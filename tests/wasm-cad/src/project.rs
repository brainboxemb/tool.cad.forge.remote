//! Shared ABI 4 actual project CAD, with a portable Unicode/space workspace.
use forge_cad_remote::{communication,wasm_contract,wasm_execution::{load_runtime,run_private_project,metrics_json},wasm_stage::NamedStage};
use forge_wasmtime_probe::project_preprocessor::{prepare,ProjectInput};
use serde_json::{Value,json};
use std::{collections::BTreeMap,fs,path::{Path,PathBuf},time::{Duration,Instant}};

struct Cleanup(PathBuf);
impl Drop for Cleanup {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}

pub(super) fn qualify(module:&Path,cli:&Path,report:&mut Value)->Result<(),String>{
    let bytes=fs::read(module).map_err(super::string)?;
    let identity=super::product_identity(module)?;
    let mut runtime=load_runtime(&bytes,&identity)?;
    let (grant,schemas)=wasm_contract::editor_reviewed()?;
    let dir=std::env::temp_dir().join(format!("forge project café {}",std::process::id()));
    fs::create_dir(&dir).map_err(super::string)?;
    let cleanup=Cleanup(dir);
    let root=cleanup.0.canonicalize().map_err(super::string)?;
    let base=root.join("cbpf");
    fs::create_dir(&base).map_err(super::string)?;
    let entry="from Helper import make\nmodel = make()\n";
    let helper="from cbpf import Box\ndef make(): return Box(10,20,3,name='ProjectBody')\n";
    let helper_path=base.join("Helper.py");
    fs::write(base.join("model.py"),entry).map_err(super::string)?;
    fs::write(&helper_path,helper).map_err(super::string)?;
    let paths=[".".to_owned()];
    let prepare_input=|entry_source:&str,buffers:&BTreeMap<PathBuf,String>|
        prepare(ProjectInput{workspace_root:&root,project_dir:&base,entry:Path::new("model.py"),
            entry_source,import_paths:&paths,buffers});
    report["project_cases"]=json!([]);
    for (name,width,overlay) in [("project-source",10.,false),("project-helper-overlay",15.,true)]{
        let started=Instant::now();
        println!("Private CAD case starting: {name}");
        let buffers=if overlay{BTreeMap::from([(helper_path.clone(),helper.replace("Box(10,","Box(15,"))])}else{BTreeMap::new()};
        let prepared=prepare_input(entry,&buffers)?;
        if prepared.files.len()!=2||prepared.source.modules().len()!=1{return Err("Unexpected exact project closure".into());}
        let stage=NamedStage::start(cli,&grant,&schemas).map_err(super::debug)?;
        communication::begin();
        let (stage,run)=run_private_project(&mut runtime,&prepared.source,name,stage)?;
        let trace=communication::finish_snapshot();
        let metrics=metrics_json(&run);
        if !run.completed()||run.metrics.delivered!=2||!stage.ready_to_finish(){
            let discarded=stage.discard();
            return Err(format!("{name}: actual project Runtime mismatch: {run:?}; cleanup {discarded:?}"));
        }
        let owned=stage.owned_bodies().clone();
        let saved=stage.finish(Instant::now()+Duration::from_secs(15),&owned).map_err(super::debug)?;
        let geometry=&saved["geometry"];
        let rows=geometry["bodies"].as_array().filter(|v|v.len()==1).ok_or("Expected one reopened body")?;
        let body=&rows[0];
        let volume=width*20.*3.;
        if geometry["body_count"]!=1||body["name"]!="ProjectBody"||body["closed"]!=true
            ||body["volume_mm3"].as_f64().is_none_or(|v|!v.is_finite()||(v-volume).abs()>1e-6)
            ||saved["saved_file_unchanged"]!=true||saved["published"]!=false
            ||saved["stage"]["cleanup_verified"]!=true||saved["reopen"]["cleanup_verified"]!=true
            ||run.sink_failed||run.events_dropped!=0||trace.dropped!=0{
            return Err(format!("{name}: actual reopened project geometry mismatch: {saved}"));
        }
        let min=body["bbox"]["min"].as_array().filter(|v|v.len()==3).ok_or("Invalid bbox min")?;
        let max=body["bbox"]["max"].as_array().filter(|v|v.len()==3).ok_or("Invalid bbox max")?;
        for ((min,max),extent) in min.iter().zip(max).zip([width,20.,3.]){
            let min=min.as_f64().ok_or("Invalid bbox minimum")?;
            let max=max.as_f64().ok_or("Invalid bbox maximum")?;
            if !min.is_finite()||!max.is_finite()||(max-min-extent).abs()>1e-6{
                return Err("Wrong project body extent".into());
            }
        }
        report["project_cases"].as_array_mut().unwrap().push(json!({"name":name,"volume_mm3":volume,
            "metrics":metrics,"native":saved,"published":false}));
        println!("Actual shared WASM project CAD verified: {name}, {volume} mm³ ({:.3}s)",started.elapsed().as_secs_f64());
    }
    let started=Instant::now();
    println!("Private CAD case starting: project-missing-import");
    let missing=prepare_input("from MissingHelper import make\nmodel = make()\n",&BTreeMap::new())
        .expect_err("missing import must fail before CAD stage");
    if !missing.contains("MissingHelper")||fs::read_to_string(&helper_path).map_err(super::string)?!=helper
        ||fs::read_to_string(base.join("model.py")).map_err(super::string)?!=entry{
        return Err("Missing import or original source preservation mismatch".into());
    }
    report["project_cases"].as_array_mut().unwrap().push(json!({"name":"project-missing-import","prepared":false,"cad_started":false,"published":false}));
    println!("Actual shared WASM project CAD verified: project-missing-import ({:.3}s)",started.elapsed().as_secs_f64());
    Ok(())
}
