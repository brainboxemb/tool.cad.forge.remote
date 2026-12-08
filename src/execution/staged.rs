//! Experimental two-phase use of the existing Execution owner. No product Run
//! switch or Assistant authorization. Only the trusted host receives this request.
use super::{Execution,Mode,Pending,Reply,RunId,Work};
use crate::{forge_model::{ForgeModel,ModelSummary},mcp,project::ProjectInputs,
    process_transport::solidcraft_stage::VerifiedNamedStage};
use std::{path::Path,sync::{Arc,atomic::{AtomicU8,Ordering}},time::{Duration,Instant}};

const STAGING:u8=0;
const AUTHORIZED:u8=1;
const PUBLISHING:u8=2;
const COMPLETED:u8=3;
const REVOKED:u8=4;

struct StageBinding {
    id:RunId,
    model:ModelSummary,
    trusted_source:bool,
    isolated_single_source:bool,
    source:String,
    project:Option<ProjectInputs>,
    cli:String,
    port:u16,
    desktop:mcp::Token,
    deadline:Instant,
    phase:AtomicU8,
}

/// Owner lifetime revokes any outstanding request or permit. No second job.
pub(super) struct OwnerStage(Arc<StageBinding>);
impl OwnerStage {
    pub(super) fn completed(&self)->bool{self.0.phase.load(Ordering::Acquire)==COMPLETED}
}
impl Drop for OwnerStage {
    fn drop(&mut self){self.0.phase.store(REVOKED,Ordering::Release);}
}

/// Move-only owner request. It cannot be constructed by a guest or cloned by
/// the consumer. Its shared identity is private to the Execution controller.
pub struct StageRequest(Arc<StageBinding>);

/// Internal job identity, never an externally constructible publication grant.
pub(crate) struct StageTicket(Arc<StageBinding>);

impl StageRequest {
    pub fn source(&self)->&str{&self.0.source}
    pub(crate) fn project(&self)->Option<&ProjectInputs>{self.0.project.as_ref()}
    pub(crate) fn run_id(&self)->RunId{self.0.id}
    pub(crate) fn ticket(&self)->StageTicket{StageTicket(self.0.clone())}
    pub fn cli(&self)->&Path{Path::new(&self.0.cli)}
    pub fn deadline(&self)->Instant{self.0.deadline}
    pub(crate) fn desktop(&self)->&mcp::Token{&self.0.desktop}
    pub(crate) fn port(&self)->u16{self.0.port}
    pub(crate) fn execution_active(&self)->bool{
        self.0.phase.load(Ordering::Acquire)==STAGING&&Instant::now()<self.0.deadline
    }
    pub(crate) fn begin_publication(&self)->bool{
        self.0.phase.compare_exchange(AUTHORIZED,PUBLISHING,Ordering::AcqRel,Ordering::Acquire).is_ok()
    }
    pub(crate) fn publication_active(&self)->bool{
        self.0.phase.load(Ordering::Acquire)==PUBLISHING&&Instant::now()<self.0.deadline
    }
    pub(crate) fn finish_publication(&self){
        let _=self.0.phase.compare_exchange(PUBLISHING,COMPLETED,Ordering::AcqRel,Ordering::Acquire);
    }
}

/// A stage authorized once by its exact Run owner. Publication consumes it.
pub struct AuthorizedPublication(VerifiedNamedStage);
impl AuthorizedPublication {
    pub fn publish(self)->Reply{Reply::Built(self.0.publish())}
    pub(crate) fn matches(&self,ticket:&StageTicket)->bool{Arc::ptr_eq(&self.0.request().0,&ticket.0)}
}

/// Actual experimental connect uses the existing desktop MCP session.
pub fn observe_staged_desktop(cli:&str,port:u16)->Result<mcp::Token,String>{
    let mut session=mcp::Session::desktop(cli,port,None,&["execute","version"])?;
    let mut token=session.native_token()?;
    token.host_build=Some(session.app_build().ok_or("Missing actual desktop version")?);
    Ok(token)
}

impl Execution {
    pub fn begin_staged_model_run(&mut self,model:&ForgeModel)->Result<(RunId,StageRequest),String>{
        self.begin_staged_run(model,None)
    }

    /// Bind the whole immutable local project input to the existing owner.
    pub fn begin_staged_project_run(&mut self,model:&ForgeModel,project:ProjectInputs)->Result<(RunId,StageRequest),String>{
        if !self.mode.uses_staged_run(){return Err("Project Run requires the isolated WASM execution route".into());}
        if project.entry_source!=model.source{return Err("Project entry differs from active source".into());}
        project.check_run_permissions([&project.entry])?;
        self.begin_staged_run(model,Some(project))
    }

