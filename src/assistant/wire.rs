//! ACP wire helpers adapted from SolidCraft (MIT). No process or tool dispatch.
//! Upstream: tangency-labs/solidcraft, 30cb37341da7f449eaa1e6c42f7ba6585467d1c7, crates/ui-egui/src/agent_chat/acp.rs.
//! Copyright (c) 2026 SolidCraft contributors. See LICENSES/solidcraft-MIT.txt.
//! Changes: removed serde derives, independent client identity, no terminal authentication.
use serde_json::{Value, json};

/// One advertised value, with an optional human-readable group label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigChoice {
    pub value: String,
    pub name: String,
    pub description: String,
    pub group: Option<String>,
}
/// A supported ACP select option; identifiers and categories belong to the agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub current_value: String,
    pub options: Vec<ConfigChoice>,
}

/// Parse ACP select options as a bounded authoritative snapshot.
#[derive(Debug, PartialEq, Eq)]
pub enum ConfigParse {
    Absent,
    Invalid,
    Snapshot(Vec<ConfigOption>),
}
pub fn config_options(v: &Value) -> ConfigParse {
    let Some(raw_list) = v.get("configOptions") else {
        return ConfigParse::Absent;
    };
    let Some(list) = raw_list.as_array() else {
        return ConfigParse::Invalid;
    };
    let mut out = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for x in list.iter().take(64) {
        match x.get("type").and_then(Value::as_str) {
            Some("select") => {}
            Some(_) => continue,
            None => return ConfigParse::Invalid,
        }
        let Some(id) = x.get("id").and_then(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 256) else {
            return ConfigParse::Invalid;
        };
        let Some(current_value) = x.get("currentValue").and_then(Value::as_str).filter(|s| s.len() <= 256) else {
            return ConfigParse::Invalid;
        };
        let Some(raw) = x.get("options").and_then(Value::as_array) else {
            return ConfigParse::Invalid;
        };
        if !ids.insert(id.to_string()) {
            continue;
        }
        let mut choices = Vec::new();
        let mut values = std::collections::HashSet::new();
        'items: for item in raw.iter().take(128) {
            if choices.len() >= 128 {
                break;
            }
            let group =
                item.get("name").and_then(Value::as_str).or_else(|| item.get("group").and_then(Value::as_str)).map(|s| s.chars().take(256).collect());
            if let Some(cs) = item.get("options").and_then(Value::as_array) {
                for c in cs.iter().take(128) {
                    if choices.len() >= 128 {
                        break 'items;
                    }
                    let Some(value) = c.get("value").and_then(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 256) else {
                        continue;
                    };
                    if !values.insert(value.to_string()) {
                        continue;
                    }
                    choices.push(ConfigChoice {
                        value: value.into(),
                        name: c.get("name").and_then(Value::as_str).unwrap_or(value).chars().take(256).collect(),
                        description: c.get("description").and_then(Value::as_str).unwrap_or("").chars().take(1024).collect(),
                        group: group.clone(),
                    });
                }
            } else {
                let Some(value) = item.get("value").and_then(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 256) else {
                    continue;
                };
                if values.insert(value.to_string()) {
                    choices.push(ConfigChoice {
                        value: value.into(),
                        name: item.get("name").and_then(Value::as_str).unwrap_or(value).chars().take(256).collect(),
                        description: item.get("description").and_then(Value::as_str).unwrap_or("").chars().take(1024).collect(),
                        group: None,
                    });
                }
            }
        }
        if choices.is_empty() {
            return ConfigParse::Invalid;
        }
        out.push(ConfigOption {
            id: id.into(),
            name: x.get("name").and_then(Value::as_str).unwrap_or(id).chars().take(256).collect(),
            description: x.get("description").and_then(Value::as_str).unwrap_or("").chars().take(1024).collect(),
            category: x.get("category").and_then(Value::as_str).unwrap_or("").chars().take(128).collect(),
            current_value: current_value.into(),
            options: choices,
        });
    }
    ConfigParse::Snapshot(out)
}

/// The protocol version we speak.
pub const PROTOCOL_VERSION: u64 = 1;

/// JSON-RPC "method not found", our answer to every agent request we don't serve.
pub const METHOD_NOT_FOUND: i64 = -32601;
/// The error code ACP agents use for "authentication required".
pub const AUTH_REQUIRED: i64 = -32000;

/// One request or notification to send.
pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}
pub fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}
pub fn reply(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}
pub fn reply_error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

pub fn initialize_params(version: &str) -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "clientCapabilities": {
            "fs": {"readTextFile": false, "writeTextFile": false},
            "terminal": false,
                    },
        "clientInfo": {"name": "forge-cad-remote", "title": "Forge CAD Remote", "version": version},
    })
}


/// ACP session configuration request, same wire contract as upstream v0.54.1.
pub fn set_config_option_params(session:&str,id:&str,value:&str)->Value {
    json!({"sessionId":session,"configId":id,"value":value})
}

/// ACP v1 HTTP transport must be explicitly advertised by the selected agent.
pub fn supports_http(result:&Value)->bool{
    result["agentCapabilities"]["mcpCapabilities"]["http"].as_bool()==Some(true)
}

/// Standard ACP session system prompt is opt-in. Match SolidCraft's capability
/// detection; the caller uses a first-prompt context block if unsupported.
pub fn supports_system_prompt(result:&Value)->bool{
    result.pointer("/agentCapabilities/sessionCapabilities/systemPrompt").is_some_and(|v|!v.is_null())
}
