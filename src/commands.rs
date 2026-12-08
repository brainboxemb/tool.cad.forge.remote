//! Shared command catalogue. Both egui actions and JSON-RPC requests use these identifiers.
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Info, Commands, Source, SetSource, Open, SaveAs, New, Save, Tabs, SelectTab, CloseTab, Connect, Connection, Build, BuildStatus, Theme, Configure, UiState, Mode, Screenshot, ScreenshotStatus,
}

impl Command {
    pub const ALL: [Self; 21] = [
        Self::Info, Self::Commands, Self::Source, Self::SetSource, Self::Open, Self::SaveAs, Self::New, Self::Save, Self::Tabs, Self::SelectTab, Self::CloseTab,
        Self::Connect, Self::Connection, Self::Build, Self::BuildStatus, Self::Theme, Self::Configure, Self::UiState, Self::Mode, Self::Screenshot, Self::ScreenshotStatus,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Info => "app.info",
            Self::Commands => "app.commands",
            Self::Source => "editor.get_source",
            Self::SetSource => "editor.set_source",
            Self::Open => "editor.open",
            Self::SaveAs => "editor.save_as",
            Self::New => "editor.new",
            Self::Save => "editor.save",
            Self::Tabs => "editor.tabs",
            Self::SelectTab => "editor.select_tab",
            Self::CloseTab => "editor.close_tab",
            Self::Connect => "connection.connect",
            Self::Connection => "connection.status",
            Self::Build => "build.start",
            Self::BuildStatus => "build.status",
            Self::Theme => "ui.set_theme",
            Self::Configure => "connection.configure",
            Self::UiState => "ui.state",
            Self::Mode => "execution.set_mode",
            Self::Screenshot => "ui.screenshot",
            Self::ScreenshotStatus => "ui.screenshot_status",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open…",
            Self::SaveAs => "Save As…",
            Self::New => "New",
            Self::Save => "Save",
            Self::Connect => "Connect",
            Self::Build => "Run",
            Self::Theme => "Theme",
            _ => self.id(),
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }

    pub fn file_io(self) -> bool {
        matches!(self, Self::Open | Self::Save | Self::SaveAs)
    }

    // Executable configuration is local-only; remote file commands also require a workspace grant.
    pub fn remote(self) -> bool {
        !matches!(self, Self::Configure | Self::Save)
    }

    pub fn schema(self) -> Value {
        let (properties, required) = match self {
            Self::SetSource => (json!({
                "source":{"type":"string"},
                "expected_revision":{"type":"integer","minimum":0},
                "replace_dirty":{"type":"boolean"}
            }), json!(["source","expected_revision","replace_dirty"])),
            Self::SelectTab | Self::CloseTab => (json!({"id":{"type":"integer","minimum":1}}), json!(["id"])),
            Self::Open | Self::SaveAs => (json!({"path":{"type":"string"}}), json!(["path"])),
            Self::ScreenshotStatus => (json!({"capture_id":{"type":"integer","minimum":1}}), json!(["capture_id"])),
            Self::Theme => (json!({"dark":{"type":"boolean"}}), json!(["dark"])),
            Self::Mode => (json!({"mode":{"type":"string","enum":crate::execution::Mode::choices().iter().map(|mode|mode.name()).collect::<Vec<_>>()}}), json!(["mode"])),
            Self::Configure => (json!({"cli":{"type":"string"},"port":{"type":"integer","minimum":1,"maximum":65535}}), json!(["cli","port"])),
            _ => (json!({}), json!([])),
        };
        json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
    }

    pub fn validate(self, params: &Value) -> Result<(), String> {
        let object = params.as_object().ok_or("Parameters must be an object")?;
        let schema = self.schema();
        let properties = schema["properties"].as_object().expect("static schema");
        if object.len() != properties.len() {
            return Err("Missing or unexpected parameters".into());
        }
        for (key, value) in object {
            let rule = properties.get(key).ok_or("Unexpected parameter")?;
            let valid = match rule["type"].as_str() {
                Some("string") => value.is_string() && rule.get("enum").and_then(Value::as_array).is_none_or(|values| values.contains(value)),
                Some("integer") => value.as_u64().is_some_and(|n| {
                    n >= rule["minimum"].as_u64().unwrap_or(0) && n <= rule["maximum"].as_u64().unwrap_or(u64::MAX)
                }),
                Some("boolean") => value.is_boolean(),
                _ => false,
            };
            if !valid { return Err(format!("Invalid parameter: {key}")); }
        }
        Ok(())
    }
}

