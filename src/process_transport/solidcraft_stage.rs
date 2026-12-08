//! Narrow real CAD staging adapter for the experimental shared Wasmtime host.
use super::{Failure,Limits,Peer,current,strict_rpc::{strict_json,strict_json_with_limit,strict_json_with_bounds}};
use serde_json::{Value,json};
use std::{collections::BTreeSet,io::Read,path::Path,time::{Duration,Instant}};

// Test-only named transport shares the same Session and private stage lifecycle.
mod named;
pub use named::{NamedStage,VerifiedNamedStage};

const HANDSHAKE_FRAME:usize=128*1024;
const CALLBACK_FRAME:usize=64*1024;
const HANDSHAKE_TOTAL:usize=256*1024;
const CALLBACK_TOTAL:usize=128*1024;
const SCHEMA_MAX_FRAME:usize=256*1024;
const SCHEMA_MAX_TOTAL:usize=512*1024;
const SCHEMA_DEPTH:usize=32;
const MAX_NOTIFICATIONS:usize=8;
const CALL:Duration=Duration::from_secs(5);
// Trusted host persistence only; guest callbacks retain CALL.
const SAVE_CALL:Duration=Duration::from_secs(15);
const RUN:Duration=Duration::from_secs(25);
#[cfg(test)]
const BODY:&str="FixtureBody";

/// Private staging accepts a typed box only; it is not a command proxy.
#[derive(Clone,Debug)]
pub struct BoxInput{
    pub dimensions:[f64;3],
    pub corner:[f64;3],
    pub name:String,
}
impl BoxInput{
    fn valid(&self)->bool{
        !self.name.is_empty()&&self.name.len()<=64&&self.name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')
            &&self.dimensions.iter().all(|d|d.is_finite()&&*d>0.0&&*d<=1000.0)
            &&self.corner.iter().zip(self.dimensions).all(|(c,d)|c.is_finite()&&c.abs()<=10000.0&&(c+d).abs()<=10000.0)
    }
}

#[derive(Clone,Copy)]
enum Budget{Handshake,Callback,HostOnly,Schema(usize),Save}

fn bounded_call_deadline(now:Instant,started:Instant,run_deadline:Instant,caller:Instant,budget:Budget)->Instant{
    let call=if matches!(budget,Budget::Save){SAVE_CALL}else{CALL};
    (now+call).min(started+RUN).min(run_deadline).min(caller)
}

/// Host-only reviewed schema data has a separate finite budget. The native
/// transport still enforces the original 4 KiB input and 64 KiB callback frame.
#[derive(Clone,Copy,Default)]
struct SchemaBudget{frame:usize,total:usize}
impl SchemaBudget{
    fn record(bytes:usize)->Option<usize>{
        let limit=bytes.checked_mul(3)?.checked_add(4096)?;
        (bytes>0&&limit<=SCHEMA_MAX_FRAME).then_some(limit)
    }
    fn for_records(bytes:impl IntoIterator<Item=usize>)->Option<Self>{
        let mut budget=Self::default();
        for n in bytes{
            let frame=Self::record(n)?;
            budget.frame=budget.frame.max(frame);
            budget.total=budget.total.checked_add(frame)?;
            if budget.total>SCHEMA_MAX_TOTAL{return None;}
        }
        Some(budget)
    }
}

struct Session{
    peer:Peer,
    document:Option<String>,
    next:u64,
    handshake_bytes:usize,
    callback_bytes:usize,
    schema_bytes:usize,
    schema_max_frame:usize,
    schema_budget:SchemaBudget,
    save_ms:Option<u128>,
    notifications:usize,
    run_deadline:Instant,
}

impl Session{
    fn start(cli:&Path,workspace:&Path,reopen:Option<&Path>,deadline:Instant)->Result<Self,Failure>{
        Self::start_bounded(cli,workspace,reopen,deadline,6,16,16*1024)
    }

    fn start_bounded(cli:&Path,workspace:&Path,reopen:Option<&Path>,deadline:Instant,
                     requests:usize,frames:usize,total_in:usize)->Result<Self,Failure>{
        Self::start_with_schema(cli,workspace,reopen,deadline,requests,frames,total_in,SchemaBudget::default())
    }

    fn start_with_schema(cli:&Path,workspace:&Path,reopen:Option<&Path>,deadline:Instant,
                     requests:usize,frames:usize,total_in:usize,schema_budget:SchemaBudget)->Result<Self,Failure>{
        let mut command=crate::process::quiet_command(cli);
        // SolidCraft owns typed parameter validation. The explicit root must
        // resolve successfully; do not silently fall back to its default scope.
        // Neither flag replaces the existing transaction capability grant.
        command.args(["mcp","--headless","--structured","--all-tools","--param-check","strict",
            "--require-allow-path","--allow-path"]).arg(workspace)
            .env_remove("FORGE_REMOTE_CONTROL_TOKEN")
            .env_remove("FORGE_REMOTE_CONTROL_PORT")
            .env_remove("FORGE_REMOTE_MCP_TOKEN")
            .env_remove("SOLIDCRAFT_CONTROL_TOKEN");
        if let Some(path)=reopen{command.arg("--in").arg(path);}
        Self::start_command(command,deadline,requests,frames,total_in,schema_budget)
    }

