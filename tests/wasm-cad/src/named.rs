//! Actual authored source -> public generic Runtime -> consumer-owned real private CAD stage.
use forge_cad_remote::wasm_stage::{NamedStage,StageFailure};
use forge_wasmtime_probe::{Runtime,RunRequest,RunStatus,CommandHandler,CommandRequest,CallContext,HandlerError,RuntimeEvent};
use serde_json::{Value,json};
use std::{collections::BTreeMap,path::Path,sync::{Arc,Mutex},time::{Duration,Instant}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Fault { None, ForeignCreation, Malformed, ForeignMeasure, PeerError }

impl Fault {
    fn message(self)->Option<&'static str>{
        match self{
            Self::None=>None,Self::ForeignCreation=>Some("Injected foreign creation"),
            Self::Malformed=>Some("Injected malformed reply"),
            Self::ForeignMeasure=>Some("Injected foreign measurement"),
            Self::PeerError=>Some("Injected peer failure"),
        }
    }
}

struct Peer {
    stage: NamedStage,
    fault: Fault,
    native_trace: Vec<Value>,
}

struct ProbePeer(Arc<Mutex<Option<Peer>>>);
impl CommandHandler for ProbePeer {
    fn call(&mut self,request:CommandRequest,context:CallContext)->Result<Value,HandlerError>{
        let mut guard=self.0.lock().map_err(|_|HandlerError::Failed("Probe unavailable".into()))?;
        let peer=guard.as_mut().ok_or_else(||HandlerError::Failed("Probe missing".into()))?;
        if peer.fault==Fault::PeerError {return Err(HandlerError::Failed(peer.fault.message().unwrap().into()));}
        let mut reply=peer.stage.call(&request.command,&request.params,context.remaining()).map_err(map_failure)?;
        peer.native_trace.push(json!({"command":request.command,"params":request.params}));
        // Typed consumer failure after an observed real reply. Runtime cannot
        // interpret CAD data. The actual native adapter separately exercises
        // these corruptions before accepting the reply (staging-host-adapter).
        let invalid=match peer.fault{
            Fault::ForeignCreation if reply["created_bodies"].is_array()=>{
                let rows=reply["bodies"].as_array_mut().ok_or_else(||HandlerError::Failed("Missing actual body inventory".into()))?;
                rows.push(json!("Foreign"));
                true
            },
            Fault::Malformed=>serde_json::from_slice::<Value>(b"{").is_err(),
            Fault::ForeignMeasure if reply["body_count"].is_number()=>{
                reply["bodies"][0]["name"]=json!("Foreign");
                true
            },
            _=>false,
        };
        if invalid{
            return Err(HandlerError::Failed(peer.fault.message().unwrap().into()));
        }
        Ok(reply)
    }
}

/// Exact public guest and independently verified manifest; no legacy backend identity.
pub(super) fn load(module:&Path)->Result<Runtime,String>{
    let bytes=std::fs::read(module).map_err(super::string)?;
    let manifest:Value=serde_json::from_slice(&std::fs::read(module.with_file_name("execution-guest.json"))
        .map_err(super::string)?).map_err(super::string)?;
    forge_cad_remote::wasm_execution::load_runtime(&bytes,&manifest["identity"])
}

