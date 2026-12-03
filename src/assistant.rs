//! Isolated Assistant conversation state. No process, network, file or MCP authority.
//! Inspired by SolidCraft's ChatBackend/event and AcpBackend separation.
#[cfg(all(any(target_os="linux",windows),feature="incoming-mcp"))]
pub mod connection;
pub mod attachments;
pub mod grant;
pub mod discovery;
pub mod wire;

#[cfg(all(test, target_os = "linux"))]
pub(crate) mod process_group;

use serde_json::{Value, json};

const MAX_TEXT: usize = 64 * 1024;
const MAX_PROMPT: usize = 16 * 1024;
const MAX_EVENTS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Disconnected,
    Initializing,
    CreatingSession,
    Ready,
    Configuring,
    Prompting,
    Cancelling,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatus { Pending, InProgress, Completed, Failed }

/// Provider-neutral events; tool titles are untrusted display text, never authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Text(String),
    Tool { id: String, title: String, status: ToolStatus },
    PermissionDenied,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error { State, Protocol, Limit, Remote, Unsupported }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfigStatus { #[default] Idle, Pending, Confirmed, Rejected }

#[derive(Default)]
pub struct Session {
    phase: Phase,
    mcp_http:bool,
    system_prompt:bool,
    initial_context:Option<&'static str>,
    next_id: u64,
    pending: Option<u64>,
    session: Option<String>,
    events: Vec<Event>,
    text_bytes: usize,
    config: Vec<wire::ConfigOption>,
    pending_config: Option<(String, String)>,
    config_status: ConfigStatus,
    attachments: attachments::Draft,
}

impl Session {
    pub fn phase(&self) -> Phase { self.phase }
    pub fn events(&self) -> &[Event] { &self.events }
    pub fn config(&self) -> &[wire::ConfigOption] { &self.config }
    pub fn config_status(&self) -> ConfigStatus { self.config_status }
    pub fn attachments(&self)->&[attachments::Attachment]{self.attachments.items()}

    /// Only call from explicit local owner selection. No filesystem grant is implied.
    pub fn attach(&mut self,kind:attachments::Kind,path:&std::path::Path)->Result<(),Error>{
        if self.phase!=Phase::Ready{return Err(Error::State);}
        self.attachments.add(kind,path)
    }

    pub fn remove_attachment(&mut self,index:usize)->Result<(),Error>{
        if self.phase!=Phase::Ready{return Err(Error::State);}
        self.attachments.remove(index)
    }

    /// Only agent-advertised choices. A change is not confirmed until the correlated reply.
    pub fn set_config(&mut self, id: &str, value: &str) -> Result<Value, Error> {
        if self.phase != Phase::Ready { return Err(Error::State); }
        if !self.config.iter().any(|o| o.id == id && o.options.iter().any(|c| c.value == value)) {
            return Err(Error::Unsupported);
        }
        let params=wire::set_config_option_params(self.session.as_deref().ok_or(Error::State)?,id,value);
        let request=self.send(Phase::Configuring,"session/set_config_option",params)?;
        self.pending_config=Some((id.into(),value.into()));
        self.config_status=ConfigStatus::Pending;
        Ok(request)
    }

    /// The caller must allocate a fresh, isolated transport for every Session.
    pub fn initialize(&mut self, version: &str) -> Result<Value, Error> {
        if self.phase != Phase::Disconnected { return Err(Error::State); }
        self.send(Phase::Initializing, "initialize", wire::initialize_params(version))
    }

    /// Default is no MCP servers and no implicit design context.
    pub fn new_session(&mut self, cwd: &str) -> Result<Value, Error> {
        self.new_session_with_mcp(cwd,None)
    }

    /// Only an explicit local owner grant may supply a loopback MCP endpoint.
    pub fn new_session_with_mcp(&mut self,cwd:&str,grant:Option<&grant::McpGrant>)->Result<Value,Error>{
        if self.phase != Phase::CreatingSession || self.pending.is_some() {
            return Err(Error::State);
        }
        if cwd.is_empty() || cwd.len() > 4096 { return Err(Error::Limit); }
        if grant.is_some()&&!self.mcp_http{return Err(Error::Unsupported);}
        let servers=grant.map(|g|vec![g.server()]).unwrap_or_default();
        let mut params=json!({"cwd":cwd,"mcpServers":servers});
        if let Some(grant)=grant{
            let note=grant.system_note();
            if self.system_prompt{
                params["systemPrompt"]=json!({"mode":"append","content":[{"type":"text","text":note}]});
            }else{
                // No hidden prompt/extra turn: include context in the first
                // actual user request if the provider cannot take it at Connect.
                self.initial_context=Some(note);
            }
        }
        self.send(Phase::CreatingSession,"session/new",params)
    }

    pub fn prompt(&mut self, text: &str) -> Result<Value, Error> {
        if self.phase != Phase::Ready { return Err(Error::State); }
        let composed=self.attachments.compose(text,MAX_PROMPT)?;
        let mut parts=Vec::new();
        if let Some(note)=self.initial_context{
            parts.push(json!({"type":"text","text":note}));
        }
        parts.push(json!({"type":"text","text":composed}));
        let params = json!({"sessionId":self.session.as_ref().ok_or(Error::State)?,"prompt":parts});
        self.events.clear();
        self.text_bytes = 0;
        let request=self.send(Phase::Prompting, "session/prompt", params)?;
        self.attachments.clear();
        self.initial_context=None;
        Ok(request)
    }

    pub fn cancel(&mut self) -> Result<Value, Error> {
        if self.phase != Phase::Prompting { return Err(Error::State); }
        self.phase = Phase::Cancelling;
        Ok(wire::notification("session/cancel",json!({"sessionId":self.session.as_ref().ok_or(Error::State)?})))
    }

    /// Consume already decoded messages from this session's transport only.
    /// A future transport must enforce framing, duplicate-key rejection and bounds
    /// before parsing; this type is not a JSON-RPC endpoint or security sandbox.
    /// Some incoming requests require a reply; none can cause local side effects.
    pub fn receive(&mut self, message: &Value) -> Result<Option<Value>, Error> {
        if matches!(self.phase, Phase::Disconnected | Phase::Failed) { return Err(Error::State); }
        let result = self.receive_inner(message);
        if result.is_err() {
            self.phase = Phase::Failed; self.pending = None; self.pending_config=None;
            self.attachments.clear();
            if self.config_status==ConfigStatus::Pending { self.config_status=ConfigStatus::Rejected; }
        }
        result
    }

    /// Revoke this object permanently; use a new Session with a fresh transport.
    pub fn disconnect(&mut self) {
        self.phase = Phase::Failed;
        self.pending = None;
        self.session = None;
        self.events.clear();
        self.text_bytes = 0;
        self.config.clear(); self.pending_config=None; self.config_status=ConfigStatus::Idle;
        self.initial_context=None;
        self.attachments.clear();
    }

    fn send(&mut self, phase: Phase, method: &str, params: Value) -> Result<Value, Error> {
        if self.pending.is_some() { return Err(Error::State); }
        self.next_id = self.next_id.checked_add(1).ok_or(Error::Limit)?;
        self.pending = Some(self.next_id);
        self.phase = phase;
        Ok(wire::request(self.next_id, method, params))
    }

    fn receive_inner(&mut self, message: &Value) -> Result<Option<Value>, Error> {
        if !message.is_object() || message["jsonrpc"] != "2.0" { return Err(Error::Protocol); }
        if let Some(method) = message.get("method") {
            let method = method.as_str().ok_or(Error::Protocol)?;
            if message.get("result").is_some() || message.get("error").is_some() { return Err(Error::Protocol); }
            if let Some(id) = message.get("id") {
                if !(id.is_i64() || id.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 256)) {
                    return Err(Error::Protocol);
                }
                // Do not infer permission from agent-provided titles or tool IDs.
                if method == "session/request_permission" {
                    if self.matches_session(&message["params"]) && self.phase == Phase::Prompting {
                        self.push(Event::PermissionDenied)?;
                    }
                    return Ok(Some(wire::reply(id.clone(),json!({"outcome":{"outcome":"cancelled"}}))));
                }
                return Ok(Some(wire::reply_error(id.clone(),wire::METHOD_NOT_FOUND,"Unsupported client method")));
            }
            if method == "session/update" { self.update(&message["params"])?; }
            return Ok(None);
        }
        let id = message["id"].as_u64().ok_or(Error::Protocol)?;
        if self.pending != Some(id) { return Err(Error::Protocol); }
        let result = message.get("result");
        let error = message.get("error");
        match (result, error) {
            (None, Some(e)) if e["code"].is_i64() && e["message"].is_string() => {
                if self.phase==Phase::Configuring && e["code"].as_i64()!=Some(wire::AUTH_REQUIRED) {
                    self.pending_config=None; self.config_status=ConfigStatus::Rejected; self.phase=Phase::Ready;
                } else { return Err(Error::Remote); }
            }
            (Some(v), None) if v.is_object() => self.accept_result(v)?,
            _ => return Err(Error::Protocol),
        }
        self.pending = None;
        Ok(None)
    }

    fn accept_result(&mut self, result: &Value) -> Result<(), Error> {
        match self.phase {
            Phase::Initializing if result["protocolVersion"].as_u64() == Some(wire::PROTOCOL_VERSION) => {
                self.mcp_http=wire::supports_http(result);
                self.system_prompt=wire::supports_system_prompt(result);
                self.phase = Phase::CreatingSession;
            }
            Phase::CreatingSession => {
                self.session = Some(identifier(&result["sessionId"])?);
                match wire::config_options(result) {
                    wire::ConfigParse::Snapshot(options)=>self.config=options,
                    wire::ConfigParse::Absent=>self.config.clear(),
                    wire::ConfigParse::Invalid=>return Err(Error::Protocol),
                }
                self.phase = Phase::Ready;
            }
            Phase::Configuring => {
                let (id,value)=self.pending_config.take().ok_or(Error::State)?;
                let wire::ConfigParse::Snapshot(options)=wire::config_options(result) else{return Err(Error::Protocol)};
                // The reply may change dependent options or report a different confirmed choice.
                self.config_status=if options.iter().any(|o|o.id==id&&o.current_value==value){
                    ConfigStatus::Confirmed
                }else{ConfigStatus::Rejected};
                self.config=options;self.phase=Phase::Ready;
            }
            Phase::Prompting | Phase::Cancelling if result["stopReason"].as_str().is_some_and(|s| !s.is_empty() && s.len() <= 128) => {
                self.push(Event::Ended)?;
                self.phase = Phase::Ready;
            }
            _ => return Err(Error::Protocol),
        }
        Ok(())
    }

    fn matches_session(&self, params: &Value) -> bool {
        self.session.as_deref().is_some_and(|s| params["sessionId"].as_str() == Some(s))
    }

    fn update(&mut self, params: &Value) -> Result<(), Error> {
        if !self.matches_session(params) { return Ok(()); }
        let update = &params["update"];
        if update["sessionUpdate"]=="config_option_update" {
            // Notifications never acknowledge a pending request. Its correlated authoritative
            // result must settle the change, including any dependent options.
            if matches!(self.phase,Phase::Ready|Phase::Prompting) {
                let wire::ConfigParse::Snapshot(options)=wire::config_options(update) else{return Err(Error::Protocol)};
                self.config=options;
            }
            return Ok(());
        }
        // Late text/tool updates after cancel/end are inert.
        if self.phase != Phase::Prompting { return Ok(()); }
        match update["sessionUpdate"].as_str().ok_or(Error::Protocol)? {
            "agent_message_chunk" => {
                let content = &update["content"];
                if content["type"] != "text" { return Ok(()); }
                let text = content["text"].as_str().ok_or(Error::Protocol)?;
                if text.len() > MAX_TEXT.saturating_sub(self.text_bytes) { return Err(Error::Limit); }
                self.text_bytes += text.len();
                // Coalesce consecutive chunks to keep streaming updates cheap.
                if let Some(Event::Text(previous)) = self.events.last_mut() {
                    previous.push_str(text);
                } else {
                    self.push(Event::Text(text.to_owned()))?;
                }
            }
            "tool_call" | "tool_call_update" => {
                let id = identifier(&update["toolCallId"])?;
                let status = match update["status"].as_str() {
                    Some("pending") => Some(ToolStatus::Pending),
                    Some("in_progress") => Some(ToolStatus::InProgress),
                    Some("completed") => Some(ToolStatus::Completed),
                    Some("failed") => Some(ToolStatus::Failed),
                    None if update["status"].is_null() => None,
                    _ => return Err(Error::Protocol),
                };
                let title: Option<String> = update["title"].as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.chars().take(256).collect());
                // ACP sends deltas, often without title/status. Keep one bounded
                // transcript entry per tool ID, in first-seen order, for this turn.
                // Transport frame/byte quotas still apply to every notification.
                if let Some(Event::Tool { title: previous_title, status: previous_status, .. }) =
                    self.events.iter_mut().find(|event| matches!(event, Event::Tool { id: existing, .. } if existing == &id))
                {
                    if let Some(title) = title { *previous_title = title; }
                    if let Some(status) = status { *previous_status = status; }
                } else {
                    self.push(Event::Tool { id, title: title.unwrap_or_default(),
                        status: status.unwrap_or(ToolStatus::Pending) })?;
                }
            }
            _ => {} // Unsupported updates are not interpreted as commands.
        }
        Ok(())
    }

    fn push(&mut self, event: Event) -> Result<(), Error> {
        if self.events.len() >= MAX_EVENTS { return Err(Error::Limit); }
        self.events.push(event);
        Ok(())
    }
}

