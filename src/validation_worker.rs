//! Shared validation adapter and exact result contract for Editor and Assistant.
use crate::validation::{Diagnostic,Mode,Outcome,ValidationService};
use serde_json::{Value,json};
use std::time::{Duration,Instant};

#[cfg(any(test,not(feature="linked-validation")))]
mod process;
#[cfg(feature="linked-validation")]
mod linked;

/// Select the explicitly compiled validation adapter. No silent native fallback.
pub fn spawn_packaged()->Result<ValidationService,String>{
    #[cfg(feature="linked-validation")]
    { linked::spawn() }
    #[cfg(not(feature="linked-validation"))]
    { process::spawn() }
}

#[cfg(all(feature="linked-validation",feature="wasm-run-preview"))]
pub fn spawn_packaged_shared(runtime:crate::wasm_preview::PreviewBackend)->Result<ValidationService,String>{
    linked::spawn_shared(runtime)
}

pub fn packaged_identity()->Option<Value>{
    option_env!("FORGE_REMOTE_VALIDATION_IDENTITY").and_then(|raw|serde_json::from_str(raw).ok())
}

/// Fixed, noninteractive qualification of the actual Remote binary and its
/// selected packaged validation adapter. It accepts no authored input and grants no CAD access.
pub fn self_test()->Result<Value,String>{
    use crate::{workspace::Workspace,forge_model::Origin,execution::Execution,mcp_bridge::ReadOwner};
    let mut service=spawn_packaged()?;
    let mut workspace=Workspace::default();
    let execution=Execution::default();
    let active=workspace.active_model().summary.id;
    let mut owner=ReadOwner::default();
    let peer=owner.enable_models(active).map_err(|e|format!("{e:?}"))?;
    let mut cases=Vec::new();
    let id=workspace.create_model("Private validation fixture","model = Box(1,2,3)",Origin::Local)?;
    let private=workspace.model(id).ok_or("Missing fixture")?;
    let denied=peer.call("model_validate",json!({"model_id":id.to_string(),"revision":private.summary.revision}),Duration::from_secs(2)).map_err(|e|format!("{e:?}"))?;
    owner.poll_models_with_validation(&mut workspace,&execution,false,Some(&mut service));
    if denied.wait()!=Err(crate::mcp_bridge::BridgeError::Rejected){return Err("Private model validation grant leaked".into());}
    cases.push("private-denied");
    let source_cases=[
        ("syntax-error","from cbpf import Box\nmodel = Box(\n","syntax","invalid",Some("PYTHON_SYNTAX")),
        ("guessed-api","from cbpf import MissingSymbol\n","model","invalid",Some("API_SYMBOL_UNAVAILABLE")),
        ("valid-model","from cbpf import Box\nmodel = Box(1,2,3)\n","model","valid",None),
    ];
    for (name,source,stage,status,code) in source_cases{
        let revision=workspace.active_model().summary.revision;
        workspace.update_model(active,revision,source,Origin::Assistant)?;
        let current=workspace.active_model();
        let args=json!({"model_id":active.to_string(),"revision":current.summary.revision});
        let deadline=Instant::now()+Duration::from_secs(120);
        loop {
            let request=peer.call("model_validate",args.clone(),Duration::from_secs(2)).map_err(|e|format!("{e:?}"))?;
            owner.poll_models_with_validation(&mut workspace,&execution,false,Some(&mut service));
            let reply=request.wait().map_err(|e|format!("{e:?}"))?;
            if !matches!(reply["status"].as_str(),Some("pending"|"checking")){
                if reply["status"]!=status||reply["stage"]!=stage||reply["cad_executed"]!=false||
                    reply["model_id"]!=active.to_string()||reply["revision"]!=current.summary.revision{
                    return Err(format!("Unexpected isolated validation: {name}: {reply}"));
                }
                if let Some(expected)=code{
                    let actual=&reply["diagnostics"][0];
                    let matched=actual["code"]==expected || (name=="syntax-error"&&actual["code"]=="PYTHON_COMPILE");
                    if !matched||actual["line"].as_u64().is_none(){return Err(format!("Missing diagnostic: {name}"));}
                }
                cases.push(name);
                break;
            }
            if Instant::now()>=deadline{return Err(format!("Validation deadline: {name}"));}
            service.poll(&workspace,Instant::now());
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let final_model=workspace.active_model();
    if final_model.can_run()||execution.model_runs(active).next().is_some(){
        return Err("Validation unexpectedly authorized CAD execution".into());
    }
    let stale=peer.call("model_validate",json!({"model_id":active.to_string(),"revision":0}),Duration::from_secs(2)).map_err(|e|format!("{e:?}"))?;
    owner.poll_models_with_validation(&mut workspace,&execution,false,Some(&mut service));
    if stale.wait()!=Err(crate::mcp_bridge::BridgeError::Rejected){return Err("Stale validation accepted".into());}
    cases.push("stale-denied");
    cases.push("no-cad-run");
    if !service.supports_project(){return Err("Packaged validator lacks project support".into());}
    let temp=tempfile::tempdir().map_err(|e|e.to_string())?;
    let root=temp.path().canonicalize().map_err(|e|e.to_string())?;
    let entry=root.join("model.py");
    let helper=root.join("Helper.py");
    let source=include_str!("../tests/fixtures/projects/simple_box/cbpf/model.py");
    let good=include_str!("../tests/fixtures/projects/simple_box/cbpf/Helper.py");
    std::fs::write(&entry,source).map_err(|e|e.to_string())?;
    std::fs::write(&helper,good).map_err(|e|e.to_string())?;
    std::fs::write(root.join("proj.yml"),include_str!("../tests/fixtures/projects/simple_box/cbpf/proj.yml")).map_err(|e|e.to_string())?;
    workspace.open(entry).map_err(|e|e.to_string())?;
    fn validate_local(service:&mut ValidationService,workspace:&Workspace,root:&std::path::Path)->Result<Outcome,String>{
        let input=crate::project::ProjectInputs::capture(workspace,Some(root))?.ok_or("Missing project fixture")?;
        service.request_project(workspace,input,Instant::now())?;
        let deadline=Instant::now()+Duration::from_secs(120);
        loop{
            service.poll(workspace,Instant::now());
            match service.project_state(workspace){
                Some(crate::validation::State::Finished(outcome))=>return Ok(outcome.clone()),
                Some(crate::validation::State::Pending(_)|crate::validation::State::Checking(_))=>(),
                _=>return Err("Project validation unavailable or stale".into()),
            }
            if Instant::now()>=deadline{return Err("Project validation deadline".into());}
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let entry_id=workspace.active_summary().id;
    if validate_local(&mut service,&workspace,&root)?!=Outcome::ModelValid{
        return Err("Valid local project rejected".into());
    }
    cases.push("project-valid");
    workspace.open(helper.clone())?;
    workspace.set_source(&good.replace("Box(1,","Box(0,"),workspace.revision(),true)?;
    workspace.select(entry_id.0)?;
    if !matches!(validate_local(&mut service,&workspace,&root)?,Outcome::ModelInvalid(_)){
        return Err("Unsaved helper change was not validated".into());
    }
    cases.push("project-unsaved-helper");
    workspace.set_source("from MissingHelper import make\nmodel = make()\n",workspace.revision(),true)?;
    if !matches!(validate_local(&mut service,&workspace,&root)?,Outcome::Unavailable(_)){
        return Err("Missing import did not stop project preparation".into());
    }
    cases.push("project-missing-import");
    workspace.set_source(source,workspace.revision(),true)?;
    workspace.open(helper.clone())?;
    workspace.set_source(good,workspace.revision(),true)?;
    workspace.select(entry_id.0)?;
    if validate_local(&mut service,&workspace,&root)?!=Outcome::ModelValid{
        return Err("Project validation did not recover".into());
    }
    let model=workspace.active_summary();
    if service.observation(model.id,model.revision)["stage"]=="model" ||
        std::fs::read_to_string(&helper).map_err(|e|e.to_string())?!=good ||
        execution.model_runs(model.id).next().is_some(){
        return Err("Project validation leaked into ordinary model observations or changed disk/CAD".into());
    }
    cases.push("project-recovery-isolated");
    Ok(json!({"result":"passed","identity":packaged_identity(),"cases":cases}))
}

fn check_identity(identity:&Value,build:&Value)->Result<(),String>{
    let valid_hash=|key:&str,n:usize|identity[key].as_str().is_some_and(|s|
        s.len()==n&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')));
    if !exact(identity,&["runtime_revision","forge_step","forge_revision","guest_sha256"])
        || !valid_hash("runtime_revision",40)||!valid_hash("forge_revision",40)||!valid_hash("guest_sha256",64)
        || identity["runtime_revision"]!=build["runtime"]["revision"]
        || identity["forge_revision"]!=build["forge"]["revision"]
        || identity["forge_step"].as_str().is_none_or(|s|!s.starts_with("step")||s.len()!=8)
        || identity["forge_step"]!=build["forge"]["step"]{
        return Err("Validation worker identity does not match installed Forge runtime".into());
    }
    Ok(())
}

fn decode(value:&Value,mode:Mode)->Result<Outcome,String>{
    let status=value["status"].as_str().ok_or("Missing validation status")?;
    match status{
        "syntax_valid" if mode==Mode::Syntax&&exact(value,&["status"])=>Ok(Outcome::SyntaxValid),
        "model_valid" if mode==Mode::Model&&exact(value,&["status"])=>Ok(Outcome::ModelValid),
        "syntax_invalid"|"model_invalid" if exact(value,&["status","diagnostics"])&&
            (status=="syntax_invalid"||mode==Mode::Model)=>{
            let rows=value["diagnostics"].as_array().filter(|r|r.len()==1).ok_or("Invalid diagnostic count")?;
            let row=&rows[0];
            if !exact(row,&["code","message","line","column"]){return Err("Invalid diagnostic fields".into());}
            let code=bounded_text(&row["code"],128)?;
            let message=bounded_text(&row["message"],2048)?;
            let position=|key:&str|->Result<Option<usize>,String>{
                if row[key].is_null(){return Ok(None);}
                row[key].as_u64().and_then(|n|usize::try_from(n).ok()).filter(|n|*n>0)
                    .map(Some).ok_or_else(||"Invalid diagnostic position".into())
            };
            let rows=vec![Diagnostic{code,message,line:position("line")?,column:position("column")?}];
            Ok(if status=="syntax_invalid"{Outcome::SyntaxInvalid(rows)}else{Outcome::ModelInvalid(rows)})
        }
        "unavailable"|"model_unavailable" if exact(value,&["status","message"])&&
            (status=="unavailable"||mode==Mode::Model)=>{
            let message=bounded_text(&value["message"],2048)?;
            Ok(if status=="unavailable"{Outcome::Unavailable(message)}else{Outcome::ModelUnavailable(message)})
        }
        _=>Err("Unexpected validation status or fields".into()),
    }
}

fn exact(value:&Value,keys:&[&str])->bool{
    value.as_object().is_some_and(|o|o.len()==keys.len()&&keys.iter().all(|k|o.contains_key(*k)))
}
fn bounded_text(value:&Value,max:usize)->Result<String,String>{
    value.as_str().filter(|s|!s.is_empty()&&s.chars().count()<=max)
        .map(str::to_owned).ok_or_else(||"Invalid validation text".into())
}
fn unavailable(message:&str)->Outcome{Outcome::Unavailable(message.into())}
#[cfg(test)]
mod tests{
    use super::*;
    pub(super) fn identity()->Value{json!({"runtime_revision":"a".repeat(40),"forge_step":"step0077",
        "forge_revision":"b".repeat(40),"guest_sha256":"c".repeat(64)})}

    #[test]
    fn exact_identity_and_status_contract(){
        let expected=identity();
        let build=json!({"runtime":{"revision":"a".repeat(40)},"forge":{"step":"step0077","revision":"b".repeat(40)}});
        assert!(check_identity(&expected,&build).is_ok());
        let mut wrong=expected.clone();wrong["forge_step"]=json!("step0063");
        assert!(check_identity(&wrong,&build).is_err());
        assert_eq!(decode(&json!({"status":"syntax_valid"}),Mode::Syntax).unwrap(),Outcome::SyntaxValid);
        assert!(decode(&json!({"status":"model_valid"}),Mode::Syntax).is_err());
        assert!(decode(&json!({"status":"model_valid","ir":{}}),Mode::Model).is_err());
        assert!(decode(&json!({"status":"syntax_invalid","diagnostics":[{"code":"X","message":"m","line":0,"column":1}]}),Mode::Syntax).is_err());
        assert!(decode(&json!({"status":"model_unavailable","message":"limit"}),Mode::Model).is_ok());
    }

}
