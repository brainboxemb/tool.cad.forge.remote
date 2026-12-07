//! Opt-in experimental editor backend. No native interpreter fallback.
//! The integrated preview shares one lazy Runtime between validation and CAD.
//! All initialization and guest calls occur off the UI owner.
use crate::{communication,execution::{Backend,BuildOutput,Mode,NativeBackend,ParameterRefresh,
    StageRequest,observe_staged_desktop},mcp::Token,parameters::Draft,wasm_contract,
    wasm_execution,wasm_stage::{NamedStage,VerifiedNamedStage}};
use forge_wasm_host::Runtime;
use serde_json::{Value,json};
use std::{path::Path,sync::{Arc,Mutex},time::Instant};

const GUEST:&[u8]=include_bytes!(env!("FORGE_REMOTE_STAGED_GUEST"));

#[derive(Clone,Default)]
pub struct PreviewBackend(Arc<Mutex<Option<Runtime>>>);

impl PreviewBackend{
    /// Used by Connect and offline validation. Never queue behind a different
    /// operation: the owner reserves this engine before dispatch.
    pub(crate) fn with_runtime<T>(&self,action:impl FnOnce(&mut Runtime)->Result<T,String>)->Result<T,String>{
        let mut host=self.0.try_lock().map_err(|_|"Shared WASM Runtime unavailable or busy")?;
        if host.is_none(){
            let identity=verify_packaged_identity()?;
            communication::record("Compiling qualified public WASM Runtime");
            *host=Some(wasm_execution::load_runtime(GUEST,&identity["identity"])?);
        }
        action(host.as_mut().expect("initialized Runtime"))
    }

    pub fn stage(&self,request:StageRequest)->Result<VerifiedNamedStage,String>{
        let mut host=self.0.try_lock().map_err(|_|"Shared WASM Runtime unavailable or busy")?;
        let host=host.as_mut().ok_or("Connect the WASM preview before Run")?;
        if Instant::now()>=request.deadline(){return Err("Staged Run expired".into());}
        let (contract,schemas)=wasm_contract::editor_reviewed()?;
        let source=request.source().to_owned();
        let prepared=request.project().map(|input|input.prepare_for_run()).transpose()?;
        if let Some(project)=&prepared{
            communication::record(&format!("Prepared project: {} files, {} source bytes",project.files.len(),project.source.source_bytes()));
        }
        let correlation=request.run_id().to_string();
        communication::record("Shared WASM generic Run");
        let stage=NamedStage::start_bound(request,&contract,&schemas).map_err(|error|{
            communication::record(&format!("Private CAD phase failed: stage initialization {error:?}"));
            wasm_execution::stage_error(error)
        })?;
        let (stage,report)=match prepared.as_ref(){
            Some(project)=>wasm_execution::run_private_project(host,&project.source,&correlation,stage)?,
            None=>wasm_execution::run_private(host,&source,&correlation,stage)?,
        };
        let metrics=wasm_execution::metrics_json(&report);
        let log=report.guest.as_ref().and_then(|v|v.get("log")).cloned().unwrap_or(Value::Null);
        if !report.completed()||!stage.ready_to_finish(){
            let discarded=stage.discard().is_ok();
            communication::record(if discarded{"Generic WASM execution refused; private stage discarded"}
                else{"Generic WASM execution refused; private stage cleanup not verified"});
            let code=if report.completed(){"WASM_INCOMPLETE_CAD_STAGE"}else{"WASM_RUNTIME_FAILED"};
            return Err(json!({"error":{"code":code,"message":"No CAD publication authorized; no native fallback"},
                "runtime_metrics":metrics,"log":log,"stage_discarded":discarded}).to_string());
        }
        let owned=stage.owned_bodies().clone();
        let mut verified=stage.finish_bound(&owned).map_err(|error|{
            communication::record(&format!("Private CAD phase failed: save/reopen {error:?}"));
            wasm_execution::stage_error(error)
        })?;
        verified.attach_runtime_report(metrics,log);
        Ok(verified)
    }
}