    fn desktop(cli:&Path,port:u16,deadline:Instant,schema_budget:SchemaBudget)->Result<Self,Failure>{
        if port==0{return Err(Failure::Protocol);}
        let mut command=crate::process::quiet_command(cli);
        command.args(["mcp","--connect"]).arg(format!("127.0.0.1:{port}"))
            .args(["--structured","--all-tools","--param-check","strict"])
            .env_remove("FORGE_REMOTE_CONTROL_TOKEN")
            .env_remove("FORGE_REMOTE_CONTROL_PORT")
            .env_remove("FORGE_REMOTE_MCP_TOKEN");
        Self::start_command(command,deadline,32,64,64*1024,schema_budget)
    }

    fn start_command(command:std::process::Command,deadline:Instant,requests:usize,frames:usize,
                     total_in:usize,schema_budget:SchemaBudget)->Result<Self,Failure>{
        if Instant::now()>=deadline{return Err(Failure::ReadTimeout);}
        let limits=Limits{request:4096,reply:HANDSHAKE_FRAME.max(schema_budget.frame),total_in,
            total_out:HANDSHAKE_TOTAL+CALLBACK_TOTAL+CALLBACK_FRAME+schema_budget.total,stderr:64*1024,
            requests,frames,call:CALL,run:RUN,cleanup:Duration::from_secs(3)};
        let mut session=Self{peer:Peer::launch_group(command,limits)?,document:None,next:1,
            handshake_bytes:0,callback_bytes:0,schema_bytes:0,schema_max_frame:0,schema_budget,save_ms:None,notifications:0,run_deadline:deadline};
        let init=session.request("initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},
            "clientInfo":{"name":"Forge fixed staging adapter","version":"1"}}),Budget::Handshake)?;
        if init["protocolVersion"]!="2025-06-18"{return Err(session.peer.abort(Failure::Protocol));}
        let deadline=session.deadline();
        if let Err(reason)=session.peer.send_frame(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,deadline){
            return Err(session.peer.abort(reason));
        }
        let list=session.request("tools/list",json!({}),Budget::Handshake)?;
        if !has_tools(&list){return Err(session.peer.abort(Failure::Protocol));}
        Ok(session)
    }

    fn execute(&mut self,name:&str,params:&Value,budget:Budget,deadline:Instant)->Result<Value,Failure>{
        let mut arguments=json!({"command":name,"params":params});
        if let Some(document)=&self.document{arguments["document"]=json!(document);}
        self.tool("execute",arguments,budget,deadline)
    }

    fn box_body(&mut self,spec:&BoxInput,deadline:Instant)->Result<Value,Failure>{
        let [length,width,height]=spec.dimensions;
        let value=self.tool("execute",json!({"command":"solid.box","params":{
            "length":length,"width":width,"height":height,"corner":spec.corner,
            "body_name":spec.name,"operation":"new"}}),Budget::Callback,deadline)?;
        if value["created_bodies"]!=json!([spec.name])||
            value["changed_bodies"]!=json!([])||value["removed_bodies"]!=json!([])||
            value["bodies"]!=json!([spec.name]){
            return Err(self.peer.abort(Failure::Protocol));
        }
        Ok(json!({"created_bodies":value["created_bodies"],"changed_bodies":value["changed_bodies"],
            "removed_bodies":value["removed_bodies"],"bodies":value["bodies"]}))
    }

    fn measure(&mut self,spec:&BoxInput,deadline:Instant)->Result<Value,Failure>{
        let value=self.tool("execute",json!({"command":"inspect.measure","params":{}}),Budget::Callback,deadline)?;
        match verified_box(&value,spec){
            Some(value)=>Ok(value),None=>Err(self.peer.abort(Failure::Protocol)),
        }
    }

    fn save(&mut self,path:&Path,deadline:Instant)->Result<(),Failure>{
        let path=path.to_str().ok_or(Failure::Protocol)?;
        let started=Instant::now();
        self.tool("save",json!({"path":path,"overwrite":false}),Budget::Save,deadline)?;
        self.save_ms=Some(started.elapsed().as_millis());
        Ok(())
    }

    fn finish(mut self)->Result<Value,Failure>{
        self.peer.shutdown(false);
        // Only the observed resource notification may arrive after the last reply.
        // All readers are now joined; a late response is a duplicate, not a new request.
        while let Ok(frame)=self.peer.replies.try_recv(){
            if !matches!(decode_frame(&frame,self.next,CALLBACK_FRAME),Ok(Frame::Notification)){
                return Err(Failure::UnexpectedFrame);
            }
            self.notifications+=1;
        }
        if self.notifications>MAX_NOTIFICATIONS{return Err(Failure::FrameCount);}
        if let Some(reason)=current(&self.peer.failure){return Err(reason);}
        if !self.peer.reaped||!self.peer.joined||!self.peer.cleanup_ok{return Err(Failure::Cleanup);}
        let mut result=json!({"handshake_bytes":self.handshake_bytes,"callback_bytes":self.callback_bytes,
            "notifications":self.notifications,"cleanup_verified":true});
        if let Some(ms)=self.save_ms{result["save_ms"]=json!(ms);}
        if self.schema_budget.total>0{
            result["schema_bytes"]=json!(self.schema_bytes);
            result["schema_max_frame"]=json!(self.schema_max_frame);
            result["schema_budget_bytes"]=json!(self.schema_budget.total);
        }
        Ok(result)
    }

    fn tool(&mut self,name:&str,arguments:Value,budget:Budget,deadline:Instant)->Result<Value,Failure>{
        let reply=self.request_until("tools/call",json!({"name":name,"arguments":arguments}),budget,deadline)?;
        let result=match budget{
            Budget::Schema(limit)=>tool_payload_with_schema(&reply,Some(limit)),
            _=>tool_payload(&reply),
        };
        match result{Ok(value)=>Ok(value),Err(reason)=>Err(self.peer.abort(reason))}
    }

    fn deadline(&self)->Instant{(Instant::now()+CALL).min(self.peer.started+RUN).min(self.run_deadline)}

    fn request(&mut self,method:&str,params:Value,budget:Budget)->Result<Value,Failure>{
        let deadline=self.deadline();
        self.request_until(method,params,budget,deadline)
    }

    fn request_until(&mut self,method:&str,params:Value,budget:Budget,deadline:Instant)->Result<Value,Failure>{
        let deadline=bounded_call_deadline(Instant::now(),self.peer.started,self.run_deadline,deadline,budget);
        let started=Instant::now();
        // Record only trusted phase names, never request/response data or paths.
        let phase=match budget{
            Budget::Handshake=>"handshake",
            Budget::Callback=>"callback",
            Budget::HostOnly=>"host-only",
            Budget::Schema(_)=>"schema",
            Budget::Save=>"save",
        };
        let allowance=deadline.saturating_duration_since(started).as_millis();
        #[cfg(test)]
        let observed=(started,params["arguments"]["command"].as_str()
            .or_else(||params["name"].as_str()).unwrap_or(method).to_owned());
        let result=self.request_inner(method,params,budget,deadline);
        crate::communication::record(&format!("Private CAD RPC {phase} elapsed_ms={} allowance_ms={allowance} outcome={:?}",
            started.elapsed().as_millis(),result.as_ref().map(|_|())));
        #[cfg(test)]
        eprintln!("Actual staging exchange: method={method} command={} elapsed_ms={} outcome={:?}",
            observed.1,observed.0.elapsed().as_millis(),result.as_ref().map(|_|()));
        match result{
            Ok(value)=>Ok(value),Err(reason)=>Err(self.peer.abort(reason)),
        }
    }

    fn request_inner(&mut self,method:&str,params:Value,budget:Budget,deadline:Instant)->Result<Value,Failure>{
        let id=self.next;self.next+=1;
        let data=json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string();
        self.peer.send_frame(data.as_bytes(),deadline)?;
        let limit=match budget{
            Budget::Handshake=>HANDSHAKE_FRAME,
            Budget::Schema(limit) if limit<=self.schema_budget.frame=>limit,
            Budget::Schema(_)=>return Err(Failure::Protocol),
            _=>CALLBACK_FRAME,
        };
        loop{
            let frame=self.peer.read_frame(deadline)?;
            // Charge every frame observed within the exchange, including notifications.
            let (total,cap)=match budget{
                Budget::Handshake=>(&mut self.handshake_bytes,HANDSHAKE_TOTAL),
                Budget::Callback=>(&mut self.callback_bytes,CALLBACK_TOTAL),
                Budget::HostOnly|Budget::Save=>(&mut self.handshake_bytes,HANDSHAKE_TOTAL),
                Budget::Schema(_)=>(&mut self.schema_bytes,self.schema_budget.total),
            };
            *total=total.checked_add(frame.len()+1).ok_or(Failure::TotalQuota)?;
            if *total>cap{return Err(Failure::TotalQuota);}
            let decoded=if matches!(budget,Budget::Schema(_)){
                self.schema_max_frame=self.schema_max_frame.max(frame.len());
                decode_schema_frame(&frame,id,limit)
            }else{decode_frame(&frame,id,limit)};
            match decoded?{
                Frame::Notification=>{
                    self.notifications+=1;
                    if self.notifications>MAX_NOTIFICATIONS{return Err(Failure::FrameCount);}
                }
                Frame::Response(value)=>return Ok(value),
            }
        }
    }
}

