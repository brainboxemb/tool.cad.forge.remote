//! Private transport to the immutable packaged Forge validation worker.
//! Call only from the revision-bound ValidationService worker, not the UI.
use crate::{
    process::quiet_command,
    process_transport::{Limits,Peer},
    validation::{Diagnostic,Mode,Outcome,ValidationService},
};
use serde_json::{Value,json};
use std::{path::PathBuf,process::Command,time::{Duration,Instant}};

const MAX_REQUEST:usize=400*1024-1;
const MAX_REPLY:usize=32*1024;
const MAX_CALLS:usize=256;
const RECYCLE_AFTER:Duration=Duration::from_secs(8*60);
const STARTUP:Duration=Duration::from_secs(90);

struct Spec { executable:PathBuf, identity:Value }

/// No shell lookup, model-provided path, or fallback to native Python.
/// Unpackaged or mismatched builds expose no installed validator.
pub fn spawn_packaged()->Result<ValidationService,String>{
    let spec=installed_spec()?;
    let mut client=Client::new(spec.identity);
    ValidationService::spawn(move|mode,source|{
        client.validate(mode,source,||quiet_command(&spec.executable))
    })
}

pub fn packaged_identity()->Option<Value>{
    option_env!("FORGE_REMOTE_VALIDATION_IDENTITY").and_then(|raw|serde_json::from_str(raw).ok())
}

/// Fixed, noninteractive qualification of the actual Remote binary and its
/// packaged sibling. It accepts no authored input and grants no CAD access.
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
        ("syntax-error","from forge import Box\nmodel = Box(\n","syntax","invalid",Some("PYTHON_SYNTAX")),
        ("guessed-api","from forge import MissingSymbol\n","model","invalid",Some("API_SYMBOL_UNAVAILABLE")),
        ("valid-model","from forge import Box\nmodel = Box(1,2,3)\n","model","valid",None),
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
    Ok(json!({"result":"passed","identity":packaged_identity(),"cases":cases}))
}

fn installed_spec()->Result<Spec,String>{
    let identity=packaged_identity().ok_or("Validation worker is not packaged in this build")?;
    let raw=option_env!("FORGE_REMOTE_BUILD_IDENTITY").ok_or("Untracked Remote build")?;
    let build:Value=serde_json::from_str(raw).map_err(|_|"Invalid Remote build identity")?;
    check_identity(&identity,&build)?;
    let executable=std::env::current_exe().map_err(|_|"Remote executable unavailable")?
        .with_file_name(if cfg!(windows){"forge-validation-worker.exe"}else{"forge-validation-worker"});
    Ok(Spec{executable,identity})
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

struct Session { peer:Peer, started:Instant, requests:usize }
struct Client { expected:Value, session:Option<Session>, failed:bool }

impl Client{
    fn new(expected:Value)->Self{Self{expected,session:None,failed:false}}

    fn validate(&mut self,mode:Mode,source:&str,command:impl FnOnce()->Command)->Outcome{
        if source.is_empty()||source.len()>64*1024{return unavailable("Invalid validation source size");}
        if self.failed{return unavailable("Validation worker unavailable");}
        if self.session.as_ref().is_some_and(|s|s.requests>=MAX_CALLS||s.started.elapsed()>=RECYCLE_AFTER){
            self.session.take(); // bounded transport kills/reaps on drop, only on worker thread
        }
        let outcome=self.request(mode,source,command);
        match outcome{
            Ok(result)=>result,
            Err(_)=>{
                self.session.take();
                // Do not repeatedly launch a mismatched/broken executable for each edit.
                self.failed=true;
                unavailable("Validation worker unavailable or protocol rejected")
            }
        }
    }

    fn request(&mut self,mode:Mode,source:&str,command:impl FnOnce()->Command)->Result<Outcome,String>{
        if self.session.is_none(){
            let limits=Limits{request:MAX_REQUEST,reply:MAX_REPLY,total_in:(MAX_REQUEST+1)*MAX_CALLS,
                total_out:(MAX_REPLY+1)*(MAX_CALLS+1),stderr:16384,requests:MAX_CALLS,
                frames:MAX_CALLS+1,call:Duration::from_secs(40),run:Duration::from_secs(10*60),
                cleanup:Duration::from_secs(2)};
            let started=Instant::now();
            let mut peer=Peer::launch_group(command(),limits).map_err(failure)?;
            let raw=peer.read_frame(started+STARTUP).map_err(failure)?;
            let hello:Value=serde_json::from_slice(&raw).map_err(|_|"Invalid validation handshake")?;
            if !exact(&hello,&["schema","kind","identity"])||hello["schema"]!=1||
                hello["kind"]!="ready"||hello["identity"]!=self.expected{
                return Err("Validation worker handshake identity mismatch".into());
            }
            self.session=Some(Session{peer,started,requests:0});
        }
        let s=self.session.as_mut().expect("initialized session");
        let id=s.requests+1;
        let request=json!({"request_id":id,"mode":if mode==Mode::Syntax{"syntax"}else{"model"},"source":source});
        let bytes=serde_json::to_vec(&request).map_err(|_|"Invalid validation request")?;
        let raw=s.peer.exchange(&bytes).map_err(failure)?;
        s.requests=id;
        let reply:Value=serde_json::from_slice(&raw).map_err(|_|"Invalid validation response")?;
        if !exact(&reply,&["schema","kind","request_id","outcome"])||reply["schema"]!=1||
            reply["kind"]!="result"||reply["request_id"]!=id{
            return Err("Unexpected validation response identity".into());
        }
        decode(&reply["outcome"],mode)
    }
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
fn failure(reason:crate::process_transport::Failure)->String{format!("{reason:?}")}

#[cfg(test)]
mod tests{
    use super::*;
    fn identity()->Value{json!({"runtime_revision":"a".repeat(40),"forge_step":"step0077",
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

    #[test]
    fn serial_peer_handshake_reply_identity_and_failure_latch(){
        let expected=identity();
        let mut client=Client::new(expected.clone());
        let python=std::env::var("FORGE_TEST_PYTHON").expect("runner supplies Python");
        let script=r#"import json,sys
print(json.dumps({"schema":1,"kind":"ready","identity":json.loads(sys.argv[1])}),flush=True)
for line in sys.stdin:
    r=json.loads(line)
    ident=r["request_id"]
    result={"status":"syntax_valid" if r["mode"]=="syntax" else "model_valid"}
    if r["source"]=="wrong": ident+=1
    print(json.dumps({"schema":1,"kind":"result","request_id":ident,"outcome":result}),flush=True)
"#;
        let command=||{let mut cmd=quiet_command(&python);cmd.args(["-u","-c",script,&expected.to_string()]);cmd};
        assert_eq!(client.validate(Mode::Syntax,"x",command),Outcome::SyntaxValid);
        assert_eq!(client.validate(Mode::Model,"x",||panic!("must reuse the same peer")),Outcome::ModelValid);
        assert!(matches!(client.validate(Mode::Model,"wrong",||panic!("must reuse peer")),Outcome::Unavailable(_)));
        assert!(matches!(client.validate(Mode::Model,"x",||panic!("must not relaunch rejected peer")),Outcome::Unavailable(_)));
        let mut wrong=Client::new(json!({"different":true}));
        assert!(matches!(wrong.validate(Mode::Syntax,"x",command),Outcome::Unavailable(_)));
    }
}
