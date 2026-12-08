//! Native execution: frozen Forge + embedded RustPython in a bounded child of this app.
//! Geometry is staged in a separate SolidCraft session and only a finished file is opened.
use crate::mcp::{self, Session, Token};
use crate::communication;
use crate::execution::BuildOutput;
use crate::parameters::Draft;
use crate::cad_publication::{canonical_workspace, check_token, publish_stage, MAX_EDIT_SNAPSHOT};
use forge_runtime::{Host, HostError, Request};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Stdio};
use std::sync::mpsc;
use std::time::Duration;

const MAX_REPLY: u64 = 1024 * 1024;
// RustPython's unoptimized native import frames exceed ordinary Rust test-thread stacks.
// Keep its native stack guard and Python recursion limit enabled.
const VM_STACK_BYTES: usize = 32 * 1024 * 1024;

pub fn connect(cli: &str, port: u16) -> Result<Token, String> {
    let mut session = Session::desktop(cli, port, None, &["execute", "open", "documents"])?;
    let host_build = session.app_build();
    let mut token = session.native_token()?;
    token.host_build = host_build;
    Ok(token)
}

pub fn build(cli: &str, port: u16, source: &str, expected: &Token) -> Result<BuildOutput, String> {
    if source.trim().is_empty() || source.len() > mcp::MAX_SOURCE {
        return Err("Source must contain 1–65536 UTF-8 bytes.".into());
    }
    let mut desktop = Session::desktop(cli, port, None, &["execute", "open", "documents"])?;
    check_token(&mut desktop, expected)?;
    drop(desktop);

    let stage = tempfile::Builder::new().prefix("forge-cad-remote-").tempdir().map_err(|e| e.to_string())?;
    let workspace = canonical_workspace(stage.path())?;
    let result = run_child(cli, source, &workspace)?;
    let output = workspace.join("model.sc");
    if !output.is_file() {
        return Err("Native worker did not produce a design file.".into());
    }
    publish_stage(cli, port, expected, stage, &workspace, &output, result, "build")
}

/// Read the bound desktop without invoking the interpreter.
pub fn refresh_parameters(cli:&str,port:u16,expected:&Token)->Result<crate::execution::ParameterRefresh,String>{
    crate::cad_publication::refresh_parameters(cli,port,expected)
}

pub fn edit_parameters(cli: &str, port: u16, expected: &Token, snapshot: &[u8],
                       draft: &Draft) -> Result<BuildOutput, String> {
    if draft.binding().document_id != expected.document_id ||
        draft.binding().document_revision != expected.revision ||
        snapshot.is_empty() || snapshot.len() as u64 > MAX_EDIT_SNAPSHOT {
        return Err("Invalid or stale generated design snapshot".into());
    }
    let mut desktop = Session::desktop(cli, port, None, &["execute", "open", "documents"])?;
    check_token(&mut desktop, expected)?;
    drop(desktop);
    let stage = tempfile::Builder::new().prefix("forge-parameter-edit-").tempdir().map_err(|e|e.to_string())?;
    let workspace = canonical_workspace(stage.path())?;
    std::fs::write(workspace.join("source.sc"), snapshot).map_err(|e|e.to_string())?;
    let mut request = draft.worker_request(draft.binding())?;
    request["cli"] = json!(cli);
    request["workspace"] = json!(workspace.to_str().ok_or("Non-UTF-8 workspace")?);
    let result = run_child_request(request)?;
    let output = workspace.join("edited.sc");
    if !output.is_file() { return Err("Parameter worker produced no edited design".into()); }
    let mut published = publish_stage(cli, port, expected, stage, &workspace, &output, result, "parameter_edit")?;
    if published.result["connection"].is_object() &&
        draft.verify_edited(&published.result["parameters"]).is_err() {
        // The new tab was already opened. Do not retry publication or retain a stale binding.
        published.result["connection"] = Value::Null;
        published.result["connection_warning"] = json!("Edited copy opened, but desktop parameter verification failed; reconnect.");
        published.snapshot = None;
    }
    Ok(published)
}

fn run_child(cli: &str, source: &str, workspace: &Path) -> Result<Value, String> {
    run_child_request(json!({"cli":cli,"source":source,
        "workspace":workspace.to_str().ok_or("Non-UTF-8 workspace")?}))
}

