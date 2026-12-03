//! Fixed trusted native-host qualification; no guest, desktop publication, or generic RPC API.
use super::{Failure,Limits,Peer,current,strict_rpc::{strict_json,strict_json_with_limit}};
use serde_json::{Value,json};
use std::{collections::BTreeSet,io::Read,path::Path,time::{Duration,Instant}};

const HANDSHAKE_FRAME:usize=128*1024;
const CALLBACK_FRAME:usize=64*1024;
const HANDSHAKE_TOTAL:usize=256*1024;
const CALLBACK_TOTAL:usize=128*1024;
const MAX_NOTIFICATIONS:usize=8;
const CALL:Duration=Duration::from_secs(5);
const RUN:Duration=Duration::from_secs(25);
const BODY:&str="FixtureBody";

#[derive(Clone,Copy)]
enum Budget{Handshake,Callback,HostOnly}

struct Session{
    peer:Peer,
    next:u64,
    handshake_bytes:usize,
    callback_bytes:usize,
    notifications:usize,
}

impl Session{
    fn start(cli:&Path,workspace:&Path,reopen:Option<&Path>)->Result<Self,Failure>{
        let mut command=crate::process::quiet_command(cli);
        command.args(["mcp","--headless","--structured","--all-tools","--allow-path"]).arg(workspace)
            .env_remove("FORGE_REMOTE_CONTROL_TOKEN")
            .env_remove("FORGE_REMOTE_CONTROL_PORT")
            .env_remove("FORGE_REMOTE_MCP_TOKEN")
            .env_remove("SOLIDCRAFT_CONTROL_TOKEN");
        if let Some(path)=reopen{command.arg("--in").arg(path);}
        let limits=Limits{request:4096,reply:HANDSHAKE_FRAME,total_in:16*1024,
            total_out:HANDSHAKE_TOTAL+CALLBACK_TOTAL+CALLBACK_FRAME,stderr:64*1024,
            requests:6,frames:16,call:CALL,run:RUN,cleanup:Duration::from_secs(3)};
        let mut session=Self{peer:Peer::launch_group(command,limits)?,next:1,
            handshake_bytes:0,callback_bytes:0,notifications:0};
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

    fn fixed_box(&mut self)->Result<(),Failure>{
        let value=self.tool("execute",json!({"command":"solid.box","params":{
            "length":60,"width":40,"height":10,"corner":[-30,-20,-5],
            "body_name":BODY,"operation":"new"}}),Budget::Callback)?;
        if value["created_bodies"]!=json!([BODY])||
            value["changed_bodies"]!=json!([])||value["removed_bodies"]!=json!([])||
            value["bodies"]!=json!([BODY]){
            return Err(self.peer.abort(Failure::Protocol));
        }
        Ok(())
    }

    fn measure(&mut self)->Result<Value,Failure>{
        let value=self.tool("execute",json!({"command":"inspect.measure","params":{}}),Budget::Callback)?;
        match verified_box(&value){
            Some(value)=>Ok(value),None=>Err(self.peer.abort(Failure::Protocol)),
        }
    }

    fn save(&mut self,path:&Path)->Result<(),Failure>{
        let path=path.to_str().ok_or(Failure::Protocol)?;
        self.tool("save",json!({"path":path,"overwrite":false}),Budget::HostOnly)?;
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
        Ok(json!({"handshake_bytes":self.handshake_bytes,"callback_bytes":self.callback_bytes,
            "notifications":self.notifications,"cleanup_verified":true}))
    }

    fn tool(&mut self,name:&str,arguments:Value,budget:Budget)->Result<Value,Failure>{
        let reply=self.request("tools/call",json!({"name":name,"arguments":arguments}),budget)?;
        match tool_payload(&reply){Ok(value)=>Ok(value),Err(reason)=>Err(self.peer.abort(reason))}
    }

    fn deadline(&self)->Instant{(Instant::now()+CALL).min(self.peer.started+RUN)}

    fn request(&mut self,method:&str,params:Value,budget:Budget)->Result<Value,Failure>{
        match self.request_inner(method,params,budget){
            Ok(value)=>Ok(value),Err(reason)=>Err(self.peer.abort(reason)),
        }
    }

    fn request_inner(&mut self,method:&str,params:Value,budget:Budget)->Result<Value,Failure>{
        let id=self.next;self.next+=1;
        let deadline=self.deadline();
        let data=json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string();
        self.peer.send_frame(data.as_bytes(),deadline)?;
        let limit=match budget{Budget::Handshake=>HANDSHAKE_FRAME,_=>CALLBACK_FRAME};
        loop{
            let frame=self.peer.read_frame(deadline)?;
            // Charge every frame observed within the exchange, including notifications.
            let (total,cap)=match budget{
                Budget::Handshake=>(&mut self.handshake_bytes,HANDSHAKE_TOTAL),
                Budget::Callback=>(&mut self.callback_bytes,CALLBACK_TOTAL),
                Budget::HostOnly=>(&mut self.handshake_bytes,HANDSHAKE_TOTAL),
            };
            *total=total.checked_add(frame.len()+1).ok_or(Failure::TotalQuota)?;
            if *total>cap{return Err(Failure::TotalQuota);}
            match decode_frame(&frame,id,limit)?{
                Frame::Notification=>{
                    self.notifications+=1;
                    if self.notifications>MAX_NOTIFICATIONS{return Err(Failure::FrameCount);}
                }
                Frame::Response(value)=>return Ok(value),
            }
        }
    }
}

enum Frame{Notification,Response(Value)}

fn decode_frame(raw:&[u8],id:u64,limit:usize)->Result<Frame,Failure>{
    let value=strict_json_with_limit(raw,limit)?;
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
    let decoded=strict_json(text.as_bytes())?;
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

fn verified_box(value:&Value)->Option<Value>{
    let bodies=value["bodies"].as_array()?;
    if value["body_count"].as_u64()!=Some(1)||bodies.len()!=1{return None;}
    let body=&bodies[0];
    if body["name"]!=BODY||body["closed"]!=true{return None;}
    let volume=body["volume_mm3"].as_f64()?;
    if !volume.is_finite()||(volume-24000.0).abs()>1e-3{return None;}
    for (key,expected) in [("min",[-30.0,-20.0,-5.0]),("max",[30.0,20.0,5.0])]{
        let row=body["bbox"][key].as_array()?;
        if row.len()!=3||row.iter().zip(expected).any(|(actual,target)|
            !actual.as_f64().is_some_and(|n|n.is_finite()&&(n-target).abs()<=1e-6)){
            return None;
        }
    }
    Some(json!({"body_count":1,"bodies":[{"name":BODY,"closed":true,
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
    let temp=tempfile::tempdir().unwrap();
    let workspace=temp.path().canonicalize().unwrap();
    let path=workspace.join("fixed-box.sc");
    let started=Instant::now();
    let mut session=Session::start(&cli,&workspace,None).expect("initialize real bounded stage");
    session.fixed_box().expect("fixed box callback");
    let first=session.measure().expect("fixed measurement callback");
    session.save(&path).expect("host-owned save");
    let stage=session.finish().expect("stage cleanup and no unexpected frames");
    let before=read_saved(&path).unwrap();
    let mut reopen=Session::start(&cli,&workspace,Some(&path)).expect("independent reopened stage");
    let second=reopen.measure().expect("independent measurement");
    let reopened=reopen.finish().expect("reopen cleanup");
    assert_eq!(first,second);
    assert_eq!(read_saved(&path).unwrap(),before);
    assert!(!super::QUARANTINED.load(std::sync::atomic::Ordering::Acquire));
    let evidence=json!({"result":"passed","scope":"fixed trusted headless staging; no guest or publication",
        "stage":stage,"reopen":reopened,"geometry":second,"saved_bytes":before.len(),
        "saved_file_unchanged":true,"elapsed_ms":started.elapsed().as_millis()});
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/staging-adapter-evidence.json",evidence.to_string()).unwrap();
    println!("{evidence}");
}
