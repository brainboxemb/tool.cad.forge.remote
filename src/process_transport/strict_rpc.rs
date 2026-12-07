//! Fixed two-call protocol feasibility, not a production MCP client.
//! Frame limits and child ownership are provided by the tested byte transport.
use super::{Failure,Limits,Peer,current};
use serde_json::{Value,json};
use std::collections::BTreeSet;

const MAX_FRAME:usize=65536;
const MAX_DEPTH:usize=24;

struct FixedSession{
    peer:Peer,
    next:u64,
}

impl FixedSession{
    fn new(peer:Peer)->Self{Self{peer,next:1}}

    fn box_then_measure(&mut self)->Result<(Value,Value),Failure>{
        let body=self.request(1,"solid.box",json!({
            "length":60,"width":40,"height":10,"corner":[-30,-20,-5],
            "body_name":"FixtureBody","operation":"new"}))?;
        let measure=self.request(2,"inspect.measure",json!({}))?;
        self.peer.finish()?;
        Ok((body,measure))
    }

    fn request(&mut self,id:u64,command:&str,params:Value)->Result<Value,Failure>{
        if let Some(reason)=current(&self.peer.failure){return Err(self.peer.abort(reason));}
        if self.next!=id || !matches!((id,command),(1,"solid.box")|(2,"inspect.measure")){
            return Err(self.peer.abort(Failure::Protocol));
        }
        let bytes=json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":"execute","arguments":{"command":command,"params":params}}}).to_string();
        let reply=self.peer.exchange(bytes.as_bytes())?;
        match decode_reply(&reply,id){
            Ok(value)=>{self.next+=1;Ok(value)}
            Err(reason)=>Err(self.peer.abort(reason)),
        }
    }
}

fn decode_reply(bytes:&[u8],id:u64)->Result<Value,Failure>{
    let value=strict_json(bytes)?;
    let obj=value.as_object().ok_or(Failure::Protocol)?;
    if value["jsonrpc"]!="2.0"||value["id"].as_u64()!=Some(id)||obj.len()!=3{
        return Err(Failure::Protocol);
    }
    if obj.contains_key("error"){
        if obj.contains_key("result"){return Err(Failure::Protocol);}
        let error=value["error"].as_object().ok_or(Failure::Protocol)?;
        if !matches!(error.len(),2|3)||!error.keys().all(|k|matches!(k.as_str(),"code"|"message"|"data"))
            ||value["error"]["code"].as_i64().is_none()||!value["error"]["message"].is_string(){
            return Err(Failure::Protocol);
        }
        return Err(Failure::RemoteError);
    }
    let result=value["result"].as_object().ok_or(Failure::Protocol)?;
    if !result.keys().all(|k|matches!(k.as_str(),"isError"|"structuredContent")){
        return Err(Failure::Protocol);
    }
    match result.get("isError"){
        Some(Value::Bool(true))=>return Err(Failure::RemoteError),
        Some(Value::Bool(false))|None=>{},
        _=>return Err(Failure::Protocol),
    }
    let structured=value["result"]["structuredContent"].as_object().ok_or(Failure::Protocol)?;
    if structured.len()!=1{return Err(Failure::Protocol);}
    let payload=structured.get("result").filter(|v|v.is_object()).ok_or(Failure::Protocol)?;
    if payload.get("error").is_some_and(|e|!e.is_null()){return Err(Failure::RemoteError);}
    Ok(payload.clone())
}

// serde_json validates the complete syntax. A second bounded walk of the
// original bytes detects duplicate keys before using the normalized Value.
// Decoding each key with the same parser catches escaped-equivalent names.
pub(crate) fn strict_json(bytes:&[u8])->Result<Value,Failure>{
    strict_json_with_limit(bytes,MAX_FRAME)
}

