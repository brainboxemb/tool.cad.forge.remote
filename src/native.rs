//! Native execution: frozen Forge + embedded RustPython in a bounded child of this app.
//! Geometry is staged in a separate SolidCraft session and only a finished file is opened.
use crate::mcp::{self, Session, Token};
use crate::communication;
use crate::execution::BuildOutput;
use crate::parameters::Draft;
use std::sync::Arc;
use forge_runtime::{Host, HostError, Request};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Stdio};
use std::sync::mpsc;
use std::time::{Duration,Instant};

mod parameter_stage;

const MAX_REPLY: u64 = 1024 * 1024;
const MAX_EDIT_SNAPSHOT: u64 = 16 * 1024 * 1024;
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

fn publish_stage(cli: &str, port: u16, expected: &Token, stage: tempfile::TempDir,
                 workspace: &Path, output: &Path, result: Value, operation: &str)
                 -> Result<BuildOutput, String> {
    // Capture before the desktop opens the file; never use a mutable path for a later edit.
    let snapshot = capture_snapshot(output);
    let mut desktop = Session::desktop(cli, port, Some(workspace), &["execute", "open", "documents"])?;
    check_token(&mut desktop, expected)?;
    // From here the desktop may have opened the file even if its reply is lost. Keep it.
    let _retained_directory = stage.keep();
    let path = output.to_str().ok_or("Non-UTF-8 generated design path")?;
    let opened = desktop.tool("open", json!({"path":path,"new_tab":true}))
        .map_err(|e| format!("Build staged at {path}, but desktop open failed or outcome is unknown: {e}"))?;
    // Publication already succeeded. An observation failure must not turn it into
    // a failed/retried build. Only retain a connection to a newly observed tab.
    let mut reply = json!({"mode":"native","operation":operation,"design_path":path,"build":result,"desktop_open":opened});
    match desktop.native_token() {
        Ok(current) if current.document_id != expected.document_id && published_tab(&mut desktop, &current, path) => {
            let parameters = desktop.native_call("parameters.list", json!({"filter":"user"}));
            let table = desktop.native_call("parameters.list", json!({"filter":"all"}));
            let host_build = desktop.app_build().map(|value| value.as_json());
            match desktop.native_token() {
                Ok(confirmed) if confirmed.document_id == current.document_id && confirmed.revision == current.revision => {
                    reply["connection"] = json!({"document_id": confirmed.document_id,
                        "revision": confirmed.revision.parse::<u64>().expect("native revision is numeric"),
                        "host_build": host_build});
                    if let Ok(value) = table {
                        if crate::parameters::table::Table::from_snapshot(&value["parameters"]).is_ok() {
                            reply["parameter_table"] = value["parameters"].clone();
                        }
                    }
                    match parameters {
                        Ok(value) if value["parameters"].is_array() => reply["parameters"] = value["parameters"].clone(),
                        Ok(_) => reply["parameter_warning"] = json!("Unexpected parameter response"),
                        Err(error) => reply["parameter_warning"] = json!(error),
                    }
                }
                _ => reply["connection_warning"] = json!("Desktop changed after publication; reconnect before next Run."),
            }
        }
        _ => reply["connection_warning"] = json!("Published design, but could not verify new active tab; reconnect."),
    }
    let snapshot = if reply["connection"].is_object() && reply["parameters"].is_array() { snapshot } else { None };
    Ok(BuildOutput { result: reply, snapshot })
}

fn capture_snapshot(path: &Path) -> Option<Arc<[u8]>> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_EDIT_SNAPSHOT + 1).read_to_end(&mut bytes).ok()?;
    (!bytes.is_empty() && bytes.len() as u64 <= MAX_EDIT_SNAPSHOT).then(||Arc::from(bytes))
}

// Bind the refreshed token to the exact staged file, not just any other active tab.
fn published_tab(session: &mut Session, token: &Token, path: &str) -> bool {
    let Ok(list) = session.native_call("document.list", json!({})) else { return false; };
    active_tab_matches(&list, token, path)
}

fn active_tab_matches(list: &Value, token: &Token, path: &str) -> bool {
    list["active_document_id"] == token.document_id &&
        list["documents"].as_array().is_some_and(|rows| rows.iter().any(|row|
            row["document_id"] == token.document_id && row["active"] == true &&
            row["path"].as_str().is_some_and(|reported| Path::new(reported) == Path::new(path))))
}

