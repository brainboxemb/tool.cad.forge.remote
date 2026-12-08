//! Migrate the historical fixed/dynamic private CAD regressions to the exact
//! product guest and existing owner/NamedStage. No new production policy.
use forge_cad_remote::{communication,execution::{Execution,Reply},mcp::Token,
    workspace::Workspace,wasm_contract,wasm_execution::{run_private,metrics_json},
    wasm_stage::NamedStage};
use forge_wasmtime_probe::{GuestIdentity,Runtime,RuntimeConfig,RunStatus,TransportLimits};
use serde_json::{Value,json};
use std::{path::Path,time::Instant};

const FIRST:&str="from cbpf import Box\nmodel = Box(60,40,10,name='FixtureBody')\n";
const SECOND:&str="from cbpf import Box\nmodel = Box(17,21,3,name='OtherBody')\n";
const SYNTAX:&str="from cbpf import Box\nmodel = Box(\n";
const SYMBOLIC:&str="from cbpf import Box\nw = 17\nd = 21\nh = 3\nmodel = Box(w,d,h,name='OtherBody')\n";
const DENIED:&str="from cbpf import Box\nfrom _forge_host import call\ntry:\n    call('document.open','{}')\nexcept RuntimeError:\n    pass\nmodel = Box(60,40,10,name='FixtureBody')\n";
const EXCESS:&str=r#"from cbpf import Box
from _forge_host import call
model = Box(60,40,10,name='FixtureBody')
call('solid.box','{"length":60,"width":40,"height":10,"corner":[-30,-20,-5],"body_name":"FixtureBody","operation":"new"}')
call('inspect.measure','{}')
try:
    call('inspect.measure','{}')
except RuntimeError:
    raise RuntimeError('caught callback quota')
raise AssertionError('quota unexpectedly allowed')
"#;

