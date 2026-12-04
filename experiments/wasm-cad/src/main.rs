//! Direct Rust consumer: actual shared Wasmtime guest -> typed CAD adapter.
use forge_cad_remote::wasm_stage::{BoxInput,BoxStage,LengthInput,ParametricBoxInput,StageFailure};
use forge_wasmtime_probe::{staging::{FixedPythonHost,SourcePythonHost,StagePeer},staged_box::{DesktopBinding,Failure,ReopenedBox,StageCommand}};
use forge_wasmtime_probe::staged_parameters::Length;
use serde_json::{Value,json};
use std::{fs,path::Path,time::{Duration,Instant}};

struct RealPeer{stage:BoxStage}
impl StagePeer for RealPeer{
    fn call(&mut self,command:StageCommand,remaining:Duration)->Result<Vec<u8>,Failure>{
        let value=match command{
            StageCommand::Box(spec)=>self.stage.create_box(BoxInput{
                dimensions:[spec.length,spec.width,spec.height],corner:spec.corner,name:spec.body_name,
            },remaining),
            StageCommand::Measure=>self.stage.measure(remaining),
            StageCommand::AddLength(d)=>self.stage.add_length(d.name(),d.value(),remaining),
            StageCommand::ParametricBox(m)=>self.stage.create_parametric_box(ParametricBoxInput{
                dimensions:m.dimensions.map(|d|match d{
                    Length::Literal(n)=>LengthInput::Literal(n),
                    Length::Reference(name)=>LengthInput::Reference(name),
                }),center:m.center,expected:BoxInput{
                    dimensions:[m.expected.length,m.expected.width,m.expected.height],
                    corner:m.expected.corner,name:m.expected.body_name,
                }
            },remaining),
        }.map_err(|error|match error{
            StageFailure::Timeout=>Failure::Timeout,StageFailure::Quota=>Failure::Quota,
            StageFailure::Sequence=>Failure::Sequence,StageFailure::Policy=>Failure::Policy,_=>Failure::Host,
        })?;
        serde_json::to_vec(&value).map_err(|_|Failure::Host)
    }
}

