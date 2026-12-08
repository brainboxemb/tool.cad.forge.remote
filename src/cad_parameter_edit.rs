//! Apply numeric parameter edits to a private, reopened design only.
//! Never contacts a desktop session or publishes a file to a user document.
use crate::mcp::Session;
use crate::parameters::{Binding, Draft};
use serde_json::{Value, json};
use std::path::Path;

const MAX_DESIGN_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) fn run(cli: &str, workspace: &Path, request: &Value) -> Result<Value, String> {
    let identity = &request["binding"];
    let binding = Binding {
        source_tab: identity["source_tab"].as_u64().ok_or("Missing source tab")?,
        source_revision: identity["source_revision"].as_u64().ok_or("Missing source revision")?,
        document_id: identity["document_id"].as_str().ok_or("Missing design ID")?.into(),
        document_revision: identity["document_revision"].as_str().ok_or("Missing design revision")?.into(),
    };
    let mut draft = Draft::from_snapshot(binding.clone(), &request["parameters"])?;
    let changes = request["changes"].as_object().ok_or("Expected numeric parameter changes")?;
    for (name, value) in changes {
        draft.set_value(&binding, name, value.as_f64().ok_or("Expected numeric parameter value")?)?;
    }
    let arguments = draft.changes(&binding)?;
    let input = workspace.join("source.sc");
    let output = workspace.join("edited.sc");
    let meta = std::fs::symlink_metadata(&input).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_DESIGN_BYTES ||
        std::fs::symlink_metadata(&output).is_ok() {
        return Err("Invalid private parameter-edit workspace".into());
    }
    let mut session = Session::headless(cli, workspace)?;
    open(&mut session, &input)?;
    draft.verify_reopened(&rows(&mut session)?)?;
    let before = measure(&mut session)?;
    let changed = session.native_call("parameters.change", arguments)?;
    if !changed["errors"].as_array().is_some_and(Vec::is_empty) {
        return Err(format!("Parameter rebuild reported feature errors: {}", changed["errors"]));
    }
    let after_rows = rows(&mut session)?;
    draft.verify_edited(&after_rows)?;
    let after = measure(&mut session)?;
    if before["body_count"] != after["body_count"] {
        return Err("Parameter edit changed body count; not supported in this preview".into());
    }
    session.tool("save", json!({
        "path":output.to_str().ok_or("Non-UTF-8 edited design path")?, "overwrite":false
    }))?;
    drop(session);
    // Verify persisted geometry in a separate process, not merely the edit response.
    let verified = (|| {
        let mut reopened = Session::headless(cli, workspace)?;
        open(&mut reopened, &output)?;
        let persisted = rows(&mut reopened)?;
        draft.verify_edited(&persisted)?;
        if persisted != after_rows {
            return Err("Reopened edited parameter table differs".to_owned());
        }
        let measured = measure(&mut reopened)?;
        if measured != after {
            return Err("Reopened edited geometry differs".to_owned());
        }
        Ok(json!({"ok":true,"parameters":persisted,"measure":measured,"change":changed}))
    })();
    if verified.is_err() {
        let _ = std::fs::remove_file(&output);
    }
    verified
}

fn open(session: &mut Session, path: &Path) -> Result<(), String> {
    session.tool("open", json!({"path":path.to_str().ok_or("Non-UTF-8 design path")?}))?;
    Ok(())
}

fn rows(session: &mut Session) -> Result<Value, String> {
    let table = session.native_call("parameters.list", json!({"filter":"user"}))?;
    let rows = table["parameters"].as_array().ok_or("Invalid parameter table")?;
    if rows.iter().any(|r| !r.get("error").is_some_and(Value::is_null)) {
        return Err("Parameter table contains unresolved values".into());
    }
    Ok(table["parameters"].clone())
}

fn measure(session: &mut Session) -> Result<Value, String> {
    let result = session.native_call("inspect.measure", json!({}))?;
    let bodies = result["bodies"].as_array().ok_or("Invalid geometry measurement")?;
    if bodies.is_empty() || result["body_count"].as_u64() != Some(bodies.len() as u64) ||
        bodies.iter().any(|b| b["closed"] != true ||
            !b["volume_mm3"].as_f64().is_some_and(|v| v.is_finite() && v > 0.0)) {
        return Err("Edited design must contain valid closed solid bodies".into());
    }
    Ok(result)
}