/// Narrow typed failure mapping for the shared host. No raw transport error or path.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum StageFailure{Timeout,Quota,Backend,Cleanup,Sequence,Policy}
impl From<Failure> for StageFailure{
    fn from(value:Failure)->Self{
        match value{
            Failure::ReadTimeout|Failure::WriteTimeout=>Self::Timeout,
            Failure::RequestQuota|Failure::FrameQuota|Failure::TotalQuota|Failure::FrameCount|Failure::StderrQuota=>Self::Quota,
            Failure::Cleanup|Failure::Quarantined=>Self::Cleanup,
            _=>Self::Backend,
        }
    }
}

/// One private headless staging transaction. The caller is the shared WASM host,
/// not the guest. The current CAD scope is a single bounded Box.
/// No command name, file path or target document can be provided by the guest.
pub struct BoxStage{
    session:Option<Session>,
    workspace:tempfile::TempDir,
    cli:std::path::PathBuf,
    spec:Option<BoxInput>,
    first:Option<Value>,
}

impl BoxStage{
    pub fn start(cli:&Path)->Result<Self,StageFailure>{
        if !cli.is_absolute()||!cli.is_file(){return Err(StageFailure::Backend);}
        let workspace=tempfile::tempdir().map_err(|_|StageFailure::Backend)?;
        let root=crate::cad_publication::canonical_workspace(workspace.path()).map_err(|_|StageFailure::Backend)?;
        let session=Session::start(cli,&root,None,Instant::now()+RUN)?;
        Ok(Self{session:Some(session),workspace,cli:cli.to_owned(),spec:None,first:None})
    }

