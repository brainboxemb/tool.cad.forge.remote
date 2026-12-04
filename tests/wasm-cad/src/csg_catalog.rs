//! Actual unchanged catalog ForgeScript through the public generic Runtime.
//! Native observations are independent acceptance data, never command replay.
use forge_cad_remote::{communication,wasm_contract,wasm_execution::{load_runtime,run_private,metrics_json},wasm_stage::NamedStage};
use forge_wasmtime_probe::RunStatus;
use serde_json::{Value,json};
use std::{path::Path,time::{Duration,Instant}};

const SOURCE:&str=include_str!("../../fixtures/catalog/csg-cube/model.py");
const GRANT:&str=include_str!("../../fixtures/catalog/csg-cube/manifest.json");

pub(super) fn qualify(module:&Path,cli:&Path,report:&mut Value)->Result<(),String>{
    let bytes=std::fs::read(module).map_err(super::string)?;
    let identity:Value=serde_json::from_slice(&std::fs::read(module.with_file_name("execution-guest.json"))
        .map_err(super::string)?).map_err(super::string)?;
    let mut runtime=load_runtime(&bytes,&identity["identity"])?;
    let (_,mut schemas)=wasm_contract::reviewed()?;
    let grant:Value=serde_json::from_str(GRANT).map_err(super::string)?;
    for (name,raw) in [
        ("parameters.add",include_str!("../../fixtures/catalog/simple-box/parameters.add.json")),
        ("solid.cylinder",include_str!("../../fixtures/catalog/csg-cube/solid.cylinder.json")),
        ("solid.combine",include_str!("../../fixtures/catalog/csg-cube/solid.combine.json")),
    ]{
        let mut rows:Vec<Value>=serde_json::from_str(raw).map_err(super::string)?;
        if rows.len()!=1||rows[0]["id"]!=name{return Err("Wrong reviewed CSG schema".into());}
        schemas.insert(name.to_owned(),rows.remove(0));
    }
    let baseline:Value=serde_json::from_str(include_str!("../../fixtures/catalog/csg-cube/measurements.json")).map_err(super::string)?;
    let edited:Value=serde_json::from_str(include_str!("../../fixtures/catalog/csg-cube/parameter-verification.json")).map_err(super::string)?;
    if edited["before_geometry"]!=baseline||SOURCE.matches("size_mm = 50").count()!=1{return Err("Unexpected exact CSG references".into());}
    let larger=SOURCE.replace("size_mm = 50","size_mm = 60");
    let foreign=r#"from _forge_host import call
call('solid.sphere','{"radius":10,"center":[0,0,0],"body_name":"Body","operation":"new"}')
try:
    call('solid.box','{"length":10,"width":10,"height":10,"center":[0,0,0],"targets":["Foreign"],"operation":"intersect"}')
except RuntimeError:
    pass
"#;
    let duplicate=r#"from _forge_host import call
call('solid.sphere','{"radius":10,"center":[0,0,0],"body_name":"Body","operation":"new"}')
call('solid.sphere','{"radius":3,"center":[0,0,0],"body_name":"Tool","operation":"new"}')
try:
    call('solid.combine','{"target":"Body","tools":["Tool","Tool"],"keep_tools":false,"operation":"cut"}')
except RuntimeError:
    pass
"#;
    report["csg_catalog_cases"]=json!([]);
    for (name,source,size,status,delivered,reference) in [
        ("csg-original",SOURCE,50.,RunStatus::Completed,8,Some(&baseline[0])),
        ("csg-size-variant",larger.as_str(),60.,RunStatus::Completed,8,Some(&edited["edits"][0]["after_geometry"][0])),
        ("csg-foreign-target",foreign,0.,RunStatus::Denied,1,None),
        ("csg-duplicate-tools",duplicate,0.,RunStatus::Denied,2,None),
        ("csg-fresh-recovery",SOURCE,50.,RunStatus::Completed,8,Some(&baseline[0])),
    ]{
        let stage=NamedStage::start(cli,&grant,&schemas).map_err(super::debug)?;
        communication::begin();
        let (stage,run)=run_private(&mut runtime,source,name,stage)?;
        let trace=communication::finish_snapshot();
        let metrics=metrics_json(&run);
        if run.status!=status||run.metrics.delivered!=delivered||run.sink_failed||run.events_dropped!=0||trace.dropped!=0{
            let discarded=stage.discard();
            return Err(format!("{name}: actual CSG Runtime outcome mismatch: {run:?}; trace {}; cleanup {discarded:?}",trace.text()));
        }
        let native=if let Some(reference)=reference{
            if !stage.ready_to_finish(){return Err("CSG Run lacks verified terminal measurement".into());}
            let owned=stage.owned_bodies().clone();
            let saved=stage.finish(Instant::now()+Duration::from_secs(15),&owned).map_err(super::debug)?;
            verify(&saved,reference,size)?;
            let guest=run.guest.as_ref().ok_or("Missing actual CSG guest result")?;
            if guest["ok"]!=true||guest["bodies"]!=json!(["CsgCube"])||guest["native_calls"]!=7
                ||!close(&guest["volumes_mm3"][0],&reference["volume_mm3"],0.01){
                return Err(format!("{name}: unexpected guest result: {guest}"));
            }
            for command in ["parameters.add","solid.sphere","solid.box","solid.cylinder","solid.combine","inspect.measure","run.completed"]{
                if !trace.text().contains(command){return Err(format!("Missing CSG Runtime trace: {command}"));}
            }
            saved
        }else{
            let discarded=stage.discard().map_err(super::debug)?;
            if discarded["saved"]!=false||!trace.text().contains("command.denied"){
                return Err("Denied CSG stage not discarded".into());
            }
            discarded
        };
        report["csg_catalog_cases"].as_array_mut().unwrap().push(json!({"name":name,
            "metrics":metrics,"native":native,"trace":trace.as_json(),"published":false}));
        println!("Actual authored CSG Runtime verified: {name}");
    }
    Ok(())
}

