//! UI-independent Build/Connect lifecycle. A real or stub backend executes the same work.
use crate::{mcp, native};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Native,
    Plugin,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self { Self::Native => "native", Self::Plugin => "plugin" }
    }
}

pub trait Backend {
    fn connect(&self, mode: Mode, cli: &str, port: u16) -> Result<mcp::Token, String>;
    fn build(&self, mode: Mode, cli: &str, port: u16, source: &str, token: &mcp::Token) -> Result<Value, String>;
}

pub const DEFAULT_CAD_PORT: u16 = 27878;

pub struct NativeBackend;

impl Backend for NativeBackend {
    fn connect(&self, mode: Mode, cli: &str, port: u16) -> Result<mcp::Token, String> {
        match mode {
            Mode::Native => native::connect(cli, port),
            Mode::Plugin => mcp::connect(cli, port),
        }
    }
    fn build(&self, mode: Mode, cli: &str, port: u16, source: &str, token: &mcp::Token) -> Result<Value, String> {
        match mode {
            Mode::Native => native::build(cli, port, source, token),
            Mode::Plugin => mcp::build(cli, port, source, token),
        }
    }
}

pub enum Work {
    Connect { mode: Mode, cli: String, port: u16 },
    Build { mode: Mode, cli: String, port: u16, source: String, token: mcp::Token },
}

pub enum Reply {
    Connected(Result<mcp::Token, String>),
    Built(Result<Value, String>),
}

impl Work {
    pub fn run(self, backend: &impl Backend) -> Reply {
        match self {
            Self::Connect { mode, cli, port } => Reply::Connected(backend.connect(mode, &cli, port)),
            Self::Build { mode, cli, port, source, token } => Reply::Built(backend.build(mode, &cli, port, &source, &token)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending { Connect, Build }

pub struct Execution {
    mode: Mode,
    cli: String,
    port: u16,
    token: Option<mcp::Token>,
    pending: Option<Pending>,
    job_id: u64,
    status: &'static str,
    result: Option<Value>,
}

impl Default for Execution {
    fn default() -> Self {
        Self { mode: Mode::Native, cli: "solidcraft-cli".into(), port: DEFAULT_CAD_PORT, token: None,
               pending: None, job_id: 0, status: "idle", result: None }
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
        Ok(())
    }
    pub fn configure(&mut self, cli: String, port: u16) -> Result<(), String> {
        self.require_idle()?;
        if port == 0 { return Err("Invalid control port".into()); }
        self.cli = cli;
        self.port = port;
        self.token = None;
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
        self.pending = Some(Pending::Connect);
        Ok(Work::Connect { mode:self.mode, cli:self.cli.clone(), port:self.port })
    }
    pub fn begin_build(&mut self, source: &str) -> Result<Work, String> {
        self.require_idle()?;
        if source.trim().is_empty() || source.len() > mcp::MAX_SOURCE {
            return Err("Source must contain 1–65536 UTF-8 bytes".into());
        }
        let token = self.token.take().ok_or("Connect before building")?;
        self.pending = Some(Pending::Build);
        self.job_id += 1;
        self.status = "running";
        self.result = None;
        Ok(Work::Build { mode:self.mode, cli:self.cli.clone(), port:self.port, source:source.to_owned(), token })
    }
    pub fn complete(&mut self, reply: Reply) -> Result<String, String> {
        match (self.pending, reply) {
            (Some(Pending::Connect), Reply::Connected(result)) => {
                self.pending = None;
                match result {
                    Ok(token) => {
                        let message = format!("Connected to document {}. Native builds open a new design tab; Plugin mode requires an empty design.", token.document_id);
                        self.token = Some(token);
                        Ok(message)
                    }
                    Err(error) => Err(format!("Connection to 127.0.0.1:{} failed.\n{error}\nCheck the SolidCraft control setting, port and CLI path, then reconnect.", self.port)),
                }
            }
            (Some(Pending::Build), Reply::Built(result)) => {
                self.pending = None;
                match result {
                    Ok(result) => {
                        self.status = "success";
                        self.token = if self.mode == Mode::Native {
                            mcp::Token::from_native_revision(&result["connection"]).ok()
                        } else { None };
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
        if self.pending.take() == Some(Pending::Build) {
            self.status = "unknown_or_failed";
            self.result = Some(json!({"error":"Worker ended without a reply"}));
        }
        self.token = None;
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
        fn build(&self, mode: Mode, cli: &str, port: u16, source: &str, token: &mcp::Token) -> Result<Value, String> {
            assert_eq!(mode, self.mode);
            assert_eq!(cli, "fake-cli");
            assert_eq!(port, 1234);
            assert_eq!(source, "Box(1,2,3)");
            assert_eq!(token.document_id, "doc");
            assert_eq!(token.revision, "revision");
            if self.fail { Err("stub error".into()) } else { Ok(json!({"stub":true})) }
        }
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
        })))).unwrap();
        assert!(state.connected());
        assert_eq!(state.connection_status()["document"]["document_id"], "new-tab");
        assert_eq!(state.connection_status()["host_build"]["version"], "refreshed");
        let work = state.begin_build("Box(1,2,3)").unwrap();
        assert!(matches!(work, Work::Build { token, .. } if token.document_id == "new-tab" && token.revision == "8"));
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