fn main(){
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    assert_eq!(args.len(),4,"fixed module, dynamic module, CLI, evidence path");
    let result=std::thread::Builder::new().stack_size(32*1024*1024).spawn(move||{
        let mut report=json!({"result":"failed","scope":"real shared fixed and dynamic WASM guests and private CAD staging; no desktop publication","cases":[]});
        let result=qualify(Path::new(&args[0]),Path::new(&args[2]),&mut report)
            .and_then(|_|qualify_source(Path::new(&args[1]),Path::new(&args[2]),&mut report));
        if let Err(error)=&result{report["error"]=json!(error);}else{report["result"]=json!("passed");}
        fs::write(Path::new(&args[3]),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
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
        let stage=BoxStage::start(cli).map_err(debug)?;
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

fn qualify_source(module:&Path,cli:&Path,report:&mut Value)->Result<(),String>{
    let bytes=fs::read(module).map_err(string)?;
    let mut host=SourcePythonHost::new(&bytes)?;
    let binding=DesktopBinding{document_id:"source-original".into(),revision:9};
    // These sources arrive at runtime in the same compiled guest. The second
    // model has a different name and dimensions, not a precompiled fixture.
    let first="from forge import Box\nmodel = Box(60,40,10,name='FixtureBody')\n";
    let second="from forge import Box\nmodel = Box(17,21,3,name='OtherBody')\n";
    let symbolic="from forge import Box\nw = 17\nd = 21\nh = 3\nmodel = Box(w,d,h,name='OtherBody')\n";
    let denial="from forge import Box\nfrom _forge_host import call\ntry:\n    call('document.open','{}')\nexcept RuntimeError:\n    pass\nmodel = Box(60,40,10,name='FixtureBody')\n";
    for (name,source,body,volume,expected,stale) in [
        ("source-a",first,"FixtureBody",24000.0,None,false),
        ("source-b",second,"OtherBody",1071.0,None,false),
        ("source-syntax-error","from forge import Box\nmodel = Box(\n","",0.0,Some(Failure::Guest),false),
        ("source-caught-denial",denial,"",0.0,Some(Failure::Policy),false),
        ("source-stale",second,"OtherBody",1071.0,Some(Failure::Stale),true),
        ("source-fresh-recovery",second,"OtherBody",1071.0,None,false),
    ]{
        let stage=BoxStage::start(cli).map_err(debug)?;
        let deadline=Instant::now()+Duration::from_secs(15);
        let run=host.run(source.as_bytes(),binding.clone(),RealPeer{stage})?;
        let guest=run.guest?;
        let state=run.state;
        let calls=if volume>0.0{2}else{0};
        if state.peer_calls!=calls||state.policy.calls()!=calls{
            return Err(format!("{name}: callback counts mismatch; attempts {}, peer {}, policy {}, delivered {}, failure {:?}, guest ok {:?}, diagnostics {:?}",
                state.attempts,state.peer_calls,state.policy.calls(),state.delivered,state.policy.failure(),guest["ok"],guest["diagnostics"]));
        }
        let mut policy=state.policy;
        let evidence;
        let authorized;
        if policy.failure().is_some(){
            evidence=state.peer.stage.discard().map_err(debug)?;
            authorized=false;
        }else{
            evidence=state.peer.stage.finish(deadline).map_err(debug)?;
            let reopened=observed(&evidence["geometry"])?;
            if reopened.body_name!=body||(reopened.volume_mm3-volume).abs()>1e-6{
                return Err(format!("{name}: wrong actual reopened model"));
            }
            if guest["ok"]!=true||guest["bodies"]!=json!([body])||guest["volumes_mm3"][0].as_f64().is_none_or(|v|(v-volume).abs()>1e-6){
                return Err(format!("{name}: unexpected guest result"));
            }
            let mut current=binding.clone();
            if stale{current.revision+=1;}
            authorized=policy.authorize(&current,&reopened).is_ok();
        }
        if policy.failure()!=expected||authorized!=expected.is_none(){
            return Err(format!("{name}: failure {:?}, authorized {authorized}",policy.failure()));
        }
        report["cases"].as_array_mut().unwrap().push(json!({"name":name,"calls":calls,
            "authorized":authorized,"failure":expected.map(|f|format!("{f:?}")),"fuel_used":run.fuel_used,
            "native":evidence,"published":false}));
        println!("Actual dynamic WASM CAD verified: {name}");
    }
    // The current Box/measure contract does not yet support symbolic
    // parameter publication. Keep the previously failing source as an
    // explicit unsupported-capability observation, not a hidden regression.
    let stage=BoxStage::start(cli).map_err(debug)?;
    let run=host.run(symbolic.as_bytes(),binding.clone(),RealPeer{stage})?;
    let guest=run.guest?;
    let state=run.state;
    let failure=state.policy.failure().ok_or("Symbolic source unexpectedly authorized by the Box-only policy")?;
    let evidence=state.peer.stage.discard().map_err(debug)?;
    report["cases"].as_array_mut().unwrap().push(json!({
        "name":"source-symbolic-unsupported","attempts":state.attempts,"calls":state.peer_calls,
        "delivered":state.delivered,"failure":format!("{failure:?}"),"guest_ok":guest["ok"],
        "authorized":false,"published":false,"native":evidence,"fuel_used":run.fuel_used}));
    println!("Actual dynamic WASM CAD observed symbolic source unsupported: {failure:?}, attempts {}, peer {}, delivered {}",
        state.attempts,state.peer_calls,state.delivered);
    qualify_parametric(&mut host,cli,&binding,report)
}

fn qualify_parametric(host:&mut SourcePythonHost,cli:&Path,binding:&DesktopBinding,report:&mut Value)->Result<(),String>{
    let single="from forge import Box\nwidth_mm = 60\nmodel = Box(width_mm,40,10,name='FixtureBody')\n";
    let multiple="from forge import Box\nwidth_mm = 17\ndepth_mm = 21\nheight_mm = 3\nmodel = Box(width_mm,depth_mm,height_mm,name='OtherBody')\n";
    let repeated="from forge import Box\nwidth_mm = 60\nmodel = Box(width_mm,width_mm,10,name='SquareBody')\n";
    let unknown=r#"from forge import Box
from _forge_host import call
call('parameters.add','{"name":"width_mm","expression":60,"unit":"mm"}')
try:
    call('solid.box','{"length":"unknown_mm","width":40,"height":10,"center":[0,0,0],"body_name":"FixtureBody","operation":"new"}')
except RuntimeError:
    pass
model = Box(60,40,10,name='FixtureBody')
"#;
    let duplicate=r#"from forge import Box
from _forge_host import call
call('parameters.add','{"name":"width_mm","expression":60,"unit":"mm"}')
try:
    call('parameters.add','{"name":"width_mm","expression":80,"unit":"mm"}')
except RuntimeError:
    pass
model = Box(60,40,10,name='FixtureBody')
"#;
    for (name,source,calls,expected,body,before,after,parameter_count) in [
        ("parametric-single",single,3,None,"FixtureBody",24000.,32000.,1),
        ("parametric-multiple",multiple,5,None,"OtherBody",1071.,2331.,3),
        ("parametric-repeated",repeated,3,None,"SquareBody",36000.,64000.,1),
        ("parametric-unknown",unknown,1,Some(Failure::Policy),"",0.,0.,1),
        ("parametric-duplicate",duplicate,1,Some(Failure::Policy),"",0.,0.,1),
        ("parametric-recovery",single,3,None,"FixtureBody",24000.,32000.,1),
    ]{
        let stage=BoxStage::start_parametric(cli).map_err(debug)?;
        let deadline=Instant::now()+Duration::from_secs(15);
        let run=host.run_with_length_parameters(source.as_bytes(),binding.clone(),RealPeer{stage})?;
        let guest=run.guest?;
        let state=run.state;
        let failure=state.policy.failure();
        if failure!=expected||state.peer_calls!=calls||state.policy.calls()!=calls||state.delivered!=calls{
            return Err(format!("{name}: failure {failure:?}, attempts {}, peer {}, delivered {}, guest {guest}",
                state.attempts,state.peer_calls,state.delivered));
        }
        let mut policy=state.policy;
        let evidence=if expected.is_some(){
            state.peer.stage.discard().map_err(debug)?
        }else{
            if guest["ok"]!=true||guest["bodies"]!=json!([body])
                ||guest["volumes_mm3"][0].as_f64().is_none_or(|v|(v-before).abs()>1e-6){
                return Err(format!("{name}: unexpected guest result {guest}"));
            }
            let evidence=state.peer.stage.finish_parametric(deadline).map_err(debug)?;
            let original=observed(&evidence["geometry"])?;
            let changed=observed(&evidence["geometry_after"])?;
            if original.body_name!=body||changed.body_name!=body
                ||(original.volume_mm3-before).abs()>1e-6||(changed.volume_mm3-after).abs()>1e-6
                ||evidence["parameters_before"].as_object().is_none_or(|o|o.len()!=parameter_count)
                ||evidence["parameters_after"].as_object().is_none_or(|o|o.len()!=parameter_count)
                ||evidence["saved_file_unchanged"]!=true||evidence["published"]!=false{
                return Err(format!("{name}: independent CAD evidence mismatch {evidence}"));
            }
            if policy.authorize(binding,&original).err()!=Some(Failure::Policy){
                return Err("Experimental parameter mode unexpectedly permitted publication".into());
            }
            evidence
        };
        report["cases"].as_array_mut().unwrap().push(json!({"name":name,"calls":calls,"delivered":state.delivered,
            "authorized":false,"failure":failure.map(|f|format!("{f:?}")),"fuel_used":run.fuel_used,
            "native":evidence,"published":false}));
        println!("Actual typed parameter WASM CAD verified: {name}");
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