fn run_child_request(input: Value) -> Result<Value, String> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = crate::process::quiet_command(executable)
        .arg("--native-worker")
        .env_remove("FORGE_REMOTE_CONTROL_TOKEN")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|e| e.to_string())?;
    let sent = child.stdin.take().ok_or("Missing worker input").and_then(|mut pipe| {
        writeln!(pipe, "{input}").map_err(|_| "Cannot write worker input")
    });
    if let Err(e) = sent {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.into());
    }
    let output = child.stdout.take().ok_or("Missing worker stdout")?;
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let reply = output.take(MAX_REPLY + 1).read_to_end(&mut bytes).map(|_| bytes);
        let _ = tx.send(reply);
    });
    let bytes = match rx.recv_timeout(Duration::from_secs(120)) {
        Ok(Ok(bytes)) if bytes.len() as u64 <= MAX_REPLY => bytes,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Native worker timed out or produced invalid output. Nothing published.".into());
        }
    };
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("Native worker exited with {status}. Nothing published."));
    }
    let result: Value = serde_json::from_slice(&bytes).map_err(|e| format!("Invalid worker reply: {e}"))?;
    if let Some(lines) = result["communication"].as_array() {
        communication::record("Native staging trace (buffered; no parent request IDs)");
        for line in lines.iter().filter_map(Value::as_str) { communication::record(line); }
    }
    if result["ok"] != true {
        return Err(json!({"error":result["error"],"log":result["log"]}).to_string());
    }
    Ok(result["result"].clone())
}

pub fn worker_main() {
    let response = match read_worker_request(std::io::stdin().lock()) {
        Ok(input) => dispatch_worker(input, parameter_worker, build_worker),
        Err(error) => worker_reply(|| Err(error)),
    };
    println!("{response}");
}

/// The existing child protocol is shared, but saved-design edits are host
/// transactions. Only authored source execution needs the Python VM stack.
fn dispatch_worker(
    input: Value,
    edit: impl FnOnce(&Value) -> Result<Value, String>,
    build: impl FnOnce(&Value) -> Result<Value, String> + Send + 'static,
) -> Value {
    match input.get("operation") {
        Some(value) if value == "parameter_edit" => worker_reply(|| edit(&input)),
        None => dispatch_build(input, build),
        Some(value) if value == "build" => dispatch_build(input, build),
        _ => worker_reply(|| Err("Unsupported worker operation".into())),
    }
}

fn dispatch_build(
    input: Value,
    build: impl FnOnce(&Value) -> Result<Value, String> + Send + 'static,
) -> Value {
    match on_vm_stack(move || Ok(worker_reply(|| build(&input)))) {
        Ok(value) => value,
        Err(error) => json!({"ok":false,"error":error}),
    }
}

fn worker_reply(work: impl FnOnce() -> Result<Value, String>) -> Value {
    communication::begin();
    let result = work();
    let trace = communication::finish();
    match result {
        Ok(value) if value["ok"] == true => json!({"ok":true,"result":value,"communication":trace}),
        Ok(value) => json!({"ok":false,"error":value["diagnostic"],"log":value["log"],"communication":trace}),
        Err(error) => json!({"ok":false,"error":error,"communication":trace}),
    }
}

