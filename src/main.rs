mod capture;
mod commands;
mod document_io;
mod control;
mod mcp;
mod native;

use commands::Command;
use serde_json::{Value, json};

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

enum Reply {
    Connected(Result<mcp::Token, String>),
    Built(Result<serde_json::Value, String>),
}

struct Editor {
    source: String,
    saved: String,
    path: Option<PathBuf>,
    cli: String,
    port: u16,
    token: Option<mcp::Token>,
    output: String,
    pending: Option<Receiver<Reply>>,
    dark: bool,
    native_mode: bool,
    source_revision: u64,
    job_id: u64,
    build_status: String,
    build_result: Option<Value>,
    control: Option<Receiver<control::Request>>,
    ui_controls: Vec<Value>,
    workspace: Option<PathBuf>,
    capture: capture::Capture,
    rendered_frames: u64,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            source: String::new(),
            saved: String::new(),
            path: None,
            cli: "solidcraft-cli".into(),
            port: 7878,
            token: None,
            output: "Open a Python file or start typing. Connect to the running CAD application.".into(),
            pending: None,
            dark: true,
            native_mode: true,
            source_revision: 0,
            job_id: 0,
            build_status: "idle".into(),
            build_result: None,
            control: None,
            ui_controls: Vec::new(),
            workspace: None,
            capture: capture::Capture::default(),
            rendered_frames: 0,
        }
    }
}

impl Editor {
    fn enabled(&self, command: Command) -> bool {
        let idle = self.pending.is_none();
        match command {
            Command::Open => idle && self.source == self.saved,
            Command::SaveAs | Command::SetSource | Command::Connect | Command::Configure | Command::Mode => idle,
            Command::Build => idle && self.token.is_some() && !self.source.trim().is_empty()
                && self.source.len() <= mcp::MAX_SOURCE,
            Command::Screenshot => !self.capture.busy(),
            _ => true,
        }
    }

    fn remote_enabled(&self, command: Command) -> bool {
        command.remote() && (!matches!(command, Command::Open | Command::SaveAs) || self.workspace.is_some())
    }

