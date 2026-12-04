//! Narrow real CAD staging adapter for the experimental shared Wasmtime host.
use super::{Failure,Limits,Peer,current,strict_rpc::{strict_json,strict_json_with_limit}};
use serde_json::{Value,json};
use std::{collections::{BTreeMap,BTreeSet},io::Read,path::Path,time::{Duration,Instant}};

const HANDSHAKE_FRAME:usize=128*1024;
const CALLBACK_FRAME:usize=64*1024;
const HANDSHAKE_TOTAL:usize=256*1024;
const CALLBACK_TOTAL:usize=128*1024;
const MAX_NOTIFICATIONS:usize=8;
const CALL:Duration=Duration::from_secs(5);
const RUN:Duration=Duration::from_secs(25);
#[cfg(test)]
const BODY:&str="FixtureBody";

/// Private staging accepts a typed box only; it is not a command proxy.
#[derive(Clone,Debug,PartialEq)]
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

/// Experimental parameter mode uses the same session and keeps symbolic names.
#[derive(Clone,Debug,PartialEq)]
pub enum LengthInput{Literal(f64),Reference(String)}
#[derive(Clone,Debug)]
pub struct ParametricBoxInput{
    pub dimensions:[LengthInput;3],
    pub center:[f64;3],
    pub expected:BoxInput,
}
const MAX_LENGTHS:usize=16;
const PARAM_REQUESTS:usize=24;
const PARAM_FRAMES:usize=40;
const PARAM_INPUT:usize=64*1024;

#[derive(Default)]
struct Parameters{
    declared:BTreeMap<String,f64>,
    model:Option<ParametricBoxInput>,
}

impl Parameters{
    fn resolve(&self,input:&ParametricBoxInput)->Option<BoxInput>{
        let mut dimensions=[0.;3];
        for (i,d) in input.dimensions.iter().enumerate(){
            dimensions[i]=match d{
                LengthInput::Literal(n)=>*n,
                LengthInput::Reference(name)=>*self.declared.get(name)?,
            };
        }
        let spec=BoxInput{dimensions,corner:std::array::from_fn(|i|input.center[i]-dimensions[i]/2.0),
            name:input.expected.name.clone()};
        (spec.valid()&&input.center.iter().all(|n|n.is_finite()&&n.abs()<=10000.0)).then_some(spec)
    }
}

#[derive(Clone,Copy)]
enum Budget{Handshake,Callback,HostOnly}

struct Session{
    peer:Peer,
    next:u64,
    handshake_bytes:usize,
    callback_bytes:usize,
    notifications:usize,
    run_deadline:Instant,
}

impl Session{
    fn start(cli:&Path,workspace:&Path,reopen:Option<&Path>,deadline:Instant)->Result<Self,Failure>{
        Self::start_bounded(cli,workspace,reopen,deadline,6,16,16*1024)
    }

