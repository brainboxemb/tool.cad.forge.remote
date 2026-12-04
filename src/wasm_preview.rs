//! Opt-in experimental editor backend. No native interpreter fallback.
//! A compiled shared Wasmtime host is prepared off the UI owner on Connect
//! and reused by the existing one-job-at-a-time Run lifecycle.
use crate::{communication,execution::{Backend,BuildOutput,Mode,NativeBackend,ParameterRefresh,
    StageRequest,observe_staged_desktop},mcp::Token,parameters::Draft,wasm_contract,
    wasm_stage::{NamedStage,VerifiedNamedStage,StageFailure}};
use forge_wasm_host::{named_policy::{BackendIdentity,NamedCommand,BACKEND_VERSION,REGISTRY_SHA256,REFERENCE_REVISION},
    staged_box::Failure,staging::{NamedPeer,SourcePythonHost,StagePeer}};
use serde_json::Value;
use std::{path::Path,sync::{Arc,Mutex},time::{Duration,Instant}};

const GUEST:&[u8]=include_bytes!(env!("FORGE_REMOTE_STAGED_GUEST"));

#[derive(Clone,Default)]
pub struct PreviewBackend(Arc<Mutex<Option<SourcePythonHost>>>);

impl PreviewBackend{
    pub fn stage(&self,request:StageRequest)->Result<VerifiedNamedStage,String>{
        let mut host=self.0.lock().map_err(|_|"WASM host unavailable")?;
        let host=host.as_mut().ok_or("Connect the WASM preview before Run")?;
        if Instant::now()>=request.deadline(){return Err("Staged Run expired".into());}
        let (contract,schemas)=wasm_contract::reviewed()?;
        let source=request.source().as_bytes().to_vec();
        communication::record("Shared WASM named Run");
        let stage=NamedStage::start_bound(request,&contract,&schemas).map_err(stage_error)?;
        let run=host.run_named(&source,Peer(stage))?;
        let state=run.state;
        if state.policy.failure().is_some()||!state.policy.finished()
            ||run.guest.as_ref().is_err()||run.guest.as_ref().is_ok_and(|guest|guest["ok"]!=true){
            state.peer.0.discard().map_err(stage_error)?;
            communication::record("Shared WASM policy denied source; private stage discarded");
            return Err("WASM named capability rejected this source; no CAD published and no native fallback".into());
        }
        state.peer.0.finish_bound(state.policy.bodies()).map_err(stage_error)
    }
}

impl Backend for PreviewBackend{
    fn connect(&self,mode:Mode,cli:&str,port:u16)->Result<Token,String>{
        if !mode.uses_staged_run(){return NativeBackend.connect(mode,cli,port);}
        let path=Path::new(cli);
        if !path.is_absolute()||!path.is_file(){return Err("WASM preview requires the absolute SolidCraft CLI path".into());}
        verify_packaged_identity()?;
        let check=||->Result<Token,String>{
            let token=observe_staged_desktop(cli,port)?;
            if token.host_build.as_ref().is_none_or(|build|build.version!=BACKEND_VERSION){
                return Err("Connected desktop differs from the qualified named backend".into());
            }
            Ok(token)
        };
        check()?;
        let mut host=self.0.lock().map_err(|_|"WASM host unavailable")?;
        if host.is_none(){
            communication::record("Compiling qualified shared WASM guest");
            *host=Some(SourcePythonHost::new(GUEST)?);
        }
        // The user may change tabs during compilation. Bind the actual current
        // desktop at completion, not the earlier observation.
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

fn verify_packaged_identity()->Result<(),String>{
    let identity=packaged_identity()?;
    let build:Value=serde_json::from_str(env!("FORGE_REMOTE_BUILD_IDENTITY")).map_err(|e|e.to_string())?;
    let (manifest,_)=wasm_contract::reviewed()?;
    if identity["runtime_revision"]!=build["runtime"]["revision"]||identity["forge_revision"]!=build["forge"]["revision"]
        ||identity["forge_step"]!=build["forge"]["step"]||identity["guest_sha256"].as_str().is_none_or(|v|v.len()!=64||
            !v.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')))
        ||manifest["backend_version"]!=BACKEND_VERSION||manifest["registry_sha256"]!=REGISTRY_SHA256
        ||manifest["reference_revision"]!=REFERENCE_REVISION{
        return Err("Unqualified WASM guest or backend schema identity".into());
    }
    Ok(())
}

struct Peer(NamedStage);
impl NamedPeer for Peer{
    fn backend_identity(&self)->BackendIdentity{
        BackendIdentity{version:self.0.version().to_owned(),registry_sha256:self.0.reference_registry().to_owned()}
    }
}
impl StagePeer<NamedCommand> for Peer{
    fn call(&mut self,cmd:NamedCommand,remaining:Duration)->Result<Vec<u8>,Failure>{
        communication::record(&format!("Approved named CAD callback: {}",cmd.name()));
        let value=self.0.call(cmd.name(),cmd.params(),remaining).map_err(|e|match e{
            StageFailure::Timeout=>Failure::Timeout,StageFailure::Quota=>Failure::Quota,
            StageFailure::Sequence=>Failure::Sequence,StageFailure::Policy=>Failure::Policy,_=>Failure::Host,
        })?;
        serde_json::to_vec(&value).map_err(|_|Failure::Host)
    }
}
fn stage_error(error:StageFailure)->String{format!("Private WASM CAD stage failed: {error:?}")}
