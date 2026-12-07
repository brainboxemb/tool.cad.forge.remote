use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use crate::communication;
use std::sync::{Arc, Mutex};
use std::process::{Child, ChildStdin, Stdio};
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

pub const STATUS: &str = "forge-preview.status";
pub const BUILD: &str = "forge-preview.build-source";
pub const MAX_SOURCE: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct Token {
    pub document_id: String,
    pub revision: String,
    pub host_build: Option<HostBuild>,
}

/// Observed desktop identity, never inferred from the CLI or target version.
#[derive(Clone, Debug)]
pub struct HostBuild {
    pub version: String,
    pub commit: Option<String>,
}

impl HostBuild {
    pub fn from_value(value: &Value) -> Option<Self> {
        if value["mode"] != "app" { return None; }
        Some(Self { version: bounded_text(&value["version"], 128)?,
                    commit: bounded_text(&value["commit"], 128) })
    }

    pub fn as_json(&self) -> Value {
        json!({"mode":"app","version":self.version,"commit":self.commit})
    }
}

impl Token {
    pub fn from_native_revision(value: &Value) -> Result<Self, String> {
        let document_id = value["document_id"].as_str().filter(|s| !s.is_empty()).ok_or("Missing desktop document ID")?;
        let revision = value["revision"].as_u64().ok_or("Missing numeric desktop revision")?;
        Ok(Self { document_id:document_id.into(), revision:revision.to_string(), host_build: HostBuild::from_value(&value["host_build"]) })
    }
}