    pub fn create_box(&mut self,spec:BoxInput,remaining:Duration)->Result<Value,StageFailure>{
        if self.spec.is_some(){return Err(StageFailure::Sequence);}
        if !spec.valid(){return Err(StageFailure::Policy);}
        let value=self.session.as_mut().ok_or(StageFailure::Sequence)?.box_body(&spec,Instant::now()+remaining.min(CALL))?;
        self.spec=Some(spec);
        Ok(value)
    }

    pub fn measure(&mut self,remaining:Duration)->Result<Value,StageFailure>{
        let spec=self.spec.as_ref().ok_or(StageFailure::Sequence)?;
        if self.first.is_some(){return Err(StageFailure::Sequence);}
        let value=self.session.as_mut().ok_or(StageFailure::Sequence)?.measure(spec,Instant::now()+remaining.min(CALL))?;
        self.first=Some(value.clone());
        Ok(value)
    }

    /// Save, clean up, independently reopen and measure. The caller must then
    /// authorize the exact binding with the shared transaction. This experiment
    /// never publishes a CAD document and the private saved file is removed.
    pub fn finish(mut self,deadline:Instant)->Result<Value,StageFailure>{
        let first=self.first.take().ok_or(StageFailure::Sequence)?;
        if Instant::now()>=deadline{return Err(StageFailure::Timeout);}
        let root=crate::cad_publication::canonical_workspace(self.workspace.path()).map_err(|_|StageFailure::Backend)?;
        let path=root.join("fixed-box.sc");
        let mut session=self.session.take().ok_or(StageFailure::Sequence)?;
        session.save(&path,deadline)?;
        let stage=session.finish()?;
        let before=read_saved(&path).map_err(|_|StageFailure::Backend)?;
        let mut reopen=Session::start(&self.cli,&root,Some(&path),deadline)?;
        let second=reopen.measure(self.spec.as_ref().ok_or(StageFailure::Sequence)?,deadline)?;
        let reopened=reopen.finish()?;
        if Instant::now()>=deadline{return Err(StageFailure::Timeout);}
        if first!=second||read_saved(&path).map_err(|_|StageFailure::Backend)?!=before{return Err(StageFailure::Backend);}
        Ok(json!({"stage":stage,"reopen":reopened,"geometry":second,"saved_bytes":before.len(),"saved_file_unchanged":true}))
    }

    /// Negative runs must not save or publish; verify clean child teardown.
    pub fn discard(mut self)->Result<Value,StageFailure>{
        let stage=self.session.take().ok_or(StageFailure::Sequence)?.finish()?;
        if self.workspace.path().join("fixed-box.sc").exists(){return Err(StageFailure::Backend);}
        Ok(json!({"stage":stage,"saved":false,"published":false}))
    }
}

enum Frame{Notification,Response(Value)}

fn decode_frame(raw:&[u8],id:u64,limit:usize)->Result<Frame,Failure>{
    decode_value(strict_json_with_limit(raw,limit)?,id)
}

fn decode_schema_frame(raw:&[u8],id:u64,limit:usize)->Result<Frame,Failure>{
    decode_value(strict_json_with_bounds(raw,limit,SCHEMA_DEPTH)?,id)
}

