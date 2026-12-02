mod mcp;

use eframe::egui;
use std::path::PathBuf;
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
        }
    }
}

impl Editor {
    fn open(&mut self) {
        if let Some(path) = rfd::FileDialog::new().add_filter("Python", &["py"]).pick_file() {
            let result = std::fs::metadata(&path).and_then(|meta| {
                if meta.len() > mcp::MAX_SOURCE as u64 {
                    return Err(std::io::Error::other("File exceeds 64 KiB"));
                }
                std::fs::read_to_string(&path)
            });
            match result {
                Ok(source) if source.len() <= mcp::MAX_SOURCE => {
                    self.saved = source.clone();
                    self.source = source;
                    self.path = Some(path);
                    self.output = "Opened local source. No build executed.".into();
                }
                Ok(_) => self.output = "File exceeds 64 KiB.".into(),
                Err(e) => self.output = format!("Open failed: {e}"),
            }
        }
    }

    fn save_as(&mut self) {
        if let Some(path) = rfd::FileDialog::new().add_filter("Python", &["py"]).set_file_name("model.py").save_file() {
            match std::fs::write(&path, self.source.as_bytes()) {
                Ok(()) => {
                    self.path = Some(path);
                    self.saved.clone_from(&self.source);
                    self.output = "Saved local source.".into();
                }
                Err(e) => self.output = format!("Save failed: {e}"),
            }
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
        let port = self.port;
        let source = self.source.clone();
        let ctx = ctx.clone();
        self.output = if build { "Building…" } else { "Connecting…" }.into();
        std::thread::spawn(move || {
            let reply = if build {
                Reply::Built(mcp::build(&cli, port, &source, &expected.expect("checked token")))
            } else {
                Reply::Connected(mcp::connect(&cli, port))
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
                            self.output = format!("Connected to document {}. Verify the empty CAD design before Build.", token.document_id);
                            self.token = Some(token);
                        }
                        Reply::Built(Ok(result)) => {
                            self.output = format!("Build reply (verify in CAD; reconnect before next build):\n{result:#}");
                        }
                        Reply::Connected(Err(e)) | Reply::Built(Err(e)) => {
                            self.output = format!("{e}\nReconnect before retrying; an interrupted build may have committed.");
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.output = "Worker ended. Reconnect and verify the CAD document.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.poll();
        let busy = self.pending.is_some();
        egui::Panel::top("toolbar").resizable(false).show(root, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Forge CAD Remote");
                if ui.button(if self.dark { "Light" } else { "Dark" }).clicked() {
                    self.dark = !self.dark;
                    ctx.set_visuals(if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy && self.source == self.saved, egui::Button::new("Open…")).clicked() {
                    self.open();
                }
                if ui.add_enabled(!busy, egui::Button::new("Save As…")).clicked() {
                    self.save_as();
                }
                ui.separator();
                ui.label("CLI");
                if ui.add_enabled(!busy, egui::TextEdit::singleline(&mut self.cli).desired_width(180.0)).changed() {
                    self.token = None;
                }
                ui.label("Port");
                if ui.add_enabled(!busy, egui::DragValue::new(&mut self.port).range(1..=65535)).changed() {
                    self.token = None;
                }
                if ui.add_enabled(!busy, egui::Button::new("Connect")).clicked() {
                    self.start(false, &ctx);
                }
                let can_build = !busy && self.token.is_some() && !self.source.trim().is_empty() && self.source.len() <= mcp::MAX_SOURCE;
                if ui.add_enabled(can_build, egui::Button::new("Build")).clicked() {
                    self.start(true, &ctx);
                }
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
                ui.add(egui::TextEdit::multiline(&mut self.source)
                    .font(egui::TextStyle::Monospace).code_editor()
                    .desired_width(f32::INFINITY).desired_rows(25));
            });
        });
    }
}

fn main() -> eframe::Result {
    eframe::run_native("Forge CAD Remote", eframe::NativeOptions::default(), Box::new(|cc| {
        let mut visuals = egui::Visuals::dark();
        visuals.selection.bg_fill = egui::Color32::from_rgb(44, 83, 115);
        cc.egui_ctx.set_visuals(visuals);
        Ok(Box::new(Editor::default()))
    }))
}
