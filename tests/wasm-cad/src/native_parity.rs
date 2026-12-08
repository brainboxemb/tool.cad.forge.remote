//! Exact shared authored native fixtures supplied by the existing Python inventory.
//! No new permission, production interface or CAD schema. Python independently
//! checks the same analytic volume and closed-body assertions as the native gate.
use forge_cad_remote::{communication,wasm_contract,wasm_execution::{run_private,metrics_json},wasm_stage::NamedStage};
use forge_wasmtime_probe::{Runtime,RunStatus};
use serde_json::{Value,json};
use std::{fs,path::Path,time::{Duration,Instant}};

pub(super) fn qualify(runtime:&mut Runtime,cli:&Path,input:&Path,report:&mut Value)->Result<(),String>{
    let fixtures:Vec<Value>=serde_json::from_slice(&fs::read(input).map_err(super::string)?).map_err(super::string)?;
    if fixtures.len()!=3{return Err("Unexpected native parity fixture count".into());}
    let (contract,schemas)=wasm_contract::reviewed()?;
    report["native_parity_cases"]=json!([]);
    for fixture in fixtures{
        let name=fixture["name"].as_str().ok_or("Missing parity fixture ID")?;
        let source=fixture["source"].as_str().ok_or("Missing parity fixture source")?;
        let success=fixture.get("expected_volumes_mm3").is_some();
        if success==fixture.get("expected_code").is_some(){return Err("Ambiguous parity expectation".into());}
        let started=Instant::now();
        println!("Private native parity case starting: {name}");
        let stage=NamedStage::start(cli,&contract,&schemas).map_err(super::debug)?;
        communication::begin();
        let (stage,run)=run_private(runtime,source,name,stage)?;
        let trace=communication::finish_snapshot();
        let status=if success{RunStatus::Completed}else{RunStatus::GuestFailed};
        if run.status!=status||run.sink_failed||run.events_dropped!=0||trace.dropped!=0{
            let discarded=stage.discard();
            return Err(format!("{name}: actual parity Runtime mismatch: {run:?}; cleanup {discarded:?}"));
        }
        let native=if success{
            if !stage.ready_to_finish(){return Err("Parity run lacks terminal private measurement".into());}
            let owned=stage.owned_bodies().clone();
            stage.finish(Instant::now()+Duration::from_secs(15),&owned).map_err(super::debug)?
        }else{
            stage.discard().map_err(super::debug)?
        };
        report["native_parity_cases"].as_array_mut().ok_or("Missing parity report")?.push(json!({
            "fixture":fixture,"metrics":metrics_json(&run),"guest":run.guest,"native":native,
            "trace_dropped":trace.dropped,"published":false
        }));
        println!("Actual shared native parity case executed: {name} ({:.3}s)",started.elapsed().as_secs_f64());
    }
    Ok(())
}