    fn start_bounded(cli:&Path,workspace:&Path,reopen:Option<&Path>,deadline:Instant,
                     requests:usize,frames:usize,total_in:usize)->Result<Self,Failure>{
        if Instant::now()>=deadline{return Err(Failure::ReadTimeout);}
        let mut command=crate::process::quiet_command(cli);
        command.args(["mcp","--headless","--structured","--all-tools","--allow-path"]).arg(workspace)
            .env_remove("FORGE_REMOTE_CONTROL_TOKEN")
            .env_remove("FORGE_REMOTE_CONTROL_PORT")
            .env_remove("FORGE_REMOTE_MCP_TOKEN")
            .env_remove("SOLIDCRAFT_CONTROL_TOKEN");
        if let Some(path)=reopen{command.arg("--in").arg(path);}
        let limits=Limits{request:4096,reply:HANDSHAKE_FRAME,total_in,
            total_out:HANDSHAKE_TOTAL+CALLBACK_TOTAL+CALLBACK_FRAME,stderr:64*1024,
            requests,frames,call:CALL,run:RUN,cleanup:Duration::from_secs(3)};
        let mut session=Self{peer:Peer::launch_group(command,limits)?,next:1,
            handshake_bytes:0,callback_bytes:0,notifications:0,run_deadline:deadline};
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

    fn box_body(&mut self,spec:&BoxInput,deadline:Instant)->Result<Value,Failure>{
        let [length,width,height]=spec.dimensions;
        self.create_body(json!({"length":length,"width":width,"height":height,"corner":spec.corner,
            "body_name":spec.name,"operation":"new"}),&spec.name,deadline)
    }

    fn length(&mut self,name:&str,value:f64,deadline:Instant)->Result<Value,Failure>{
        let ack=self.tool("execute",json!({"command":"parameters.add","params":{
            "name":name,"expression":value,"unit":"mm"}}),Budget::Callback,deadline)?;
        if ack.as_object().is_none_or(|o|o.len()!=4)||ack["name"]!=name||ack["unit"]!="mm"
            ||!same_length(&ack["value"],value)||!same_length(&ack["display_value"],value){
            return Err(self.peer.abort(Failure::Protocol));
        }
        Ok(ack)
    }

    fn parametric_body(&mut self,input:&ParametricBoxInput,deadline:Instant)->Result<Value,Failure>{
        let dimensions=input.dimensions.each_ref().map(|d|match d{
            LengthInput::Literal(n)=>json!(n),LengthInput::Reference(name)=>json!(name),
        });
        self.create_body(json!({"length":dimensions[0],"width":dimensions[1],"height":dimensions[2],
            "center":input.center,"body_name":input.expected.name,"operation":"new"}),&input.expected.name,deadline)
    }

    fn create_body(&mut self,params:Value,name:&str,deadline:Instant)->Result<Value,Failure>{
        let value=self.tool("execute",json!({"command":"solid.box","params":params}),Budget::Callback,deadline)?;
        if value["created_bodies"]!=json!([name])||
            value["changed_bodies"]!=json!([])||value["removed_bodies"]!=json!([])||
            value["bodies"]!=json!([name]){
            return Err(self.peer.abort(Failure::Protocol));
        }
        Ok(json!({"created_bodies":value["created_bodies"],"changed_bodies":value["changed_bodies"],
            "removed_bodies":value["removed_bodies"],"bodies":value["bodies"]}))
    }

    fn measure(&mut self,spec:&BoxInput,deadline:Instant)->Result<Value,Failure>{
        self.measure_volume(spec,spec.dimensions.iter().product(),deadline)
    }

    fn measure_volume(&mut self,spec:&BoxInput,volume:f64,deadline:Instant)->Result<Value,Failure>{
        let value=self.tool("execute",json!({"command":"inspect.measure","params":{}}),Budget::Callback,deadline)?;
        match verified_box_volume(&value,spec,volume){
            Some(value)=>Ok(value),None=>Err(self.peer.abort(Failure::Protocol)),
        }
    }

    fn save(&mut self,path:&Path,deadline:Instant)->Result<(),Failure>{
        let path=path.to_str().ok_or(Failure::Protocol)?;
        self.tool("save",json!({"path":path,"overwrite":false}),Budget::HostOnly,deadline)?;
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

    fn tool(&mut self,name:&str,arguments:Value,budget:Budget,deadline:Instant)->Result<Value,Failure>{
        let reply=self.request_until("tools/call",json!({"name":name,"arguments":arguments}),budget,deadline)?;
        match tool_payload(&reply){Ok(value)=>Ok(value),Err(reason)=>Err(self.peer.abort(reason))}
    }

    fn deadline(&self)->Instant{(Instant::now()+CALL).min(self.peer.started+RUN).min(self.run_deadline)}

    fn request(&mut self,method:&str,params:Value,budget:Budget)->Result<Value,Failure>{
        let deadline=self.deadline();
        self.request_until(method,params,budget,deadline)
    }

    fn request_until(&mut self,method:&str,params:Value,budget:Budget,deadline:Instant)->Result<Value,Failure>{
        let deadline=deadline.min(self.deadline());
        match self.request_inner(method,params,budget,deadline){
            Ok(value)=>Ok(value),Err(reason)=>Err(self.peer.abort(reason)),
        }
    }

    fn request_inner(&mut self,method:&str,params:Value,budget:Budget,deadline:Instant)->Result<Value,Failure>{
        let id=self.next;self.next+=1;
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
    parameters:Option<Parameters>,
}

impl BoxStage{
    pub fn start(cli:&Path)->Result<Self,StageFailure>{
        Self::start_mode(cli,false)
    }

    /// Explicit experimental mode; never used by the literal publication gate.
    pub fn start_parametric(cli:&Path)->Result<Self,StageFailure>{
        Self::start_mode(cli,true)
    }

    fn start_mode(cli:&Path,parametric:bool)->Result<Self,StageFailure>{
        if !cli.is_absolute()||!cli.is_file(){return Err(StageFailure::Backend);}
        let workspace=tempfile::tempdir().map_err(|_|StageFailure::Backend)?;
        let root=workspace.path().canonicalize().map_err(|_|StageFailure::Backend)?;
        let deadline=Instant::now()+RUN;
        let session=if parametric{
            Session::start_bounded(cli,&root,None,deadline,PARAM_REQUESTS,PARAM_FRAMES,PARAM_INPUT)?
        }else{Session::start(cli,&root,None,deadline)?};
        Ok(Self{session:Some(session),workspace,cli:cli.to_owned(),spec:None,first:None,
            parameters:parametric.then(Parameters::default)})
    }

    pub fn create_box(&mut self,spec:BoxInput,remaining:Duration)->Result<Value,StageFailure>{
        if self.spec.is_some(){return Err(StageFailure::Sequence);}
        if self.parameters.as_ref().is_some_and(|p|!p.declared.is_empty())||!spec.valid(){
            return Err(StageFailure::Policy);
        }
        let value=self.session.as_mut().ok_or(StageFailure::Sequence)?.box_body(&spec,Instant::now()+remaining.min(CALL))?;
        self.spec=Some(spec);
        Ok(value)
    }

    pub fn add_length(&mut self,name:&str,value:f64,remaining:Duration)->Result<Value,StageFailure>{
        let p=self.parameters.as_mut().ok_or(StageFailure::Policy)?;
        if self.spec.is_some(){return Err(StageFailure::Sequence);}
        if !valid_parameter_name(name)||!valid_length(value)||p.declared.contains_key(name){
            return Err(StageFailure::Policy);
        }
        if p.declared.len()>=MAX_LENGTHS{return Err(StageFailure::Quota);}
        let ack=self.session.as_mut().ok_or(StageFailure::Sequence)?
            .length(name,value,Instant::now()+remaining.min(CALL))?;
        p.declared.insert(name.to_owned(),value);
        Ok(ack)
    }

    pub fn create_parametric_box(&mut self,input:ParametricBoxInput,remaining:Duration)->Result<Value,StageFailure>{
        let p=self.parameters.as_mut().ok_or(StageFailure::Policy)?;
        if self.spec.is_some(){return Err(StageFailure::Sequence);}
        let computed=p.resolve(&input).ok_or(StageFailure::Policy)?;
        if computed!=input.expected{return Err(StageFailure::Policy);}
        let value=self.session.as_mut().ok_or(StageFailure::Sequence)?
            .parametric_body(&input,Instant::now()+remaining.min(CALL))?;
        self.spec=Some(computed);
        p.model=Some(input);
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
        if self.parameters.is_some(){return Err(StageFailure::Policy);}
        let first=self.first.take().ok_or(StageFailure::Sequence)?;
        if Instant::now()>=deadline{return Err(StageFailure::Timeout);}
        let root=self.workspace.path().canonicalize().map_err(|_|StageFailure::Backend)?;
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

    /// Independently reopen and recompute one direct reference in a disposable
    /// model. Only trusted host-selected numeric changes; no publication permit.
    pub fn finish_parametric(mut self,deadline:Instant)->Result<Value,StageFailure>{
        let mut p=self.parameters.take().ok_or(StageFailure::Policy)?;
        let model=p.model.take().ok_or(StageFailure::Sequence)?;
        let first=self.first.take().ok_or(StageFailure::Sequence)?;
        let original=self.spec.as_ref().ok_or(StageFailure::Sequence)?;
        let selected=model.dimensions.iter().find_map(|d|match d{
            LengthInput::Reference(name)=>Some(name.clone()),_=>None,
        }).ok_or(StageFailure::Policy)?;
        let old=*p.declared.get(&selected).ok_or(StageFailure::Policy)?;
        // Choose a valid host-only edit, never ask the guest for a new expression.
        let new=if old<=980.0{old+20.0}else{old-20.0};
        if Instant::now()>=deadline{return Err(StageFailure::Timeout);}
        let root=self.workspace.path().canonicalize().map_err(|_|StageFailure::Backend)?;
        let path=root.join("fixed-box.sc");
        let mut session=self.session.take().ok_or(StageFailure::Sequence)?;
        session.save(&path,deadline)?;
        let stage=session.finish()?;
        let saved=read_saved(&path).map_err(|_|StageFailure::Backend)?;
        let mut reopen=Session::start_bounded(&self.cli,&root,Some(&path),deadline,
            PARAM_REQUESTS,PARAM_FRAMES,PARAM_INPUT)?;
        let initial=parameter_rows(&mut reopen,&p,&model,deadline)?;
        let measured=reopen.measure(original,deadline)?;
        if measured!=first{return Err(StageFailure::Backend);}
        p.declared.insert(selected.clone(),new);
        let after_spec=p.resolve(&model).ok_or(StageFailure::Policy)?;
        let changes=BTreeMap::from([(selected.clone(),new.to_string())]);
        let changed=reopen.tool("execute",json!({"command":"parameters.change","params":{
            "changes":changes}}),Budget::HostOnly,deadline)?;
        if changed["errors"]!=json!([]){return Err(StageFailure::Backend);}
        let after=parameter_rows(&mut reopen,&p,&model,deadline)?;
        for (name,row) in &initial{
            let next=after.get(name).ok_or(StageFailure::Backend)?;
            if name==&selected{
                if next["used_by"]!=row["used_by"]||next["expression"]==row["expression"]{
                    return Err(StageFailure::Backend);
                }
            }else if next!=row{return Err(StageFailure::Backend);}
        }
        let recomputed=reopen.measure(&after_spec,deadline)?;
        let reopened=reopen.finish()?;
        if Instant::now()>=deadline{return Err(StageFailure::Timeout);}
        if read_saved(&path).map_err(|_|StageFailure::Backend)?!=saved{return Err(StageFailure::Backend);}
        Ok(json!({"stage":stage,"reopen":reopened,"geometry":measured,"geometry_after":recomputed,
            "parameters_before":initial,"parameters_after":after,"changed_parameter":selected,
            "saved_bytes":saved.len(),"saved_file_unchanged":true,"published":false}))
    }

    /// Negative runs must not save or publish; verify clean child teardown.
    pub fn discard(mut self)->Result<Value,StageFailure>{
        let stage=self.session.take().ok_or(StageFailure::Sequence)?.finish()?;
        if self.workspace.path().join("fixed-box.sc").exists(){return Err(StageFailure::Backend);}
        Ok(json!({"stage":stage,"saved":false,"published":false}))
    }
}

fn valid_length(value:f64)->bool{value.is_finite()&&value>0.0&&value<=1000.0}

fn valid_parameter_name(name:&str)->bool{
    let mut bytes=name.bytes();
    name.len()<=64&&bytes.next().is_some_and(|c|c.is_ascii_alphabetic()||c==b'_')
        &&bytes.all(|c|c.is_ascii_alphanumeric()||c==b'_')
}

fn same_length(v:&Value,expected:f64)->bool{
    v.as_f64().is_some_and(|n|n.is_finite()&&(n-expected).abs()<=1e-9_f64.max(expected.abs()*1e-10))
}

fn parameter_rows(session:&mut Session,p:&Parameters,model:&ParametricBoxInput,deadline:Instant)
    ->Result<BTreeMap<String,Value>,StageFailure>{
    let value=session.tool("execute",json!({"command":"parameters.list","params":{"filter":"all"}}),
        Budget::HostOnly,deadline)?;
    let rows=value["parameters"].as_array().ok_or(StageFailure::Backend)?;
    let mut result=BTreeMap::new();
    for row in rows.iter().filter(|row|row["source"]=="user"){
        let name=row["name"].as_str().ok_or(StageFailure::Backend)?;
        let expected=*p.declared.get(name).ok_or(StageFailure::Backend)?;
        let referenced=model.dimensions.iter().any(|d|matches!(d,LengthInput::Reference(n) if n==name));
        if row["unit"]!="mm"||!row.get("error").is_some_and(Value::is_null)
            ||!same_length(&row["value"],expected)||!same_length(&row["display_value"],expected)
            ||!row["uses"].as_array().is_some_and(Vec::is_empty)
            ||!row["expression"].as_str().and_then(|v|v.parse::<f64>().ok()).is_some_and(|n|same_length(&json!(n),expected))
            ||(referenced&&!row["used_by"].as_array().is_some_and(|a|!a.is_empty())){
            return Err(StageFailure::Backend);
        }
        if result.insert(name.to_owned(),row.clone()).is_some(){return Err(StageFailure::Backend);}
    }
    if result.len()!=p.declared.len(){return Err(StageFailure::Backend);}
    Ok(result)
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

#[cfg(test)]
fn verified_box(value:&Value,spec:&BoxInput)->Option<Value>{
    verified_box_volume(value,spec,spec.dimensions.iter().product())
}

fn verified_box_volume(value:&Value,spec:&BoxInput,expected:f64)->Option<Value>{
    if !expected.is_finite()||expected<=0.0{return None;}
    let bodies=value["bodies"].as_array()?;
    if value["body_count"].as_u64()!=Some(1)||bodies.len()!=1{return None;}
    let body=&bodies[0];
    if body["name"]!=spec.name||body["closed"]!=true{return None;}
    let volume=body["volume_mm3"].as_f64()?;
    let close=|actual:f64,expected:f64|actual.is_finite()&&(actual-expected).abs()<=1e-6_f64.max(expected.abs()*1e-8);
    if !close(volume,expected){return None;}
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
    let root=workspace.path().canonicalize().unwrap();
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
fn actual_host_top_holes(){
    use std::f64::consts::PI;
    let cli=std::path::PathBuf::from(std::env::var_os("FORGE_TEST_SOLIDCRAFT_CLI").expect("runner supplies CLI"));
    assert!(cli.is_absolute()&&cli.is_file());
    let workspace=tempfile::tempdir().unwrap();
    let root=workspace.path().canonicalize().unwrap();
    let path=root.join("four-countersinks.sc");
    let deadline=Instant::now()+RUN;
    let spec=BoxInput{dimensions:[80.,40.,10.],corner:[-40.,-20.,-5.],name:"Plate".into()};
    let centers=[[-30.,-10.],[30.,-10.],[-30.,10.],[30.,10.]];
    let volume=32000.-504.*PI;
    let mut stage=Session::start_bounded(&cli,&root,None,deadline,12,28,32*1024).unwrap();
    stage.box_body(&spec,deadline).unwrap();
    let mut features=BTreeSet::new();
    for [x,y] in centers{
        let ack=stage.tool("execute",json!({"command":"solid.hole","params":{
            "targets":["Plate"],"position":[x,y,5.],"direction":[0,0,-1],"diameter":6,
            "type":"countersink","cs_diameter":12,"cs_angle":90}}),Budget::Callback,deadline).unwrap();
        assert_eq!(ack["created_bodies"],json!([]));
        assert_eq!(ack["removed_bodies"],json!([]));
        assert_eq!(ack["changed_bodies"],json!(["Plate"]));
        assert_eq!(ack["bodies"],json!(["Plate"]));
        assert!(features.insert(ack["feature"].as_u64().expect("native hole feature")));
    }
    let measured=stage.measure_volume(&spec,volume,deadline).unwrap();
    let faces=stage.tool("execute",json!({"command":"model.faces","params":{"body":"Plate"}}),
        Budget::HostOnly,deadline).unwrap();
    let topology=verify_countersink_faces(&faces,&centers);
    stage.save(&path,deadline).unwrap();
    let staged=stage.finish().unwrap();
    let saved=read_saved(&path).unwrap();
    let mut reopened=Session::start_bounded(&cli,&root,Some(&path),deadline,12,28,32*1024).unwrap();
    assert_eq!(reopened.measure_volume(&spec,volume,deadline).unwrap(),measured);
    let faces2=reopened.tool("execute",json!({"command":"model.faces","params":{"body":"Plate"}}),
        Budget::HostOnly,deadline).unwrap();
    assert_eq!(verify_countersink_faces(&faces2,&centers),topology);
    let finished=reopened.finish().unwrap();
    assert_eq!(read_saved(&path).unwrap(),saved);
    assert!(!super::QUARANTINED.load(std::sync::atomic::Ordering::Acquire));
    let evidence=json!({"result":"passed","scope":"trusted native top-hole fixture only",
        "stage":staged,"reopen":finished,"features":features,"geometry":measured,
        "topology":topology,"saved_file_unchanged":true,"published":false});
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/staging-top-holes-evidence.json",evidence.to_string()).unwrap();
    println!("{evidence}");
}

#[cfg(test)]
fn verify_countersink_faces(value:&Value,centers:&[[f64;2];4])->Value{
    use std::f64::consts::PI;
    assert_eq!(value["body"],"Plate");
    let rows=value["faces"].as_array().expect("actual analytic face list");
    let close=|a:f64,b:f64|(a-b).abs()<=1e-5_f64.max(b.abs()*1e-6);
    let triple=|v:&Value|-> [f64;3]{
        let a=v.as_array().filter(|a|a.len()==3).expect("native triple");
        let p=[a[0].as_f64().unwrap(),a[1].as_f64().unwrap(),a[2].as_f64().unwrap()];
        assert!(p.iter().all(|n|n.is_finite()));
        p
    };
    let locate=|p:[f64;3]|centers.iter().position(|c|close(p[0],c[0])&&close(p[1],c[1]))
        .expect("wall at expected hole center");
    let mut cylinders=[0.;4];
    let mut cones=[0.;4];
    for face in rows{
        let area=face["area"].as_f64().filter(|v|v.is_finite()&&*v>0.).expect("positive face area");
        match face["surface_type"].as_str(){
            Some("plane")=>{},
            Some("cylinder")=>{
                let c=&face["cylinder"];
                let axis=triple(&c["axis"]);
                assert!(close(axis[0],0.)&&close(axis[1],0.)&&close(axis[2].abs(),1.));
                assert!(close(c["radius"].as_f64().unwrap(),3.));
                cylinders[locate(triple(&c["origin"]))]+=area;
            },
            Some("cone")=>{
                let c=&face["cone"];
                let axis=triple(&c["axis"]);
                let apex=triple(&c["apex"]);
                assert!(close(axis[0],0.)&&close(axis[1],0.)&&close(axis[2],1.));
                assert!(close(c["half_angle_deg"].as_f64().unwrap(),45.));
                assert!(close(apex[2],-1.));
                cones[locate(apex)]+=area;
            },
            _=>panic!("Unexpected native surface: {face}"),
        }
    }
    let cylinder_area=42.*PI;
    let cone_area=9.*PI*18_f64.sqrt();
    assert!(cylinders.iter().all(|v|close(*v,cylinder_area)),"{cylinders:?}");
    assert!(cones.iter().all(|v|close(*v,cone_area)),"{cones:?}");
    // Evidence retains actual per-center areas rounded at the comparison precision.
    let rounded=|a:[f64;4]|a.map(|v|(v*1e5).round()/1e5);
    json!({"centers":centers,"cylinder_areas_mm2":rounded(cylinders),"cone_areas_mm2":rounded(cones),
        "cylinder_radius_mm":3,"cone_half_angle_deg":45,"cone_apex_z_mm":-1})
}