fn close(a:&Value,b:&Value,tolerance:f64)->bool{
    a.as_f64().zip(b.as_f64()).is_some_and(|(x,y)|(x-y).abs()<=tolerance)
}
fn verify(saved:&Value,reference:&Value,size:f64)->Result<(),String>{
    let geom=&saved["geometry"];
    let body=&geom["bodies"][0];
    if saved["saved_file_unchanged"]!=true||saved["published"]!=false||
        saved["stage"]["cleanup_verified"]!=true||saved["reopen"]["cleanup_verified"]!=true||
        geom["body_count"]!=1||body["name"]!="CsgCube"||body["closed"]!=true||
        !close(&body["volume_mm3"],&reference["volume_mm3"],0.01){
        return Err(format!("Independent CSG geometry mismatch: {saved}"));
    }
    for (actual,expected) in [("min","minimum"),("max","maximum")]{
        let a=body["bbox"][actual].as_array().ok_or("Missing actual CSG bounds")?;
        let b=reference[expected].as_array().ok_or("Missing reference CSG bounds")?;
        if a.len()!=3||b.len()!=3||!a.iter().zip(b).all(|(x,y)|close(x,y,1e-5)){
            return Err(format!("Independent CSG bounds mismatch: {saved}"));
        }
    }
    let params=saved["verified_user_parameters"].as_object().ok_or("Missing CSG parameters")?;
    let row=&saved["verified_user_parameters"]["size_mm"];
    if params.len()!=1||row["name"]!="size_mm"||row["unit"]!="mm"||row["value"].as_f64()!=Some(size)||
        row["expression"].as_str().and_then(|v|v.parse::<f64>().ok())!=Some(size)||
        row["used_by"].as_array().is_none_or(|a|a.len()!=10){
        return Err(format!("CSG parameter observation mismatch: {params:?}"));
    }
    Ok(())
}