pub(super) fn qualify(host:&mut Runtime,cli:&Path,report:&mut Value)->Result<(),String> {
    let (contract,schemas)=reviewed()?;
    let box_source="from cbpf import Box\nmodel = Box(60,40,10,name='FixtureBody')\n";
    let sphere_source="from cbpf import Sphere\nmodel = Sphere(r=5,name='RoundBody').move(x=12,y=-3,z=7)\n";
    let mixed="from cbpf import Box, Sphere\nplate = Box(60,40,10,name='FixtureBody')\nball = Sphere(r=5,name='RoundBody').move(x=80,y=-3,z=7)\n";
    let denied="from cbpf import Box\nfrom _forge_host import call\ntry:\n    call('document.open','{}')\nexcept RuntimeError:\n    pass\nmodel = Box(60,40,10,name='FixtureBody')\n";
    let duplicate=r#"from cbpf import Sphere
from _forge_host import call
try:
    call('solid.sphere','{"radius":3,"radius":4,"center":[0,0,0],"body_name":"RoundBody","operation":"new"}')
except RuntimeError:
    pass
model = Sphere(r=5,name='RoundBody')
"#;
    let partial=r#"from _forge_host import call
call('solid.box','{"length":60,"width":40,"height":10,"corner":[-30,-20,-5],"body_name":"FixtureBody","operation":"new"}')
try:
    call('document.open','{}')
except RuntimeError:
    pass
"#;
    report["named_cases"]=json!([]);
    for (name,source,fault,expected,calls,delivered,native_calls) in [
        ("named-box",box_source,Fault::None,RunStatus::Completed,2,2,2),
        ("named-sphere",sphere_source,Fault::None,RunStatus::Completed,2,2,2),
        ("named-mixed",mixed,Fault::None,RunStatus::Completed,3,3,3),
        ("named-denied",denied,Fault::None,RunStatus::Denied,1,0,0),
        ("named-duplicate",duplicate,Fault::None,RunStatus::InvalidTransport,0,0,0),
        ("named-partial-denial",partial,Fault::None,RunStatus::Denied,2,1,1),
        ("named-foreign-body",box_source,Fault::ForeignCreation,RunStatus::HandlerFailed,1,0,1),
        ("named-malformed-reply",sphere_source,Fault::Malformed,RunStatus::HandlerFailed,1,0,1),
        ("named-foreign-measure",sphere_source,Fault::ForeignMeasure,RunStatus::HandlerFailed,2,1,2),
        ("named-peer-error",box_source,Fault::PeerError,RunStatus::HandlerFailed,1,0,0),
        ("named-fresh-recovery",sphere_source,Fault::None,RunStatus::Completed,2,2,2),
    ] {
        let started=Instant::now();
        println!("Private CAD case starting: {name}");
        let stage=NamedStage::start(cli,&contract,&schemas).map_err(|e|format!("{name}: actual backend admission: {e:?}"))?;
        let deadline=Instant::now()+Duration::from_secs(15);
        let shared=Arc::new(Mutex::new(Some(Peer{stage,fault,native_trace:vec![]})));
        let run=host.run(RunRequest{source,correlation_id:Some(name)},ProbePeer(shared.clone()),|_:&RuntimeEvent|{});
        let state=shared.lock().map_err(|_|"Probe unavailable")?.take().ok_or("Probe missing")?;
        let success=expected==RunStatus::Completed;
        if run.status!=expected||run.metrics.dispatched!=calls||run.metrics.delivered!=delivered
            ||state.native_trace.len()!=native_calls||run.events_dropped!=0||run.sink_failed
            ||(success&&(!state.stage.ready_to_finish()||run.guest.as_ref().is_none_or(|g|g["ok"]!=true)))
            ||fault.message().is_some_and(|message|run.error.as_deref()!=Some(message)){
            return Err(format!("{name}: unexpected public Runtime outcome {run:?}; native calls {}",state.native_trace.len()));
        }
        let trace=state.native_trace;
        let evidence=if success{
            let owned=state.stage.owned_bodies().clone();
            let evidence=state.stage.finish(deadline,&owned).map_err(|e|format!("{name}: actual reopen: {e:?}"))?;
            verify_geometry(name,&evidence["geometry"],run.guest.as_ref().unwrap())?;
            evidence
        }else{
            state.stage.discard().map_err(|e|format!("{name}: actual discard: {e:?}"))?
        };
        report["named_cases"].as_array_mut().unwrap().push(json!({"name":name,
            "failure":(!success).then(||expected.as_str()),"finished":success,"calls":calls,"delivered":delivered,
            "native_calls":native_calls,"injected_fault":(fault!=Fault::None).then(||format!("{fault:?}")),
            "native_trace":trace,"native":evidence,"guest":run.guest,"published":false,
            "metrics":forge_cad_remote::wasm_execution::metrics_json(&run),"fuel_used":run.metrics.fuel_used}));
        println!("Actual named WASM CAD verified: {name} ({:.3}s)",started.elapsed().as_secs_f64());
    }
    qualify_consumer_admission(cli,&contract,&schemas,report)?;
    Ok(())
}

