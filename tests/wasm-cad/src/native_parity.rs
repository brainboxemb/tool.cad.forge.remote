//! Technical-only authored native fixture through the shared public Runtime.
//! Reuse the exact existing source, reviewed schemas and private save/reopen;
//! no desktop executable, no alternate geometry interpreter or publication.
use forge_cad_remote::{wasm_contract,wasm_execution::{run_private,metrics_json},wasm_stage::NamedStage};
use serde_json::{Value,json};
use std::{path::Path,time::{Duration,Instant}};

const SOURCE:&str=include_str!("../../fixtures/models/parameter_box.py");
const PARITY:&str=include_str!("../../fixtures/native-parity/manifest.json");
const PARAMETER_SCHEMA:&str=include_str!("../../fixtures/catalog/simple-box/parameters.add.json");

pub(super) fn qualify(module:&Path,cli:&Path,report:&mut Value)->Result<(),String>{
    let mut runtime=super::named::load(module)?;
    let (_,mut schemas)=wasm_contract::reviewed()?;
    // Only the three commands this fixture needs: do not negotiate unused
    // sketch/cylinder schemas or enlarge the qualified transport budgets.
    let mut grant:Value=serde_json::from_str(PARITY).map_err(super::string)?;
    grant["commands"].as_object_mut().ok_or("Missing parity grants")?
        .retain(|name,_|matches!(name.as_str(),"parameters.add"|"solid.box"|"inspect.measure"));
    schemas.retain(|name,_|matches!(name.as_str(),"solid.box"|"inspect.measure"));
    let mut rows:Vec<Value>=serde_json::from_str(PARAMETER_SCHEMA).map_err(super::string)?;
    if rows.len()!=1||rows[0]["id"]!="parameters.add"{return Err("Wrong reviewed parameter schema".into());}
    schemas.insert("parameters.add".to_owned(),rows.remove(0));
    if SOURCE.matches("width_mm = 60").count()!=1{return Err("Native fixture identity changed".into());}
    let wider=SOURCE.replace("width_mm = 60","width_mm = 80");
    report["native_parity_cases"]=json!([]);
    for (name,source,width,volume,bbox) in [
        ("native-parametric-box",SOURCE,60.,30780.,[27.,28.5,5.]),
        ("native-parametric-width-variant",wider.as_str(),80.,56980.,[37.,38.5,5.]),
    ]{
        let stage=NamedStage::start(cli,&grant,&schemas).map_err(super::debug)?;
        let (stage,run)=run_private(&mut runtime,source,name,stage)?;
        let metrics=metrics_json(&run);
        if !run.completed()||run.metrics.delivered!=6||run.sink_failed||run.events_dropped!=0
            ||!stage.ready_to_finish(){
            let discarded=stage.discard();
            return Err(format!("{name}: incomplete authored parity run: {run:?}; cleanup {discarded:?}"));
        }
        let owned=stage.owned_bodies().clone();
        let saved=stage.finish(Instant::now()+Duration::from_secs(15),&owned).map_err(super::debug)?;
        let geom=&saved["geometry"];
        let body=&geom["bodies"][0];
        let close=|v:&Value,n:f64|v.as_f64().is_some_and(|x|(x-n).abs()<0.00001);
        if saved["saved_file_unchanged"]!=true||saved["published"]!=false||
            saved["backend"]["live_selected_schemas_matched"]!=true||
            saved["backend"]["live_verified_commands"]!=json!(["inspect.measure","parameters.add","solid.box"])||
            geom["body_count"]!=1||body["name"]!="Box"||body["closed"]!=true||
            !close(&body["volume_mm3"],volume)||
            ["min","max"].iter().zip([bbox.map(|n|-n),bbox]).any(|(key,coords)|
                body["bbox"][*key].as_array().is_none_or(|a|a.len()!=3||a.iter().zip(coords).any(|(v,n)|!close(v,n)))){
            return Err(format!("{name}: independent native baseline geometry mismatch: {saved}"));
        }
        let params=&saved["verified_user_parameters"];
        if params.as_object().is_none_or(|p|p.len()!=4){return Err("Expected four actual user rows".into());}
        for (parameter,value,unit) in [("width_mm",width,"mm"),("wall_mm",3.,"mm"),("height_mm",10.,"mm"),("scale_ratio",2.,"")]{
            let row=&params[parameter];
            if row["name"]!=parameter||row["unit"]!=unit||!close(&row["value"],value)||
                row["used_by"].as_array().is_none_or(|r|r.is_empty()){
                return Err(format!("{name}: actual parameter {parameter} mismatch: {row}"));
            }
        }
        report["native_parity_cases"].as_array_mut().unwrap().push(json!({
            "name":name,"volume_mm3":volume,"metrics":metrics,"native":saved}));
    }
    Ok(())
}