pub(super) fn qualify(runtime:&mut Runtime,bytes:&[u8],identity:&Value,cli:&Path,report:&mut Value)->Result<(),String>{
    // The historical quota fixture deliberately admits exactly two callbacks.
    // Only the test's limit changes; the guest bytes and transport stay exact.
    let mut config=RuntimeConfig::new(GuestIdentity{
        runtime_revision:identity["runtime_revision"].as_str().ok_or("Missing Runtime identity")?.into(),
        forge_revision:identity["forge_revision"].as_str().ok_or("Missing Forge identity")?.into(),
        sha256:identity["sha256"].as_str().ok_or("Missing guest hash")?.into(),
        abi:forge_wasmtime_probe::UNIFIED_ABI,
    });
    config.limits.max_calls=2;
    config.limits.max_exchange_bytes=128*1024;
    let started=Instant::now();
    let mut quota=Runtime::load_with_transport_limits(bytes,config,
        TransportLimits{max_request_bytes:4096,max_reply_bytes:65536}).map_err(super::string)?;
    let seconds=started.elapsed().as_secs_f64();
    report["runtime_setup_seconds"]["quota"]=json!(seconds);
    println!("Private quota Runtime setup: {seconds:.3}s");
    let (contract,schemas)=wasm_contract::reviewed()?;
    report["historical_cases_abi"]=json!(4);
    for (name,source,body,dims,status,dispatched,delivered,stale) in [
        ("actual-box",FIRST,"FixtureBody",[60.,40.,10.],RunStatus::Completed,2,2,false),
        ("caught-denial",DENIED,"",[0.;3],RunStatus::Denied,1,0,false),
        ("caught-excess",EXCESS,"",[0.;3],RunStatus::LimitExceeded,2,2,false),
        ("syntax-error",SYNTAX,"",[0.;3],RunStatus::GuestFailed,0,0,false),
        ("stale-binding",FIRST,"FixtureBody",[60.,40.,10.],RunStatus::Completed,2,2,true),
        ("fresh-recovery",FIRST,"FixtureBody",[60.,40.,10.],RunStatus::Completed,2,2,false),
        ("source-a",FIRST,"FixtureBody",[60.,40.,10.],RunStatus::Completed,2,2,false),
        ("source-b",SECOND,"OtherBody",[17.,21.,3.],RunStatus::Completed,2,2,false),
        ("source-syntax-error",SYNTAX,"",[0.;3],RunStatus::GuestFailed,0,0,false),
        ("source-caught-denial",DENIED,"",[0.;3],RunStatus::Denied,1,0,false),
        ("source-stale",SECOND,"OtherBody",[17.,21.,3.],RunStatus::Completed,2,2,true),
        ("source-fresh-recovery",SECOND,"OtherBody",[17.,21.,3.],RunStatus::Completed,2,2,false),
        ("source-symbolic-unsupported",SYMBOLIC,"",[0.;3],RunStatus::Denied,1,0,false),
    ]{
        let mut workspace=Workspace::default();
        workspace.set_source(source,workspace.revision(),true)?;
        let model=workspace.active_model();
        let mut owner=Execution::default();
        owner.configure(cli.to_str().ok_or("Non-UTF-8 CLI")?.into(),1)?;
        owner.begin_connect()?;
        // No real desktop in the private gate. The existing MCP stub and
        // actual desktop-stale publication gate exercise desktop revision.
        owner.complete(Reply::Connected(Ok(Token{document_id:"private-fixture".into(),revision:"7".into(),host_build:None})))?;
        let (id,request)=owner.begin_staged_model_run(&model)?;
        let stage=NamedStage::start_bound(request,&contract,&schemas).map_err(super::debug)?;
        communication::begin();
        let host=if name=="caught-excess"{&mut quota}else{&mut *runtime};
        let (stage,run)=run_private(host,source,name,stage)?;
        let trace=communication::finish_snapshot();
        if run.status!=status||run.metrics.dispatched!=dispatched||run.metrics.delivered!=delivered
            ||run.sink_failed||run.events_dropped!=0||trace.dropped!=0
            ||(name=="caught-excess"&&run.metrics.attempted!=3){
            let cleanup=stage.discard();
            return Err(format!("{name}: actual unified regression mismatch: {run:?}; cleanup {cleanup:?}"));
        }
        let metrics=metrics_json(&run);
        let mut rejection=None;
        let (native,authorized)=if run.completed(){
            let guest=run.guest.as_ref().ok_or("Missing guest result")?;
            let owned=stage.owned_bodies().clone();
            let verified=stage.finish_bound(&owned).map_err(super::debug)?;
            let evidence=verified.evidence().clone();
            check_geometry(&evidence,guest,body,dims)?;
            if stale{
                workspace.set_source("from cbpf import Box\nmodel = Box(1,2,3)\n",workspace.revision(),true)?;
                let error=match owner.authorize_staged_publication(verified,&workspace.active_model()){
                    Ok(_)=>return Err("Stale source received a publication permit".into()),
                    Err(error)=>error,
                };
                if error!="Source changed before staged publication"||owner.busy(){
                    return Err(format!("{name}: incorrect stale-owner rejection: {error}"));
                }
                rejection=Some(error);
                (evidence,false)
            }else{
                let permit=owner.authorize_staged_publication(verified,&workspace.active_model())?;
                // This gate is private: never call publish, even on success.
                drop(permit);
                owner.worker_lost();
                (evidence,true)
            }
        }else{
            if matches!(name,"syntax-error"|"source-syntax-error")&&
                run.guest.as_ref().is_none_or(|g|g["diagnostic"]["code"]!="MODEL_SYNTAX_ERROR"){
                return Err(format!("{name}: missing actual syntax diagnostic: {:?}",run.guest));
            }
            let discarded=stage.discard().map_err(super::debug)?;
            if discarded["saved"]!=false{return Err("Failed run saved a model".into());}
            let _=owner.reject_staging(id,"Private fixture rejected");
            (discarded,false)
        };
        if native["published"]!=false||native["stage"]["cleanup_verified"]!=true||owner.busy(){
            return Err(format!("{name}: incomplete cleanup or unexpected publication"));
        }
        report["cases"].as_array_mut().ok_or("Missing case inventory")?.push(json!({
            "name":name,"authorized":authorized,"published":false,
            "owner_rejection":rejection,"metrics":metrics,"native":native
        }));
        println!("Actual unified historical CAD regression verified: {name}");
    }
    Ok(())
}

fn check_geometry(native:&Value,guest:&Value,body:&str,dims:[f64;3])->Result<(),String>{
    let close=|value:&Value,target:f64|value.as_f64().is_some_and(|v|(v-target).abs()<0.00001);
    let volume=dims.iter().product::<f64>();
    let geometry=&native["geometry"];
    let rows=geometry["bodies"].as_array().ok_or("Missing measured bodies")?;
    if rows.len()!=1||geometry["body_count"]!=1||rows[0]["name"]!=body||
        rows[0]["closed"]!=true||!close(&rows[0]["volume_mm3"],volume)||
        guest["ok"]!=true||guest["bodies"]!=json!([body])||
        guest["native_calls"]!=1||!close(&guest["volumes_mm3"][0],volume)||
        native["saved_file_unchanged"]!=true||native["reopen"]["cleanup_verified"]!=true||
        native["saved_bytes"].as_u64().is_none_or(|v|v==0){
        return Err(format!("Independent historical CAD geometry mismatch: {native}; guest {guest}"));
    }
    for (key,sign) in [("min",-0.5),("max",0.5)]{
        let coordinates=rows[0]["bbox"][key].as_array().ok_or("Missing bounding box")?;
        if coordinates.len()!=3||coordinates.iter().zip(dims).any(|(v,d)|!close(v,sign*d)){
            return Err(format!("Independent bounding box mismatch: {native}"));
        }
    }
    Ok(())
}