pub(crate) struct Session {
    child: Child,
    input: ChildStdin,
    output: Receiver<Result<String, String>>,
    next_id: u64,
    trace_link: communication::Link,
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_done: Receiver<()>,
    #[cfg(any(feature="native-runtime",test,all(any(target_os="linux",windows),feature="wasm-staging")))]
    has_version: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Session {
    fn open(cli: &str, port: u16) -> Result<Self, String> {
        Self::desktop(cli, port, None, &[STATUS, BUILD])
    }

    pub(crate) fn desktop(cli: &str, port: u16, workspace: Option<&Path>, required: &[&str]) -> Result<Self, String> {
        if port == 0 { return Err("Specify a nonzero desktop port.".into()); }
        let mut args = vec!["mcp".to_owned(), "--connect".into(), format!("127.0.0.1:{port}"), "--structured".into(), "--all-tools".into()];
        if let Some(path) = workspace {
            args.extend(["--allow-path".into(), path.to_str().ok_or("Non-UTF-8 workspace path")?.to_owned()]);
        }
        communication::record(&format!("Desktop MCP 127.0.0.1:{port}"));
        Self::start(cli, &args, required, "Desktop")
    }

    #[cfg(feature = "native-runtime")]
    pub(crate) fn headless(cli: &str, workspace: &Path) -> Result<Self, String> {
        communication::record("Staging MCP (isolated headless)");
        Self::start(cli, &["mcp".into(), "--headless".into(), "--structured".into(), "--all-tools".into(), "--allow-path".into(),
            workspace.to_str().ok_or("Non-UTF-8 workspace path")?.to_owned()], &["execute", "save"], "Staging")
    }

    fn start(cli: &str, args: &[String], required: &[&str], scope: &'static str) -> Result<Self, String> {
        if cli.trim().is_empty() { return Err("Specify the SolidCraft CLI executable.".into()); }
        let mut child = crate::process::quiet_command(cli)
            .args(args)
            .env_remove("FORGE_REMOTE_CONTROL_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start SolidCraft CLI {cli:?}: {e}"))?;
        let input = child.stdin.take().ok_or("Missing CLI stdin")?;
        let stdout = child.stdout.take().ok_or("Missing CLI stdout")?;
        let mut stderr_pipe = child.stderr.take().ok_or("Missing CLI stderr")?;
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let stderr_writer = Arc::clone(&stderr);
        let (done, stderr_done) = mpsc::sync_channel(1);
        thread::spawn(move || {
            // Drain the pipe continuously but retain only a bounded prefix.
            let mut chunk = [0u8; 1024];
            while let Ok(count) = stderr_pipe.read(&mut chunk) {
                if count == 0 { break; }
                if let Ok(mut bytes) = stderr_writer.lock() {
                    let room = 4096usize.saturating_sub(bytes.len());
                    bytes.extend_from_slice(&chunk[..count.min(room)]);
                }
            }
            let _ = done.send(());
        });
        let (tx, output) = mpsc::sync_channel(16);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line.map_err(|e| e.to_string())).is_err() {
                    break;
                }
            }
        });
        let mut session = Self { child, input, output, next_id: 1, trace_link: communication::new_link(scope), stderr, stderr_done,
            #[cfg(any(feature="native-runtime",test,all(any(target_os="linux",windows),feature="wasm-staging")))]
            has_version: false };
        let init = session.request("initialize", json!({
            "protocolVersion":"2025-06-18", "capabilities":{},
            "clientInfo":{"name":"Forge CAD Remote","version":"0.1.0"}
        }))?;
        if init.get("protocolVersion").and_then(Value::as_str) != Some("2025-06-18") {
            return Err("Unsupported MCP protocol version.".into());
        }
        session.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let tools = session.request("tools/list", json!({}))?;
        require_named_tools(&tools, required)?;
        #[cfg(any(feature="native-runtime",test,all(any(target_os="linux",windows),feature="wasm-staging")))]
        { session.has_version = tools["tools"].as_array().is_some_and(|rows| rows.iter().any(|tool| tool["name"] == "version")); }
        Ok(session)
    }

    fn send(&mut self, value: &Value) -> Result<(), String> {
        writeln!(self.input, "{value}").and_then(|_| self.input.flush()).map_err(|e| e.to_string())
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let name = params["name"].as_str().unwrap_or("");
        let command = params["arguments"]["command"].as_str().unwrap_or("");
        let operation = format!("{method} {name} {command}");
        let id=self.next_id;
        communication::record_rpc(self.trace_link,id,operation.trim(),communication::RpcEvent::Attempt);
        let start = Instant::now();
        let result = self.request_inner(method, params);
        let failed = result.as_ref().map_or(true, |v| v["isError"] == true);
        let duration_ms=start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let event=if result.is_ok(){communication::RpcEvent::Result{failed,duration_ms}}
            else{communication::RpcEvent::Unknown{duration_ms}};
        communication::record_rpc(self.trace_link,id,operation.trim(),event);
        result.map_err(|error| {
            // When the child terminated, give the stderr drain a brief chance to finish.
            let _ = self.stderr_done.recv_timeout(Duration::from_millis(100));
            let error = communication::redact_stderr(&error);
            let detail = self.stderr.lock().map(|bytes| communication::redact_stderr(&String::from_utf8_lossy(&bytes))).unwrap_or_default();
            if detail.trim().is_empty() {
                format!("{}: {error}", operation.trim())
            } else {
                format!("{}: {error}\nSolidCraft CLI stderr:\n{}", operation.trim(), detail.trim())
            }
        })
    }

    fn request_inner(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        let deadline = Instant::now() + Duration::from_secs(45);
        loop {
            let line = self.output.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|e| format!("MCP response unavailable: {e}"))??;
            let response: Value = serde_json::from_str(&line).map_err(|e| format!("Invalid MCP JSON: {e}"))?;
            if response.get("id").is_none() {
                continue; // resource notifications are not replies
            }
            if response["id"] != json!(id) {
                return Err("Unexpected MCP response id.".into());
            }
            if let Some(error) = response.get("error") {
                return Err(error.to_string());
            }
            return response.get("result").cloned().ok_or_else(|| "Missing MCP result.".into());
        }
    }

    #[cfg(any(feature="native-runtime",test,all(any(target_os="linux",windows),feature="wasm-staging")))]
    pub(crate) fn tool(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let reply = self.request("tools/call", json!({"name":name,"arguments":arguments}))?;
        payload(&reply)
    }

    #[cfg(any(feature="native-runtime",test,all(any(target_os="linux",windows),feature="wasm-staging")))]
    pub(crate) fn native_call(&mut self, command: &str, params: Value) -> Result<Value, String> {
        self.tool("execute", json!({"command":command,"params":params}))
    }

    #[cfg(any(feature="native-runtime",test,all(any(target_os="linux",windows),feature="wasm-staging")))]
    pub(crate) fn app_build(&mut self) -> Option<HostBuild> {
        if !self.has_version { return None; }
        let value = self.tool("version", json!({})).ok()?;
        HostBuild::from_value(&value)
    }

    #[cfg(any(feature="native-runtime",test,all(any(target_os="linux",windows),feature="wasm-staging")))]
    pub(crate) fn native_token(&mut self) -> Result<Token, String> {
        let value = self.native_call("document.revision", json!({}))?;
        Token::from_native_revision(&value)
    }

    fn status(&mut self) -> Result<Token, String> {
        token(&self.request("tools/call", json!({"name":STATUS,"arguments":{}}))?)
    }

    fn build(&mut self, source: &str, expected: &Token) -> Result<Value, String> {
        if source.trim().is_empty() || source.len() > MAX_SOURCE {
            return Err("Source must contain 1–65536 UTF-8 bytes.".into());
        }
        let actual = self.status()?;
        if actual.document_id != expected.document_id || actual.revision != expected.revision {
            return Err("Active document changed. Reconnect and verify before building.".into());
        }
        let result = self.request("tools/call", json!({"name":BUILD,"arguments":{
            "source":source,"document_id":expected.document_id,"revision":expected.revision
        }}))?;
        if result["isError"] == true {
            return Err(result.to_string());
        }
        Ok(result)
    }
}

