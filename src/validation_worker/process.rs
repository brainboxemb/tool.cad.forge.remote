//! Legacy private-process adapter; retained as the comparison baseline.
use super::{packaged_identity,check_identity,decode,exact,unavailable};
use crate::{process::quiet_command,process_transport::{Limits,Peer},
    validation::{Mode,Outcome,ValidationInput,ValidationService}};
use serde_json::{Value,json};
use std::{path::PathBuf,process::Command,time::{Duration,Instant}};

const MAX_SOURCE_REQUEST:usize=400*1024-1;
const MAX_REQUEST:usize=2*forge_wasm_host::project_source::MAX_PROJECT_WIRE_BYTES+4096-1;
const MAX_REPLY:usize=32*1024;
const MAX_CALLS:usize=256;
const RECYCLE_AFTER:Duration=Duration::from_secs(8*60);
const STARTUP:Duration=Duration::from_secs(90);

struct Spec { executable:PathBuf, identity:Value }

/// No shell lookup, model-provided path, or fallback to native Python.
/// Unpackaged or mismatched builds expose no installed validator.
pub(super) fn spawn()->Result<ValidationService,String>{
    let spec=installed_spec()?;
    let mut client=Client::new(spec.identity);
    ValidationService::spawn_with_project(move|mode,input|{
        client.validate_input(mode,input,||quiet_command(&spec.executable))
    })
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

struct Session { peer:Peer, started:Instant, requests:usize }
struct Client { expected:Value, session:Option<Session>, failed:bool }

impl Client{
    fn new(expected:Value)->Self{Self{expected,session:None,failed:false}}

    fn validate_input(&mut self,mode:Mode,input:&ValidationInput,command:impl FnOnce()->Command)->Outcome{
        match input{
            ValidationInput::Source(source)=>self.validate(mode,source,command),
            ValidationInput::Project(input)=>{
                let prepared=match input.prepare(){
                    Ok(project)=>project,
                    Err(message)=>return Outcome::Unavailable(message),
                };
                let wire=String::from_utf8(prepared.source.encode()).expect("canonical project JSON");
                self.send(mode,"project",&wire,command)
            }
        }
    }

    fn validate(&mut self,mode:Mode,source:&str,command:impl FnOnce()->Command)->Outcome{
        if source.is_empty()||source.len()>64*1024{return unavailable("Invalid validation source size");}
        self.send(mode,"source",source,command)
    }

    fn send(&mut self,mode:Mode,field:&str,source:&str,command:impl FnOnce()->Command)->Outcome{
        if self.failed{return unavailable("Validation worker unavailable");}
        if self.session.as_ref().is_some_and(|s|s.requests>=MAX_CALLS||s.started.elapsed()>=RECYCLE_AFTER){
            self.session.take(); // bounded transport kills/reaps on drop, only on worker thread
        }
        let outcome=self.request(mode,field,source,command);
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

    fn request(&mut self,mode:Mode,field:&str,source:&str,command:impl FnOnce()->Command)->Result<Outcome,String>{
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
        let request=json!({"request_id":id,"mode":if mode==Mode::Syntax{"syntax"}else{"model"},(field):source});
        let bytes=serde_json::to_vec(&request).map_err(|_|"Invalid validation request")?;
        if bytes.len()>if field=="source"{MAX_SOURCE_REQUEST}else{MAX_REQUEST}{return Err("Validation request exceeds frame limit".into());}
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

fn failure(reason:crate::process_transport::Failure)->String{format!("{reason:?}")}


#[cfg(test)]
mod tests{
    use super::*;
    use super::super::tests::identity;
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