    fn begin_staged_run(&mut self,model:&ForgeModel,project:Option<ProjectInputs>)->Result<(RunId,StageRequest),String>{
        if self.mode!=Mode::Native&&!self.mode.uses_staged_run(){return Err("Experimental staging requires a desktop CAD connection".into());}
        let isolated_single_source=self.mode.uses_staged_run()&&project.is_none();
        let (id,work)=if isolated_single_source&&model.bounded_source(){
            self.begin_authorized_model_work(model)?
        }else{self.begin_model_work(model)?};
        let Work::Build{cli,port,source,token,..}=work else{unreachable!()};
        if let Some(project)=&project{self.runs.bind_project(id,project.workspace_revision);}
        let binding=Arc::new(StageBinding{id,model:model.summary.clone(),trusted_source:model.can_run(),isolated_single_source,source,project,cli,port,
            desktop:token,deadline:Instant::now()+Duration::from_secs(30),phase:AtomicU8::new(STAGING)});
        self.pending_stage=Some(OwnerStage(binding.clone()));
        Ok((id,StageRequest(binding)))
    }

    /// The owner is still busy: neither editor nor other CAD work may interleave.
    /// No final reply is accepted until this stage is authorized or rejected.
    pub fn authorize_staged_publication(&mut self,stage:VerifiedNamedStage,
                                      current:&ForgeModel)->Result<AuthorizedPublication,String>{
        self.authorize_staged(stage,current,None)
    }

    /// Project publication requires the current whole-workspace revision and
    /// unchanged selected root in addition to the ordinary entry identity.
    pub fn authorize_staged_project_publication(&mut self,stage:VerifiedNamedStage,
                                      current:&ForgeModel,workspace_revision:u64,root:Option<&Path>)->Result<AuthorizedPublication,String>{
        self.authorize_staged(stage,current,Some((workspace_revision,root)))
    }

    fn authorize_staged(&mut self,stage:VerifiedNamedStage,current:&ForgeModel,
                        project_context:Option<(u64,Option<&Path>)>)->Result<AuthorizedPublication,String>{
        let request=stage.request();
        if !self.owns_request(request){return Err("Stage belongs to a different or completed Run".into());}
        if let Err(reason)=check_current(&request.0,current,Instant::now()).and_then(|_|check_project_context(request.project(),project_context)){
            let id=request.0.id;
            let _=self.reject_staging(id,reason);
            return Err(reason.into());
        }
        if request.0.phase.compare_exchange(STAGING,AUTHORIZED,Ordering::AcqRel,Ordering::Acquire).is_err(){
            return Err("Stage is no longer awaiting authorization".into());
        }
        Ok(AuthorizedPublication(stage))
    }

    pub fn reject_staging(&mut self,id:RunId,reason:&str)->Result<String,String>{
        if !self.pending_stage.as_ref().is_some_and(|binding|binding.0.id==id){
            return Err("No matching staged Run".into());
        }
        self.pending_stage=None;
        self.complete(Reply::Built(Err(reason.into())))
    }

    fn owns_request(&self,request:&StageRequest)->bool{
        self.pending==Some(Pending::Build)&&self.job_id==request.0.id.0&&
            self.pending_stage.as_ref().is_some_and(|expected|Arc::ptr_eq(&expected.0,&request.0))
    }
}

fn check_current(binding:&StageBinding,current:&ForgeModel,now:Instant)->Result<(),&'static str>{
    if now>=binding.deadline{return Err("Staged Run expired before authorization");}
    if current.can_run()!=binding.trusted_source||
        !(current.can_run()||(binding.isolated_single_source&&current.bounded_source())){
        return Err("Local Run permission no longer available");
    }
    if current.summary!=binding.model||current.source!=binding.source{
        return Err("Source changed before staged publication");
    }
    Ok(())
}

