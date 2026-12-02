use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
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
}

struct Session {
    child: Child,
    input: ChildStdin,
    output: Receiver<Result<String, String>>,
    next_id: u64,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Session {
    fn open(cli: &str, port: u16) -> Result<Self, String> {
        if port == 0 || cli.trim().is_empty() {
            return Err("Specify a CLI executable and nonzero port.".into());
        }
        let mut child = Command::new(cli)
            .args(["mcp", "--connect", &format!("127.0.0.1:{port}")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Cannot start SolidCraft CLI: {e}"))?;
        let input = child.stdin.take().ok_or("Missing CLI stdin")?;
        let stdout = child.stdout.take().ok_or("Missing CLI stdout")?;
        let (tx, output) = mpsc::sync_channel(16);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line.map_err(|e| e.to_string())).is_err() {
                    break;
                }
            }
        });
        let mut session = Self { child, input, output, next_id: 1 };
        let init = session.request("initialize", json!({
            "protocolVersion":"2025-06-18", "capabilities":{},
            "clientInfo":{"name":"Forge CAD Remote","version":"0.1.0"}
        }))?;
        if init.get("protocolVersion").and_then(Value::as_str) != Some("2025-06-18") {
            return Err("Unsupported MCP protocol version.".into());
        }
        session.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let tools = session.request("tools/list", json!({}))?;
        require_tools(&tools)?;
        Ok(session)
    }

    fn send(&mut self, value: &Value) -> Result<(), String> {
        writeln!(self.input, "{value}").and_then(|_| self.input.flush()).map_err(|e| e.to_string())
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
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

fn require_tools(result: &Value) -> Result<(), String> {
    let tools = result["tools"].as_array().ok_or("Invalid tools/list result")?;
    for name in [STATUS, BUILD] {
        if !tools.iter().any(|tool| tool["name"] == name) {
            return Err(format!("Missing {name}; install matching Forge preview plugin."));
        }
    }
    Ok(())
}

fn token(result: &Value) -> Result<Token, String> {
    if result["isError"] == true {
        return Err(result.to_string());
    }
    let payload = if let Some(value) = result.get("structuredContent") {
        value.clone()
    } else {
        let content = result["content"].as_array().ok_or("Missing status content")?;
        if content.len() != 1 || content[0]["type"] != "text" {
            return Err("Unsupported status payload.".into());
        }
        serde_json::from_str(content[0]["text"].as_str().ok_or("Missing status text")?)
            .map_err(|e| format!("Invalid status JSON: {e}"))?
    };
    let get = |key| payload[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned)
        .ok_or_else(|| format!("Missing {key} in plugin status."));
    Ok(Token { document_id: get("document_id")?, revision: get("revision")? })
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
