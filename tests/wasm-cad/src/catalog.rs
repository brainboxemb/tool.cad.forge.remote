//! Real authored catalog source through public Runtime; no trace replay.
use forge_cad_remote::{communication,wasm_contract,wasm_execution::{load_runtime,run_private,metrics_json},wasm_stage::NamedStage};
use forge_wasmtime_probe::RunStatus;
use serde_json::{Value,json};
use std::{path::Path,time::{Duration,Instant}};

const SOURCE:&str=include_str!("../../fixtures/catalog/simple-box/model.py");
const GRANT:&str=include_str!("../../fixtures/catalog/simple-box/manifest.json");
const PARAMETER_SCHEMA:&str=include_str!("../../fixtures/catalog/simple-box/parameters.add.json");

pub(super) fn qualify(module:&Path,cli:&Path,report:&mut Value)->Result<(),String>{
    let bytes=std::fs::read(module).map_err(super::string)?;
    let identity:Value=serde_json::from_slice(&std::fs::read(module.with_file_name("execution-guest.json"))
        .map_err(super::string)?).map_err(super::string)?;
    let mut runtime=load_runtime(&bytes,&identity["identity"])?;
    let (_,mut schemas)=wasm_contract::reviewed()?;
    let grant:Value=serde_json::from_str(GRANT).map_err(super::string)?;
    let mut rows:Vec<Value>=serde_json::from_str(PARAMETER_SCHEMA).map_err(super::string)?;
    if rows.len()!=1||rows[0]["id"]!="parameters.add"{return Err("Wrong catalog schema".into());}
    schemas.insert("parameters.add".to_owned(),rows.remove(0));
    if SOURCE.matches("height_mm = 10.0").count()!=1{return Err("Unexpected exact catalog source".into());}
    let taller=SOURCE.replace("height_mm = 10.0","height_mm = 15.0");
    let duplicate=r#"from _forge_host import call
call('parameters.add','{"name":"height_mm","unit":"mm","expression":10}')
try:
    call('parameters.add','{"name":"height_mm","unit":"mm","expression":10}')
except RuntimeError:
    pass
"#;
    let unknown=r#"from _forge_host import call
try:
    call('solid.box','{"length":40,"width":30,"height":"unknown_mm","center":[0,0,0],"body_name":"Box","operation":"new"}')
except RuntimeError:
    pass
"#;
    let expression=r#"from _forge_host import call
call('parameters.add','{"name":"height_mm","unit":"mm","expression":10}')
try:
    call('solid.box','{"length":40,"width":30,"height":"height_mm","center":[0,0,"abs(height_mm)"],"body_name":"Box","operation":"new"}')
except RuntimeError:
    pass
"#;
    report["catalog_cases"]=json!([]);
    for (name,source,height,status,delivered) in [
        ("catalog-simple-box",SOURCE,10.,RunStatus::Completed,5),
        ("catalog-height-variant",taller.as_str(),15.,RunStatus::Completed,5),
        ("catalog-duplicate-declaration",duplicate,0.,RunStatus::Denied,1),
        ("catalog-unknown-reference",unknown,0.,RunStatus::Denied,0),
        ("catalog-unsupported-expression",expression,0.,RunStatus::Denied,1),
        ("catalog-fresh-recovery",SOURCE,10.,RunStatus::Completed,5),
    ]{
        let started=Instant::now();
        println!("Private CAD case starting: {name}");
        let stage=NamedStage::start(cli,&grant,&schemas).map_err(super::debug)?;
        communication::begin();
        let (stage,run)=run_private(&mut runtime,source,name,stage)?;
        let trace=communication::finish_snapshot();
        let metrics=metrics_json(&run);
        if run.status!=status||run.metrics.delivered!=delivered||run.sink_failed||run.events_dropped!=0||trace.dropped!=0{
            let discarded=stage.discard();
            return Err(format!("{name}: actual Runtime outcome mismatch: {run:?}; cleanup {discarded:?}"));
        }
        let evidence=if run.completed(){
            if !stage.ready_to_finish(){return Err("Catalog Run lacks verified terminal measurement".into());}
            let owned=stage.owned_bodies().clone();
            let saved=stage.finish(Instant::now()+Duration::from_secs(15),&owned).map_err(super::debug)?;
            let guest=run.guest.as_ref().ok_or("Missing actual guest result")?;
            verify(&saved,height)?;
            if guest["ok"]!=true||guest["bodies"]!=json!(["Box"])||guest["native_calls"]!=4
                ||!close(&guest["volumes_mm3"][0],40.*30.*height){
                return Err(format!("{name}: unexpected guest result: {guest}"));
            }
            if !trace.text().contains("parameters.add")||!trace.text().contains("solid.box")||
                !trace.text().contains("inspect.measure")||!trace.text().contains("run.completed"){
                return Err("Missing generic catalog Runtime trace".into());
            }
            saved
        }else{
            let discarded=stage.discard().map_err(super::debug)?;
            if discarded["saved"]!=false||!trace.text().contains("command.denied"){
                return Err("Denied catalog stage not discarded".into());
            }
            discarded
        };
        report["catalog_cases"].as_array_mut().unwrap().push(json!({"name":name,
            "metrics":metrics,"native":evidence,"trace":trace.as_json(),"published":false}));
        println!("Actual authored catalog Runtime verified: {name} ({:.3}s)",started.elapsed().as_secs_f64());
    }
    Ok(())
}

fn close(v:&Value,n:f64)->bool{v.as_f64().is_some_and(|x|(x-n).abs()<0.00001)}
fn verify(saved:&Value,height:f64)->Result<(),String>{
    let geom=&saved["geometry"];
    let body=&geom["bodies"][0];
    if saved["saved_file_unchanged"]!=true||saved["published"]!=false||
        saved["stage"]["cleanup_verified"]!=true||saved["reopen"]["cleanup_verified"]!=true||
        geom["body_count"]!=1||body["name"]!="Box"||body["closed"]!=true||
        !close(&body["volume_mm3"],40.*30.*height)||
        ["min","max"].iter().zip([[-20.,-15.,0.],[20.,15.,height]]).any(|(key,coords)|
            body["bbox"][*key].as_array().is_none_or(|a|a.len()!=3||a.iter().zip(coords).any(|(v,n)|!close(v,n)))){
        return Err(format!("Catalog independent geometry mismatch: {saved}"));
    }
    let params=&saved["verified_user_parameters"];
    if params.as_object().is_none_or(|p|p.len()!=3){return Err("Missing three verified catalog parameter rows".into());}
    for (name,value) in [("length_mm",40.),("width_mm",30.),("height_mm",height)]{
        let row=&params[name];
        if row["name"]!=name||row["unit"]!="mm"||!close(&row["value"],value)||
            row["expression"].as_str().and_then(|v|v.parse::<f64>().ok())!=Some(value)||
            row["used_by"].as_array().is_none_or(|r|r.is_empty()){
            return Err(format!("Catalog parameter {name} mismatch: {row}"));
        }
    }
    Ok(())
}