fn decode_value(value:Value,id:u64)->Result<Frame,Failure>{
    let object=value.as_object().ok_or(Failure::Protocol)?;
    if value["jsonrpc"]!="2.0"{return Err(Failure::Protocol);}
    if !object.contains_key("id"){
        if value["method"]=="notifications/resources/list_changed"&&
            (object.len()==2||(object.len()==3&&value["params"]==json!({}))){
            return Ok(Frame::Notification);
        }
        return Err(Failure::Protocol);
    }
    if value["id"].as_u64()!=Some(id)||object.len()!=3{return Err(Failure::Protocol);}
    if object.contains_key("error"){return Err(Failure::RemoteError);}
    let result=object.get("result").filter(|v|v.is_object()).ok_or(Failure::Protocol)?;
    Ok(Frame::Response(result.clone()))
}

fn has_tools(reply:&Value)->bool{
    let Some(rows)=reply["tools"].as_array()else{return false;};
    if rows.len()>128{return false;}
    let mut names=BTreeSet::new();
    for row in rows{
        let Some(name)=row["name"].as_str().filter(|s|!s.is_empty()&&s.len()<=128)else{return false;};
        if !names.insert(name){return false;}
    }
    names.contains("execute")&&names.contains("save")
}

fn tool_payload(reply:&Value)->Result<Value,Failure>{
    tool_payload_with_schema(reply,None)
}

fn tool_payload_with_schema(reply:&Value,schema_limit:Option<usize>)->Result<Value,Failure>{
    let obj=reply.as_object().ok_or(Failure::Protocol)?;
    if !obj.keys().all(|k|matches!(k.as_str(),"isError"|"content"|"structuredContent")){
        return Err(Failure::Protocol);
    }
    match obj.get("isError"){
        Some(Value::Bool(true))=>return Err(Failure::RemoteError),
        Some(Value::Bool(false))|None=>{},
        _=>return Err(Failure::Protocol),
    }
    let structured=unwrapped(&reply["structuredContent"]).ok_or(Failure::Protocol)?;
    let content=reply["content"].as_array().filter(|a|a.len()==1).ok_or(Failure::Protocol)?;
    if content[0]["type"]!="text"||content[0].as_object().is_none_or(|o|o.len()!=2){
        return Err(Failure::Protocol);
    }
    let text=content[0]["text"].as_str().ok_or(Failure::Protocol)?;
    let decoded=match schema_limit{
        Some(limit)=>strict_json_with_bounds(text.as_bytes(),limit,SCHEMA_DEPTH)?,
        None=>strict_json(text.as_bytes())?,
    };
    let text_value=unwrapped(&decoded).ok_or(Failure::Protocol)?;
    if text_value!=structured{return Err(Failure::Protocol);}
    if structured.get("error").is_some_and(|v|!v.is_null()){return Err(Failure::RemoteError);}
    Ok(structured.clone())
}

fn unwrapped(value:&Value)->Option<&Value>{
    let obj=value.as_object()?;
    if obj.len()==1&&obj.contains_key("result"){obj["result"].as_object()?;Some(&obj["result"])}
    else{Some(value)}
}

fn verified_box(value:&Value,spec:&BoxInput)->Option<Value>{
    let bodies=value["bodies"].as_array()?;
    if value["body_count"].as_u64()!=Some(1)||bodies.len()!=1{return None;}
    let body=&bodies[0];
    if body["name"]!=spec.name||body["closed"]!=true{return None;}
    let volume=body["volume_mm3"].as_f64()?;
    let close=|actual:f64,expected:f64|actual.is_finite()&&(actual-expected).abs()<=1e-6_f64.max(expected.abs()*1e-8);
    if !close(volume,spec.dimensions.iter().product()){return None;}
    let max=std::array::from_fn(|i|spec.corner[i]+spec.dimensions[i]);
    for (key,expected) in [("min",spec.corner),("max",max)]{
        let row=body["bbox"][key].as_array()?;
        if row.len()!=3||row.iter().zip(expected).any(|(actual,target)|
            !actual.as_f64().is_some_and(|n|close(n,target))){
            return None;
        }
    }
    Some(json!({"body_count":1,"bodies":[{"name":spec.name,"closed":true,
        "volume_mm3":volume,"bbox":{"min":body["bbox"]["min"],"max":body["bbox"]["max"]}}]}))
}

fn read_saved(path:&Path)->std::io::Result<Vec<u8>>{
    const LIMIT:u64=16*1024*1024;
    let file=std::fs::File::open(path)?;
    let mut bytes=Vec::new();
    file.take(LIMIT+1).read_to_end(&mut bytes)?;
    if bytes.is_empty()||bytes.len() as u64>LIMIT{
        return Err(std::io::Error::other("Saved fixture outside bounds"));
    }
    Ok(bytes)
}

