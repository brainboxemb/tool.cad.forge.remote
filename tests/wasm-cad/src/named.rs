//! Actual authored source -> shared named policy -> real private CAD stage.
use forge_cad_remote::wasm_stage::{NamedStage,StageFailure};
use forge_wasmtime_probe::{named_policy::{BackendIdentity,NamedCommand,BACKEND_VERSION,REGISTRY_SHA256},
    staged_box::Failure,staging::{NamedPeer,SourcePythonHost,StagePeer}};
use serde_json::{Value,json};
use std::{collections::BTreeMap,path::Path,time::{Duration,Instant}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Fault { None, ForeignCreation, Malformed, ForeignMeasure, PeerError }

struct Peer {
    stage: NamedStage,
    fault: Fault,
    native_trace: Vec<Value>,
}

impl NamedPeer for Peer {
    fn backend_identity(&self)->BackendIdentity {
        BackendIdentity{version:self.stage.version().to_owned(),registry_sha256:self.stage.reference_registry().to_owned()}
    }
}
impl StagePeer<NamedCommand> for Peer {
    fn call(&mut self,cmd:NamedCommand,remaining:Duration)->Result<Vec<u8>,Failure> {
        if self.fault==Fault::PeerError { return Err(Failure::Host); }
        let mut reply=self.stage.call(cmd.name(),cmd.params(),remaining).map_err(map_failure)?;
        self.native_trace.push(json!({"command":cmd.name(),"params":cmd.params()}));
        // Explicit test-only injected boundary faults AFTER observing actual CAD.
        // Never mistake these for faults naturally emitted by SolidCraft.
        if self.fault==Fault::Malformed { return Ok(b"{".to_vec()); }
        if self.fault==Fault::ForeignCreation && reply["created_bodies"].is_array() {
            reply["bodies"].as_array_mut().ok_or(Failure::Host)?.push(json!("Foreign"));
        }
        if self.fault==Fault::ForeignMeasure && reply["body_count"].is_number() {
            reply["bodies"][0]["name"]=json!("Foreign");
        }
        serde_json::to_vec(&reply).map_err(|_|Failure::Host)
    }
}

pub(super) fn qualify(host:&mut SourcePythonHost,cli:&Path,report:&mut Value)->Result<(),String> {
    let contract:Value=serde_json::from_str(include_str!("../fixtures/named/manifest.json")).map_err(super::string)?;
    let mut schemas=BTreeMap::new();
    for (name,raw) in [
        ("solid.box",include_str!("../fixtures/named/solid.box.json")),
        ("solid.sphere",include_str!("../fixtures/named/solid.sphere.json")),
        ("inspect.measure",include_str!("../fixtures/named/inspect.measure.json")),
    ] {
        let records:Vec<Value>=serde_json::from_str(raw).map_err(super::string)?;
        if records.len()!=1 {return Err("Expected one reviewed schema record".into());}
        schemas.insert(name.to_owned(),records.into_iter().next().unwrap());
    }
    if contract["backend_version"]!=BACKEND_VERSION||contract["registry_sha256"]!=REGISTRY_SHA256 {
        return Err("Reviewed manifest differs from shared host".into());
    }
    let box_source="from forge import Box\nmodel = Box(60,40,10,name='FixtureBody')\n";
    let sphere_source="from forge import Sphere\nmodel = Sphere(r=5,name='RoundBody').move(x=12,y=-3,z=7)\n";
    let mixed="from forge import Box, Sphere\nplate = Box(60,40,10,name='FixtureBody')\nball = Sphere(r=5,name='RoundBody').move(x=80,y=-3,z=7)\n";
    let denied="from forge import Box\nfrom _forge_host import call\ntry:\n    call('document.open','{}')\nexcept RuntimeError:\n    pass\nmodel = Box(60,40,10,name='FixtureBody')\n";
    let duplicate=r#"from forge import Sphere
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
        ("named-box",box_source,Fault::None,None,2,2,2),
        ("named-sphere",sphere_source,Fault::None,None,2,2,2),
        ("named-mixed",mixed,Fault::None,None,3,3,3),
        ("named-denied",denied,Fault::None,Some(Failure::Policy),0,0,0),
        ("named-duplicate",duplicate,Fault::None,Some(Failure::Policy),0,0,0),
        ("named-partial-denial",partial,Fault::None,Some(Failure::Policy),1,1,1),
        ("named-foreign-body",box_source,Fault::ForeignCreation,Some(Failure::Host),1,0,1),
        ("named-malformed-reply",sphere_source,Fault::Malformed,Some(Failure::Host),1,0,1),
        ("named-foreign-measure",sphere_source,Fault::ForeignMeasure,Some(Failure::Host),2,1,2),
        ("named-peer-error",box_source,Fault::PeerError,Some(Failure::Host),1,0,0),
        ("named-fresh-recovery",sphere_source,Fault::None,None,2,2,2),
    ] {
        let stage=NamedStage::start(cli,&contract,&schemas).map_err(|e|format!("{name}: actual backend admission: {e:?}"))?;
        let deadline=Instant::now()+Duration::from_secs(15);
        let run=host.run_named(source.as_bytes(),Peer{stage,fault,native_trace:vec![]})?;
        let guest=run.guest?;
        let state=run.state;
        let success=expected.is_none();
        if state.policy.failure()!=expected||state.policy.finished()!=success||state.peer_calls!=calls
            ||state.policy.calls()!=calls||state.delivered!=delivered||state.peer.native_trace.len()!=native_calls
            ||guest["ok"]!=success {
            return Err(format!("{name}: outcome {:?}, calls {}, delivered {}, native {}, guest {guest}",
                state.policy.failure(),state.peer_calls,state.delivered,state.peer.native_trace.len()));
        }
        let trace=state.peer.native_trace;
        let evidence=if success {
            let evidence=state.peer.stage.finish(deadline,state.policy.bodies()).map_err(|e|format!("{name}: actual reopen: {e:?}"))?;
            verify_geometry(name,&evidence["geometry"],&guest)?;
            evidence
        } else {
            state.peer.stage.discard().map_err(|e|format!("{name}: actual discard: {e:?}"))?
        };
        report["named_cases"].as_array_mut().unwrap().push(json!({"name":name,
            "failure":expected.map(|f|format!("{f:?}")),"finished":success,"calls":calls,"delivered":delivered,
            "native_calls":native_calls,"injected_fault":(fault!=Fault::None).then(||format!("{fault:?}")),
            "native_trace":trace,"native":evidence,"guest":guest,"published":false,"fuel_used":run.fuel_used}));
        println!("Actual named WASM CAD verified: {name}");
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

fn map_failure(error:StageFailure)->Failure {
    match error{
        StageFailure::Timeout=>Failure::Timeout,StageFailure::Quota=>Failure::Quota,
        StageFailure::Sequence=>Failure::Sequence,StageFailure::Policy=>Failure::Policy,_=>Failure::Host,
    }
}