// Test the actual consumer boundary directly, without the legacy Runtime
// policy masking rejected calls. No guest or desktop publication is involved.
fn qualify_consumer_admission(cli:&Path,contract:&Value,schemas:&BTreeMap<String,Value>,
    report:&mut Value)->Result<(),String>{
    let box_params=json!({"length":60,"width":40,"height":10,"corner":[-30,-20,-5],
        "body_name":"FixtureBody","operation":"new"});
    let remaining=Duration::from_secs(5);
    report["consumer_admission_cases"]=json!([]);
    for name in ["unknown-before-create","unknown-after-create","duplicate-body","fresh-recovery"]{
        let started=Instant::now();
        println!("Private CAD case starting: {name}");
        let mut stage=NamedStage::start(cli,contract,schemas).map_err(super::debug)?;
        if name!="unknown-before-create"{
            stage.call("solid.box",&box_params,remaining).map_err(super::debug)?;
        }
        let evidence=if name=="fresh-recovery"{
            stage.call("inspect.measure",&json!({}),remaining).map_err(super::debug)?;
            let evidence=stage.finish(Instant::now()+Duration::from_secs(15),
                &std::collections::BTreeSet::from(["FixtureBody".to_owned()])).map_err(super::debug)?;
            if evidence["geometry"]["body_count"]!=1||evidence["geometry"]["bodies"][0]["volume_mm3"]
                .as_f64().is_none_or(|v|(v-24000.).abs()>0.001){
                return Err("Direct consumer recovery geometry mismatch".into());
            }
            evidence
        }else{
            let denied=if name=="duplicate-body"{stage.call("solid.box",&box_params,remaining)}
                else{stage.call("document.open",&json!({}),remaining)};
            if !matches!(denied,Err(StageFailure::Policy))||
                !matches!(stage.call("inspect.measure",&json!({}),remaining),Err(StageFailure::Policy)){
                return Err(format!("{name}: consumer denial was not latched"));
            }
            let evidence=stage.discard().map_err(super::debug)?;
            if evidence["saved"]!=false{return Err("Denied consumer stage saved a document".into());}
            evidence
        };
        if evidence["published"]!=false{return Err("Direct consumer fixture published".into());}
        report["consumer_admission_cases"].as_array_mut().unwrap().push(json!({
            "name":name,"native":evidence,"published":false}));
        println!("Actual direct consumer admission verified: {name} ({:.3}s)",started.elapsed().as_secs_f64());
    }
    Ok(())
}

fn reviewed()->Result<(Value,BTreeMap<String,Value>),String>{
    forge_cad_remote::wasm_contract::reviewed()
}

