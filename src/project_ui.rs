//! Project settings window; local descriptor edits are independent of Python model tabs.
use super::Editor;
use eframe::egui;
use forge_cad_remote::{commands::Command, project::{self, Project}};
use serde_json::json;
use std::{path::{Path, PathBuf}, sync::mpsc::{self, Receiver, TryRecvError}};

#[derive(Default)]
pub(super) struct ProjectPanel {
    project: Option<Project>,
    draft: String,
    visible: bool,
    pending: Option<Receiver<Result<Project, String>>>,
    open_entry: bool,
    error: Option<String>,
    context_key: Option<(Option<PathBuf>, Option<PathBuf>)>,
    context: Option<Result<Option<PathBuf>, String>>,
}

impl ProjectPanel {
    fn start(&mut self, open_entry: bool, ctx: &egui::Context,
             task: impl FnOnce() -> Result<Project, String> + Send + 'static) {
        if self.pending.is_some() { return; }
        let (send, receive) = mpsc::channel();
        let wake = ctx.clone();
        match std::thread::Builder::new().name("project-config".into()).spawn(move || {
            let _ = send.send(task());
            wake.request_repaint();
        }) {
            Ok(_) => { self.pending = Some(receive); self.open_entry = open_entry; self.error = None; }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn dirty(&self) -> bool {
        self.project.as_ref().is_some_and(|project| project.source != self.draft)
    }
}

impl Editor {
    pub(super) fn project_dirty(&self) -> bool { self.project_panel.dirty() }
    pub(super) fn project_busy(&self) -> bool { self.project_panel.pending.is_some() }

    pub(super) fn project_descriptor(&self) -> Result<Option<PathBuf>, String> {
        self.document.path().map_or(Ok(None), |script| project::associated(script, self.explorer.root()))
    }

    pub(super) fn project_runtime_ready(&self) -> Result<(), String> {
        if let Some(path) = self.project_descriptor()? {
            if self.project_panel.project.as_ref().is_some_and(|p| p.path == path) && self.project_dirty() {
                return Err("Save or revert the project settings before Run.".into());
            }
            let project = Project::load(&path)?;
            if !project.settings.import_paths.is_empty() {
                return Err("Project import paths are configured, but multi-file Runtime execution is not yet supported. No model was run.".into());
            }
        }
        Ok(())
    }

    pub(super) fn project_context(&self) -> Option<&Result<Option<PathBuf>, String>> {
        self.project_panel.context.as_ref()
    }

    pub(super) fn invalidate_project_context(&mut self) {
        self.project_panel.context_key = None;
    }

    pub(super) fn refresh_project_context(&mut self) {
        let key = (self.document.path().map(Path::to_owned), self.explorer.root().map(Path::to_owned));
        if self.project_panel.context_key.as_ref() != Some(&key) {
            self.project_panel.context = Some(self.project_descriptor());
            self.project_panel.context_key = Some(key);
        }
    }

    pub(super) fn open_project_dialog(&mut self, ctx: &egui::Context) {
        if !self.enabled(Command::Open) || self.project_busy() { return; }
        if let Some(path) = rfd::FileDialog::new().add_filter("CBPF project", &["yml"]).pick_file() {
            self.open_project_path(path, true, ctx);
        }
    }

    pub(super) fn open_active_project_settings(&mut self, ctx: &egui::Context) {
        match self.project_descriptor() {
            Ok(Some(path)) => self.open_project_path(path, false, ctx),
            Ok(None) => self.output = "No proj.yml associated with the active script.".into(),
            Err(error) => self.output = error,
        }
    }

    pub(super) fn open_project_path(&mut self, path: PathBuf, open_entry: bool, ctx: &egui::Context) {
        if !self.enabled(Command::Open) || self.project_busy() { return; }
        if self.project_dirty() {
            self.project_panel.visible = true;
            self.project_panel.error = Some("Save or revert the existing project settings before opening another.".into());
            return;
        }
        self.project_panel.visible = true;
        self.project_panel.start(open_entry, ctx, move || Project::load(&path));
    }

    pub(super) fn show_project(&mut self, ctx: &egui::Context) {
        let completed = self.project_panel.pending.as_ref().and_then(|pending| match pending.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Disconnected) => Some(Err("Project worker stopped".into())),
            Err(TryRecvError::Empty) => None,
        });
        if let Some(result) = completed {
            self.project_panel.pending = None;
            match result {
                Ok(project) => {
                    let entry = if self.project_panel.open_entry { Some(project.entry()) } else { None };
                    self.project_panel.draft = project.source.clone();
                    self.project_panel.project = Some(project);
                    self.project_panel.error = None;
                    self.project_panel.context_key = None;
                    if let Some(entry) = entry {
                        match entry.and_then(|path| path.to_str().map(str::to_owned).ok_or("Non-UTF-8 project entry".into())) {
                            Ok(path) => {
                                if let Some(folder) = self.project_panel.project.as_ref().and_then(|p| p.path.parent()) {
                                    self.explorer.ensure_folder(folder.to_owned(), ctx);
                                }
                                self.ui_command(Command::Open, json!({"path": path}), ctx);
                            }
                            Err(error) => self.output = error,
                        }
                    }
                }
                Err(error) => self.project_panel.error = Some(error),
            }
        }
        self.refresh_project_context();
        if !self.project_panel.visible { return; }
        let mut visible = true;
        let mut save = false;
        let mut revert = false;
        let busy = self.project_busy();
        let dirty = self.project_dirty();
        egui::Window::new("Project Settings — proj.yml").open(&mut visible)
            .default_width(510.0).resizable(true).show(ctx, |ui| {
                if busy { ui.spinner(); }
                if let Some(error) = &self.project_panel.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if let Some(project) = &self.project_panel.project {
                    ui.label(project.path.display().to_string());
                    ui.label(format!("Entry: {}", project.settings.entry));
                    if !project.settings.import_paths.is_empty() {
                        ui.colored_label(ui.visuals().warn_fg_color, "Project import paths are saved, but project Run/validation are not yet supported.");
                    }
                    ui.small("Relative paths use the directory containing proj.yml. Wildcards are passed to CBPF, not expanded by this editor.");
                    ui.add_enabled(!busy, egui::TextEdit::multiline(&mut self.project_panel.draft)
                        .code_editor().desired_rows(12).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        save = ui.add_enabled(!busy && dirty, egui::Button::new("Save")).clicked();
                        revert = ui.add_enabled(!busy && dirty, egui::Button::new("Revert")).clicked();
                        if dirty { ui.label("Unsaved project settings"); }
                    });
                }
            });
        self.project_panel.visible = visible;
        if revert {
            if let Some(project) = &self.project_panel.project {
                self.project_panel.draft = project.source.clone();
                self.project_panel.error = None;
            }
        }
        if save {
            if let Some(mut project) = self.project_panel.project.clone() {
                let draft = self.project_panel.draft.clone();
                self.project_panel.start(false, ctx, move || {
                    project.save_text(&draft)?;
                    Ok(project)
                });
            }
        }
    }
}
