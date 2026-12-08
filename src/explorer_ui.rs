//! Local docked folder browser. This state never grants remote or Assistant access.
use super::Editor;
use eframe::egui;
use forge_cad_remote::{commands::Command, explorer::{Entry, Inventory}};
use serde_json::json;
use std::{path::{Path, PathBuf}, sync::mpsc::{self, Receiver, TryRecvError}};

#[derive(Default)]
pub(super) struct Explorer {
    visible: bool,
    inventory: Option<Inventory>,
    pending: Option<Receiver<Result<Inventory, String>>>,
    error: Option<String>,
}

impl Explorer {
    pub(super) fn snapshot(&self) -> serde_json::Value {
        json!({"visible":self.visible,"busy":self.pending.is_some(),"loaded":self.inventory.is_some(),
            "incomplete":self.inventory.as_ref().is_some_and(|tree|tree.incomplete)})
    }

    pub(super) fn root(&self) -> Option<&Path> {
        self.inventory.as_ref().map(|tree| tree.root.as_path())
    }

    pub(super) fn ensure_folder(&mut self, folder: PathBuf, ctx: &egui::Context) {
        self.visible = true;
        if !self.root().is_some_and(|root| folder.starts_with(root)) {
            self.scan(folder, ctx);
        }
    }

    pub(super) fn scan(&mut self, folder: PathBuf, ctx: &egui::Context) {
        if self.pending.is_some() { return; }
        let (send, receive) = mpsc::channel();
        let wake = ctx.clone();
        match std::thread::Builder::new().name("explorer-scan".into()).spawn(move || {
            let _ = send.send(Inventory::scan(&folder));
            wake.request_repaint();
        }) {
            Ok(_) => { self.pending = Some(receive); self.error = None; }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn poll(&mut self) {
        let Some(pending) = &self.pending else { return; };
        let result = match pending.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Explorer worker stopped".into()),
        };
        self.pending = None;
        match result {
            Ok(inventory) => self.inventory = Some(inventory),
            Err(error) => self.error = Some(error),
        }
    }
}

impl Editor {
    pub(super) fn open_explorer_folder(&mut self, ctx: &egui::Context) {
        if !self.enabled(Command::Open) || self.explorer.pending.is_some() { return; }
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            self.explorer.visible = true;
            self.explorer.scan(folder, ctx);
        }
    }

    pub(super) fn toggle_explorer(&mut self) {
        self.explorer.visible = !self.explorer.visible;
    }

    pub(super) fn show_explorer(&mut self, root: &mut egui::Ui, ctx: &egui::Context) {
        self.explorer.poll();
        if !self.explorer.visible { return; }
        let can_open = self.enabled(Command::Open) && self.explorer.pending.is_none();
        let active = self.document.path().map(Path::to_owned);
        let mut pick_folder = false;
        let mut refresh = false;
        let mut close = false;
        let mut open = None;
        egui::Panel::left("local_explorer").resizable(true).default_size(230.0)
            .size_range(150.0..=450.0).show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("Explorer");
                    let button = ui.button("Hide");
                    self.ui_controls.push(json!({"command":"ui.explorer_hide","enabled":button.enabled(),"hovered":button.hovered(),
                        "rect":{"x":button.rect.min.x,"y":button.rect.min.y,"width":button.rect.width(),"height":button.rect.height()}}));
                    close = button.clicked();
                });
                ui.horizontal_wrapped(|ui| {
                    pick_folder = ui.add_enabled(can_open, egui::Button::new("Open Folder…")).clicked();
                    refresh = ui.add_enabled(can_open && self.explorer.inventory.is_some(), egui::Button::new("Refresh")).clicked();
                });
                if self.explorer.pending.is_some() { ui.spinner(); }
                if let Some(error) = &self.explorer.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if let Some(tree) = &self.explorer.inventory {
                    ui.label(tree.root.display().to_string());
                    if tree.incomplete { ui.label("Some entries were skipped or the inventory limit was reached."); }
                    ui.separator();
                    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                        for entry in &tree.entries {
                            show_entry(ui, entry, active.as_deref(), can_open, &mut open);
                        }
                    });
                } else {
                    ui.label("Open a folder to browse local CAD source.");
                }
            });
        if close { self.explorer.visible = false; }
        if pick_folder { self.open_explorer_folder(ctx); }
        if refresh {
            self.invalidate_project_context();
            if let Some(folder) = self.explorer.inventory.as_ref().map(|tree| tree.root.clone()) {
                self.explorer.scan(folder, ctx);
            }
        }
        if let Some(path) = open {
            if path.file_name().and_then(|name| name.to_str()) == Some(forge_cad_remote::project::FILE_NAME) {
                let result = self.explorer.inventory.as_ref().ok_or("Explorer folder not selected".to_owned())
                    .and_then(|tree| tree.project_path(&path));
                match result {
                    Ok(path) => self.open_project_path(path, false, ctx),
                    Err(error) => self.output = error,
                }
                return;
            }
            let result = self.explorer.inventory.as_ref().ok_or("Explorer folder not selected".to_owned())
                .and_then(|tree| tree.source_path(&path))
                .and_then(|path| path.to_str().map(str::to_owned).ok_or("Non-UTF-8 source path".into()));
            match result {
                Ok(path) => self.ui_command(Command::Open, json!({"path": path}), ctx),
                Err(error) => self.output = error,
            }
        }
    }
}

fn show_entry(ui: &mut egui::Ui, entry: &Entry, active: Option<&Path>, enabled: bool, open: &mut Option<PathBuf>) {
    let name = entry.path.file_name().unwrap_or(entry.path.as_os_str()).to_string_lossy();
    if let Some(children) = &entry.children {
        egui::CollapsingHeader::new(name.as_ref()).id_salt(&entry.path)
            .default_open(active.is_some_and(|path| path.starts_with(&entry.path)))
            .show(ui, |ui| {
                for child in children { show_entry(ui, child, active, enabled, open); }
            });
    } else if entry.path.extension().and_then(|s| s.to_str()) == Some("py") {
        let response = ui.add_enabled_ui(enabled, |ui| ui.selectable_label(active == Some(entry.path.as_path()), name.as_ref())).inner;
        if response.double_clicked() { *open = Some(entry.path.clone()); }
    } else if name == forge_cad_remote::project::FILE_NAME {
        let response = ui.add_enabled_ui(enabled, |ui| ui.selectable_label(false, name.as_ref())).inner
            .on_hover_text("Double-click to edit project settings");
        if response.double_clicked() { *open = Some(entry.path.clone()); }
    } else {
        ui.label(name.as_ref());
    }
}