/// Trusted host discovery has a separate, explicitly bounded frame budget.
pub(super) fn strict_json_with_limit(bytes:&[u8],limit:usize)->Result<Value,Failure>{
    strict_json_with_bounds(bytes,limit,MAX_DEPTH)
}

/// A larger depth is reserved for trusted, version-bound schema discovery.
pub(super) fn strict_json_with_bounds(bytes:&[u8],limit:usize,max_depth:usize)->Result<Value,Failure>{
    if bytes.is_empty()||bytes.len()>limit{return Err(Failure::Protocol);}
    let value:Value=serde_json::from_slice(bytes).map_err(|_|Failure::Protocol)?;
    let mut scan=Scan{bytes,pos:0,max_depth};
    scan.value(0)?;
    scan.space();
    if scan.pos!=bytes.len(){return Err(Failure::Protocol);}
    Ok(value)
}

struct Scan<'a>{bytes:&'a [u8],pos:usize,max_depth:usize}
impl Scan<'_>{
    fn peek(&self)->Option<u8>{self.bytes.get(self.pos).copied()}
    fn space(&mut self){while matches!(self.peek(),Some(b' '|b'\t'|b'\n'|b'\r')){self.pos+=1;}}
    fn take(&mut self,b:u8)->Result<(),Failure>{
        self.space();
        if self.peek()!=Some(b){return Err(Failure::Protocol);}
        self.pos+=1;Ok(())
    }
    fn quoted(&mut self)->Result<&[u8],Failure>{
        self.space();
        let start=self.pos;
        self.take(b'"')?;
        loop{
            match self.peek().ok_or(Failure::Protocol)?{
                b'"'=>{self.pos+=1;return Ok(&self.bytes[start..self.pos]);}
                b'\\'=>{self.pos+=2;if self.pos>self.bytes.len(){return Err(Failure::Protocol);}}
                _=>self.pos+=1,
            }
        }
    }
    fn value(&mut self,depth:usize)->Result<(),Failure>{
        if depth>self.max_depth{return Err(Failure::Protocol);}
        self.space();
        match self.peek(){
            Some(b'{')=>{
                self.pos+=1;self.space();
                let mut keys=BTreeSet::new();
                if self.peek()==Some(b'}'){self.pos+=1;return Ok(());}
                loop{
                    let key:String=serde_json::from_slice(self.quoted()?).map_err(|_|Failure::Protocol)?;
                    if !keys.insert(key){return Err(Failure::Protocol);}
                    self.take(b':')?;
                    self.value(depth+1)?;
                    self.space();
                    if self.peek()==Some(b'}'){self.pos+=1;break;}
                    self.take(b',')?;
                }
            }
            Some(b'[')=>{
                self.pos+=1;self.space();
                if self.peek()==Some(b']'){self.pos+=1;return Ok(());}
                loop{
                    self.value(depth+1)?;self.space();
                    if self.peek()==Some(b']'){self.pos+=1;break;}
                    self.take(b',')?;
                }
            }
            Some(b'"')=>{self.quoted()?;}
            Some(_)=>{
                let start=self.pos;
                while matches!(self.peek(),Some(b) if !b" \t\r\n,]}".contains(&b)){self.pos+=1;}
                if self.pos==start{return Err(Failure::Protocol);}
            }
            None=>return Err(Failure::Protocol),
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn qualify(){
    let python=std::env::var("FORGE_TEST_PYTHON").expect("stub action supplies Python");
    let script=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/staged_rpc_peer.py");
    let open=|scenario:&str|{
        let mut command=crate::process::quiet_command(&python);
        command.arg("-u").arg(&script).arg(scenario);
        FixedSession::new(Peer::launch(command,Limits::default()).unwrap())
    };
    for name in ["success","fresh-recovery"]{
        let mut session=open(name);
        let (body,measure)=session.box_then_measure().unwrap();
        assert_eq!(body["created_bodies"],json!(["FixtureBody"]));
        assert_eq!(measure["body_count"],1);
        assert_eq!(session.next,3);
        assert!(session.peer.reaped&&session.peer.joined);
        println!("Fixed staging RPC verified: {name}");
    }
    for (name,reason) in [
        ("duplicate-key",Failure::Protocol),("escaped-key",Failure::Protocol),
        ("nested-key",Failure::Protocol),("wrong-id",Failure::Protocol),
        ("string-id",Failure::Protocol),("wrong-version",Failure::Protocol),
        ("both-result-error",Failure::Protocol),("notification",Failure::Protocol),
        ("batch",Failure::Protocol),("invalid-json",Failure::Protocol),
        ("bad-structured",Failure::Protocol),("bad-error-flag",Failure::Protocol),
        ("rpc-error",Failure::RemoteError),("tool-error",Failure::RemoteError),
        ("native-error",Failure::RemoteError),("late-duplicate",Failure::Protocol),
    ]{
        let mut session=open(name);
        let error=session.box_then_measure().unwrap_err();
        // A duplicate may be caught by the byte layer before decoding the next ID.
        if name=="late-duplicate"{assert!(matches!(error,Failure::Protocol|Failure::UnexpectedFrame));}
        else{assert_eq!(error,reason,"{name}");}
        assert_eq!(session.request(2,"inspect.measure",json!({})),Err(error));
        assert!(session.peer.reaped&&session.peer.joined,"{name}: cleanup");
        if name!="late-duplicate"{assert_eq!(session.peer.requests,1,"{name}: unexpected second request");}
        println!("Fixed staging RPC verified: {name}");
    }
    // An unsolicited oversized frame can latch before the first request.
    let mut early=open("early-oversize");
    let deadline=std::time::Instant::now()+std::time::Duration::from_secs(2);
    while current(&early.peer.failure).is_none()&&std::time::Instant::now()<deadline{
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(current(&early.peer.failure),Some(Failure::FrameQuota));
    assert_eq!(early.box_then_measure(),Err(Failure::FrameQuota));
    assert!(early.peer.reaped&&early.peer.joined);
    assert_eq!(early.peer.requests,0);
    let mut recovered=open("fresh-recovery");
    recovered.box_then_measure().unwrap();
    assert!(recovered.peer.reaped&&recovered.peer.joined);
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn strict_json_keys_and_depth(){
        assert_eq!(strict_json(br#"{"a":[{"a":1},{"a":2}],"b":"\\\""}"#).unwrap()["a"][1]["a"],2);
        for bad in [br#"{"a":1,"a":2}"#.as_slice(),br#"{"a":1,"\u0061":2}"#,
                    br#"{"x":[{"a":1,"a":2}]}"#,br#"{"a":1} {"b":2}"#,b"[1,]"]{
            assert_eq!(strict_json(bad),Err(Failure::Protocol));
        }
        let deep=format!("{}0{}","[".repeat(MAX_DEPTH+1),"]".repeat(MAX_DEPTH+1));
        assert_eq!(strict_json(deep.as_bytes()),Err(Failure::Protocol));
        assert_eq!(strict_json(&vec![b' ';MAX_FRAME+1]),Err(Failure::Protocol));
    }
    #[test]
    fn strict_response_contract(){
        let ok=br#"{"jsonrpc":"2.0","id":1,"result":{"structuredContent":{"result":{"error":null,"x":1}}}}"#;
        assert_eq!(decode_reply(ok,1).unwrap()["x"],1);
        for bad in [br#"{"jsonrpc":"2.0","id":1,"result":{}}"#.as_slice(),
            br#"{"jsonrpc":"2.0","id":1.0,"result":{}}"#,
            br#"{"jsonrpc":"2.0","id":1,"error":{"code":-1,"message":1}}"#,
            br#"{"jsonrpc":"2.0","id":1,"result":{"structuredContent":{"result":[]}}}"#]{
            assert_eq!(decode_reply(bad,1),Err(Failure::Protocol));
        }
    }
}