impl Backend for PreviewBackend{
    fn connect(&self,mode:Mode,cli:&str,port:u16)->Result<Token,String>{
        if !mode.uses_staged_run(){return NativeBackend.connect(mode,cli,port);}
        let path=Path::new(cli);
        if !path.is_absolute()||!path.is_file(){return Err("WASM preview requires the absolute SolidCraft CLI path".into());}
        verify_packaged_identity()?;
        let (contract,_)=wasm_contract::editor_reviewed()?;
        let version=contract["backend_version"].as_str().ok_or("Missing reviewed backend version")?;
        let check=||->Result<Token,String>{
            let token=observe_staged_desktop(cli,port)?;
            if token.host_build.as_ref().is_none_or(|build|build.version!=version){
                return Err("Connected desktop differs from the qualified backend".into());
            }
            Ok(token)
        };
        check()?;
        self.with_runtime(|_|Ok(()))?;
        // Bind the actual current desktop after potentially expensive compilation.
        check()
    }
    fn build(&self,mode:Mode,cli:&str,port:u16,source:&str,token:&Token)->Result<BuildOutput,String>{
        NativeBackend.build(mode,cli,port,source,token)
    }
    fn refresh_parameters(&self,cli:&str,port:u16,token:&Token)->Result<ParameterRefresh,String>{
        NativeBackend.refresh_parameters(cli,port,token)
    }
    fn edit_parameters(&self,cli:&str,port:u16,token:&Token,snapshot:&[u8],draft:&Draft)->Result<BuildOutput,String>{
        NativeBackend.edit_parameters(cli,port,token,snapshot,draft)
    }
}

pub fn packaged_identity()->Result<Value,String>{
    serde_json::from_str(env!("FORGE_REMOTE_STAGED_IDENTITY")).map_err(|e|e.to_string())
}

fn verify_packaged_identity()->Result<Value,String>{
    let identity=packaged_identity()?;
    let build:Value=serde_json::from_str(env!("FORGE_REMOTE_BUILD_IDENTITY")).map_err(|e|e.to_string())?;
    let id=&identity["identity"];
    if identity["schema"]!=1||identity["guest"]!="forge_unified.wasm"||id["abi"]!=forge_wasm_host::UNIFIED_ABI
        ||id["runtime_revision"]!=build["runtime"]["revision"]||id["forge_revision"]!=build["forge"]["revision"]
        ||identity["forge_step"]!=build["forge"]["step"]||!identity["lock_sha256"].as_str().is_some_and(|s|
            s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))){
        return Err("Unqualified WASM guest identity".into());
    }
    #[cfg(feature="linked-validation")]
    {
        let validation=crate::validation_worker::packaged_identity().ok_or("Missing shared validation identity")?;
        if validation["runtime_revision"]!=id["runtime_revision"]
            ||validation["forge_revision"]!=id["forge_revision"]
            ||validation["forge_step"]!=identity["forge_step"]
            ||validation["guest_sha256"]!=id["sha256"]{
            return Err("Validation and execution guest identity differ".into());
        }
    }
    // Runtime::load also checks the actual embedded guest bytes against SHA-256,
    // the ABI and the frozen Forge inventory. The trusted build verifies the manifest.
    Ok(identity)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn clones_reuse_one_compiled_runtime_and_reject_overlapping_access(){
        let backend=PreviewBackend::default();
        let clone=backend.clone();
        assert!(Arc::ptr_eq(&backend.0,&clone.0));
        let address=backend.with_runtime(|runtime|{
            assert_eq!(runtime.info().guest.abi,forge_wasm_host::UNIFIED_ABI);
            assert!(clone.with_runtime(|_|Ok(())).is_err());
            Ok(runtime as *mut Runtime as usize)
        }).unwrap();
        assert_eq!(clone.with_runtime(|runtime|Ok(runtime as *mut Runtime as usize)).unwrap(),address);
    }
}