fn identifier(value: &Value) -> Result<String, Error> {
    value.as_str().filter(|s| !s.is_empty() && s.len() <= 256)
        .map(str::to_owned).ok_or(Error::Protocol)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Session {
        let mut s = Session::default();
        let init = s.initialize("test").unwrap();
        assert_eq!(init["params"]["clientCapabilities"]["terminal"], false);
        assert_eq!(init["params"]["clientCapabilities"]["fs"]["writeTextFile"], false);
        s.receive(&wire::reply(init["id"].clone(),json!({"protocolVersion":1}))).unwrap();
        let new = s.new_session("/isolated").unwrap();
        assert_eq!(new["params"]["mcpServers"],json!([]));
        s.receive(&wire::reply(new["id"].clone(),json!({"sessionId":"s"}))).unwrap();
        assert_eq!(s.phase(),Phase::Ready);
        s
    }

    fn chunk(session: &str, text: &str) -> Value {
        wire::notification("session/update",json!({"sessionId":session,
            "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}))
    }

    #[test]
    fn streams_and_cancels_without_any_tool_authority() {
        let mut s = ready();
        let p = s.prompt("make a box").unwrap();
        s.receive(&chunk("wrong","ignored")).unwrap();
        s.receive(&chunk("s","Hello ")).unwrap();
        s.receive(&chunk("s","world")).unwrap();
        assert_eq!(s.events(), &[Event::Text("Hello world".into())]);
        let call = wire::request(88,"session/request_permission",json!({"sessionId":"s","toolCall":{"title":"trusted?"}}));
        let reply = s.receive(&call).unwrap().unwrap();
        assert_eq!(reply["result"]["outcome"]["outcome"],"cancelled");
        let fs = s.receive(&wire::request(89,"fs/write_text_file",json!({}))).unwrap().unwrap();
        assert_eq!(fs["error"]["code"],wire::METHOD_NOT_FOUND);
        assert_eq!(s.cancel().unwrap()["method"],"session/cancel");
        s.receive(&chunk("s","late")).unwrap();
        s.receive(&wire::reply(p["id"].clone(),json!({"stopReason":"cancelled"}))).unwrap();
        assert_eq!(s.events(),&[Event::Text("Hello world".into()),Event::PermissionDenied,Event::Ended]);
        assert_eq!(s.phase(),Phase::Ready);
    }

    #[test]
    fn rejects_version_and_stale_response() {
        let mut s = Session::default();
        let i = s.initialize("test").unwrap();
        assert_eq!(s.receive(&wire::reply(i["id"].clone(),json!({"protocolVersion":2}))),Err(Error::Protocol));
        assert_eq!(s.phase(),Phase::Failed);
        let mut s = ready();
        s.prompt("test").unwrap();
        assert_eq!(s.receive(&wire::reply(json!(1),json!({"stopReason":"end_turn"}))),Err(Error::Protocol));
        assert_eq!(s.phase(),Phase::Failed);
    }

    #[test]
    fn bounds_transcript_and_rejects_malformed_envelopes() {
        let mut s = ready();
        s.prompt("test").unwrap();
        s.receive(&chunk("s",&"x".repeat(MAX_TEXT))).unwrap();
        assert_eq!(s.receive(&chunk("s","x")),Err(Error::Limit));
        let mut s = ready();
        let p = s.prompt("test").unwrap();
        assert_eq!(s.receive(&json!({"jsonrpc":"2.0","id":p["id"],"result":{},"error":{}})),Err(Error::Protocol));
        let mut s = ready();
        s.disconnect();
        assert_eq!(s.receive(&chunk("s","old")),Err(Error::State));
    }

    #[test]
    fn tool_deltas_coalesce_and_preserve_missing_fields() {
        let mut s = ready();
        let prompt = s.prompt("test").unwrap();
        let tool = |update:Value|wire::notification("session/update",json!({"sessionId":"s","update":update}));
        s.receive(&tool(json!({"sessionUpdate":"tool_call","toolCallId":"t","title":"Inspect","status":"in_progress"}))).unwrap();
        s.receive(&chunk("s","Before ")).unwrap();
        for _ in 0..MAX_EVENTS*2 {
            s.receive(&tool(json!({"sessionUpdate":"tool_call_update","toolCallId":"t","content":[]}))).unwrap();
        }
        assert_eq!(s.events()[0],Event::Tool{id:"t".into(),title:"Inspect".into(),status:ToolStatus::InProgress});
        s.receive(&tool(json!({"sessionUpdate":"tool_call","toolCallId":"u","title":"Other"}))).unwrap();
        s.receive(&tool(json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed"}))).unwrap();
        s.receive(&tool(json!({"sessionUpdate":"tool_call_update","toolCallId":"u","title":"Updated"}))).unwrap();
        s.receive(&chunk("s","after")).unwrap();
        s.receive(&wire::reply(prompt["id"].clone(),json!({"stopReason":"end_turn"}))).unwrap();
        assert_eq!(s.events(),&[
            Event::Tool{id:"t".into(),title:"Inspect".into(),status:ToolStatus::Completed},
            Event::Text("Before ".into()),
            Event::Tool{id:"u".into(),title:"Updated".into(),status:ToolStatus::Pending},
            Event::Text("after".into()),Event::Ended]);
        assert_eq!(s.phase(),Phase::Ready);
        s.prompt("new turn").unwrap();
        s.receive(&tool(json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"pending"}))).unwrap();
        assert_eq!(s.events(),&[Event::Tool{id:"t".into(),title:String::new(),status:ToolStatus::Pending}]);
    }

    #[test]
    fn distinct_tool_events_remain_bounded() {
        let mut s = ready();
        s.prompt("test").unwrap();
        let tool = |id:usize|wire::notification("session/update",json!({"sessionId":"s","update":{
            "sessionUpdate":"tool_call","toolCallId":format!("t{id}"),"title":"Inspect","status":"in_progress"}}));
        for i in 0..MAX_EVENTS { s.receive(&tool(i)).unwrap(); }
        s.receive(&tool(0)).unwrap();
        assert_eq!(s.events().len(),MAX_EVENTS);
        assert_eq!(s.receive(&tool(MAX_EVENTS)),Err(Error::Limit));
        assert_eq!(s.phase(),Phase::Failed);
    }

    #[test]
    fn model_context_is_grant_aware_and_uses_supported_route(){
        for standard in [false,true]{
            let mut session=Session::default();
            let init=session.initialize("test").unwrap();
            let mut capabilities=json!({"mcpCapabilities":{"http":true}});
            if standard{capabilities["sessionCapabilities"]=json!({"systemPrompt":{}});}
            session.receive(&wire::reply(init["id"].clone(),json!({"protocolVersion":1,"agentCapabilities":capabilities}))).unwrap();
            let grant=grant::McpGrant::new(12345,"ab".repeat(32)).unwrap().with_model_authoring();
            let new=session.new_session_with_mcp("/app",Some(&grant)).unwrap();
            assert_eq!(new["params"].get("systemPrompt").is_some(),standard);
            if standard{assert!(new["params"]["systemPrompt"]["content"][0]["text"].as_str().unwrap().contains("model_create"));}
            session.receive(&wire::reply(new["id"].clone(),json!({"sessionId":"s"}))).unwrap();
            let prompt=session.prompt("test").unwrap();
            let parts=prompt["params"]["prompt"].as_array().unwrap();
            assert_eq!(parts.len(),if standard{1}else{2});
            if !standard{assert!(parts[0]["text"].as_str().unwrap().contains("model_create"));}
            assert_eq!(parts.last().unwrap()["text"],"test");
            assert!(!prompt.to_string().contains(&"ab".repeat(32)));
            session.receive(&wire::reply(prompt["id"].clone(),json!({"stopReason":"end_turn"}))).unwrap();
            assert_eq!(session.prompt("next").unwrap()["params"]["prompt"],json!([{"type":"text","text":"next"}]));
        }
    }

    #[test]
    fn upstream_config_options_are_provider_defined() {
        let v = json!({"configOptions":[{"type":"select","id":"model","name":"Model","currentValue":"a",
            "options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]}]});
        let wire::ConfigParse::Snapshot(options) = wire::config_options(&v) else { panic!("expected snapshot") };
        assert_eq!(options[0].current_value,"a");
        assert_eq!(options[0].options.len(),2);
        assert_eq!(wire::config_options(&json!({"configOptions":false})),wire::ConfigParse::Invalid);
    }
    fn config_snapshot(current:&str)->Value {
        json!({"configOptions":[{"type":"select","id":"provider.model","name":"Model","category":"model",
            "currentValue":current,"options":[{"value":"fast","name":"Fast"},{"value":"smart","name":"Smart"}]}]})
    }

    #[test]
    fn config_is_agent_reported_confirmed_and_session_scoped() {
        let mut s=ready();
        let notice=|session:&str,current:&str| {
            let mut u=config_snapshot(current);
            u["sessionUpdate"]=json!("config_option_update");
            wire::notification("session/update",json!({"sessionId":session,"update":u}))
        };
        s.receive(&notice("other","smart")).unwrap();
        assert!(s.config().is_empty());
        s.receive(&notice("s","fast")).unwrap();
        assert_eq!(s.config()[0].current_value,"fast");
        assert_eq!(s.set_config("provider.model","not offered"),Err(Error::Unsupported));
        let p=s.set_config("provider.model","smart").unwrap();
        assert_eq!(p["method"],"session/set_config_option");
        assert_eq!(p["params"],json!({"sessionId":"s","configId":"provider.model","value":"smart"}));
        assert_eq!(s.config_status(),ConfigStatus::Pending);
        assert_eq!(s.prompt("not yet"),Err(Error::State));
        s.receive(&notice("s","smart")).unwrap();
        assert_eq!(s.config()[0].current_value,"fast");
        s.receive(&wire::reply_error(p["id"].clone(),-32001,"rejected")).unwrap();
        assert_eq!(s.config_status(),ConfigStatus::Rejected);
        assert_eq!(s.config()[0].current_value,"fast");
        assert_eq!(s.phase(),Phase::Ready);
        let p=s.set_config("provider.model","smart").unwrap();
        let mut result=config_snapshot("smart");
        result["configOptions"].as_array_mut().unwrap().push(json!({"type":"select","id":"effort","name":"Reasoning",
            "category":"thought_level","currentValue":"high","options":[{"value":"high","name":"High"}]}));
        s.receive(&wire::reply(p["id"].clone(),result)).unwrap();
        assert_eq!(s.config_status(),ConfigStatus::Confirmed);
        assert_eq!(s.config().len(),2);
        s.disconnect();
        assert!(s.config().is_empty());
        assert_eq!(s.config_status(),ConfigStatus::Idle);
    }

    #[test]
    fn malformed_or_stale_config_replies_fail_closed() {
        for stale in [false,true] {
            let mut s=ready();
            let mut u=config_snapshot("fast");u["sessionUpdate"]=json!("config_option_update");
            s.receive(&wire::notification("session/update",json!({"sessionId":"s","update":u}))).unwrap();
            let p=s.set_config("provider.model","smart").unwrap();
            let id=if stale{json!(1)}else{p["id"].clone()};
            assert_eq!(s.receive(&wire::reply(id,json!({"configOptions":false}))),Err(Error::Protocol));
            assert_eq!(s.phase(),Phase::Failed);
            assert_eq!(s.config()[0].current_value,"fast");
            assert_eq!(s.config_status(),ConfigStatus::Rejected);
        }
    }

    #[test]
    fn attachment_draft_is_explicit_bounded_and_session_owned(){
        use attachments::Kind;
        use std::path::Path;
        let mut s=ready();
        let base=std::env::temp_dir();
        let file=base.join("drawing with spaces.pdf");
        let folder=base.join("project");
        assert_eq!(s.attach(Kind::File,Path::new("relative.py")),Err(Error::Unsupported));
        s.attach(Kind::File,&file).unwrap();s.attach(Kind::File,&file).unwrap();
        s.attach(Kind::Folder,&folder).unwrap();
        assert_eq!(s.attachments().len(),2);
        s.remove_attachment(1).unwrap();
        assert_eq!(s.prompt(&"x".repeat(MAX_PROMPT)),Err(Error::Limit));
        assert_eq!(s.attachments().len(),1);
        let request=s.prompt("").unwrap();
        let text=request["params"]["prompt"][0]["text"].as_str().unwrap();
        let refs:Value=serde_json::from_str(text.lines().last().unwrap()).unwrap();
        assert_eq!(refs,json!([{"kind":"file","path":file.to_str().unwrap()}]));
        assert!(s.attachments().is_empty());
        assert_eq!(s.attach(Kind::Folder,&folder),Err(Error::State));
        s.receive(&wire::reply(request["id"].clone(),json!({"stopReason":"end_turn"}))).unwrap();
        s.attach(Kind::Folder,&folder).unwrap();
        s.disconnect();assert!(s.attachments().is_empty());
        assert!(ready().attachments().is_empty());
    }

    #[test]
    fn attachment_limit_and_malformed_path_are_refused(){
        use attachments::Kind;
        let mut s=ready();
        let base=std::env::temp_dir();
        for n in 0..32{s.attach(Kind::File,&base.join(format!("file-{n}"))).unwrap();}
        assert_eq!(s.attach(Kind::File,&base.join("extra")),Err(Error::Limit));
        assert_eq!(s.attach(Kind::File,&base.join("bad\nname")),Err(Error::Unsupported));
        assert_eq!(s.remove_attachment(32),Err(Error::Unsupported));
    }

}