/// Snapshot of owner state for command availability. The caller still enforces
/// schema validation and dispatch authorization against the current state.
#[derive(Clone, Copy, Debug, Default)]
pub struct Availability {
    pub execution_busy: bool,
    /// A shared Runtime is leased by a dispatched validation, not a pending edit.
    pub shared_runtime_busy: bool,
    pub file_busy: bool,
    pub close_prompt: bool,
    pub close_approved: bool,
    pub pending_run_confirm: bool,
    pub parameter_draft_dirty: bool,
    pub connected: bool,
    pub can_build: bool,
    pub capture_busy: bool,
    pub workspace_granted: bool,
}

impl Availability {
    /// Explain the same owner guards used by source editing and model authoring.
    pub fn source_block_reason(&self)->Option<&'static str>{
        if self.close_prompt||self.close_approved{Some("Finish or cancel the close confirmation.")}
        else if self.pending_run_confirm{Some("Finish or cancel the Run confirmation.")}
        else if self.execution_busy{Some("CAD operation in progress. Wait for its result.")}
        else if self.file_busy{Some("File or project operation in progress. Wait for its result.")}
        else if self.parameter_draft_dirty{Some("Unapplied parameter changes. Open Parameters and Apply or Revert pending.")}
        else{None}
    }

    pub fn connect_block_reason(&self)->Option<&'static str>{
        self.source_block_reason().or(if self.shared_runtime_busy{
            Some("Model validation is using the shared Runtime. Wait for validation to finish.")
        }else{None})
    }

    pub fn enabled(&self, command: Command) -> bool {
        let idle = !self.execution_busy && !self.file_busy && !self.close_prompt && !self.close_approved && !self.pending_run_confirm;
        match command {
            Command::Open | Command::New | Command::SelectTab | Command::CloseTab | Command::SetSource | Command::Configure | Command::Mode => self.source_block_reason().is_none(),
            Command::Connect => self.connect_block_reason().is_none(),
            Command::Save | Command::SaveAs => idle,
            Command::Build => idle && !self.parameter_draft_dirty && !self.shared_runtime_busy && self.connected && self.can_build,
            Command::Screenshot => !self.capture_busy,
            _ => true,
        }
    }

    /// The local Run button may initiate explicit confirmation of a dirty draft.
    /// This does not grant direct or remote build authorization.
    pub fn local_enabled(&self, command: Command) -> bool {
        if self.pending_run_confirm { return false; }
        if command == Command::Build {
            !self.execution_busy && !self.shared_runtime_busy && !self.file_busy && !self.close_prompt && !self.close_approved && self.connected && self.can_build
        } else {
            self.enabled(command)
        }
    }

    pub fn remote_enabled(&self, command: Command) -> bool {
        command.remote() && (!matches!(command, Command::Open | Command::SaveAs) || self.workspace_granted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_and_connect_block_reasons_match_owner_guards(){
        let ready=Availability::default();
        for state in [
            ready,
            Availability{parameter_draft_dirty:true,..ready},
            Availability{execution_busy:true,..ready},
            Availability{file_busy:true,..ready},
            Availability{close_prompt:true,..ready},
            Availability{close_approved:true,..ready},
            Availability{pending_run_confirm:true,..ready},
            Availability{shared_runtime_busy:true,..ready},
        ]{
            assert_eq!(state.enabled(Command::SetSource),state.source_block_reason().is_none());
            assert_eq!(state.enabled(Command::Connect),state.connect_block_reason().is_none());
        }
        let dirty=Availability{parameter_draft_dirty:true,..ready};
        assert!(dirty.source_block_reason().unwrap().contains("Apply or Revert pending"));
        let validation=Availability{shared_runtime_busy:true,..ready};
        assert!(validation.source_block_reason().is_none());
        assert!(validation.connect_block_reason().unwrap().contains("validation"));
    }

    #[test]
    fn stable_unique_ids_and_strict_schema() {
        for c in Command::ALL {
            assert_eq!(Command::parse(c.id()), Some(c));
        }
        let count = Command::ALL.into_iter().map(Command::id).collect::<std::collections::BTreeSet<_>>().len();
        assert_eq!(count, Command::ALL.len());
        assert!(Command::Build.validate(&json!({"source":"bad"})).is_err());
        assert!(Command::SetSource.validate(&json!({"source":"x","expected_revision":0,"replace_dirty":true})).is_ok());
        assert!(Command::SetSource.validate(&json!({"source":"x","expected_revision":-1,"replace_dirty":true})).is_err());
        assert!(!Command::Configure.remote());
        assert!(Command::Open.remote());
        assert!(Command::Open.validate(&json!({})).is_err());
    }

    #[test]
    fn run_confirmation_does_not_grant_direct_or_remote_execution() {
        let ready = Availability { connected: true, can_build: true, ..Default::default() };
        assert!(ready.enabled(Command::Build));
        let dirty = Availability { parameter_draft_dirty: true, ..ready };
        assert!(!dirty.enabled(Command::Build));
        assert!(dirty.local_enabled(Command::Build));
        assert!(!dirty.enabled(Command::SetSource));
        assert!(dirty.enabled(Command::Save));
        let pending = Availability { pending_run_confirm: true, ..dirty };
        assert!(!pending.enabled(Command::Build));
        for command in Command::ALL { assert!(!pending.local_enabled(command)); }
        for blocked in [
            Availability { execution_busy: true, ..ready },
            Availability { file_busy: true, ..ready },
            Availability { close_prompt: true, ..ready },
            Availability { close_approved: true, ..ready },
            Availability { connected: false, ..ready },
            Availability { can_build: false, ..ready },
        ] {
            assert!(!blocked.enabled(Command::Build));
            assert!(!blocked.local_enabled(Command::Build));
        }
    }

    #[test]
    fn shared_runtime_validation_blocks_connect_and_run_without_blocking_edits() {
        let ready = Availability { connected: true, can_build: true, ..Default::default() };
        let leased = Availability { shared_runtime_busy: true, ..ready };
        for command in [Command::Connect, Command::Build] {
            assert!(!leased.enabled(command));
            assert!(!leased.local_enabled(command));
        }
        for command in [Command::Open, Command::New, Command::SetSource, Command::Save,
            Command::Mode, Command::Configure, Command::Screenshot, Command::Source] {
            assert!(leased.enabled(command), "{command:?}");
            assert!(leased.local_enabled(command));
        }
        // Dirty-draft confirmation must not bypass the engine reservation.
        let dirty = Availability { parameter_draft_dirty: true, ..leased };
        assert!(!dirty.local_enabled(Command::Build));
        assert!(ready.local_enabled(Command::Build));
        assert!(ready.enabled(Command::Connect));
    }

    #[test]
    fn remote_file_grants_and_screenshot_state_remain_independent() {
        let ungranted = Availability::default();
        for command in [Command::Configure, Command::Save, Command::Open, Command::SaveAs] {
            assert!(!ungranted.remote_enabled(command));
        }
        let granted = Availability { workspace_granted: true, ..ungranted };
        assert!(granted.remote_enabled(Command::Open));
        assert!(granted.remote_enabled(Command::SaveAs));
        assert!(!granted.remote_enabled(Command::Configure));
        assert!(!granted.remote_enabled(Command::Save));
        assert!(granted.remote_enabled(Command::Source));
        assert!(!granted.enabled(Command::Build));
        let capture = Availability { capture_busy: true, ..granted };
        assert!(!capture.enabled(Command::Screenshot));
        assert!(capture.enabled(Command::ScreenshotStatus));
        let busy = Availability { execution_busy: true, ..granted };
        assert!(!busy.enabled(Command::New));
        assert!(!busy.enabled(Command::SaveAs));
        assert!(busy.enabled(Command::Screenshot));
        assert!(busy.enabled(Command::Source));
        let file_busy = Availability { file_busy:true, ..granted };
        for command in [Command::New,Command::Open,Command::SaveAs,Command::Save,Command::SetSource,Command::Connect,Command::Build] {
            assert!(!file_busy.enabled(command));
            assert!(!file_busy.local_enabled(command));
        }
        assert!(file_busy.enabled(Command::Source));
        assert!(file_busy.enabled(Command::Screenshot));
    }
}