fn check_project_context(project:Option<&ProjectInputs>,context:Option<(u64,Option<&Path>)>)->Result<(),&'static str>{
    let Some(project)=project else{return Ok(());};
    let Some((revision,root))=context else{return Err("Missing current project owner context");};
    let base=project.descriptor.path.parent().ok_or("Missing project directory")?;
    let effective_root=root.filter(|root|base.starts_with(root)).unwrap_or(base);
    if revision!=project.workspace_revision||effective_root!=project.root{
        return Err("Project workspace changed before staged publication");
    }
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{forge_model::Origin,workspace::Workspace,forge_run::RunState};
    fn connected()->Execution{
        let mut e=Execution::default();
        e.begin_connect().unwrap();
        e.complete(Reply::Connected(Ok(mcp::Token{document_id:"doc".into(),revision:"7".into(),host_build:None}))).unwrap();
        e
    }
    #[test]
    fn project_context_requires_current_workspace_and_selected_root(){
        let folder=tempfile::tempdir().unwrap();
        let root=folder.path().canonicalize().unwrap();
        let base=root.join("project");
        std::fs::create_dir(&base).unwrap();
        let entry=base.join("model.py");
        let helper=base.join("Helper.py");
        std::fs::write(&entry,"import Helper\n").unwrap();
        std::fs::write(&helper,"pass\n").unwrap();
        std::fs::write(base.join("proj.yml"),"schema: 1\nentry: model.py\nimport_paths: [.]\n").unwrap();
        let mut w=Workspace::default();
        w.open(entry.clone()).unwrap();
        let entry_id=w.active_id();
        w.open(helper).unwrap();
        w.select(entry_id).unwrap();
        let project=ProjectInputs::capture(&w,Some(&root)).unwrap().unwrap();
        assert!(check_project_context(Some(&project),Some((w.revision(),Some(&root)))).is_ok());
        assert!(check_project_context(Some(&project),None).is_err());
        assert!(check_project_context(Some(&project),Some((w.revision(),Some(&base)))).is_err());
        let helper_model=w.models().into_iter().find(|m|m.id.0!=entry_id).unwrap();
        w.update_model(helper_model.id,helper_model.revision,"changed",Origin::Local).unwrap();
        assert!(check_project_context(Some(&project),Some((w.revision(),Some(&root)))).is_err());
        assert!(check_project_context(None,None).is_ok());
    }
    #[cfg(feature="wasm-run-preview")]
    #[test]
    fn assistant_source_only_enters_explicit_isolated_single_source_run(){
        let mut w=Workspace::default();
        let id=w.create_model("Agent box","from cbpf import Box\nmodel = Box(20,10,5)",Origin::Assistant).unwrap();
        w.select(id.0).unwrap();
        let model=w.active_model();
        assert!(!model.can_run()&&model.bounded_source());
        let mut native=connected();
        assert!(native.begin_model_run(&model).is_err());
        assert!(native.begin_staged_model_run(&model).is_err());
        let mut isolated=Execution::default();
        isolated.set_mode(Mode::WasmPreview).unwrap();
        isolated.begin_connect().unwrap();
        isolated.complete(Reply::Connected(Ok(mcp::Token{document_id:"doc".into(),revision:"7".into(),host_build:None}))).unwrap();
        assert!(isolated.begin_model_run(&model).is_err());
        let (run,request)=isolated.begin_staged_model_run(&model).unwrap();
        assert_eq!(isolated.model_run(run).unwrap().summary_json()["assistant_origin"],true);
        assert!(check_current(&request.0,&model,Instant::now()).is_ok());
        let updated=w.update_model(id,model.summary.revision,"model = Box(2,3,4)",Origin::Assistant).unwrap();
        assert!(check_current(&request.0,&updated,Instant::now()).is_err());
        assert!(check_current(&request.0,&model,request.deadline()).is_err());
        assert!(isolated.reject_staging(run,"fixture cancellation").is_err());
        assert!(w.ai_origin()&&!w.can_build());
    }

    #[test]
    fn dropping_owner_revokes_even_an_authorized_request(){
        let mut w=Workspace::default();
        w.set_source("model = Box(1,2,3)",w.revision(),true).unwrap();
        let mut e=connected();
        let (_,request)=e.begin_staged_model_run(&w.active_model()).unwrap();
        request.0.phase.store(AUTHORIZED,Ordering::Release);
        drop(e);
        assert!(!request.begin_publication());
        assert!(!request.publication_active());
    }
    #[test]
    fn exact_owner_source_permission_and_deadline_are_required(){
        let mut w=Workspace::default();
        w.set_source("from cbpf import Box\nmodel = Box(1,2,3)",w.revision(),true).unwrap();
        let model=w.active_model();
        let mut e=connected();
        let mut other=connected();
        let (id,request)=e.begin_staged_model_run(&model).unwrap();
        let (_,foreign)=other.begin_staged_model_run(&model).unwrap();
        assert!(e.busy()&&e.owns_request(&request)&&!e.owns_request(&foreign));
        assert_eq!(e.model_run(id).unwrap().state,RunState::Running);
        assert!(e.begin_model_run(&model).is_err());
        assert!(check_current(&request.0,&model,Instant::now()).is_ok());
        assert!(check_current(&request.0,&model,request.deadline()).is_err());
        let mut altered=model.clone();altered.source.push_str("\n# different");
        assert!(check_current(&request.0,&altered,Instant::now()).is_err());
        w.update_model(model.summary.id,model.summary.revision,"model = Box(2,3,4)",Origin::Assistant).unwrap();
        assert!(check_current(&request.0,&w.active_model(),Instant::now()).is_err());
        assert!(e.reject_staging(id,"denied fixture").is_err());
        assert!(!e.busy()&&!e.owns_request(&request));
        assert_eq!(e.model_run(id).unwrap().state,RunState::UnknownOrFailed);
        assert!(e.reject_staging(id,"replay").is_err());
        assert!(other.complete(Reply::Built(Ok(serde_json::json!({"unverified":true}).into()))).is_err());
        assert!(!other.busy());
    }
}
