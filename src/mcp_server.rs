//! Incoming MCP read-only semantic gateway, not a network or protocol implementation.
//! The future transport must authenticate first and dispatch on the UI thread.
use crate::{commands::Command, workspace::Workspace};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceBinding {
    pub tab_id: u64,
    pub revision: u64,
}

impl SourceBinding {
    pub fn from_workspace(workspace: &Workspace) -> Self {
        Self { tab_id: workspace.active_id(), revision: workspace.revision() }
    }
}

/// Trusted UI owns this state. Off by default; changing a grant invalidates queued reads.
#[derive(Default)]
pub struct ReadAccess {
    enabled: bool,
    generation: u64,
    source: Option<SourceBinding>,
}

/// Only a validated tool can enter the queue. Client data cannot construct a grant.
#[derive(Debug)]
pub struct PreparedRead {
    generation: u64,
    tool: Tool,
    binding: Option<SourceBinding>,
}

impl ReadAccess {
    /// Grant metadata and optionally the exact active source revision, never all tabs.
    pub fn enable(&mut self, source: Option<SourceBinding>) -> Result<(), String> {
        self.disable()?;
        self.source = source;
        self.enabled = true;
        Ok(())
    }

    pub fn disable(&mut self) -> Result<(), String> {
        self.enabled = false;
        self.source = None;
        self.generation = self.generation.checked_add(1).ok_or("Read grant generation exhausted")?;
        Ok(())
    }

    pub fn catalogue(&self) -> Result<Value, String> {
        self.require_enabled()?;
        let tools = Tool::ALL.into_iter()
            .filter(|tool| *tool != Tool::EditorRead || self.source.is_some())
            .map(Tool::spec).collect::<Vec<_>>();
        Ok(json!({"tools":tools}))
    }

    pub fn prepare(&self, name: &str, arguments: &Value) -> Result<PreparedRead, String> {
        self.require_enabled()?;
        let tool = Tool::parse(name).ok_or("Unknown read-only tool")?;
        let object = arguments.as_object().ok_or("Tool arguments must be an object")?;
        let binding = if tool == Tool::EditorRead {
            if object.len() != 2 { return Err("Expected tab_id and revision".into()); }
            let requested = SourceBinding {
                tab_id: arguments["tab_id"].as_u64().filter(|id| *id > 0).ok_or("Invalid tab ID")?,
                revision: arguments["revision"].as_u64().ok_or("Invalid source revision")?,
            };
            if self.source != Some(requested) { return Err("Source not granted".into()); }
            Some(requested)
        } else {
            if !object.is_empty() { return Err("Unexpected tool arguments".into()); }
            None
        };
        Ok(PreparedRead { generation:self.generation, tool, binding })
    }

    /// Call synchronously on the UI thread using its current source binding and existing dispatcher.
    /// No source selection, mutation, filesystem or execution command is reachable.
    pub fn dispatch(&self, request: PreparedRead, active: SourceBinding,
                    mut invoke: impl FnMut(Command, Value) -> Result<Value, String>) -> Result<Value, String> {
        self.require_enabled()?;
        if request.generation != self.generation { return Err("Read grant changed".into()); }
        match request.tool {
            Tool::AppInfo => Ok(project_info(&invoke(Command::Info, json!({}))?)),
            Tool::ConnectionStatus => Ok(project_connection(&invoke(Command::Connection, json!({}))?)),
            Tool::EditorTabs => {
                if self.source != Some(active) { return Ok(json!({"active":null,"tabs":[]})); }
                let tabs = invoke(Command::Tabs, json!({}))?;
                if tabs["active"].as_u64() != Some(active.tab_id) { return Err("Active tab changed".into()); }
                let row = tabs["tabs"].as_array().and_then(|rows| {
                    let mut matches = rows.iter().filter(|row| row["id"].as_u64() == Some(active.tab_id));
                    let found = matches.next()?;
                    if matches.next().is_some() { None } else { Some(found) }
                }).ok_or("Granted tab missing or ambiguous")?;
                Ok(json!({"active":active.tab_id,"tabs":[{"id":active.tab_id,
                    "revision":active.revision,"name":string(&row["name"]),"dirty":boolean(&row["dirty"])}]}))
            }
            Tool::EditorRead => {
                if request.binding != Some(active) || self.source != Some(active) {
                    return Err("Granted source changed".into());
                }
                let snapshot = invoke(Command::Source, json!({}))?;
                if snapshot["revision"].as_u64() != Some(active.revision) {
                    return Err("Source changed during read".into());
                }
                let source = snapshot["source"].as_str().ok_or("Invalid source response")?;
                if source.len() > crate::mcp::MAX_SOURCE { return Err("Source exceeds read limit".into()); }
                Ok(json!({"tab_id":active.tab_id,"revision":active.revision,"source":source,
                    "dirty":boolean(&snapshot["dirty"])}))
            }
        }
    }

