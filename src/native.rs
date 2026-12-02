//! Native execution: frozen Forge + embedded RustPython in a bounded child of this app.
//! Geometry is staged in a separate SolidCraft session and only a finished file is opened.
use crate::mcp::{self, Session, Token};
use rustpython::{Interpreter, InterpreterBuilderExt};
use rustpython_vm::{AsObject, compiler::Mode};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

thread_local! {
    static HOST: RefCell<Option<Session>> = const { RefCell::new(None) };
}

const MAX_REPLY: u64 = 1024 * 1024;
// RustPython's unoptimized native import frames exceed ordinary Rust test-thread stacks.
// Keep its native stack guard and Python recursion limit enabled.
const VM_STACK_BYTES: usize = 32 * 1024 * 1024;

pub fn connect(cli: &str, port: u16) -> Result<Token, String> {
    Session::desktop(cli, port, None, &["execute", "open", "documents"])?.native_token()
}

pub fn build(cli: &str, port: u16, source: &str, expected: &Token) -> Result<Value, String> {
    if source.trim().is_empty() || source.len() > mcp::MAX_SOURCE {
        return Err("Source must contain 1–65536 UTF-8 bytes.".into());
    }
    let mut desktop = Session::desktop(cli, port, None, &["execute", "open", "documents"])?;
    check_token(&mut desktop, expected)?;
    drop(desktop);

    let stage = tempfile::Builder::new().prefix("forge-cad-remote-").tempdir().map_err(|e| e.to_string())?;
    let result = run_child(cli, source, stage.path())?;
    let output = stage.path().join("model.sc");
    if !output.is_file() {
        return Err("Native worker did not produce a design file.".into());
    }
    let mut desktop = Session::desktop(cli, port, Some(stage.path()), &["execute", "open", "documents"])?;
    check_token(&mut desktop, expected)?;
    // From here the desktop may have opened the file even if its reply is lost. Keep it.
    let directory = stage.keep();
    let output = directory.join("model.sc");
    let path = output.to_str().ok_or("Non-UTF-8 generated design path")?;
    let opened = desktop.tool("open", json!({"path":path,"new_tab":true}))
        .map_err(|e| format!("Build staged at {path}, but desktop open failed or outcome is unknown: {e}"))?;
    Ok(json!({"mode":"native","design_path":path,"build":result,"desktop_open":opened}))
}

fn check_token(session: &mut Session, expected: &Token) -> Result<(), String> {
    let actual = session.native_token()?;
    if actual.document_id != expected.document_id || actual.revision != expected.revision {
        return Err("Desktop design changed; reconnect before building. No design replaced.".into());
    }
    Ok(())
}

fn run_child(cli: &str, source: &str, workspace: &Path) -> Result<Value, String> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = Command::new(executable)
        .arg("--native-worker")
        .env_remove("FORGE_REMOTE_CONTROL_TOKEN")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|e| e.to_string())?;
    let input = json!({"cli":cli,"source":source,"workspace":workspace.to_str().ok_or("Non-UTF-8 workspace")?});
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
    if result["ok"] != true {
        return Err(json!({"error":result["error"],"log":result["log"]}).to_string());
    }
    Ok(result["result"].clone())
}

