//! Public generic Runtime adapter. No legacy staged-abi dependency in the application.
//! One synchronous call on the existing CAD Job thread; Remote owns the private stage.
use crate::{communication,wasm_stage::{NamedStage,StageFailure}};
use forge_wasm_host::{Runtime,RuntimeConfig,GuestIdentity,RunRequest,CommandHandler,CommandRequest,
    CallContext,HandlerError,RunReport,RuntimeEvent,PROJECT_ABI,UNIFIED_ABI,ProjectRunRequest,TransportLimits};
use forge_wasm_host::project_source::ProjectSource;
use serde_json::{Value,json};
use std::sync::{Arc,Mutex};

pub fn load_runtime(bytes:&[u8],identity:&Value)->Result<Runtime,String>{
    let field=|key:&str|identity[key].as_str().map(str::to_owned).ok_or_else(||format!("Missing execution identity {key}"));
    let abi=identity["abi"].as_u64().and_then(|n|u32::try_from(n).ok()).ok_or("Missing execution ABI")?;
    if !matches!(abi,PROJECT_ABI|UNIFIED_ABI){return Err("Unsupported execution ABI".into());}
    let mut config=RuntimeConfig::new(GuestIdentity{
        runtime_revision:field("runtime_revision")?,forge_revision:field("forge_revision")?,
        sha256:field("sha256")?,abi,
    });
    // Preserve the currently reviewed eight body creations + terminal measure.
    config.limits.max_calls=9;
    config.limits.max_exchange_bytes=128*1024;
    // Keep the reviewed CAD adapter bounds. ABI 3 supports larger transport, but
    // this consumer has not yet qualified larger native CAD messages.
    let runtime=Runtime::load_with_transport_limits(bytes,config,TransportLimits{max_request_bytes:4096,max_reply_bytes:65536}).map_err(|e|e.to_string())?;
    if runtime.info().max_request_bytes!=4096||runtime.info().max_reply_bytes!=65536{return Err("Unexpected Runtime transport limits".into());}
    Ok(runtime)
}

/// Only the trusted handler can touch this private transaction. Runtime owns
/// the handler until run returns; recover the stage for reopen/discard afterwards.
pub fn run_private(runtime:&mut Runtime,source:&str,correlation:&str,stage:NamedStage)
    ->Result<(NamedStage,RunReport),String>{
    run_input(runtime,RunInput::Source(source),correlation,stage)
}

/// The project bundle is the existing shared typed source, not a joined script.
pub fn run_private_project(runtime:&mut Runtime,project:&ProjectSource,correlation:&str,stage:NamedStage)
    ->Result<(NamedStage,RunReport),String>{
    run_input(runtime,RunInput::Project(project),correlation,stage)
}

enum RunInput<'a>{Source(&'a str),Project(&'a ProjectSource)}
fn run_input(runtime:&mut Runtime,input:RunInput<'_>,correlation:&str,stage:NamedStage)->Result<(NamedStage,RunReport),String>{
    let state=Arc::new(Mutex::new(Some(stage)));
    let handler=PrivateHandler(state.clone());
    let report=match input{
        RunInput::Source(source)=>runtime.run(RunRequest{source,correlation_id:Some(correlation)},handler,record_event),
        RunInput::Project(project)=>runtime.run_project(ProjectRunRequest{project,correlation_id:Some(correlation)},handler,record_event),
    };
    let stage=state.lock().map_err(|_|"Private CAD stage unavailable")?.take().ok_or("Missing private CAD stage")?;
    Ok((stage,report))
}

struct PrivateHandler(Arc<Mutex<Option<NamedStage>>>);
impl CommandHandler for PrivateHandler{
    fn call(&mut self,request:CommandRequest,context:CallContext)->Result<Value,HandlerError>{
        let mut guard=self.0.lock().map_err(|_|HandlerError::Failed("Private CAD stage unavailable".into()))?;
        let stage=guard.as_mut().ok_or_else(||HandlerError::Failed("Missing private CAD stage".into()))?;
        stage.call(&request.command,&request.params,context.remaining()).map_err(|error|match error{
            StageFailure::Policy|StageFailure::Sequence=>HandlerError::Denied("CAD command not authorized for this stage".into()),
            StageFailure::Timeout=>HandlerError::Timeout,
            _=>HandlerError::Failed(stage_error(error)),
        })
    }
}

/// Existing bounded Communication ring, not raw guest arguments/replies or a
/// second log service. Host events are live; guest log itself is buffered.
fn record_event(event:&RuntimeEvent){
    if let Some(sha)=event.details["project_sha256"].as_str(){
        if sha.len()==64&&sha.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){
            communication::record(&format!("Project source SHA-256 {sha}"));
        }
    }
    let command=event.command.as_deref().unwrap_or("-");
    let call=event.call_id.map(|n|n.to_string()).unwrap_or_else(||"-".into());
    let correlation=event.correlation_id.as_deref().unwrap_or("-");
    let request=event.details["request_bytes"].as_u64().map(|n|n.to_string()).unwrap_or_else(||"-".into());
    let response=event.details["response_bytes"].as_u64().map(|n|n.to_string()).unwrap_or_else(||"-".into());
    communication::record(&format!("WASM {correlation} #{} {} call={call} {command} in={request} B out={response} B",
        event.sequence,event.kind.as_str()));
}

pub fn metrics_json(report:&RunReport)->Value{
    let m=&report.metrics;
    json!({"schema":1,"status":report.status.as_str(),
        "duration_ms":report.duration.as_millis().min(u128::from(u64::MAX)) as u64,
        "attempted":m.attempted,"dispatched":m.dispatched,"delivered":m.delivered,"failed":m.failed,
        "request_bytes":m.request_bytes,"response_bytes":m.response_bytes,
        "handler_ms":m.handler_time.as_millis().min(u128::from(u64::MAX)) as u64,
        "fuel_used":m.fuel_used,"final_memory_bytes":m.final_memory_bytes,
        "last_event_sequence":report.last_event_sequence,"events_dropped":report.events_dropped,"sink_failed":report.sink_failed})
}

pub fn stage_error(error:StageFailure)->String{format!("Private WASM CAD stage failed: {error:?}")}