    /// The one semantic command path, shared by the GUI and the control transport.
    fn execute(&mut self, command: Command, params: Value, ctx: &egui::Context, remote: bool) -> Result<Value, String> {
        command.validate(&params)?;
        if remote && !self.remote_enabled(command) { return Err("Command requires a local action or an explicit workspace grant".into()); }
        if !self.enabled(command) {
            return Err(format!("Command disabled: {}", command.id()));
        }
        match command {
            Command::Info => Ok(json!({"name":"Forge CAD Remote","version":env!("CARGO_PKG_VERSION"),"control_version":1,"instance":std::process::id()})),
            Command::Commands => Ok(json!(Command::ALL.map(|c| json!({
                "id":c.id(),"label":c.label(),"enabled":self.enabled(c),"remote":self.remote_enabled(c),"input_schema":c.schema()
            })))),
            Command::Source => Ok(json!({"source":self.source,"revision":self.source_revision,"dirty":self.source != self.saved})),
            Command::SetSource => {
                let source = params["source"].as_str().ok_or("Missing source")?;
                if params["expected_revision"].as_u64() != Some(self.source_revision) {
                    return Err("Stale source revision".into());
                }
                if self.source != self.saved && params["replace_dirty"] != true {
                    return Err("Unsaved source; explicit replacement required".into());
                }
                if source.len() > mcp::MAX_SOURCE {
                    return Err("Source exceeds 64 KiB".into());
                }
                if source != self.source {
                    self.source = source.to_owned();
                    self.source_revision += 1;
                }
                Ok(json!({"revision":self.source_revision,"dirty":self.source != self.saved}))
            }
            Command::Open | Command::SaveAs => {
                let name = params["path"].as_str().ok_or("Missing path")?;
                let writing = command == Command::SaveAs;
                let path = if remote {
                    document_io::remote_path(self.workspace.as_deref().ok_or("No workspace grant")?, name, writing)?
                } else {
                    PathBuf::from(name)
                };
                if writing {
                    document_io::save(&path, &self.source, !remote)?;
                    self.saved.clone_from(&self.source);
                    self.output = "Saved local source.".into();
                } else {
                    let source = document_io::read(&path)?;
                    self.source_revision += 1;
                    self.saved = source.clone();
                    self.source = source;
                    self.output = "Opened local source. No build executed.".into();
                }
                self.path = Some(path);
                Ok(json!({"revision":self.source_revision,"dirty":self.source != self.saved}))
            }
            Command::Connect => {
                self.start(false, ctx);
                Ok(json!({"state":"connecting"}))
            }
            Command::Connection => Ok(json!({
                "mode":if self.native_mode {"native"} else {"plugin"},
                "state": if self.pending.is_some() { "busy" } else if self.token.is_some() { "connected" } else { "disconnected" },
                "document":self.token.as_ref().map(|t| json!({"document_id":t.document_id,"revision":t.revision}))
            })),
            Command::Build => {
                self.start(true, ctx);
                Ok(json!({"job_id":self.job_id,"state":self.build_status}))
            }
            Command::BuildStatus => Ok(json!({"job_id":self.job_id,"state":self.build_status,"result":self.build_result})),
            Command::Mode => {
                self.native_mode = params["mode"] == "native";
                self.token = None;
                self.output = if self.native_mode { "Native mode selected; reconnect to SolidCraft." } else { "Plugin mode selected; requires matching experimental plugin API." }.into();
                Ok(json!({"mode":if self.native_mode {"native"} else {"plugin"}}))
            }
            Command::Configure => {
                self.cli = params["cli"].as_str().ok_or("Missing CLI")?.to_owned();
                self.port = params["port"].as_u64().ok_or("Missing port")? as u16;
                self.token = None;
                Ok(json!({"port":self.port}))
            }
            Command::UiState => Ok(json!({"controls":self.ui_controls,"frame":self.rendered_frames,"dark":self.dark})),
            Command::Screenshot => self.capture.start(ctx),
            Command::ScreenshotStatus => self.capture.status(params["capture_id"].as_u64().ok_or("Missing capture ID")?),
            Command::Theme => {
                self.dark = params["dark"].as_bool().ok_or("Missing theme")?;
                let mut visuals = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
                visuals.selection.bg_fill = egui::Color32::from_rgb(44, 83, 115);
                ctx.set_visuals(visuals);
                Ok(json!({"dark":self.dark}))
            }
        }
    }

    fn ui_command(&mut self, command: Command, params: Value, ctx: &egui::Context) {
        if let Err(error) = self.execute(command, params, ctx, false) {
            self.output = error;
        }
    }

    fn record_control(&mut self, command: Command, response: &egui::Response) {
        self.ui_controls.push(json!({"command":command.id(),"enabled":response.enabled(),
            "rect":{"x":response.rect.min.x,"y":response.rect.min.y,"width":response.rect.width(),"height":response.rect.height()}}));
    }

    fn command_button(&mut self, ui: &mut egui::Ui, command: Command, ctx: &egui::Context) {
        let response = ui.push_id(command.id(), |ui| ui.add_enabled(self.enabled(command), egui::Button::new(command.label()))).inner;
        self.record_control(command, &response);
        if response.clicked() {
            if matches!(command, Command::Open | Command::SaveAs) {
                let dialog = rfd::FileDialog::new().add_filter("Python", &["py"]);
                let path = if command == Command::Open { dialog.pick_file() } else { dialog.set_file_name("model.py").save_file() };
                if let Some(path) = path {
                    if let Some(name) = path.to_str() { self.ui_command(command, json!({"path":name}), ctx); }
                    else { self.output = "Non-UTF-8 path is unsupported.".into(); }
                }
            } else { self.ui_command(command, json!({}), ctx); }
        }
    }

