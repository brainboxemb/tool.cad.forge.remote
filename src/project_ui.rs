//! Project settings window; local descriptor edits are independent of Python model tabs.
use super::Editor;
use eframe::egui;
use forge_cad_remote::{commands::Command, project::{self, Project, Settings}};
use serde_json::json;
use std::{path::{Path, PathBuf}, sync::mpsc::{self, Receiver, TryRecvError}};

#[derive(Default)]
pub(super) struct ProjectPanel {
    project: Option<Project>,
    draft: String,
    form: Option<Settings>,
    raw: bool,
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
        self.project.as_ref().is_some_and(|project|
            project.source != self.draft || (!self.raw && self.form.as_ref() != Some(&project.settings)))
    }

    fn effective_text(&self) -> Result<String, String> {
        if self.raw { return Ok(self.draft.clone()); }
        let form = self.form.as_ref().ok_or("Project settings unavailable")?;
        if Settings::parse(&self.draft).as_ref() == Ok(form) { Ok(self.draft.clone()) }
        else { form.to_yaml() }
    }

    fn switch_mode(&mut self, raw: bool) -> Result<(), String> {
        if raw == self.raw { return Ok(()); }
        if raw { self.draft = self.effective_text()?; }
        else { self.form = Some(Settings::parse(&self.draft)?); }
        self.raw = raw;
        Ok(())
    }

    fn reset(&mut self, project: &Project) {
        self.draft = project.source.clone();
        self.form = Some(project.settings.clone());
        self.error = None;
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

    pub(super) fn create_active_project(&mut self, ctx: &egui::Context) {
        if !self.enabled(Command::Open) || self.project_busy() { return; }
        if self.project_dirty() {
            self.project_panel.visible = true;
            self.project_panel.error = Some("Save or revert the existing project settings first.".into());
            return;
        }
        let script = match self.project_descriptor() {
            Ok(None) => self.document.path().map(Path::to_owned),
            Ok(Some(_)) => { self.open_active_project_settings(ctx); return; }
            Err(error) => { self.output = error; return; }
        };
        let Some(script) = script else {
            self.output = "Save the Python script before creating a project.".into(); return;
        };
        self.project_panel.visible = true;
        self.project_panel.start(false, ctx, move || Project::create(&script));
    }

    pub(super) fn project_ui_state(&self) -> serde_json::Value {
        let panel = &self.project_panel;
        // Observation only: do not disclose the descriptor, paths or source to control clients.
        json!({"visible":panel.visible,"busy":self.project_busy(),"dirty":panel.dirty(),
            "raw":panel.raw,"loaded":panel.project.is_some(),"error":panel.error.is_some(),
            "path_count":panel.form.as_ref().map(|settings|settings.import_paths.len())})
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
                    self.project_panel.reset(&project);
                    self.project_panel.project = Some(project);
                    if let Some(folder) = self.project_panel.project.as_ref().and_then(|p| p.path.parent()) {
                        self.explorer.ensure_folder(folder.to_owned(), ctx);
                        if let Some(root) = self.explorer.root().filter(|root| folder.starts_with(root)).map(Path::to_owned) {
                            self.explorer.scan(root, ctx);
                        }
                    }
                    self.project_panel.context_key = None;
                    if let Some(entry) = entry.filter(|_| !self.close_prompt && !self.close_approved) {
                        match entry.and_then(|path| path.to_str().map(str::to_owned).ok_or("Non-UTF-8 project entry".into())) {
                            Ok(path) => {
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
        let mut mode = None;
        let mut browse = None;
        let mut hide = false;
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
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy, egui::Button::new("Import paths")).clicked() { mode = Some(false); }
                        if ui.add_enabled(!busy, egui::Button::new("YAML source")).clicked() { mode = Some(true); }
                    });
                    if self.project_panel.raw {
                        ui.add_enabled(!busy, egui::TextEdit::multiline(&mut self.project_panel.draft)
                            .code_editor().desired_rows(12).desired_width(f32::INFINITY));
                    } else if let Some(form) = &mut self.project_panel.form {
                        ui.small("Structured edits rewrite YAML formatting and comments. Use YAML source to keep comments.");
                        ui.add_enabled_ui(!busy, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Entry");
                                ui.text_edit_singleline(&mut form.entry);
                            });
                            let mut remove = None;
                            let mut swap = None;
                            let count = form.import_paths.len();
                            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                                for (index, path) in form.import_paths.iter_mut().enumerate() {
                                    ui.push_id(index, |ui| {
                                        ui.horizontal(|ui| {
                                            let field = ui.add(egui::TextEdit::singleline(path).desired_width(210.0));
                                            record(&mut self.ui_controls, &format!("ui.project_path.{index}"), &field);
                                            if ui.button("Browse…").clicked() { browse = Some(Some(index)); }
                                            if ui.add_enabled(index > 0, egui::Button::new("↑")).clicked() { swap = Some((index, index - 1)); }
                                            if ui.add_enabled(index + 1 < count, egui::Button::new("↓")).clicked() { swap = Some((index, index + 1)); }
                                            let button = ui.button("Remove");
                                            record(&mut self.ui_controls, &format!("ui.project_remove.{index}"), &button);
                                            if button.clicked() { remove = Some(index); }
                                        });
                                    });
                                }
                            });
                            if let Some(index) = remove { form.import_paths.remove(index); }
                            else if let Some((a,b)) = swap { form.import_paths.swap(a,b); }
                            ui.horizontal(|ui| {
                                let add = ui.add_enabled(form.import_paths.len() < 128, egui::Button::new("+ Add"));
                                record(&mut self.ui_controls, "ui.project_add", &add);
                                if add.clicked() { form.import_paths.push(".".into()); }
                                if ui.add_enabled(form.import_paths.len() < 128, egui::Button::new("Add folder…")).clicked() { browse = Some(None); }
                            });
                        });
                    }
                    ui.horizontal(|ui| {
                        let button = ui.add_enabled(!busy && dirty, egui::Button::new("Save"));
                        record(&mut self.ui_controls, "ui.project_save", &button);
                        save = button.clicked();
                        let button = ui.add_enabled(!busy && dirty, egui::Button::new("Revert"));
                        record(&mut self.ui_controls, "ui.project_revert", &button);
                        revert = button.clicked();
                        let button = ui.button("Close");
                        record(&mut self.ui_controls, "ui.project_close", &button);
                        hide = button.clicked();
                        if dirty { ui.label("Unsaved project settings"); }
                    });
                }
            });
        self.project_panel.visible = visible && !hide;
        if let Some(raw) = mode {
            if let Err(error) = self.project_panel.switch_mode(raw) { self.project_panel.error = Some(error); }
        }
        if let Some(index) = browse {
            if let Some(project) = &self.project_panel.project {
                let dialog = rfd::FileDialog::new().set_directory(project.path.parent().unwrap_or(Path::new(".")));
                if let Some(folder) = dialog.pick_folder() {
                    match project.relative_folder(&folder) {
                        Ok(path) => if let Some(form) = &mut self.project_panel.form {
                            if let Some(index) = index { form.import_paths[index] = path; }
                            else { form.import_paths.push(path); }
                        },
                        Err(error) => self.project_panel.error = Some(error),
                    }
                }
            }
        }
        if revert {
            if let Some(project) = self.project_panel.project.clone() { self.project_panel.reset(&project); }
        }
        if save {
            if let Some(mut project) = self.project_panel.project.clone() {
                match self.project_panel.effective_text() {
                    Ok(draft) => self.project_panel.start(false, ctx, move || {
                        project.save_text(&draft)?;
                        Ok(project)
                    }),
                    Err(error) => self.project_panel.error = Some(error),
                }
            }
        }
    }
}

fn record(controls: &mut Vec<serde_json::Value>, id: &str, response: &egui::Response) {
    if response.rect.is_positive() {
        controls.push(json!({"command":id,"enabled":response.enabled(),
            "rect":{"x":response.rect.min.x,"y":response.rect.min.y,"width":response.rect.width(),"height":response.rect.height()}}));
    }
}