// Independent direct control observations below are fixture-only, not a new
// application backend or guest-accessible command path.
pub(super) fn qualify_publication(host:Runtime,cli:&Path,port:u16,report:&mut Value)->Result<(),String>{
    use std::sync::{Arc,Mutex};
    let host=Arc::new(Mutex::new(host));
    use forge_cad_remote::{execution::{Execution,Reply,observe_staged_desktop},workspace::Workspace,
        forge_model::Origin,forge_run::RunState};
    let (contract,schemas)=reviewed()?;
    let cli_text=cli.to_str().ok_or("Non-UTF-8 CLI")?;
    let connect=||->Result<Execution,String>{
        let mut owner=Execution::default();
        owner.configure(cli_text.to_owned(),port)?;
        owner.begin_connect()?;
        owner.complete(Reply::Connected(observe_staged_desktop(cli_text,port)))?;
        Ok(owner)
    };
    let create=||->Result<Workspace,String>{
        let mut w=Workspace::default();
        w.set_source("from cbpf import Box\nmodel = Box(60,40,10,name='FixtureBody')\n",w.revision(),true)?;
        Ok(w)
    };
    let revision=||fixture_cad(port,"document.revision",json!({}));
    let exec=|name:&str,params:Value|fixture_cad(port,"engine.execute",json!({"command":name,"params":params}));
    exec("file.new",json!({"name":"WASM publication sentinel","new_tab":true}))?;
    exec("solid.box",json!({"length":7,"width":8,"height":9}))?;
    let original=revision()?;
    let original_measure=exec("inspect.measure",json!({}))?;
    let original_tabs=exec("document.list",json!({}))?;
    if original_measure["body_count"]!=1||original_measure["bodies"][0]["volume_mm3"].as_f64().is_none_or(|v|(v-504.).abs()>0.001){
        return Err("Sentinel geometry mismatch".into());
    }
    for case in ["source-stale","permission-revoked","wrong-owner","owner-lost","desktop-stale","publish"]{
        let mut workspace=create()?;
        let model=workspace.active_model();
        let mut owner=connect()?;
        let (id,request)=owner.begin_staged_model_run(&model)?;
        let source=request.source().to_owned();
        let stage=NamedStage::start_bound(request,&contract,&schemas).map_err(super::debug)?;
        let (stage,run)=forge_cad_remote::wasm_execution::run_private(
            &mut *host.lock().map_err(|_|"Public Runtime unavailable")?,&source,case,stage)?;
        if !run.completed()||!stage.ready_to_finish()||run.guest.as_ref().is_none_or(|g|g["ok"]!=true){
            stage.discard().map_err(super::debug)?;
            return Err(format!("{case}: public Runtime or consumer stage failed"));
        }
        let guest=run.guest.ok_or("Missing actual guest result")?;
        let owned=stage.owned_bodies().clone();
        let verified=stage.finish_bound(&owned).map_err(super::debug)?;
        verify_geometry("named-box",&verified.evidence()["geometry"],&guest)?;
        let proof=verified.evidence().clone();
        if !owner.busy()||owner.model_run(id).is_none_or(|run|run.state!=RunState::Running){
            return Err("Run owner did not retain busy state".into());
        }
        let mut evidence=json!({"case":case,"private_stage":proof,"published":false});
        match case{
            "source-stale"=>{
                workspace.update_model(model.summary.id,model.summary.revision,"model = Box(1,2,3)",Origin::Local)?;
                if owner.authorize_staged_publication(verified,&workspace.active_model()).is_ok(){
                    return Err("Stale source was authorized".into());
                }
            }
            "permission-revoked"=>{
                workspace.mark_ai_origin();
                if owner.authorize_staged_publication(verified,&workspace.active_model()).is_ok(){
                    return Err("Revoked permission was authorized".into());
                }
            }
            "wrong-owner"=>{
                let mut other=connect()?;
                let (other_id,_request)=other.begin_staged_model_run(&model)?;
                if other.authorize_staged_publication(verified,&model).is_ok()||!other.busy(){
                    return Err("Wrong owner accepted stage or lost unrelated job".into());
                }
                let _=other.reject_staging(other_id,"fixture cancelled unrelated stage");
                let _=owner.reject_staging(id,"fixture discarded foreign stage");
            }
            "owner-lost"=>{
                let permit=owner.authorize_staged_publication(verified,&workspace.active_model())?;
                owner.worker_lost();
                if !matches!(permit.publish(),Reply::Built(Err(_))){
                    return Err("Revoked owner permit published".into());
                }
            }
            "desktop-stale"=>{
                let permit=owner.authorize_staged_publication(verified,&workspace.active_model())?;
                exec("file.new",json!({"name":"Changed desktop fixture","new_tab":true}))?;
                let changed=revision()?;
                let before=exec("document.list",json!({}))?;
                if owner.complete(permit.publish()).is_ok()||revision()!=Ok(changed.clone())
                    ||exec("document.list",json!({}))?!=before{
                    return Err("Stale desktop was changed by publication".into());
                }
                exec("document.activate",json!({"document_id":original["document_id"]}))?;
                evidence["stale_desktop_denied"]=json!(true);
            }
            "publish"=>{
                let permit=owner.authorize_staged_publication(verified,&workspace.active_model())?;
                if !owner.busy(){return Err("Owner became idle before publication".into());}
                owner.complete(permit.publish())?;
                let observed=revision()?;
                let measurement=exec("inspect.measure",json!({}))?;
                verify_geometry("named-box",&measurement,&guest)?;
                let result=owner.build_status();
                let retained=owner.model_run(id).ok_or("Missing Run history")?.measurement_json();
                if observed["document_id"]==original["document_id"]||result["result"]["mode"]!="wasm"
                    ||result["result"]["connection"]["document_id"]!=observed["document_id"]
                    ||retained["state"]!="available"||retained["model_revision"]!=model.summary.revision
                    ||retained["measurement"]["bodies"][0]["volume_mm3"].as_f64().is_none_or(|v|(v-24000.).abs()>0.001)
                    ||!owner.connected()||owner.parameter_binding(workspace.active_id(),workspace.revision()).is_some(){
                    return Err("Published Run observation mismatch".into());
                }
                let tabs=exec("document.list",json!({}))?;
                if !tabs["documents"].as_array().is_some_and(|rows|rows.iter().any(|r|r["document_id"]==original["document_id"])){
                    return Err("Original tab was replaced".into());
                }
                evidence["published"]=json!(true);
                evidence["desktop_geometry"]=measurement;
                evidence["run_measurement"]=retained;
                evidence["published_revision"]=observed.clone();
                exec("document.activate",json!({"document_id":original["document_id"]}))?;
            }
            _=>unreachable!(),
        }
        if case!="publish"&&owner.model_run(id).is_none_or(|run|run.state!=RunState::UnknownOrFailed||run.measurement_json()["state"]!="unavailable"){
            return Err(format!("{case}: denied Run became a success"));
        }
        if owner.busy()||revision()?["document_id"]!=original["document_id"]
            ||revision()?["revision"]!=original["revision"]||exec("inspect.measure",json!({}))?!=original_measure{
            return Err(format!("{case}: original desktop not preserved"));
        }
        if ["source-stale","permission-revoked","wrong-owner","owner-lost"].contains(&case)
            &&exec("document.list",json!({}))?!=original_tabs{
            return Err(format!("{case}: denied stage opened a tab"));
        }
        evidence["original_preserved"]=json!(true);
        report["cases"].as_array_mut().unwrap().push(evidence);
        println!("Actual owner-authorized WASM desktop case verified: {case}");
    }
    // The existing application Job, not a second controller or interpreter,
    // now exercises the same actual shared guest and CAD publisher.
    for case in ["job-publish","job-denied","job-owner-lost"]{
        use forge_cad_remote::execution_job::{Event,Job};
        use forge_cad_remote::communication;
        let mut workspace=create()?;
        if case=="job-denied"{
            workspace.set_source("from _forge_host import call\ncall('document.open','{}')\n",workspace.revision(),true)?;
        }
        let model=workspace.active_model();
        let before=exec("document.list",json!({}))?;
        let mut owner=connect()?;
        let (id,request)=owner.begin_staged_model_run(&model)?;
        let host=host.clone();
        let contract=contract.clone();
        let schemas=schemas.clone();
        let mut job=Job::start_staged(request,move|request|{
            communication::record("Actual named WASM stage");
            let source=request.source().to_owned();
            let stage=NamedStage::start_bound(request,&contract,&schemas).map_err(super::debug)?;
            let (stage,run)=forge_cad_remote::wasm_execution::run_private(
                &mut *host.lock().map_err(|_|"Public Runtime unavailable")?,&source,"owner-job",stage)?;
            if !run.completed()||!stage.ready_to_finish()||run.guest.as_ref().is_none_or(|g|g["ok"]!=true){
                stage.discard().map_err(super::debug)?;
                return Err("Public Runtime or consumer policy denied source".into());
            }
            let owned=stage.owned_bodies().clone();
            stage.finish_bound(&owned).map_err(super::debug)
        },||{})?;
        let deadline=Instant::now()+Duration::from_secs(35);
        let mut evidence=json!({"case":case,"published":false});
        let mut stage_seen=false;
        loop{
            if Instant::now()>=deadline{return Err(format!("{case}: Job timed out"));}
            match job.poll(){
                Event::Pending(_)=>std::thread::sleep(Duration::from_millis(10)),
                Event::StageReady(reported,verified,_)=>{
                    if reported!=id||!owner.busy()||stage_seen||case=="job-denied"{
                        return Err("Unexpected staged Job event".into());
                    }
                    stage_seen=true;
                    evidence["private_stage"]=verified.evidence().clone();
                    let permit=owner.authorize_staged_publication(verified,&workspace.active_model())?;
                    if case=="job-owner-lost"{
                        owner.worker_lost();
                        // Even a previously authorized permit cannot publish now.
                        job.authorize(permit)?;
                    }else{job.authorize(permit)?;}
                }
                Event::StageFailed(reported,error,trace)=>{
                    if case!="job-denied"||reported!=id||stage_seen||!trace.text().contains("Actual named WASM stage"){
                        return Err(format!("{case}: unexpected stage failure {error}"));
                    }
                    let _=owner.reject_staging(id,&error);
                    break;
                }
                Event::Completed(reply,trace)=>{
                    if !stage_seen||!trace.text().contains("Actual named WASM stage")
                        ||!trace.text().contains("Run owner authorized desktop publication"){
                        return Err("Lost continuous staged Job trace".into());
                    }
                    if case=="job-owner-lost"{
                        if !matches!(reply,Reply::Built(Err(_))){return Err("Revoked Job permit published".into());}
                        break;
                    }
                    if case!="job-publish"{return Err("Unexpected staged completion".into());}
                    owner.complete(reply)?;
                    let published=revision()?;
                    let measurement=exec("inspect.measure",json!({}))?;
                    let retained=owner.model_run(id).ok_or("Missing async Run")?.measurement_json();
                    if published["document_id"]==original["document_id"]||retained["state"]!="available"
                        ||retained["model_revision"]!=model.summary.revision
                        ||measurement["bodies"][0]["volume_mm3"].as_f64().is_none_or(|v|(v-24000.).abs()>0.001)
                        ||retained["measurement"]["bodies"][0]["volume_mm3"].as_f64().is_none_or(|v|(v-24000.).abs()>0.001){
                        return Err("Async Run publication observation mismatch".into());
                    }
                    evidence["published"]=json!(true);
                    evidence["desktop_geometry"]=measurement;
                    evidence["run_measurement"]=retained;
                    evidence["continuous_trace"]=trace.as_json();
                    exec("document.activate",json!({"document_id":original["document_id"]}))?;
                    break;
                }
                Event::Lost(_)=>return Err(format!("{case}: staged worker lost")),
            }
        }
        if owner.busy()||revision()?["document_id"]!=original["document_id"]
            ||exec("inspect.measure",json!({}))?!=original_measure{
            return Err(format!("{case}: original desktop not preserved"));
        }
        if case!="job-publish"&&(exec("document.list",json!({}))?!=before
            ||owner.model_run(id).is_none_or(|run|run.state!=RunState::UnknownOrFailed)){
            return Err(format!("{case}: denied Job changed desktop or history"));
        }
        evidence["original_preserved"]=json!(true);
        report["cases"].as_array_mut().unwrap().push(evidence);
        println!("Actual asynchronous WASM editor Job verified: {case}");
    }
    Ok(())
}