    fn poll_control(&mut self, ctx: &egui::Context) {
        // Queue is bounded; avoid starving the actual frame.
        for _ in 0..8 {
            let Some(request) = self.control.as_ref().and_then(|rx| rx.try_recv().ok()) else { break };
            if std::time::Instant::now() >= request.deadline {
                let _ = request.reply.send(Err("Request expired before dispatch".into()));
                continue;
            }
            let result = self.execute(request.command, request.params, ctx, true);
            let _ = request.reply.send(result);
        }
    }

    fn start(&mut self, build: bool, ctx: &egui::Context) {
        let expected = self.token.take();
        if build && expected.is_none() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let cli = self.cli.clone();
        let native_mode = self.native_mode;
        let port = self.port;
        let source = self.source.clone();
        let ctx = ctx.clone();
        if build {
            self.job_id += 1;
            self.build_status = "running".into();
            self.build_result = None;
        }
        self.output = if build { "Building…" } else { "Connecting…" }.into();
        std::thread::spawn(move || {
            let reply = if build {
                let expected = expected.expect("checked token");
                Reply::Built(if native_mode { native::build(&cli, port, &source, &expected) } else { mcp::build(&cli, port, &source, &expected) })
            } else {
                Reply::Connected(if native_mode { native::connect(&cli, port) } else { mcp::connect(&cli, port) })
            };
            let _ = tx.send(reply);
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(reply) => {
                    self.pending = None;
                    match reply {
                        Reply::Connected(Ok(token)) => {
                            self.output = format!("Connected to document {}. Native builds open a new design tab; Plugin mode requires an empty design.", token.document_id);
                            self.token = Some(token);
                        }
                        Reply::Built(Ok(result)) => {
                            self.build_status = "success".into();
                            self.build_result = Some(result.clone());
                            self.output = format!("Build reply (verify in CAD; reconnect before next build):\n{result:#}");
                        }
                        Reply::Built(Err(e)) => {
                            self.build_status = "unknown_or_failed".into();
                            self.build_result = Some(json!({"error":e}));
                            self.output = format!("{e}\nReconnect before retrying; an interrupted build may have committed.");
                        }
                        Reply::Connected(Err(e)) => {
                            self.output = format!("{e}\nReconnect before retrying; an interrupted build may have committed.");
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    if self.build_status == "running" { self.build_status = "unknown_or_failed".into(); }
                    self.output = "Worker ended. Reconnect and verify the CAD document.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }
}

impl eframe::App for Editor {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        self.capture.poll();
        self.poll_control(ctx);
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.rendered_frames += 1;
        self.ui_controls.clear();
        let busy = self.pending.is_some();
        egui::Panel::top("toolbar").resizable(false).show(root, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Forge CAD Remote");
                let response = ui.push_id(Command::Theme.id(), |ui| ui.button(if self.dark { "Light" } else { "Dark" })).inner;
                self.record_control(Command::Theme, &response);
                if response.clicked() {
                    self.ui_command(Command::Theme, json!({"dark":!self.dark}), &ctx);
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                self.command_button(ui, Command::Open, &ctx);
                self.command_button(ui, Command::SaveAs, &ctx);
                ui.separator();
                ui.label("CLI");
                let mut cli = self.cli.clone();
                let mut port = self.port;
                let cli_changed = ui.add_enabled(self.enabled(Command::Configure), egui::TextEdit::singleline(&mut cli).desired_width(180.0)).changed();
                ui.label("Port");
                let port_changed = ui.add_enabled(self.enabled(Command::Configure), egui::DragValue::new(&mut port).range(1..=65535)).changed();
                if cli_changed || port_changed { self.ui_command(Command::Configure, json!({"cli":cli,"port":port}), &ctx); }
                ui.label("Execution");
                let mut mode = self.native_mode;
                let response = ui.add_enabled_ui(self.enabled(Command::Mode), |ui| {
                    egui::ComboBox::from_id_salt(Command::Mode.id()).selected_text(if mode {"Native"} else {"Plugin"}).show_ui(ui, |ui| {
                        ui.selectable_value(&mut mode, true, "Native");
                        ui.selectable_value(&mut mode, false, "Plugin (experimental)");
                    }).response
                }).inner;
                self.record_control(Command::Mode, &response);
                if mode != self.native_mode {
                    self.ui_command(Command::Mode, json!({"mode":if mode {"native"} else {"plugin"}}), &ctx);
                }
                self.command_button(ui, Command::Connect, &ctx);
                self.command_button(ui, Command::Build, &ctx);
                if busy { ui.spinner(); }
            });
        });
        egui::Panel::bottom("output").resizable(true).default_size(130.0).show(root, |ui| {
            ui.strong("Build output");
            egui::ScrollArea::both().show(ui, |ui| { ui.label(&self.output); });
        });
        egui::CentralPanel::default().show(root, |ui| {
            let label = self.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Untitled.py".into());
            ui.horizontal(|ui| {
                ui.strong(label);
                if self.source != self.saved { ui.label("Modified"); }
                ui.label(format!("{} bytes", self.source.len()));
            });
            ui.separator();
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                let mut draft = self.source.clone();
                let response = ui.push_id(Command::SetSource.id(), |ui| ui.add_enabled(self.enabled(Command::SetSource), egui::TextEdit::multiline(&mut draft)
                    .font(egui::TextStyle::Monospace).code_editor()
                    .desired_width(f32::INFINITY).desired_rows(25))).inner;
                self.record_control(Command::SetSource, &response);
                if response.changed() {
                    self.ui_command(Command::SetSource, json!({"source":draft,"expected_revision":self.source_revision,"replace_dirty":true}), &ctx);
                }
            });
        });
    }
}

fn main() -> eframe::Result {
    if std::env::args().nth(1).as_deref() == Some("--native-worker") {
        native::worker_main();
        return Ok(());
    }
    eframe::run_native("Forge CAD Remote", eframe::NativeOptions::default(), Box::new(|cc| {
        let mut visuals = egui::Visuals::dark();
        visuals.selection.bg_fill = egui::Color32::from_rgb(44, 83, 115);
        cc.egui_ctx.set_visuals(visuals);
        let mut editor = Editor::default();
        if let Ok(cli) = std::env::var("FORGE_REMOTE_CLI") { editor.cli = cli; }
        if let Ok(port) = std::env::var("FORGE_REMOTE_CAD_PORT") {
            editor.port = port.parse::<u16>().ok().filter(|p| *p != 0).unwrap_or(7878);
        }
        if let Ok(path) = std::env::var("FORGE_REMOTE_WORKSPACE") {
            match document_io::workspace(Path::new(&path)) {
                Ok(root) => editor.workspace = Some(root),
                Err(error) => editor.output = format!("Remote workspace not granted: {error}"),
            }
        }
        editor.control = match control::start(cc.egui_ctx.clone()) {
            Ok(receiver) => receiver,
            Err(error) => { editor.output = format!("Control not started: {error}"); None }
        };
        Ok(Box::new(editor))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_commands_share_revision_and_dirty_guards() {
        let mut editor = Editor::default();
        let ctx = egui::Context::default();
        let set = |revision, replace_dirty| json!({"source":"from forge import Box\n","expected_revision":revision,"replace_dirty":replace_dirty});
        assert!(editor.execute(Command::Build, json!({}), &ctx, false).is_err());
        assert!(editor.execute(Command::SetSource, set(0, false), &ctx, false).is_ok());
        assert!(editor.execute(Command::SetSource, set(0, true), &ctx, false).is_err());
        assert!(editor.execute(Command::SetSource, set(1, false), &ctx, false).is_err());
        assert!(!editor.enabled(Command::Open));
        let source = editor.execute(Command::Source, json!({}), &ctx, false).unwrap();
        assert_eq!(source["revision"], 1);
        assert_eq!(source["source"], "from forge import Box\n");
    }
}
