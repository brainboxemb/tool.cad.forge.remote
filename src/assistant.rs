//! Isolated Assistant conversation state. No process, network, file or MCP authority.
//! Inspired by SolidCraft's ChatBackend/event and AcpBackend separation.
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
pub enum Error { State, Protocol, Limit, Remote }

#[derive(Default)]
pub struct Session {
    phase: Phase,
    next_id: u64,
    pending: Option<u64>,
    session: Option<String>,
    events: Vec<Event>,
    text_bytes: usize,
}

impl Session {
    pub fn phase(&self) -> Phase { self.phase }
    pub fn events(&self) -> &[Event] { &self.events }

    /// The caller must allocate a fresh, isolated transport for every Session.
    pub fn initialize(&mut self, version: &str) -> Result<Value, Error> {
        if self.phase != Phase::Disconnected { return Err(Error::State); }
        self.send(Phase::Initializing, "initialize", wire::initialize_params(version))
    }

    /// No MCP servers, file/terminal APIs or implicit design context in this milestone.
    pub fn new_session(&mut self, cwd: &str) -> Result<Value, Error> {
        if self.phase != Phase::CreatingSession || self.pending.is_some() {
            return Err(Error::State);
        }
        if cwd.is_empty() || cwd.len() > 4096 { return Err(Error::Limit); }
        self.send(Phase::CreatingSession, "session/new", json!({"cwd":cwd,"mcpServers":[]}))
    }

    pub fn prompt(&mut self, text: &str) -> Result<Value, Error> {
        if self.phase != Phase::Ready { return Err(Error::State); }
        if text.trim().is_empty() || text.len() > MAX_PROMPT { return Err(Error::Limit); }
        let params = json!({"sessionId":self.session.as_ref().ok_or(Error::State)?,
            "prompt":[{"type":"text","text":text}]});
        self.events.clear();
        self.text_bytes = 0;
        self.send(Phase::Prompting, "session/prompt", params)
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
        if result.is_err() { self.phase = Phase::Failed; self.pending = None; }
        result
    }

    /// Revoke this object permanently; use a new Session with a fresh transport.
    pub fn disconnect(&mut self) {
        self.phase = Phase::Failed;
        self.pending = None;
        self.session = None;
        self.events.clear();
        self.text_bytes = 0;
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
            (None, Some(e)) if e["code"].is_i64() && e["message"].is_string() => return Err(Error::Remote),
            (Some(v), None) if v.is_object() => self.accept_result(v)?,
            _ => return Err(Error::Protocol),
        }
        self.pending = None;
        Ok(None)
    }

    fn accept_result(&mut self, result: &Value) -> Result<(), Error> {
        match self.phase {
            Phase::Initializing if result["protocolVersion"].as_u64() == Some(wire::PROTOCOL_VERSION) => {
                self.phase = Phase::CreatingSession;
            }
            Phase::CreatingSession => {
                self.session = Some(identifier(&result["sessionId"])?);
                self.phase = Phase::Ready;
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
        // Late updates after cancel/end or for a different session are inert.
        if self.phase != Phase::Prompting || !self.matches_session(params) { return Ok(()); }
        let update = &params["update"];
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
                let status = match update["status"].as_str().unwrap_or("pending") {
                    "pending" => ToolStatus::Pending,
                    "in_progress" => ToolStatus::InProgress,
                    "completed" => ToolStatus::Completed,
                    "failed" => ToolStatus::Failed,
                    _ => return Err(Error::Protocol),
                };
                let title = update["title"].as_str().unwrap_or("").chars().take(256).collect();
                self.push(Event::Tool { id, title, status })?;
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
    fn tool_status_and_event_limit() {
        let mut s = ready();
        s.prompt("test").unwrap();
        let tool = wire::notification("session/update",json!({"sessionId":"s","update":{
            "sessionUpdate":"tool_call","toolCallId":"t","title":"Inspect","status":"in_progress"}}));
        for _ in 0..MAX_EVENTS { s.receive(&tool).unwrap(); }
        assert_eq!(s.events()[0],Event::Tool{id:"t".into(),title:"Inspect".into(),status:ToolStatus::InProgress});
        assert_eq!(s.receive(&tool),Err(Error::Limit));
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
}