    fn require_enabled(&self) -> Result<(), String> {
        if self.enabled { Ok(()) } else { Err("Read access is disabled".into()) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool { AppInfo, EditorTabs, EditorRead, ConnectionStatus }

impl Tool {
    const ALL: [Self; 4] = [Self::AppInfo, Self::EditorTabs, Self::EditorRead, Self::ConnectionStatus];

    fn name(self) -> &'static str {
        match self {
            Self::AppInfo => "app_info",
            Self::EditorTabs => "editor_tabs",
            Self::EditorRead => "editor_read",
            Self::ConnectionStatus => "connection_status",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }

    fn spec(self) -> Value {
        let (description, properties, required) = match self {
            Self::AppInfo => ("Version and immutable build identity", json!({}), json!([])),
            Self::ConnectionStatus => ("Connection state and host version without private endpoint data", json!({}), json!([])),
            Self::EditorTabs => ("Only the explicitly granted active source revision", json!({}), json!([])),
            Self::EditorRead => ("Read the explicitly granted unchanged source revision",
                json!({"tab_id":{"type":"integer","minimum":1},"revision":{"type":"integer","minimum":0}}),
                json!(["tab_id","revision"])),
        };
        json!({"name":self.name(),"description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}})
    }
}

fn string(value: &Value) -> Value {
    value.as_str().map_or(Value::Null, |v| json!(v))
}

fn boolean(value: &Value) -> Value {
    value.as_bool().map_or(Value::Null, |v| json!(v))
}

fn project_info(info: &Value) -> Value {
    let identity = &info["build_identity"];
    json!({"name":string(&info["name"]),"version":string(&info["version"]),
        "revision":string(&info["revision"]),"native_runtime":boolean(&info["native_runtime"]),
        "build_identity":{"remote_commit":string(&identity["remote_commit"]),
            "forge":{"step":string(&identity["forge"]["step"]),
                "revision":string(&identity["forge"]["revision"]),
                "package_version":string(&identity["forge"]["package_version"])},
            "runtime":{"revision":string(&identity["runtime"]["revision"])},
            "solidcraft_target":string(&identity["solidcraft_target"])}})
}

fn project_connection(status: &Value) -> Value {
    let host = &status["host_build"];
    json!({"mode":string(&status["mode"]),"state":string(&status["state"]),
        "host_build":if host.is_object() {
            json!({"version":string(&host["version"]),"commit":string(&host["commit"])})
        } else { Value::Null }})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding() -> SourceBinding { SourceBinding {tab_id:1,revision:7} }

    #[test]
    fn disabled_and_mutating_tools_never_prepare() {
        let mut access = ReadAccess::default();
        assert!(access.catalogue().is_err());
        assert!(access.prepare("app_info", &json!({})).is_err());
        access.enable(None).unwrap();
        for name in ["run_model","build.start","editor_write","editor.set_source","workspace_open",
                     "connection.configure","model_parameters","run_status","ui.screenshot"] {
            assert!(access.prepare(name, &json!({})).is_err(), "{name}");
        }
        assert!(access.prepare("app_info", &json!({"secret":true})).is_err());
        assert!(access.prepare("editor_read", &json!({"tab_id":1,"revision":7})).is_err());
        let request = access.prepare("editor_tabs", &json!({})).unwrap();
        assert_eq!(access.dispatch(request,binding(),|_,_|panic!("No granted source")).unwrap(),
            json!({"active":null,"tabs":[]}));
    }

    #[test]
    fn revoke_or_regrant_invalidates_queued_read() {
        let mut access = ReadAccess::default();
        access.enable(Some(binding())).unwrap();
        let request = access.prepare("editor_read", &json!({"tab_id":1,"revision":7})).unwrap();
        access.disable().unwrap();
        access.enable(Some(binding())).unwrap();
        assert!(access.dispatch(request,binding(),|_,_|panic!("Stale grant dispatched")).is_err());
    }

    #[test]
    fn source_grant_refuses_switch_edit_and_malformed_arguments() {
        let mut access = ReadAccess::default();
        access.enable(Some(binding())).unwrap();
        for args in [json!({"tab_id":2,"revision":7}), json!({"tab_id":1,"revision":8}),
                     json!({"tab_id":0,"revision":7}), json!({"tab_id":1,"revision":7,"extra":true}),
                     json!({"tab_id":1,"revision":-1}), json!({"tab_id":1,"revision":"7"})] {
            assert!(access.prepare("editor_read",&args).is_err(), "{args}");
        }
        for active in [SourceBinding{tab_id:2,revision:7}, SourceBinding{tab_id:1,revision:8}] {
            let request = access.prepare("editor_read", &json!({"tab_id":1,"revision":7})).unwrap();
            assert!(access.dispatch(request,active,|_,_|panic!("Ungrant read dispatched")).is_err());
        }
        let request = access.prepare("editor_read", &json!({"tab_id":1,"revision":7})).unwrap();
        assert!(access.dispatch(request,binding(),|_,_|Ok(json!({"source":"private","revision":8}))).is_err());
    }

    #[test]
    fn projects_only_granted_active_tab_and_source() {
        let mut w = Workspace::default();
        w.set_source("private first",0,false).unwrap();
        w.new_tab().unwrap();
        w.set_source("shared second",w.revision(),false).unwrap();
        let active = SourceBinding::from_workspace(&w);
        let mut access = ReadAccess::default();
        access.enable(Some(active)).unwrap();
        let mut dispatch = |cmd, params| {
            assert_eq!(params,json!({}));
            match cmd {
                Command::Tabs => Ok(w.tab_list()),
                Command::Source => Ok(w.snapshot()),
                _ => panic!("Unexpected dispatcher command"),
            }
        };
        let request = access.prepare("editor_tabs",&json!({})).unwrap();
        let result = access.dispatch(request,active,&mut dispatch).unwrap();
        assert_eq!(result["tabs"].as_array().unwrap().len(),1);
        assert_eq!(result["tabs"][0]["id"],active.tab_id);
        let request = access.prepare("editor_read",&json!({"tab_id":active.tab_id,"revision":active.revision})).unwrap();
        let result = access.dispatch(request,active,&mut dispatch).unwrap();
        assert_eq!(result["source"],"shared second");
        assert!(!result.to_string().contains("private first"));
        assert!(result.get("path").is_none());
    }

    #[test]
    fn metadata_projection_does_not_expose_endpoints_or_unreviewed_fields() {
        let mut access = ReadAccess::default();
        access.enable(None).unwrap();
        let request = access.prepare("connection_status",&json!({})).unwrap();
        let result = access.dispatch(request,binding(),|cmd,_|{
            assert_eq!(cmd,Command::Connection);
            Ok(json!({"state":"connected","mode":"native","port":27878,
                "document":{"document_id":"secret"},"host_build":{"version":"0.53.0","commit":"abc","path":"private"}}))
        }).unwrap();
        assert_eq!(result,json!({"state":"connected","mode":"native","host_build":{"version":"0.53.0","commit":"abc"}}));
        let request = access.prepare("app_info",&json!({})).unwrap();
        let result = access.dispatch(request,binding(),|cmd,_|{
            assert_eq!(cmd,Command::Info);
            Ok(json!({"name":"Forge CAD Remote","instance":9,"build_identity":{"forge":{"step":"step0056","path":"private"}}}))
        }).unwrap();
        assert_eq!(result["build_identity"]["forge"]["step"],"step0056");
        assert!(!result.to_string().contains("private"));
        assert!(result.get("instance").is_none());
    }
}