fn fixture_cad(port:u16,method:&str,params:Value)->Result<Value,String>{
    use std::{io::{BufRead,BufReader,Read,Write},net::{TcpStream,SocketAddr},path::PathBuf};
    let directory=std::env::var_os("SOLIDCRAFT_CONTROL_DIR").ok_or("Missing fixture control directory")?;
    let token=std::fs::read_to_string(PathBuf::from(directory).join(format!("{port}.token"))).map_err(super::string)?;
    let address=SocketAddr::from(([127,0,0,1],port));
    let mut stream=TcpStream::connect_timeout(&address,Duration::from_secs(10)).map_err(super::string)?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(super::string)?;
    stream.set_write_timeout(Some(Duration::from_secs(10))).map_err(super::string)?;
    let request=json!({"id":1,"method":method,"params":params,"token":token.trim()});
    writeln!(stream,"{request}").map_err(super::string)?;
    let mut line=String::new();
    BufReader::new(stream).take(16*1024*1024).read_line(&mut line).map_err(super::string)?;
    let value:Value=serde_json::from_str(&line).map_err(super::string)?;
    if value["ok"]!=true{return Err(format!("Fixture CAD command {method} failed"));}
    Ok(value["result"].clone())
}

/// Actual public generic Runtime -> existing consumer stage. These are real
/// SolidCraft measurements, separate from the retained legacy compatibility cases.
pub(super) fn qualify_generic(module:&Path,cli:&Path,report:&mut Value)->Result<(),String>{
    use forge_cad_remote::{communication,wasm_execution::{load_runtime,run_private,metrics_json}};
    use forge_wasmtime_probe::RunStatus;
    let bytes=std::fs::read(module).map_err(super::string)?;
    let manifest:Value=serde_json::from_slice(&std::fs::read(module.with_file_name("execution-guest.json"))
        .map_err(super::string)?).map_err(super::string)?;
    let mut wrong=manifest["identity"].clone();wrong["sha256"]=json!("0".repeat(64));
    if load_runtime(&bytes,&wrong).is_ok(){return Err("Wrong execution guest hash accepted".into());}
    let mut wrong=manifest["identity"].clone();wrong["abi"]=json!(999);
    if load_runtime(&bytes,&wrong).is_ok(){return Err("Wrong execution ABI accepted".into());}
    let mut runtime=load_runtime(&bytes,&manifest["identity"])?;
    let (contract,schemas)=forge_cad_remote::wasm_contract::reviewed()?;
    let box_source="from cbpf import Box\nprint('generic-runtime-output')\nmodel = Box(60,40,10,name='FixtureBody')\n";
    let sphere_source="from cbpf import Sphere\nmodel = Sphere(r=5,name='RoundBody').move(x=12,y=-3,z=7)\n";
    let mixed="from cbpf import Box, Sphere\nplate = Box(60,40,10,name='FixtureBody')\nball = Sphere(r=5,name='RoundBody').move(x=80,y=-3,z=7)\n";
    let denied="from cbpf import Box\nfrom _forge_host import call\ntry:\n    call('document.open','{}')\nexcept RuntimeError:\n    pass\nmodel = Box(60,40,10,name='FixtureBody')\n";
    let duplicate=r#"from cbpf import Sphere
from _forge_host import call
try:
    call('solid.sphere','{"radius":3,"radius":4,"center":[0,0,0],"body_name":"RoundBody","operation":"new"}')
except RuntimeError:
    pass
model = Sphere(r=5,name='RoundBody')
"#;
    let partial=r#"from _forge_host import call
call('solid.box','{"length":60,"width":40,"height":10,"corner":[-30,-20,-5],"body_name":"FixtureBody","operation":"new"}')
try:
    call('document.open','{}')
except RuntimeError:
    pass
"#;
    report["generic_cases"]=json!([]);
    for (name,source,status,dispatched,delivered,geometry) in [
        ("generic-box",box_source,RunStatus::Completed,2,2,Some("named-box")),
        ("generic-sphere",sphere_source,RunStatus::Completed,2,2,Some("named-sphere")),
        ("generic-mixed",mixed,RunStatus::Completed,3,3,Some("named-mixed")),
        ("generic-caught-denial",denied,RunStatus::Denied,1,0,None),
        ("generic-malformed-json",duplicate,RunStatus::InvalidTransport,0,0,None),
        ("generic-partial-denial",partial,RunStatus::Denied,2,1,None),
        ("generic-fresh-recovery",sphere_source,RunStatus::Completed,2,2,Some("named-sphere")),
    ]{
        let started=Instant::now();
        println!("Private CAD case starting: {name}");
        let stage=NamedStage::start(cli,&contract,&schemas).map_err(super::debug)?;
        communication::begin();
        let (stage,run)=run_private(&mut runtime,source,name,stage)?;
        let trace=communication::finish_snapshot();
        if run.status!=status||run.metrics.dispatched!=dispatched||run.metrics.delivered!=delivered
            ||run.sink_failed||run.events_dropped!=0||trace.dropped!=0
            ||!trace.text().contains(if run.completed(){"run.completed"}else{"run.failed"}){
            return Err(format!("{name}: public Runtime outcome mismatch: {run:?}"));
        }
        let evidence=if let Some(geometry)=geometry{
            if !stage.ready_to_finish(){return Err("Successful run lacks terminal private measurement".into());}
            let owned=stage.owned_bodies().clone();
            let evidence=stage.finish(Instant::now()+Duration::from_secs(15),&owned).map_err(super::debug)?;
            let guest=run.guest.as_ref().ok_or("Missing actual guest result")?;
            verify_geometry(geometry,&evidence["geometry"],guest)?;
            if name=="generic-box"&&!guest["log"]["text"].as_str().is_some_and(|s|s.contains("generic-runtime-output")){
                return Err("Missing actual buffered guest output".into());
            }
            evidence
        }else{
            let evidence=stage.discard().map_err(super::debug)?;
            if evidence["saved"]!=false{return Err("Denied generic run saved a model".into());}
            evidence
        };
        report["generic_cases"].as_array_mut().unwrap().push(json!({"name":name,
            "metrics":metrics_json(&run),"native":evidence,"trace":trace.as_json(),"published":false}));
        println!("Actual generic public Runtime CAD verified: {name} ({:.3}s)",started.elapsed().as_secs_f64());
    }
    Ok(())
}