/// Resolve the existing directory itself, never a not-yet-created output file.
/// SolidCraft rejects DOS short names and Windows device namespaces in agent paths.
/// Canonicalize first (expands aliases), then express a local disk path in ordinary syntax.
/// This does not bypass SolidCraft's path authorization or add any other allowed directory.
fn canonical_workspace(path: &Path) -> Result<PathBuf, String> {
    let resolved = path.canonicalize().map_err(|e| format!("Cannot resolve staging workspace: {e}"))?;
    if !resolved.is_dir() {
        return Err("Staging workspace is not a directory.".into());
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let prefix = match resolved.components().next() {
            Some(Component::Prefix(prefix)) => prefix.kind(),
            _ => return Err("Staging workspace has no Windows drive.".into()),
        };
        match prefix {
            Prefix::VerbatimDisk(_) => {
                let text = resolved.to_str().ok_or("Non-UTF-8 workspace")?;
                let ordinary = text.strip_prefix(r"\\?\").ok_or("Invalid canonical drive path")?;
                return Ok(PathBuf::from(ordinary));
            }
            Prefix::Disk(_) => return Ok(resolved),
            _ => return Err("Native staging requires a local Windows drive.".into()),
        }
    }
    #[cfg(not(windows))]
    Ok(resolved)
}

fn check_token(session: &mut Session, expected: &Token) -> Result<(), String> {
    let actual = session.native_token()?;
    if actual.document_id != expected.document_id || actual.revision != expected.revision {
        return Err("Desktop design changed; reconnect before building. No design replaced.".into());
    }
    Ok(())
}

fn run_child(cli: &str, source: &str, workspace: &Path) -> Result<Value, String> {
    run_child_request(json!({"cli":cli,"source":source,
        "workspace":workspace.to_str().ok_or("Non-UTF-8 workspace")?}))
}

fn run_child_request(input: Value) -> Result<Value, String> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = crate::process::quiet_command(executable)
        .arg("--native-worker").arg("--stream-communication")
        .env_remove("FORGE_REMOTE_CONTROL_TOKEN")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| e.to_string())?;
    let sent = child.stdin.take().ok_or("Missing worker input").and_then(|mut pipe| {
        writeln!(pipe, "{input}").map_err(|_| "Cannot write worker input")
    });
    if let Err(e) = sent {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.into());
    }
    let result=match receive_child(&mut child,Instant::now()+Duration::from_secs(120)){
        Ok(value)=>value,
        Err(error)=>{
            let _=child.kill();
            let _=child.wait();
            return Err(format!("{error}. Nothing published."));
        }
    };
    if result["ok"] != true {
        return Err(json!({"error":result["error"],"log":result["log"]}).to_string());
    }
    Ok(result["result"].clone())
}

enum ChildEvent {
    Trace(Vec<u8>),
    TraceEnd,
    Result(Vec<u8>),
    Invalid,
}

/// Each pipe has its own drain. Only the CAD worker consumes the events.
fn drain_trace(input:impl Read,sender:mpsc::SyncSender<ChildEvent>){
    let mut reader=BufReader::new(input);
    loop{
        let mut line=Vec::new();
        let event=match reader.by_ref().take(communication::child_stream::MAX_FRAME+1).read_until(b'\n',&mut line){
            Ok(0)=>ChildEvent::TraceEnd,
            Ok(_) if line.len() as u64<=communication::child_stream::MAX_FRAME&&line.last()==Some(&b'\n')=>{
                line.pop();ChildEvent::Trace(line)
            }
            _=>ChildEvent::Invalid,
        };
        let finished=matches!(event,ChildEvent::TraceEnd|ChildEvent::Invalid);
        if sender.send(event).is_err()||finished{return;}
    }
}

fn collect_child(rx:&mpsc::Receiver<ChildEvent>,deadline:Instant)->Result<Value,String>{
    let mut trace=communication::child_stream::Import::default();
    let mut ended=false;
    let mut result=None;
    while !ended||result.is_none(){
        let remaining=deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero(){return Err("Native worker timed out".into());}
        match rx.recv_timeout(remaining).map_err(|_|"Native worker timed out or stream ended unexpectedly")?{
            ChildEvent::Trace(bytes) if !ended=>trace.frame(&bytes)?,
            ChildEvent::TraceEnd if !ended=>ended=true,
            ChildEvent::Result(bytes) if result.is_none()=>{
                result=Some(serde_json::from_slice::<Value>(&bytes).map_err(|_|"Invalid native worker reply")?);
            }
            _=>return Err("Invalid native worker stream".into()),
        }
    }
    let value=result.expect("result received");
    if !value.is_object()||!value["ok"].is_boolean(){return Err("Invalid native worker result".into());}
    Ok(value)
}