pub fn connect(cli: &str, port: u16) -> Result<Token, String> {
    Session::open(cli, port)?.status()
}

pub fn build(cli: &str, port: u16, source: &str, expected: &Token) -> Result<Value, String> {
    Session::open(cli, port)?.build(source, expected)
}

#[cfg(test)]
fn require_tools(result: &Value) -> Result<(), String> {
    require_named_tools(result, &[STATUS, BUILD])
}

fn require_named_tools(result: &Value, required: &[&str]) -> Result<(), String> {
    let tools = result["tools"].as_array().ok_or("Invalid tools/list result")?;
    for &name in required {
        if !tools.iter().any(|tool| tool["name"] == name) {
            return Err(format!("Missing required MCP tool {name}; check host and execution mode."));
        }
    }
    Ok(())
}

fn payload(result: &Value) -> Result<Value, String> {
    if result["isError"] == true { return Err(result.to_string()); }
    if let Some(value) = result.get("structuredContent") {
        return Ok(value.get("result").unwrap_or(value).clone());
    }
    let content = result["content"].as_array().ok_or("Missing MCP content")?;
    let first = content.first().ok_or("Empty MCP content")?;
    if first["type"] != "text" { return Err("Unsupported MCP payload".into()); }
    let text = first["text"].as_str().ok_or("Missing MCP text")?;
    Ok(serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned())))
}

fn token(result: &Value) -> Result<Token, String> {
    let payload = payload(result)?;
    let get = |key| payload[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned)
        .ok_or_else(|| format!("Missing {key} in plugin status."));
    Ok(Token { document_id: get("document_id")?, revision: get("revision")?, host_build: None })
}