fn read_worker_request(input: impl Read) -> Result<Value, String> {
    let mut bytes = Vec::new();
    input.take(512 * 1024 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > 512 * 1024 { return Err("Worker input too large".into()); }
    let input: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if !input.is_object() { return Err("Expected worker request object".into()); }
    Ok(input)
}

fn worker_context(input: &Value) -> Result<(&str, PathBuf), String> {
    let cli = input["cli"].as_str().ok_or("Missing CLI")?;
    let workspace = canonical_workspace(Path::new(input["workspace"].as_str().ok_or("Missing workspace")?))?;
    Ok((cli, workspace))
}

fn parameter_worker(input: &Value) -> Result<Value, String> {
    let (cli, workspace) = worker_context(input)?;
    crate::cad_parameter_edit::run(cli, &workspace, input)
}

fn on_vm_stack(work: impl FnOnce() -> Result<Value, String> + Send + 'static) -> Result<Value, String> {
    std::thread::Builder::new()
        .name("forge-python-vm".into())
        .stack_size(VM_STACK_BYTES)
        .spawn(work)
        .map_err(|error| format!("Cannot start embedded interpreter: {error}"))?
        .join()
        .map_err(|_| "Embedded interpreter thread panicked".to_owned())?
}

fn build_worker(input: &Value) -> Result<Value, String> {
    let (cli, workspace) = worker_context(input)?;
    let source = input["source"].as_str().ok_or("Missing source")?;
    if source.trim().is_empty() || source.len() > mcp::MAX_SOURCE {
        return Err("Invalid source size".into());
    }
    let host = Rc::new(StagingHost { session: RefCell::new(Session::headless(cli, &workspace)?) });
    let request = Request { source, filename: "document://remote/model.py" };
    let result = forge_runtime::execute(&request, host.clone()).map_err(|error| error.0)?;
    if result["ok"] != true { return Ok(result); }
    let path = workspace.join("model.sc");
    host.session.borrow_mut().tool("save", json!({
        "path":path.to_str().ok_or("Non-UTF-8 output path")?, "overwrite":false
    }))?;
    Ok(result)
}

struct StagingHost {
    session: RefCell<Session>,
}

impl Host for StagingHost {
    fn call(&self, name: &str, params: Value) -> Result<Value, HostError> {
        if !allowed_command(name) || (name == "view.pick" && !allowed_ray_pick(&params)) {
            return Err(HostError::PermissionDenied(format!("Unsupported staging command {name}")));
        }
        let mut session = self.session.try_borrow_mut()
            .map_err(|_| HostError::CommandFailed("Staging session already in use".into()))?;
        session.native_call(name, params).map_err(HostError::CommandFailed)
    }
}

fn allowed_command(name: &str) -> bool {
    // Only the isolated staging session is accessible to Python. It does not own the desktop.
    (matches!(name, "view.pick" | "plastic.boss") || ["solid.", "sketch.", "parameters.", "component.", "occurrence.", "model.", "inspect.", "timeline."]
        .iter().any(|prefix| name.starts_with(prefix)))
        && !matches!(name, "parameters.export" | "parameters.import" | "timeline.export_script"
            | "component.insert_design" | "component.relink" | "component.update_links" | "component.replace_with_link")
}

fn allowed_ray_pick(params: &Value) -> bool {
    // Step0056 absolute hole entry needs only read-only world rays on named staged bodies.
    // No camera, pixel, point-cloud or other view commands are exposed.
    let Some(object) = params.as_object() else { return false; };
    if object.keys().any(|key| !matches!(key.as_str(), "rays" | "bodies" | "clouds"))
        || params["clouds"] != false {
        return false;
    }
    let Some(bodies) = params["bodies"].as_array() else { return false; };
    let Some(rays) = params["rays"].as_array() else { return false; };
    !bodies.is_empty() && bodies.iter().all(|body| body.as_str().is_some_and(|s| !s.is_empty()))
        && !rays.is_empty() && rays.len() <= 1024 && rays.iter().all(|ray| {
            let triple = |key| ray[key].as_array().is_some_and(|v| v.len() == 3 &&
                v.iter().all(|n| n.as_f64().is_some_and(f64::is_finite)));
            ray.as_object().is_some_and(|o| o.len() == 2) && triple("origin") && triple("dir")
                && ray["dir"].as_array().is_some_and(|v| v.iter().any(|n| n.as_f64().is_some_and(|x| x != 0.0)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_edit_dispatch_does_not_enter_python_vm_thread() {
        let caller = std::thread::current().id();
        let reply = dispatch_worker(json!({"operation":"parameter_edit"}), |request| {
            assert_eq!(std::thread::current().id(), caller);
            assert_eq!(request["operation"], "parameter_edit");
            communication::record("host edit");
            Ok(json!({"ok":true}))
        }, |_| panic!("Parameter edit must not invoke the Python path"));
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["communication"], json!(["host edit"]));
    }

    #[test]
    fn source_dispatch_uses_vm_thread_and_preserves_diagnostics() {
        for input in [json!({}), json!({"operation":"build"})] {
            let caller = std::thread::current().id();
            let reply = dispatch_worker(input, |_| panic!("Unexpected edit"), move |_| {
                assert_ne!(std::thread::current().id(), caller);
                assert_eq!(std::thread::current().name(), Some("forge-python-vm"));
                communication::record("source execution");
                Ok(json!({"ok":false,"diagnostic":{"code":"MODEL_SYNTAX_ERROR"},"log":{"text":"source log"}}))
            });
            assert_eq!(reply["ok"], false);
            assert_eq!(reply["error"]["code"], "MODEL_SYNTAX_ERROR");
            assert_eq!(reply["log"]["text"], "source log");
            assert_eq!(reply["communication"], json!(["source execution"]));
        }
    }

    #[test]
    fn invalid_worker_requests_do_not_start_either_path() {
        for operation in [json!("unknown"), json!(null), json!(1), json!({})] {
            let reply = dispatch_worker(json!({"operation":operation}),
                |_| panic!("Unexpected edit"), |_| panic!("Unexpected build"));
            assert_eq!(reply["ok"], false);
            assert_eq!(reply["error"], "Unsupported worker operation");
        }
        for input in [b"not json".as_slice(), b"[]", b"null"] {
            assert!(read_worker_request(input).is_err());
        }
        assert!(read_worker_request(std::io::repeat(b' ').take(512 * 1024 + 1)).is_err());
        assert_eq!(read_worker_request(b"{}".as_slice()).unwrap(), json!({}));
    }

    #[test]
    fn staging_adapter_policy() {
        for name in ["solid.box", "sketch.create", "parameters.change", "inspect.measure", "view.pick", "plastic.boss"] {
            assert!(allowed_command(name), "{name}");
        }
        for name in ["document.revision", "app.info", "save", "open", "plugin.install",
                     "parameters.export", "component.insert_design", "timeline.export_script", "view.set", "view.screenshot", "view.other", "plastic.other", "plastic.export"] {
            assert!(!allowed_command(name), "{name}");
        }
    }

    #[test]
    fn staging_pick_accepts_only_named_body_world_rays() {
        let good = json!({"bodies":["Body1"],"clouds":false,
            "rays":[{"origin":[25.0,-15.0,0.001],"dir":[0.0,0.0,-1.0]}]});
        assert!(allowed_ray_pick(&good));
        for (key, value) in [("pixels", json!([[1,2]])), ("clouds", json!(true)),
            ("bodies", json!([])), ("rays", json!([])), ("all", json!(true)),
            ("rays", json!([{"origin":[0,0,0],"dir":[0,0,0]}]))] {
            let mut bad = good.clone();
            bad[key] = value;
            assert!(!allowed_ray_pick(&bad), "{bad}");
        }
    }

    #[test]
    fn actual_shared_runtime_compiles_source() {
        let result = on_vm_stack(|| {
            forge_runtime::compile(&Request {
                source:"from cbpf import Box\nprint('café')\nwidth_mm=20\nmodel=Box(width_mm,10,5)\n",
                filename:"document://remote/model.py",
            }).map_err(|error| error.0)
        }).unwrap();
        assert_eq!(result["ok"], true, "{result}");
        assert!(result["log"]["text"].as_str().unwrap().contains("café"));
        assert!(result["ir"]["parameters"].as_array().unwrap().iter().any(|p| p["name"] == "width_mm"));
    }

    #[test]
    fn shared_runtime_preserves_structured_diagnostics() {
        let cases = [
            ("from cbpf import Box\nmodel = Box(\n", "MODEL_SYNTAX_ERROR", 2),
            ("from cbpf import MissingSymbol\n", "API_SYMBOL_UNAVAILABLE", 1),
            ("raise RuntimeError('failed')\n", "MODEL_EXECUTION_ERROR", 1),
            ("from cbpf import Box\nmodel = Box(0,2,3)\n", "INVALID_DIMENSION", 2),
            ("from cbpf import Box\nwidth_mm=60\nwidth_mm=40\nmodel=Box(width_mm,40,10)\n", "PARAMETER_REASSIGNMENT", 3),
        ];
        for (source, code, line) in cases {
            let result = on_vm_stack(move || forge_runtime::compile(&Request {
                source,filename:"document://remote/model.py"
            }).map_err(|error| error.0)).unwrap();
            assert_eq!(result["ok"], false, "{result}");
            assert_eq!(result["diagnostic"]["code"], code, "{result}");
            assert_eq!(result["diagnostic"]["location"]["path"], "document://remote/model.py", "{result}");
            assert_eq!(result["diagnostic"]["location"]["line"], line, "{result}");
        }
    }
}