fn receive_child(child:&mut std::process::Child,deadline:Instant)->Result<Value,String>{
    let output=child.stdout.take().ok_or("Missing worker stdout")?;
    let trace=child.stderr.take().ok_or("Missing worker trace pipe")?;
    let (tx,rx)=mpsc::sync_channel(64);
    let trace_tx=tx.clone();
    std::thread::Builder::new().name("native-trace-reader".into()).spawn(move||drain_trace(trace,trace_tx))
        .map_err(|_|"Cannot start native trace reader")?;
    std::thread::Builder::new().name("native-result-reader".into()).spawn(move||{
        let mut bytes=Vec::new();
        let result=output.take(MAX_REPLY+1).read_to_end(&mut bytes);
        let event=if result.is_ok()&&bytes.len() as u64<=MAX_REPLY{ChildEvent::Result(bytes)}else{ChildEvent::Invalid};
        let _=tx.send(event);
    }).map_err(|_|"Cannot start native result reader")?;
    let value=collect_child(&rx,deadline)?;
    // EOF alone does not establish a successful exit. Never wait indefinitely.
    loop{
        if let Some(status)=child.try_wait().map_err(|e|e.to_string())?{
            if !status.success(){return Err(format!("Native worker exited with {status}"));}
            return Ok(value);
        }
        let remaining=deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero(){return Err("Native worker timed out after stream completion".into());}
        std::thread::sleep(remaining.min(Duration::from_millis(10)));
    }
}