pub fn worker_main() {
    let result = on_vm_stack(worker);
    let response = match result {
        Ok(value) if value["ok"] == true => json!({"ok":true,"result":value}),
        Ok(value) => json!({"ok":false,"error":value["diagnostic"],"log":value["log"]}),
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
    let source = input["source"].as_str().ok_or("Missing source")?;
    let workspace = Path::new(input["workspace"].as_str().ok_or("Missing workspace")?);
    if source.trim().is_empty() || source.len() > mcp::MAX_SOURCE {
        return Err("Invalid source size".into());
    }
    let session = Session::headless(cli, workspace)?;
    HOST.with(|host| *host.borrow_mut() = Some(session));
    let result = run_python(source, true);
    let mut session = HOST.with(|host| host.borrow_mut().take()).ok_or("Missing headless session")?;
    let result = result?;
    if result["ok"] != true { return Ok(result); }
    let path = workspace.join("model.sc");
    session.tool("save", json!({"path":path.to_str().ok_or("Non-UTF-8 output path")?,"overwrite":false}))?;
    Ok(result)
}

fn run_python(source: &str, execute: bool) -> Result<Value, String> {
    run_script(source, execute, include_str!("native_runner.py"))
}

fn run_script(source: &str, execute: bool, script: &str) -> Result<Value, String> {
    let mut settings = rustpython_vm::Settings::default();
    settings.isolated = true;
    settings.ignore_environment = true;
    settings.install_signal_handlers = false;
    settings.path_list.clear();
    settings.import_site = false;
    settings.user_site_directory = false;
    settings.write_bytecode = false;
    settings.allow_external_library = false;
    // Unlike the WASM experiment, native entropy is available; no deterministic seed.
    let builder = Interpreter::builder(settings).init_stdlib();
    let native = _forge_host::module_def(&builder.ctx);
    builder.add_native_module(native)
        .add_frozen_modules(rustpython_vm::py_freeze!(dir = "python"))
        .build().enter(|vm| {
            let scope = vm.new_scope_with_builtins();
            scope.globals.set_item("source", vm.ctx.new_str(source).into(), vm).map_err(|_| "Set source failed")?;
            scope.globals.set_item("execute_model", vm.ctx.new_bool(execute).into(), vm).map_err(|_| "Set mode failed")?;
            let code = vm.compile(script, Mode::Exec, "<forge-native>".into())
                .map_err(|e| format!("Runner compile failed: {e:?}"))?;
            vm.run_code_obj(code, scope.clone()).map_err(|error| {
                let mut traceback = String::new();
                let _ = vm.write_exception(&mut traceback, &error);
                if traceback.is_empty() {
                    traceback = error.as_object().str(vm).ok().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                }
                format!("Embedded Python execution failed: {traceback}")
            })?;
            let result = scope.globals.get_item("result", vm).map_err(|_| "Missing runner result")?;
            let text = result.str(vm).map_err(|_| "Runner result is not a string")?;
            serde_json::from_str(text.to_str().ok_or("Runner result is not UTF-8")?).map_err(|e| e.to_string())
        })
}

#[rustpython_vm::pymodule]
mod _forge_host {
    use super::HOST;
    use rustpython_vm::{PyResult, VirtualMachine};
    #[pyfunction]
    fn call(name: String, args: String, vm: &VirtualMachine) -> PyResult<String> {
        HOST.with(|host| {
            let params = serde_json::from_str(&args).map_err(|e| vm.new_runtime_error(e.to_string()))?;
            let mut slot = host.borrow_mut();
            let session = slot.as_mut().ok_or_else(|| vm.new_runtime_error("No native host"))?;
            // Only the isolated staging session is accessible to Python. It does not own the desktop.
            // No app, file, plugin or document-switching commands can pass through this callback.
            if !["solid.", "sketch.", "parameters.", "component.", "occurrence.", "model.", "inspect.", "timeline."].iter().any(|prefix| name.starts_with(prefix))
                || matches!(name.as_str(), "parameters.export" | "parameters.import" | "timeline.export_script" | "component.insert_design" | "component.relink" | "component.update_links" | "component.replace_with_link") {
                return Err(vm.new_runtime_error(format!("Unsupported staging command {name}")));
            }
            session.native_call(&name, params).map(|v| v.to_string()).map_err(|e| vm.new_runtime_error(e))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_python(source: &'static str, execute: bool) -> Result<Value, String> {
        on_vm_stack(move || run_python(source, execute))
    }

    fn test_script(script: &'static str) -> Result<Value, String> {
        on_vm_stack(move || run_script("", false, script))
    }

    #[test]
    fn native_vm_import_probes() {
        let probes = [
            ("basic", "result = '{\"ok\":true}'"),
            ("encodings", "import encodings; result = '{\"ok\":true}'"),
            ("json", "import encodings; import json; result = json.dumps({'ok':True})"),
            ("os", "import os; assert os.name in ('posix', 'nt'); result = '{\"ok\":true}'"),
            ("ast", "import encodings; import ast; assert ast.parse('a=1'); result = '{\"ok\":true}'"),
            ("forge", "import encodings; from forge import Box, Sketch, Component; result = '{\"ok\":true}'"),
        ];
        let mut errors = Vec::new();
        for (name, script) in probes {
            match test_script(script) {
                Ok(value) if value["ok"] == true => (),
                other => errors.push(format!("{name}: {other:?}")),
            }
        }
        assert!(errors.is_empty(), "Native VM probes:\n{}", errors.join("\n"));
    }
    #[test]
    fn frozen_forge_compiles_in_native_vm() {
        let result = test_python("from forge import Box\nmodel = Box(20,10,5)\n", false).unwrap();
        assert_eq!(result["ok"], true, "{result}");
        assert!(result["ir"].is_object());
        let invalid = test_python("from forge import Box\nmodel = Box(0,10,5)\n", false).unwrap();
        assert_eq!(invalid["ok"], false, "{invalid}");
    }
    #[test]
    fn native_runtime_preserves_print_output_and_parameter_ir() {
        let result = test_python(
            "from forge import Box\nprint('café')\nwidth_mm=20\nmodel=Box(width_mm,10,5)\n", false,
        ).unwrap();
        assert_eq!(result["ok"], true, "{result}");
        assert!(result["log"]["text"].as_str().unwrap().contains("café"));
        assert_eq!(result["log"]["truncated"], false);
        assert!(result["ir"]["parameters"].as_array().unwrap().iter().any(|p| p["name"] == "width_mm"));
        let large = test_python("from forge import Box\nprint('x'*20000)\nmodel=Box(1,2,3)\n", false).unwrap();
        assert_eq!(large["ok"], true, "{large}");
        assert_eq!(large["log"]["truncated"], true);
        assert!(large["log"]["text"].as_str().unwrap().len() <= 16384);
    }

    #[test]
    fn native_runtime_structured_diagnostics() {
        // Same contract as the plugin's memory diagnostics probe. Do not mask missing source locations.
        let cases = [
            ("from forge import Box\nmodel = Box(\n", "MODEL_SYNTAX_ERROR", 2),
            ("from forge import MissingSymbol\n", "API_SYMBOL_UNAVAILABLE", 1),
            ("raise RuntimeError('failed')\n", "MODEL_EXECUTION_ERROR", 1),
            ("from forge import Box\nmodel = Box(0,2,3)\n", "INVALID_DIMENSION", 2),
            ("from forge import Box\nwidth_mm=60\nwidth_mm=40\nmodel=Box(width_mm,40,10)\n", "PARAMETER_REASSIGNMENT", 3),
        ];
        let mut failures = Vec::new();
        for (source, code, line) in cases {
            let result = test_python(source, false).unwrap();
            let d = &result["diagnostic"];
            if result["ok"] != false || d["code"] != code
                || d["location"]["path"] != "document://remote/model.py"
                || d["location"]["line"] != line
            {
                failures.push(json!({"expected":[code,line],"actual":result}));
            }
        }
        assert!(failures.is_empty(), "Native memory diagnostics: {failures:#?}");
    }

}