fn bounded_text(value: &Value, limit: usize) -> Option<String> {
    let text = value.as_str()?;
    (!text.trim().is_empty() && text.len() <= limit && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "requires Python stdio fixture; run the stub action"]
    fn bounded_stage_direct_child() { crate::process_transport::qualify(); }

    #[test]
    #[ignore = "requires Python stdio fixture; run the stub action"]
    fn bounded_stage_strict_rpc() { crate::process_transport::qualify_rpc(); }

    #[test]
    #[ignore = "requires Python stdio fixture; run the stub action"]
    fn bounded_assistant_stream() { crate::process_transport::qualify_assistant(); }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires Python stdio fixture; run the stub action"]
    fn bounded_assistant_process_group() { crate::assistant::process_group::qualify(); }

    use super::*;
    #[test]
    fn only_observed_app_identity_is_accepted() {
        let v = HostBuild::from_value(&json!({"mode":"app","version":"0.53.0","commit":"abc"})).unwrap();
        assert_eq!(v.version,"0.53.0");
        assert_eq!(v.as_json()["commit"],"abc");
        for invalid in [json!({"mode":"headless","version":"0.53.0"}), json!({"mode":"app"}),
                        json!({"mode":"app","version":"0.53.0\nother"}), json!({"mode":"app","version":"x".repeat(129)})] {
            assert!(HostBuild::from_value(&invalid).is_none());
        }
    }

    #[test]
    fn exact_tools_required() {
        assert!(require_tools(&json!({"tools":[{"name":STATUS},{"name":BUILD}]})).is_ok());
        assert!(require_tools(&json!({"tools":[{"name":"execute"},{"name":BUILD}]})).is_err());
    }
    #[test]
    fn status_requires_both_tokens() {
        assert!(token(&json!({"structuredContent":{"document_id":"a"}})).is_err());
        assert!(token(&json!({"isError":true,"structuredContent":{"document_id":"a","revision":"b"}})).is_err());
        assert_eq!(token(&json!({"structuredContent":{"document_id":"a","revision":"b"}})).unwrap().revision,"b");
    }
    #[test]
    #[ignore = "requires Python stdio fixture; run the stub action"]
    fn stub_stdio_roundtrip() {
        let python = std::env::var("FORGE_TEST_PYTHON").expect("stub action supplies Python");
        let peer = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp_peer.py");
        let open = |scenario: &str| Session::start(&python,
            &["-u".into(), peer.to_string_lossy().into_owned(), scenario.into()], &[STATUS, BUILD], "Fixture");
        let mut session = open("success").unwrap();
        let expected = session.status().unwrap();
        assert_eq!(expected.document_id, "stub-document");
        assert!(session.build("from cbpf import Box", &expected).is_ok());
        let stale = Token { document_id:expected.document_id, revision:"stale".into(), host_build: None };
        assert!(session.build("from cbpf import Box", &stale).unwrap_err().contains("changed"));
        assert!(open("missing-tool").is_err());
        assert!(open("bad-protocol").is_err());
        assert!(open("wrong-id").is_err());
        let error = match open("stderr-exit") { Ok(_) => panic!("Expected failed connection"), Err(error) => error };
        assert!(error.contains("Fixture connection refused"), "{error}");
        assert!(!error.contains(&"a".repeat(64)), "{error}");
        let mut rejected = open("reject-build").unwrap();
        let expected = rejected.status().unwrap();
        assert!(rejected.build("from cbpf import Box", &expected).is_err());
    }

    #[test]
    #[ignore = "requires Python stdio fixture; run the stub action"]
    fn native_stdio_roundtrip() {
        let python = std::env::var("FORGE_TEST_PYTHON").expect("stub action supplies Python");
        let peer = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp_peer.py");
        let open = |scenario: &str| Session::start(&python,
            &["-u".into(), peer.to_string_lossy().into_owned(), scenario.into()], &["execute", "open", "documents"], "Fixture");
        let mut session = open("native-success").unwrap();
        assert_eq!(session.app_build().unwrap().version, "0.53.0-fixture");
        for scenario in ["native-no-version","native-headless-version","native-bad-version"] {
            assert!(open(scenario).unwrap().app_build().is_none());
        }
        let token = session.native_token().unwrap();
        assert_eq!(token.document_id, "stub-native");
        assert_eq!(token.revision, "7");
        assert_eq!(session.native_call("inspect.measure", json!({})).unwrap()["stub"], true);
        let mut rejected = open("native-error").unwrap();
        assert!(rejected.native_call("inspect.measure", json!({})).is_err());
        let mut malformed = open("native-invalid-revision").unwrap();
        assert!(malformed.native_token().is_err());
        // A newly scoped stage cannot observe a previous saved active tab.
        // The ordinary trusted desktop observer still checks its exact binding.
        let mut scoped = open("native-foreign-active-scope").unwrap();
        assert!(crate::cad_publication::check_token(&mut scoped,&token).is_err());
        let mut observer = open("native-success").unwrap();
        assert!(crate::cad_publication::check_token(&mut observer,&token).is_ok());
        let stale=Token{revision:"8".into(),..token};
        assert!(crate::cad_publication::check_token(&mut observer,&stale).is_err());
        crate::cad_publication::qualify_publication(|scenario| open(scenario).unwrap());
    }

}