fn verify_geometry(name:&str,geometry:&Value,guest:&Value)->Result<(),String> {
    let rows=geometry["bodies"].as_array().ok_or("Missing actual named measurements")?;
    let sphere=4.0/3.0*std::f64::consts::PI*125.0;
    let expected:Vec<(&str,f64,[f64;3],[f64;3])>=match name {
        "named-box"=>vec![("FixtureBody",24000.,[-30.,-20.,-5.],[30.,20.,5.])],
        "named-mixed"=>vec![("FixtureBody",24000.,[-30.,-20.,-5.],[30.,20.,5.]),
            ("RoundBody",sphere,[75.,-8.,2.],[85.,2.,12.])],
        _=>vec![("RoundBody",sphere,[7.,-8.,2.],[17.,2.,12.])],
    };
    if rows.len()!=expected.len()||geometry["body_count"].as_u64()!=Some(rows.len() as u64)
        ||guest["native_calls"].as_u64()!=Some(rows.len() as u64) {
        return Err(format!("{name}: wrong body count"));
    }
    let names:Vec<_>=expected.iter().map(|r|r.0).collect();
    if guest["bodies"]!=json!(names) {return Err(format!("{name}: guest body identity differs"));}
    for (i,(row,(body,volume,min,max))) in rows.iter().zip(expected).enumerate() {
        let close=|value:&Value,target:f64,tolerance:f64|value.as_f64().is_some_and(|v|(v-target).abs()<=tolerance);
        if row["name"]!=body||row["closed"]!=true||!close(&row["volume_mm3"],volume,0.001)
            ||!close(&guest["volumes_mm3"][i],volume,0.001)
            ||["min","max"].iter().zip([min,max]).any(|(key,coords)|
                row["bbox"][*key].as_array().is_none_or(|a|a.len()!=3||a.iter().zip(coords).any(|(v,n)|!close(v,n,1e-5)))) {
            return Err(format!("{name}: independent CAD fixture mismatch {row}"));
        }
    }
    Ok(())
}

fn map_failure(error:StageFailure)->HandlerError {
    match error{
        StageFailure::Policy|StageFailure::Sequence=>HandlerError::Denied("CAD command not authorized for this stage".into()),
        StageFailure::Timeout=>HandlerError::Timeout,
        _=>HandlerError::Failed(format!("Private stage failed: {error:?}")),
    }
}
