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
            Self::Mode => (json!({"mode":{"type":"string","enum":["native","plugin"]}}), json!(["mode"])),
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

#[cfg(test)]
mod tests {
    use super::*;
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
}
