//! UI-independent Build/Connect lifecycle. A real or stub backend executes the same work.
use crate::{mcp, native,forge_model::{ForgeModel,ModelId},forge_run::{ForgeRun,History,RunId}};
use serde_json::{Value, json};
use crate::parameters::{Binding, Draft};
use std::sync::Arc;
#[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
mod staged;
#[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
pub use staged::{StageRequest,AuthorizedPublication,observe_staged_desktop};
#[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
pub(crate) use staged::StageTicket;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Native,
    Plugin,
    #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
    WasmPreview,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Native => "native", Self::Plugin => "plugin",
            #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
            Self::WasmPreview => "wasm-preview",
        }
    }
    pub const fn choices()->&'static [Self]{
        &[Self::Native,Self::Plugin,
          #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
          Self::WasmPreview]
    }
    pub fn from_name(name:&str)->Option<Self>{Self::choices().iter().copied().find(|mode|mode.name()==name)}
    pub fn uses_staged_run(self)->bool{
        #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
        { self==Self::WasmPreview }
        #[cfg(not(all(any(target_os="linux",windows),feature="wasm-run-preview")))]
        { false }
    }
    pub fn supports_parameter_refresh(self)->bool{
        self==Self::Native||self.uses_staged_run()
    }
    pub fn label(self)->&'static str{
        match self{
            Self::Native=>"Native",Self::Plugin=>"Plugin",
            #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
            Self::WasmPreview=>"WASM (experimental)",
        }
    }
}

/// Immutable native design bytes are private to the application, never RPC metadata.
pub struct BuildOutput {
    pub result: Value,
    pub snapshot: Option<Arc<[u8]>>,
}

impl From<Value> for BuildOutput {
    fn from(result: Value) -> Self { Self { result, snapshot: None } }
}

/// Read-only observation of one exact native document across a stable revision.
pub struct ParameterRefresh {
    pub token:mcp::Token,
    pub table:Value,
}

pub trait Backend {
    fn connect(&self, mode: Mode, cli: &str, port: u16) -> Result<mcp::Token, String>;
    fn build(&self, mode: Mode, cli: &str, port: u16, source: &str, token: &mcp::Token) -> Result<BuildOutput, String>;
    fn refresh_parameters(&self,_cli:&str,_port:u16,_token:&mcp::Token)->Result<ParameterRefresh,String>{
        Err("Read-only parameter observation unavailable".into())
    }
    fn edit_parameters(&self, _cli: &str, _port: u16, _token: &mcp::Token,
                       _snapshot: &[u8], _draft: &Draft) -> Result<BuildOutput, String> {
        Err("Parameter editing requires the native runtime".into())
    }
}

pub const DEFAULT_CAD_PORT: u16 = 27878;

pub struct NativeBackend;

impl Backend for NativeBackend {
    fn connect(&self, mode: Mode, cli: &str, port: u16) -> Result<mcp::Token, String> {
        match mode {
            Mode::Native => native::connect(cli, port),
            Mode::Plugin => mcp::connect(cli, port),
            #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
            Mode::WasmPreview=>Err("Use the qualified WASM preview backend".into()),
        }
    }
    fn build(&self, mode: Mode, cli: &str, port: u16, source: &str, token: &mcp::Token) -> Result<BuildOutput, String> {
        match mode {
            Mode::Native => native::build(cli, port, source, token),
            Mode::Plugin => mcp::build(cli, port, source, token).map(Into::into),
            #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
            Mode::WasmPreview=>Err("WASM Run must use the staged owner lifecycle".into()),
        }
    }
    fn refresh_parameters(&self,cli:&str,port:u16,token:&mcp::Token)->Result<ParameterRefresh,String>{
        native::refresh_parameters(cli,port,token)
    }
    fn edit_parameters(&self, cli: &str, port: u16, token: &mcp::Token,
                       snapshot: &[u8], draft: &Draft) -> Result<BuildOutput, String> {
        native::edit_parameters(cli, port, token, snapshot, draft)
    }
}

