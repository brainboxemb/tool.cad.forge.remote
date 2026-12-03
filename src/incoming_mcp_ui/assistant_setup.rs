//! Optional Assistant setup preview, separate from external MCP grant controls.
//! No installed agent is launched by this window.
use eframe::egui;
use forge_cad_remote::assistant::discovery::{self, Candidate};
use serde_json::{Value,json};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct Setup {
    pub(super) open: bool,
    rows: Option<Vec<Candidate>>,
    pending: Option<Receiver<Vec<Candidate>>>,
    failed: bool,
}

impl Setup {
    pub(super) fn status(&self) -> Value {
        json!({"open": self.open, "scanning": self.pending.is_some(),
            "scanned": self.rows.is_some(), "failed": self.failed,
            "candidates": self.rows.as_deref().unwrap_or(&[]).iter().map(|r|
                json!({"id":r.id,"name":r.name,"found":r.found})).collect::<Vec<_>>()})
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, controls: &mut Vec<Value>) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(rows) => { self.rows = Some(rows); self.pending = None; }
                Err(TryRecvError::Disconnected) => { self.pending = None; self.failed = true; }
                Err(TryRecvError::Empty) => { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }
            }
        }
        if !self.open { return; }
        let mut open = self.open;
        let mut refresh = false;
        let mut close = false;
        egui::Window::new("Assistant (setup preview)").open(&mut open).resizable(true)
            .default_width(430.0).show(ctx, |ui| {
                ui.label("ACP adapters on this computer");
                ui.label("Optional integrated chat. Existing external agents can use Tools → MCP Server independently.");
                ui.label("Discovery only. Chat, connection and execution are not available.");
                let button = ui.add_enabled(self.pending.is_none(), egui::Button::new("Refresh installed agents"));
                super::record(controls,"ui.assistant_refresh",&button);
                refresh = button.clicked();
                if self.pending.is_some() { ui.spinner(); ui.label("Scanning…"); }
                else if self.failed { ui.label("Discovery failed; refresh to retry."); }
                else if let Some(rows) = &self.rows {
                    egui::Grid::new("assistant_candidates").striped(true).show(ui, |ui| {
                        for row in rows {
                            ui.label(row.name);
                            ui.label(if row.found { "Found (unverified)" } else { "Not found" });
                            ui.end_row();
                        }
                    });
                    ui.label("No adapter version, login or compatibility has been verified.");
                } else { ui.label("Refresh to look for installed adapters. Nothing starts automatically."); }
                let button = ui.button("Close");
                super::record(controls,"ui.assistant_close",&button);
                close = button.clicked();
            });
        self.open = open && !close;
        if refresh && self.pending.is_none() {
            self.rows = None;
            self.failed = false;
            let (tx, rx) = mpsc::channel();
            let repaint = ctx.clone();
            if std::thread::Builder::new().name("assistant-discovery".into()).spawn(move || {
                let _ = tx.send(discovery::scan());
                repaint.request_repaint();
            }).is_ok() { self.pending = Some(rx); }
            else { self.failed = true; }
        }
    }
}
