//! Direct Rust consumer: actual shared Wasmtime guest -> typed CAD adapter.
use forge_cad_remote::wasm_stage::{FixedStage,StageFailure};
use forge_wasmtime_probe::{staging::{FixedPythonHost,StagePeer},staged_box::{DesktopBinding,Failure,ReopenedBox,StageCommand}};
use serde_json::{Value,json};
use std::{fs,path::Path,time::{Duration,Instant}};

struct RealPeer{stage:FixedStage}
impl StagePeer for RealPeer{
    fn call(&mut self,command:StageCommand,remaining:Duration)->Result<Vec<u8>,Failure>{
        let value=match command{
            StageCommand::Box(spec) if spec.length==60.0&&spec.width==40.0&&spec.height==10.0
                &&spec.corner==[-30.0,-20.0,-5.0]&&spec.body_name=="FixtureBody"=>self.stage.create_box(remaining),
            StageCommand::Box(_)=>return Err(Failure::Policy),
            StageCommand::Measure=>self.stage.measure(remaining),
        }.map_err(|error|match error{
            StageFailure::Timeout=>Failure::Timeout,StageFailure::Quota=>Failure::Quota,
            StageFailure::Sequence=>Failure::Sequence,_=>Failure::Host,
        })?;
        serde_json::to_vec(&value).map_err(|_|Failure::Host)
    }
}

fn main(){
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    assert_eq!(args.len(),3,"qualified shared module, CLI, evidence path");
    let result=std::thread::Builder::new().stack_size(32*1024*1024).spawn(move||{
        let mut report=json!({"result":"failed","scope":"real shared fixed WASM guest and private CAD staging; no desktop publication","cases":[]});
        let result=qualify(Path::new(&args[0]),Path::new(&args[1]),&mut report);
        if let Err(error)=&result{report["error"]=json!(error);}else{report["result"]=json!("passed");}
        fs::write(Path::new(&args[2]),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
        result
    }).unwrap().join().unwrap();
    if let Err(error)=result{eprintln!("{error}");std::process::exit(1);}
}

fn qualify(module:&Path,cli:&Path,report:&mut Value)->Result<(),String>{
    let bytes=fs::read(module).map_err(string)?;
    let mut host=FixedPythonHost::new(&bytes)?;
    let binding=DesktopBinding{document_id:"fixed-original".into(),revision:7};
    for (name,index,attempts,calls,expected,stale) in [
        ("actual-box",0,2,2,None,false),
        ("caught-denial",2,1,0,Some(Failure::Policy),false),
        ("caught-excess",4,3,2,Some(Failure::Quota),false),
        ("syntax-error",7,0,0,Some(Failure::Guest),false),
        ("stale-binding",0,2,2,Some(Failure::Stale),true),
        ("fresh-recovery",8,2,2,None,false),
    ]{
        let stage=FixedStage::start(cli).map_err(debug)?;
        let deadline=Instant::now()+Duration::from_secs(15);
        let run=host.run(index,binding.clone(),RealPeer{stage})?;
        let guest=run.guest?;
        let state=run.state;
        if state.attempts!=attempts||state.peer_calls!=calls||state.policy.calls()!=calls{
            return Err(format!("{name}: callback counts mismatch"));
        }
        let mut policy=state.policy;
        let evidence;
        let authorized;
        if policy.failure().is_some(){
            evidence=state.peer.stage.discard().map_err(debug)?;
            authorized=false;
        }else{
            // The permit must be based on actual independently reopened native
            // geometry, never guest result JSON or fixture constants.
            evidence=state.peer.stage.finish(deadline).map_err(debug)?;
            let reopened=observed(&evidence["geometry"])?;
            let mut current=binding.clone();
            if stale{current.revision+=1;}
            authorized=policy.authorize(&current,&reopened).is_ok();
        }
        if policy.failure()!=expected||authorized!=expected.is_none(){
            return Err(format!("{name}: failure {:?}, authorized {authorized}",policy.failure()));
        }
        if expected.is_none()&&(guest["ok"]!=true||guest["volumes_mm3"][0].as_f64()!=Some(24000.0)){
            return Err(format!("{name}: unexpected guest result"));
        }
        report["cases"].as_array_mut().unwrap().push(json!({"name":name,"attempts":attempts,"calls":calls,
            "authorized":authorized,"failure":expected.map(|f|format!("{f:?}")),"fuel_used":run.fuel_used,
            "native":evidence,"published":false}));
        println!("Actual shared WASM CAD verified: {name}");
    }
    Ok(())
}

fn observed(value:&Value)->Result<ReopenedBox,String>{
    let rows=value["bodies"].as_array().ok_or("Missing actual body measurements")?;
    if rows.len()!=1||value["body_count"].as_u64()!=Some(1){return Err("Expected one reopened body".into());}
    let body=&rows[0];
    let triple=|v:&Value|->Result<[f64;3],String>{
        let row=v.as_array().filter(|v|v.len()==3).ok_or("Invalid bbox")?;
        Ok([row[0].as_f64().ok_or("Invalid x")?,row[1].as_f64().ok_or("Invalid y")?,row[2].as_f64().ok_or("Invalid z")?])
    };
    Ok(ReopenedBox{body_count:rows.len(),closed:body["closed"].as_bool().ok_or("Missing closed state")?,
        body_name:body["name"].as_str().ok_or("Missing body name")?.into(),
        volume_mm3:body["volume_mm3"].as_f64().ok_or("Missing volume")?,
        min:triple(&body["bbox"]["min"])?,max:triple(&body["bbox"]["max"])?})
}
fn string(e:impl std::fmt::Display)->String{e.to_string()}
fn debug(e:impl std::fmt::Debug)->String{format!("{e:?}")}