pub fn worker_main() {
    let streaming=std::env::args().skip(1).any(|arg|arg=="--stream-communication");
    let result = on_vm_stack(move|| {
        if streaming{communication::begin_stream(communication::child_stream::write_row);}
        else{communication::begin();}
        let result = worker();
        let trace = communication::finish();
        Ok(match result {
            Ok(value) if value["ok"] == true => json!({"ok":true,"result":value,"communication":trace}),
            Ok(value) => json!({"ok":false,"error":value["diagnostic"],"log":value["log"],"communication":trace}),
            Err(error) => json!({"ok":false,"error":error,"communication":trace}),
        })
    });
    let response = match result {
        Ok(value) => value,
        Err(error) => json!({"ok":false,"error":error}),
    };
    println!("{response}");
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

fn worker() -> Result<Value, String> {
    let mut bytes = Vec::new();
    std::io::stdin().take(512 * 1024 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > 512 * 1024 { return Err("Worker input too large".into()); }
    let input: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let cli = input["cli"].as_str().ok_or("Missing CLI")?;
    let workspace = canonical_workspace(Path::new(input["workspace"].as_str().ok_or("Missing workspace")?))?;
    match input.get("operation").and_then(Value::as_str) {
        Some("parameter_edit") => return parameter_stage::run(cli, &workspace, &input),
        None | Some("build") => {}
        _ => return Err("Unsupported worker operation".into()),
    }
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
    (name == "view.pick" || ["solid.", "sketch.", "parameters.", "component.", "occurrence.", "model.", "inspect.", "timeline."]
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
    fn child_trace_is_visible_before_terminal_reply(){
        let (tx,rx)=mpsc::sync_channel(4);
        let live=communication::LiveTrace::default();
        let observer=live.clone();
        let collector=std::thread::spawn(move||{
            communication::begin_live(live);
            let result=collect_child(&rx,Instant::now()+Duration::from_secs(5));
            (result,communication::finish_snapshot())
        });
        let frame=json!({"version":1,"scope":"Staging","session":1,"id":1,
            "direction":"TX attempt","operation":"tools/list","status":"pending","duration_ms":null});
        tx.send(ChildEvent::Trace(serde_json::to_vec(&frame).unwrap())).unwrap();
        let deadline=Instant::now()+Duration::from_secs(2);
        loop{
            if observer.rows_snapshot().is_some_and(|s|s.rows.iter().any(|r|r.status=="pending")){break;}
            assert!(Instant::now()<deadline,"trace not published before result");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!collector.is_finished());
        let mut reply=frame;
        reply["direction"]=json!("RX result");reply["status"]=json!("ok");reply["duration_ms"]=json!(7);
        tx.send(ChildEvent::Trace(serde_json::to_vec(&reply).unwrap())).unwrap();
        tx.send(ChildEvent::TraceEnd).unwrap();
        tx.send(ChildEvent::Result(br#"{"ok":true,"communication":["legacy"]}"#.to_vec())).unwrap();
        let (result,snapshot)=collector.join().unwrap();
        assert_eq!(result.unwrap()["ok"],true);
        assert_eq!(snapshot.rows.len(),2);
        assert_eq!(snapshot.rows[0].link,snapshot.rows[1].link);
        assert_eq!(snapshot.rows[1].status,"ok");
    }

    #[test]
    fn incomplete_or_malformed_child_stream_cannot_publish(){
        let (tx,rx)=mpsc::sync_channel(4);
        tx.send(ChildEvent::Trace(b"invalid".to_vec())).unwrap();
        assert!(collect_child(&rx,Instant::now()+Duration::from_secs(1)).is_err());
        let (tx,rx)=mpsc::sync_channel(4);
        tx.send(ChildEvent::Result(br#"{"ok":true}"#.to_vec())).unwrap();
        drop(tx);
        assert!(collect_child(&rx,Instant::now()+Duration::from_secs(1)).is_err());
        let (tx,rx)=mpsc::sync_channel(4);
        drain_trace(std::io::Cursor::new(vec![b'x';4097]),tx);
        assert!(matches!(rx.try_recv().unwrap(),ChildEvent::Invalid));
    }

    #[test]
    fn published_token_must_name_the_generated_file() {
        let token = Token { document_id: "new".into(), revision: "7".into(), host_build: None };
        let mut list = json!({"active_document_id":"new","documents":[
            {"document_id":"new","active":true,"path":"stage/model.sc"}
        ]});
        assert!(active_tab_matches(&list, &token, "stage/model.sc"));
        assert!(!active_tab_matches(&list, &token, "other/model.sc"));
        list["active_document_id"] = json!("other");
        assert!(!active_tab_matches(&list, &token, "stage/model.sc"));
    }

    #[test]
    fn staging_workspace_resolves_existing_directory() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("Forge staging café");
        std::fs::create_dir(&nested).unwrap();
        let resolved = canonical_workspace(&nested.join("..").join("Forge staging café")).unwrap();
        assert!(resolved.is_absolute());
        assert_eq!(resolved.canonicalize().unwrap(), nested.canonicalize().unwrap());
        assert!(canonical_workspace(&nested.join("absent")).is_err());
        let file = nested.join("file");
        std::fs::write(&file, b"test").unwrap();
        assert!(canonical_workspace(&file).is_err());
        #[cfg(windows)]
        {
            assert!(matches!(resolved.components().next(), Some(std::path::Component::Prefix(p))
                if matches!(p.kind(), std::path::Prefix::Disk(_))));
            assert!(!resolved.to_string_lossy().starts_with(r"\\?\"));
        }
    }

    #[test]
    fn staging_adapter_policy() {
        for name in ["solid.box", "sketch.create", "parameters.change", "inspect.measure", "view.pick"] {
            assert!(allowed_command(name), "{name}");
        }
        for name in ["document.revision", "app.info", "save", "open", "plugin.install",
                     "parameters.export", "component.insert_design", "timeline.export_script", "view.set", "view.screenshot", "view.other"] {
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
                source:"from forge import Box\nprint('café')\nwidth_mm=20\nmodel=Box(width_mm,10,5)\n",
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
            ("from forge import Box\nmodel = Box(\n", "MODEL_SYNTAX_ERROR", 2),
            ("from forge import MissingSymbol\n", "API_SYMBOL_UNAVAILABLE", 1),
            ("raise RuntimeError('failed')\n", "MODEL_EXECUTION_ERROR", 1),
            ("from forge import Box\nmodel = Box(0,2,3)\n", "INVALID_DIMENSION", 2),
            ("from forge import Box\nwidth_mm=60\nwidth_mm=40\nmodel=Box(width_mm,40,10)\n", "PARAMETER_REASSIGNMENT", 3),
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