#[test]
fn persistence_deadline_never_extends_guest_callbacks_or_owner_deadline(){
    let start=Instant::now();
    for budget in [Budget::Handshake,Budget::Callback,Budget::HostOnly,Budget::Schema(100)]{
        assert_eq!(bounded_call_deadline(start,start,start+RUN,start+RUN,budget),start+CALL);
    }
    assert_eq!(bounded_call_deadline(start,start,start+RUN,start+RUN,Budget::Save),start+SAVE_CALL);
    assert_eq!(bounded_call_deadline(start,start,start+RUN,start+Duration::from_secs(2),Budget::Save),start+Duration::from_secs(2));
    assert_eq!(bounded_call_deadline(start+Duration::from_secs(20),start,start+RUN,start+RUN,Budget::Save),start+RUN);
    assert_eq!(bounded_call_deadline(start,start,start+Duration::from_secs(3),start+RUN,Budget::Save),start+Duration::from_secs(3));
}

#[test]
fn reviewed_schema_budget_is_separate_from_callback_limits(){
    let budget=SchemaBudget::for_records([57063,14131,32660,11128,9864,5625]).unwrap();
    assert!(budget.frame>CALLBACK_FRAME&&budget.total>HANDSHAKE_TOTAL);
    assert!(SchemaBudget::for_records([usize::MAX]).is_none());
    assert!(SchemaBudget::for_records([57063;4]).is_none());
    let mut nested=json!({"description":"x".repeat(40000)});
    for _ in 0..24{nested=json!({"nested":nested});}
    let payload=json!({"result":nested});
    let result=json!({"structuredContent":payload,"content":[{"type":"text","text":payload.to_string()}]});
    let raw=json!({"jsonrpc":"2.0","id":9,"result":result}).to_string();
    assert!(raw.len()>CALLBACK_FRAME);
    assert!(decode_frame(raw.as_bytes(),9,CALLBACK_FRAME).is_err());
    assert!(tool_payload(&result).is_err());
    assert!(matches!(decode_schema_frame(raw.as_bytes(),9,budget.frame),Ok(Frame::Response(_))));
    assert!(tool_payload_with_schema(&result,Some(budget.frame)).is_ok());
    assert!(decode_schema_frame(br#"{"jsonrpc":"2.0","id":9,"id":9,"result":{}}"#,9,budget.frame).is_err());
}

#[test]
fn strict_dual_content_and_notification_boundary(){
    let payload=json!({"result":{"created_bodies":[BODY]}});
    let valid=json!({"structuredContent":payload,"content":[{"type":"text","text":payload.to_string()}]});
    assert_eq!(tool_payload(&valid).unwrap(),payload["result"]);
    let mut mismatch=valid.clone();
    mismatch["content"][0]["text"]=json!(r#"{"result":{"created_bodies":["Other"]}}"#);
    assert_eq!(tool_payload(&mismatch),Err(Failure::Protocol));
    let mut duplicate=valid.clone();
    duplicate["content"][0]["text"]=json!(r#"{"x":1,"x":1}"#);
    assert_eq!(tool_payload(&duplicate),Err(Failure::Protocol));
    let mut denied=valid.clone();denied["isError"]=true.into();
    assert_eq!(tool_payload(&denied),Err(Failure::RemoteError));
    assert!(matches!(decode_frame(br#"{"jsonrpc":"2.0","method":"notifications/resources/list_changed"}"#,1,128),Ok(Frame::Notification)));
    for bad in [br#"{"jsonrpc":"2.0","method":"notifications/other"}"#.as_slice(),
        br#"{"jsonrpc":"2.0","method":"notifications/resources/list_changed","params":{"x":1}}"#,
        br#"{"jsonrpc":"2.0","id":2,"result":{}}"#,
        br#"{"jsonrpc":"2.0","id":1,"id":1,"result":{}}"#]{
        assert!(decode_frame(bad,1,128).is_err());
    }
    assert!(decode_frame(br#"{"jsonrpc":"2.0","id":1,"result":{}}"#,1,16).is_err());
    assert!(!has_tools(&json!({"tools":[{"name":"execute"},{"name":"execute"},{"name":"save"}]})));
}

#[test]
#[ignore="requires checksum-qualified actual SolidCraft; run staging-host-adapter profile"]
fn actual_host(){
    let cli=std::path::PathBuf::from(std::env::var_os("FORGE_TEST_SOLIDCRAFT_CLI").expect("runner supplies CLI"));
    assert!(cli.is_absolute()&&cli.is_file());
    let started=Instant::now();
    let mut stage=BoxStage::start(&cli).expect("initialize real bounded stage");
    let spec=BoxInput{dimensions:[60.0,40.0,10.0],corner:[-30.0,-20.0,-5.0],name:BODY.into()};
    let body=stage.create_box(spec.clone(),CALL).expect("fixed box callback");
    assert_eq!(body["created_bodies"],json!([BODY]));
    let measured=stage.measure(CALL).expect("fixed measurement callback");
    let mut evidence=stage.finish(started+RUN).expect("stage and reopened cleanup");
    assert_eq!(evidence["geometry"],measured);
    let mut negative=BoxStage::start(&cli).unwrap();
    negative.create_box(spec,CALL).unwrap();
    assert_eq!(negative.discard().unwrap()["saved"],false);
    assert!(!super::QUARANTINED.load(std::sync::atomic::Ordering::Acquire));
    evidence["result"]=json!("passed");
    evidence["scope"]=json!("fixed trusted headless staging; no guest or publication");
    evidence["negative_discard"]=json!(true);
    // Bypass the test-only BoxInput guard and send an otherwise valid native
    // request with an unknown field. The pinned engine, not Remote's geometry
    // policy, must reject it. The bounded transport closes the failed stage.
    let workspace=tempfile::tempdir().unwrap();
    let root=crate::cad_publication::canonical_workspace(workspace.path()).unwrap();
    let deadline=Instant::now()+RUN;
    let mut native=Session::start(&cli,&root,None,deadline).unwrap();
    let invalid=native.tool("execute",json!({"command":"solid.box","params":{
        "length":60,"width":40,"height":10,"corner":[-30,-20,-5],
        "body_name":BODY,"operation":"new","operaton":"new"}}),Budget::Callback,deadline);
    assert_eq!(invalid,Err(Failure::RemoteError));
    assert!(native.peer.reaped&&native.peer.joined&&native.peer.cleanup_ok);
    assert!(!root.join("named-model.sc").exists());
    assert!(!super::QUARANTINED.load(std::sync::atomic::Ordering::Acquire));
    evidence["native_strict_validation"]=json!({"unknown_field_denied":true,"cleanup_verified":true});
    evidence["elapsed_ms"]=json!(started.elapsed().as_millis());
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/staging-adapter-evidence.json",evidence.to_string()).unwrap();
    println!("{evidence}");
}

#[test]
fn typed_box_checks_dimensions_names_and_actual_measurement(){
    let mut spec=BoxInput{dimensions:[17.0,21.0,3.0],corner:[-8.5,-10.5,-1.5],name:"OtherBody".into()};
    assert!(spec.valid());
    let mut data=json!({"body_count":1,"bodies":[{"name":"OtherBody","closed":true,"volume_mm3":1071,
        "bbox":{"min":[-8.5,-10.5,-1.5],"max":[8.5,10.5,1.5]}}]});
    assert!(verified_box(&data,&spec).is_some());
    data["bodies"][0]["volume_mm3"]=json!(24000);
    assert!(verified_box(&data,&spec).is_none());
    spec.name="../invalid".into();assert!(!spec.valid());
    spec.name="Valid".into();spec.dimensions[1]=0.0;assert!(!spec.valid());
    spec.dimensions[1]=21.0;spec.corner[0]=10000.0;assert!(!spec.valid());
    spec.corner[0]=0.0;spec.dimensions[2]=f64::NAN;assert!(!spec.valid());
}


#[test]
#[ignore="requires checksum-qualified actual SolidCraft; run staging-host-adapter profile"]
fn actual_host_parametric_box(){
    // Trusted fixed qualification only. No guest or desktop command authority.
    let cli=std::path::PathBuf::from(std::env::var_os("FORGE_TEST_SOLIDCRAFT_CLI").expect("runner supplies CLI"));
    assert!(cli.is_absolute()&&cli.is_file());
    let workspace=tempfile::tempdir().unwrap();
    let root=crate::cad_publication::canonical_workspace(workspace.path()).unwrap();
    let path=root.join("parameter-box.sc");
    let deadline=Instant::now()+RUN;
    let before=BoxInput{dimensions:[60.0,40.0,10.0],corner:[-30.0,-20.0,-5.0],name:BODY.into()};
    let after=BoxInput{dimensions:[80.0,40.0,10.0],corner:[-40.0,-20.0,-5.0],name:BODY.into()};
    let mut stage=Session::start_bounded(&cli,&root,None,deadline,12,28,32*1024).unwrap();
    let declared=stage.tool("execute",json!({"command":"parameters.add","params":{
        "name":"width_mm","expression":60,"unit":"mm"}}),Budget::Callback,deadline).unwrap();
    assert_eq!(declared["name"],"width_mm","{declared}");
    assert_eq!(declared["unit"],"mm","{declared}");
    assert_eq!(declared["value"].as_f64(),Some(60.0),"{declared}");
    let body=stage.tool("execute",json!({"command":"solid.box","params":{
        "length":"width_mm","width":40,"height":10,"center":[0,0,0],
        "body_name":BODY,"operation":"new"}}),Budget::Callback,deadline).unwrap();
    assert_eq!(body["created_bodies"],json!([BODY]));
    let measured=stage.measure(&before,deadline).unwrap();
    stage.save(&path,deadline).unwrap();
    let staged=stage.finish().unwrap();
    let saved=read_saved(&path).unwrap();
    let mut reopened=Session::start_bounded(&cli,&root,Some(&path),deadline,12,28,32*1024).unwrap();
    let read_rows=|session:&mut Session|{
        session.tool("execute",json!({"command":"parameters.list","params":{"filter":"all"}}),Budget::HostOnly,deadline).unwrap()
    };
    let find_width=|table:&Value|->Value{
        let rows=table["parameters"].as_array().expect("native parameter rows");
        let matches:Vec<_>=rows.iter().filter(|row|row["name"]=="width_mm").collect();
        assert_eq!(matches.len(),1,"{table}");
        assert_eq!(matches[0]["source"],"user");
        assert_eq!(matches[0]["unit"],"mm");
        assert_eq!(matches[0]["error"],Value::Null);
        matches[0].clone()
    };
    let initial_rows=read_rows(&mut reopened);
    let initial=find_width(&initial_rows);
    assert_eq!(initial["display_value"].as_f64(),Some(60.0));
    assert!(initial["used_by"].as_array().is_some_and(|rows|!rows.is_empty()),"{initial}");
    assert_eq!(reopened.measure(&before,deadline).unwrap(),measured);
    let change=reopened.tool("execute",json!({"command":"parameters.change","params":{
        "changes":{"width_mm":"80"}}}),Budget::HostOnly,deadline).unwrap();
    assert_eq!(change["errors"],json!([]),"{change}");
    let changed_rows=read_rows(&mut reopened);
    let changed=find_width(&changed_rows);
    assert_eq!(changed["display_value"].as_f64(),Some(80.0));
    assert_eq!(changed["used_by"],initial["used_by"]);
    let recomputed=reopened.measure(&after,deadline).unwrap();
    let finished=reopened.finish().unwrap();
    assert_eq!(read_saved(&path).unwrap(),saved);
    assert!(!super::QUARANTINED.load(std::sync::atomic::Ordering::Acquire));
    let evidence=json!({"result":"passed","scope":"trusted native parameter fixture only",
        "stage":staged,"reopen":finished,"declaration":declared,
        "parameter_before":initial,"parameter_after":changed,
        "geometry_before":measured,"geometry_after":recomputed,
        "saved_file_unchanged":true,"published":false});
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/staging-parameter-evidence.json",evidence.to_string()).unwrap();
    println!("{evidence}");
}

#[test]
#[ignore="requires checksum-qualified actual SolidCraft; run staging-host-adapter profile"]
fn actual_host_named_reply_faults(){
    let cli=std::path::PathBuf::from(std::env::var_os("FORGE_TEST_SOLIDCRAFT_CLI").expect("runner supplies CLI"));
    named::qualify_native_reply_faults(&cli);
}

#[cfg(test)]
mod actual_host_catalog;

#[cfg(test)]
mod actual_host_csg;


#[cfg(all(test,windows,feature="wasm-staging"))]
#[test]
#[ignore="requires checksum-qualified actual Windows SolidCraft"]
fn actual_host_windows_unicode_workspace(){
    let cli=std::path::PathBuf::from(std::env::var_os("FORGE_TEST_SOLIDCRAFT_CLI").expect("runner supplies CLI"));
    let workspace=tempfile::Builder::new().prefix("Forge staging café ").tempdir().unwrap();
    let root=crate::cad_publication::canonical_workspace(workspace.path()).unwrap();
    let path=root.join("Box café with spaces.sc");
    assert!(!root.to_str().unwrap().starts_with(r"\\?\"));
    let spec=BoxInput{dimensions:[7.,8.,9.],corner:[0.,0.,0.],name:BODY.into()};
    let deadline=Instant::now()+RUN;
    let mut stage=Session::start(&cli,&root,None,deadline).unwrap();
    stage.box_body(&spec,deadline).unwrap();
    let first=stage.measure(&spec,deadline).unwrap();
    stage.save(&path,deadline).unwrap();
    let staged=stage.finish().unwrap();
    let bytes=read_saved(&path).unwrap();
    let mut reopened=Session::start(&cli,&root,Some(&path),deadline).unwrap();
    assert_eq!(first,reopened.measure(&spec,deadline).unwrap());
    let proof=reopened.finish().unwrap();
    assert_eq!(read_saved(&path).unwrap(),bytes);
    // A real native attempt outside the authorized temporary directory must fail.
    let outside=tempfile::tempdir().unwrap();
    let external=crate::cad_publication::canonical_workspace(outside.path()).unwrap().join("not-authorized.sc");
    let deadline=Instant::now()+RUN;
    let mut denied=Session::start(&cli,&root,None,deadline).unwrap();
    denied.box_body(&spec,deadline).unwrap();
    assert!(denied.save(&external,deadline).is_err());
    assert!(!external.exists());
    assert!(denied.peer.reaped&&denied.peer.joined&&denied.peer.cleanup_ok);
    let result=json!({"result":"passed","scope":"Windows private native staging only","geometry":first,
        "stage":staged,"reopen":proof,"outside_path_denied":true,"saved_file_unchanged":true});
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/staging-windows-paths.json",result.to_string()).unwrap();
    println!("{result}");
}