pub enum Work {
    Connect { mode: Mode, cli: String, port: u16 },
    Build { mode: Mode, cli: String, port: u16, source: String, token: mcp::Token },
    RefreshParameters { cli:String,port:u16,token:mcp::Token },
    EditParameters { cli: String, port: u16, token: mcp::Token, snapshot: Arc<[u8]>, draft: Draft },
}

pub enum Reply {
    Connected(Result<mcp::Token, String>),
    Built(Result<BuildOutput, String>),
    Refreshed(Result<ParameterRefresh,String>),
}

impl Work {
    pub fn run(self, backend: &impl Backend) -> Reply {
        match self {
            Self::Connect { mode, cli, port } => Reply::Connected(backend.connect(mode, &cli, port)),
            Self::Build { mode, cli, port, source, token } => Reply::Built(backend.build(mode, &cli, port, &source, &token)),
            Self::RefreshParameters{cli,port,token}=>Reply::Refreshed(backend.refresh_parameters(&cli,port,&token)),
            Self::EditParameters { cli, port, token, snapshot, draft } => Reply::Built(backend.edit_parameters(&cli, port, &token, &snapshot, &draft)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending { Connect, Build, Refresh }

pub struct Execution {
    mode: Mode,
    cli: String,
    port: u16,
    token: Option<mcp::Token>,
    pending: Option<Pending>,
    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    pending_stage: Option<staged::OwnerStage>,
    job_id: u64,
    runs:History,
    status: &'static str,
    result: Option<Value>,
    snapshot: Option<Arc<[u8]>>,
}

impl Default for Execution {
    fn default() -> Self {
        Self { mode: Mode::Native, cli: "solidcraft-cli".into(), port: DEFAULT_CAD_PORT, token: None,
               pending: None, job_id: 0, runs:History::default(), status: "idle", result: None, snapshot: None,
               #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
               pending_stage:None }
    }
}

impl Execution {
    pub fn mode(&self) -> Mode { self.mode }
    pub fn cli(&self) -> &str { &self.cli }
    pub fn port(&self) -> u16 { self.port }
    pub fn busy(&self) -> bool { self.pending.is_some() }
    pub fn connected(&self) -> bool { self.token.is_some() && !self.busy() }
    pub fn set_mode(&mut self, mode: Mode) -> Result<(), String> {
        self.require_idle()?;
        self.mode = mode;
        self.token = None;
        self.snapshot = None;
        Ok(())
    }
    pub fn configure(&mut self, cli: String, port: u16) -> Result<(), String> {
        self.require_idle()?;
        if port == 0 { return Err("Invalid control port".into()); }
        self.cli = cli;
        self.port = port;
        self.token = None;
        self.snapshot = None;
        Ok(())
    }
    pub fn host_build(&self) -> Option<&mcp::HostBuild> { self.token.as_ref()?.host_build.as_ref() }
    pub fn connection_status(&self) -> Value {
        json!({
            "mode": self.mode.name(),
            "port": self.port,
            "state": if self.busy() {"busy"} else if self.connected() {"connected"} else {"disconnected"},
            "document":self.token.as_ref().map(|t| json!({"document_id":t.document_id,"revision":t.revision})),
            "host_build":self.host_build().map(mcp::HostBuild::as_json)
        })
    }
    pub fn build_status(&self) -> Value {
        json!({"job_id":self.job_id,"state":self.status,"result":self.result})
    }
    pub fn begin_connect(&mut self) -> Result<Work, String> {
        self.require_idle()?;
        self.token = None;
        self.snapshot = None;
        self.pending = Some(Pending::Connect);
        Ok(Work::Connect { mode:self.mode, cli:self.cli.clone(), port:self.port })
    }
    /// Start a source run using the existing CAD work queue. No backend call here.
    pub fn begin_model_run(&mut self,model:&ForgeModel)->Result<(RunId,Work),String>{
        if self.mode.uses_staged_run(){return Err("WASM Run requires staged authorization".into());}
        self.begin_model_work(model)
    }

    fn begin_model_work(&mut self,model:&ForgeModel)->Result<(RunId,Work),String>{
        if !model.can_run(){return Err("Model is empty or not authorized to run".into());}
        self.begin_authorized_model_work(model)
    }

    fn begin_authorized_model_work(&mut self,model:&ForgeModel)->Result<(RunId,Work),String>{
        let work=self.begin_build_work(&model.source)?;
        let id=RunId(self.job_id);
        self.runs.start(id,model.summary.clone());
        self.runs.bind_assistant_origin(id,!model.can_run());
        Ok((id,work))
    }

    pub fn model_run(&self,id:RunId)->Option<&ForgeRun>{self.runs.get(id)}
    pub fn model_runs(&self,id:ModelId)->impl Iterator<Item=&ForgeRun>{self.runs.list(id)}

    pub fn begin_build(&mut self, source: &str) -> Result<Work, String> {
        if self.mode.uses_staged_run(){return Err("WASM Run requires staged authorization".into());}
        self.begin_build_work(source)
    }

    fn begin_build_work(&mut self, source:&str)->Result<Work,String>{
        self.require_idle()?;
        if source.trim().is_empty() || source.len() > mcp::MAX_SOURCE {
            return Err("Source must contain 1–65536 UTF-8 bytes".into());
        }
        let token = self.token.take().ok_or("Connect before building")?;
        self.snapshot = None;
        self.pending = Some(Pending::Build);
        self.job_id += 1;
        self.status = "running";
        self.result = None;
        Ok(Work::Build { mode:self.mode, cli:self.cli.clone(), port:self.port, source:source.to_owned(), token })
    }
    pub fn parameter_binding(&self, source_tab: u64, source_revision: u64) -> Option<Binding> {
        if self.mode != Mode::Native || self.busy() || self.snapshot.is_none() { return None; }
        let token = self.token.as_ref()?;
        Some(Binding { source_tab, source_revision, document_id:token.document_id.clone(),
                       document_revision:token.revision.clone() })
    }

    /// Only observe the currently bound native document; no implicit selection or mutation.
    pub fn begin_parameter_refresh(&mut self)->Result<Work,String>{
        self.require_idle()?;
        if !self.mode.supports_parameter_refresh(){return Err("Refresh requires a bound desktop CAD session".into());}
        let token=self.token.clone().ok_or("Connect before refreshing")?;
        self.pending=Some(Pending::Refresh);
        Ok(Work::RefreshParameters{cli:self.cli.clone(),port:self.port,token})
    }

    pub fn begin_parameter_edit(&mut self, draft: &Draft, source_tab: u64,
                                source_revision: u64) -> Result<Work, String> {
        self.require_idle()?;
        let current = self.parameter_binding(source_tab, source_revision)
            .ok_or("No verified generated design snapshot")?;
        draft.changes(&current)?;
        let token = self.token.take().expect("verified binding has a token");
        let snapshot = self.snapshot.take().expect("verified binding has a snapshot");
        self.pending = Some(Pending::Build);
        self.job_id += 1;
        self.status = "running";
        self.result = None;
        Ok(Work::EditParameters { cli:self.cli.clone(), port:self.port, token,
            snapshot, draft:draft.clone() })
    }

    pub fn complete(&mut self, reply: Reply) -> Result<String, String> {
        #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
        if let Some(stage)=self.pending_stage.take(){
            if !stage.completed()||!matches!(&reply,Reply::Built(_)){
                drop(stage);
                self.worker_lost();
                return Err("Staged Run has not completed authorized publication".into());
            }
            // Dropping the owner guard also prevents any later use.
            drop(stage);
        }
        match (self.pending, reply) {
            (Some(Pending::Connect), Reply::Connected(result)) => {
                self.pending = None;
                match result {
                    Ok(token) => {
                        let description=if self.mode.uses_staged_run(){
                            "Experimental WASM Run supports only the qualified named Box/Sphere subset; no native fallback."
                        }else{"Native builds open a new design tab; Plugin mode requires an empty design."};
                        let message = format!("Connected to document {}. {description}", token.document_id);
                        self.token = Some(token);
                        Ok(message)
                    }
                    Err(error) => Err(format!("Connection to 127.0.0.1:{} failed.\n{error}\nCheck the SolidCraft control setting, port and CLI path, then reconnect.", self.port)),
                }
            }
            (Some(Pending::Refresh),Reply::Refreshed(result))=>{
                self.pending=None;
                let expected=self.token.take().ok_or("Missing refresh binding")?;
                match result{
                    Ok(observed) if observed.token.document_id==expected.document_id=>{
                        let changed=observed.token.revision!=expected.revision;
                        if changed{self.snapshot=None;}
                        self.token=Some(observed.token);
                        Ok(if self.snapshot.is_some(){"Parameters refreshed; generated snapshot still current."}else{
                            "Parameters refreshed from SolidCraft. Read-only; Run again before editing."}.into())
                    }
                    Ok(_)=>{self.snapshot=None;Err("Active document changed; reconnect before Run.".into())}
                    Err(error)=>{self.snapshot=None;Err(error)}
                }
            }
            (Some(Pending::Build), Reply::Built(result)) => {
                self.pending = None;
                self.runs.complete(RunId(self.job_id),&result);
                match result {
                    Ok(output) => {
                        let result = output.result;
                        self.status = "success";
                        self.token = if self.mode == Mode::Native || self.mode.uses_staged_run() {
                            mcp::Token::from_native_revision(&result["connection"]).ok()
                        } else { None };
                        self.snapshot = if self.token.is_some() { output.snapshot } else { None };
                        let followup = if self.token.is_some() {
                            "Connected; ready for next Run."
                        } else { "Reconnect before next Run." };
                        let message = format!("Run reply (verify in CAD). {followup}\n{result:#}");
                        self.result = Some(result);
                        Ok(message)
                    }
                    Err(error) => {
                        self.status = "unknown_or_failed";
                        self.result = Some(json!({"error":error}));
                        Err(format!("{error}\nReconnect before retrying; an interrupted build may have committed."))
                    }
                }
            }
            _ => {
                self.worker_lost();
                Err("Unexpected worker reply. Reconnect and verify the CAD document.".into())
            }
        }
    }
    pub fn worker_lost(&mut self) {
        #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
        { self.pending_stage=None; }
        if self.pending.take() == Some(Pending::Build) {
            self.runs.lost(RunId(self.job_id));
            self.status = "unknown_or_failed";
            self.result = Some(json!({"error":"Worker ended without a reply"}));
        }
        self.token = None;
        self.snapshot = None;
    }

    fn require_idle(&self) -> Result<(), String> {
        if self.busy() { Err("Operation already running".into()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Stub { mode: Mode, fail: bool }

    impl Backend for Stub {
        fn connect(&self, mode: Mode, cli: &str, port: u16) -> Result<mcp::Token, String> {
            assert_eq!(mode, self.mode);
            assert_eq!(cli, "fake-cli");
            assert_eq!(port, 1234);
            Ok(mcp::Token {document_id:"doc".into(), revision:"revision".into(),
                host_build: (mode == Mode::Native).then(||mcp::HostBuild {version:"fixture".into(),commit:None})})
        }
        fn build(&self, mode: Mode, cli: &str, port: u16, source: &str, token: &mcp::Token) -> Result<BuildOutput, String> {
            assert_eq!(mode, self.mode);
            assert_eq!(cli, "fake-cli");
            assert_eq!(port, 1234);
            assert_eq!(source, "Box(1,2,3)");
            assert_eq!(token.document_id, "doc");
            assert_eq!(token.revision, "revision");
            if self.fail { Err("stub error".into()) } else { Ok(json!({"stub":true}).into()) }
        }
    }

    #[test]
    fn model_run_is_bound_to_source_revision_and_uses_existing_worker(){
        use crate::{workspace::Workspace,forge_model::Origin,forge_run::RunState};
        let mut models=Workspace::default();
        let id=models.create_model("Box","Box(1,2,3)",Origin::Local).unwrap();
        let model=models.model(id).unwrap();
        let mut execution=Execution::default();
        let stub=Stub{mode:Mode::Native,fail:false};
        execution.configure("fake-cli".into(),1234).unwrap();
        let connect=execution.begin_connect().unwrap();
        execution.complete(connect.run(&stub)).unwrap();
        let (run,work)=execution.begin_model_run(&model).unwrap();
        assert_eq!(execution.model_run(run).unwrap().state,RunState::Running);
        assert!(execution.begin_model_run(&model).is_err());
        let next=models.update_model(id,model.summary.revision,"Box(9,9,9)",Origin::Local).unwrap();
        assert!(next.summary.revision>model.summary.revision);
        execution.complete(work.run(&stub)).unwrap();
        let result=execution.model_run(run).unwrap();
        assert_eq!(result.model,model.summary);
        assert_eq!(result.state,RunState::Succeeded);
        assert_eq!(execution.model_runs(id).count(),1);
        let ai=models.create_model("Agent","Box(1,2,3)",Origin::Assistant).unwrap();
        assert!(execution.begin_model_run(&models.model(ai).unwrap()).is_err());
    }

    #[test]
    fn lost_model_run_has_terminal_unknown_state(){
        use crate::{workspace::Workspace,forge_model::Origin,forge_run::RunState};
        let mut models=Workspace::default();
        let id=models.create_model("Box","Box(1,2,3)",Origin::Local).unwrap();
        let model=models.model(id).unwrap();
        let mut execution=Execution::default();
        let stub=Stub{mode:Mode::Native,fail:false};
        execution.configure("fake-cli".into(),1234).unwrap();
        let connect=execution.begin_connect().unwrap();
        execution.complete(connect.run(&stub)).unwrap();
        let (run,_work)=execution.begin_model_run(&model).unwrap();
        execution.worker_lost();
        assert_eq!(execution.model_run(run).unwrap().state,RunState::UnknownOrFailed);
        assert_eq!(execution.model_run(run).unwrap().diagnostic_code.as_deref(),Some("WORKER_LOST"));
    }

    #[test]
    fn default_control_port_and_run_label() {
        assert_eq!(Execution::default().port(), 27878);
        assert_eq!(crate::commands::Command::Build.label(), "Run");
        assert_eq!(crate::commands::Command::Build.id(), "build.start");
    }

    #[test]
    fn both_modes_use_same_guarded_lifecycle() {
        for mode in [Mode::Native, Mode::Plugin] {
            let mut state = Execution::default();
            let stub = Stub { mode, fail:false };
            state.set_mode(mode).unwrap();
            state.configure("fake-cli".into(), 1234).unwrap();
            assert!(state.begin_build("Box(1,2,3)").is_err());
            let work = state.begin_connect().unwrap();
            assert!(state.busy());
            assert!(state.set_mode(mode).is_err());
            assert!(state.begin_connect().is_err());
            state.complete(work.run(&stub)).unwrap();
            assert!(state.connected());
            assert!(state.begin_build("").is_err());
            assert!(state.connected());
            let work = state.begin_build("Box(1,2,3)").unwrap();
            assert_eq!(state.build_status()["state"], "running");
            assert!(state.begin_build("Box(1,2,3)").is_err());
            state.complete(work.run(&stub)).unwrap();
            assert_eq!(state.build_status()["state"], "success");
            assert_eq!(state.build_status()["result"]["stub"], true);
            assert!(!state.connected());
            assert!(state.begin_build("Box(1,2,3)").is_err());
        }
    }

    #[test]
    fn connection_failure_names_actual_endpoint() {
        let mut state = Execution::default();
        state.configure("missing-cli".into(), 27879).unwrap();
        state.begin_connect().unwrap();
        let error = state.complete(Reply::Connected(Err("CLI not found".into()))).unwrap_err();
        assert!(error.contains("127.0.0.1:27879"));
        assert!(error.contains("CLI not found"));
        assert!(!state.connected());
    }

    #[test]
    fn verified_native_publication_keeps_connection() {
        let mut state = Execution::default();
        let stub = Stub { mode: Mode::Native, fail: false };
        state.configure("fake-cli".into(), 1234).unwrap();
        let work = state.begin_connect().unwrap();
        state.complete(work.run(&stub)).unwrap();
        state.begin_build("Box(1,2,3)").unwrap();
        state.complete(Reply::Built(Ok(json!({
            "connection": {"document_id":"new-tab","revision":8,"host_build":{"mode":"app","version":"refreshed"}}
        }).into()))).unwrap();
        assert!(state.connected());
        assert_eq!(state.connection_status()["document"]["document_id"], "new-tab");
        assert_eq!(state.connection_status()["host_build"]["version"], "refreshed");
        let work = state.begin_build("Box(1,2,3)").unwrap();
        assert!(matches!(work, Work::Build { token, .. } if token.document_id == "new-tab" && token.revision == "8"));
    }

    #[test]
    fn edit_requires_immutable_snapshot_and_current_source_binding() {
        let mut state = Execution::default();
        let stub = Stub { mode:Mode::Native, fail:false };
        state.configure("fake-cli".into(), 1234).unwrap();
        let work = state.begin_connect().unwrap();
        state.complete(work.run(&stub)).unwrap();
        assert!(state.parameter_binding(1,3).is_none());
        state.begin_build("Box(1,2,3)").unwrap();
        state.complete(Reply::Built(Ok(BuildOutput {
            result:json!({"connection":{"document_id":"generated","revision":8}}),
            snapshot:Some(Arc::from(&b"immutable design"[..]))
        }))).unwrap();
        let binding = state.parameter_binding(1,3).unwrap();
        let mut draft = Draft::from_snapshot(binding.clone(), &json!([{
            "name":"width_mm","expression":"60","unit":"mm","display_value":60,
            "source":"user","uses":[],"error":null
        }])).unwrap();
        draft.set_value(&binding,"width_mm",80.0).unwrap();
        assert!(state.begin_parameter_edit(&draft,2,3).is_err());
        assert!(state.begin_parameter_edit(&draft,1,4).is_err());
        let work = state.begin_parameter_edit(&draft,1,3).unwrap();
        assert!(matches!(work, Work::EditParameters { snapshot, .. } if &*snapshot == b"immutable design"));
        assert!(state.busy());
        state.worker_lost();
        assert!(state.parameter_binding(1,3).is_none());
    }

    #[test]
    fn refresh_preserves_snapshot_only_for_exact_revision(){
        let mut state=Execution::default();
        state.begin_connect().unwrap();
        state.complete(Reply::Connected(Ok(mcp::Token{document_id:"original".into(),revision:"1".into(),host_build:None}))).unwrap();
        state.begin_build("Box(1,2,3)").unwrap();
        state.complete(Reply::Built(Ok(BuildOutput{result:json!({"connection":{"document_id":"generated","revision":8}}),
            snapshot:Some(Arc::from(&b"immutable"[..]))}))).unwrap();
        for revision in ["8","9"]{
            let work=state.begin_parameter_refresh().unwrap();
            assert!(matches!(work,Work::RefreshParameters{token,..} if token.document_id=="generated"&&token.revision=="8"));
            assert!(state.busy());
            state.complete(Reply::Refreshed(Ok(ParameterRefresh{token:mcp::Token{document_id:"generated".into(),
                revision:revision.into(),host_build:None},table:json!([])}))).unwrap();
            assert_eq!(state.parameter_binding(1,3).is_some(),revision=="8");
            assert!(state.connected());
        }
        state.begin_parameter_refresh().unwrap();
        assert!(state.complete(Reply::Refreshed(Ok(ParameterRefresh{token:mcp::Token{document_id:"wrong".into(),revision:"9".into(),
            host_build:None},table:json!([])}))).is_err());
        assert!(!state.connected()&&state.snapshot.is_none());
    }

    #[test]
    fn failure_or_mode_change_never_retains_connection() {
        let mut state = Execution::default();
        let stub = Stub {mode:Mode::Native, fail:true};
        state.configure("fake-cli".into(), 1234).unwrap();
        let work = state.begin_connect().unwrap();
        state.complete(work.run(&stub)).unwrap();
        let work = state.begin_build("Box(1,2,3)").unwrap();
        assert!(state.complete(work.run(&stub)).is_err());
        assert_eq!(state.build_status()["state"], "unknown_or_failed");
        assert!(!state.connected());
        let work = state.begin_connect().unwrap();
        state.complete(work.run(&stub)).unwrap();
        state.set_mode(Mode::Plugin).unwrap();
        assert!(!state.connected());
        assert_eq!(state.connection_status()["mode"], "plugin");
        assert!(state.connection_status()["host_build"].is_null());
    }
}
