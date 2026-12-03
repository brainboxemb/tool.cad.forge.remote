#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod capture;
mod build_identity;
mod theme;
mod parameter_ui;
mod validation_ui;
mod communication_ui;
#[cfg(feature="incoming-mcp")]
mod incoming_mcp;
#[cfg(feature="incoming-mcp")]
mod incoming_mcp_ui;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const REVISION: &str = match option_env!("FORGE_REMOTE_BUILD_REVISION") { Some(value) => value, None => "local build" };
mod control;

use forge_cad_remote::{commands::Command, workspace::Workspace, document_io, execution::{Execution, Mode, NativeBackend, Reply, Work}, native};
use serde_json::{Value, json};
use forge_cad_remote::communication;
use forge_cad_remote::parameters::Draft;

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

struct Editor {
    document: Workspace,
    validation: Option<forge_cad_remote::validation::ValidationService>,
    execution: Execution,
    output: String,
    pending: Option<Receiver<(Reply, communication::Snapshot)>>,
    trace: String,
    trace_rows: communication::Snapshot,
    live_trace: Option<communication::LiveTrace>,
    parameters: Option<Value>,
    parameter_draft: Option<Draft>,
    pending_run_confirm: bool,
    parameter_table: Option<Value>,
    parameter_filter: forge_cad_remote::parameters::table::Filter,
    output_tab: OutputTab,
    editor_docked: bool,
    dock_expanded: bool,
    dock_height: f32,
    dock_preferred_height: f32,
    dark: bool,
    close_prompt: bool,
    close_approved: bool,
    close_error: Option<String>,
    about_open: bool,
    source_widget_id: Option<egui::Id>,
    source_selection: Option<(u64,u64,egui::text::CCursorRange)>,

    control: Option<Receiver<control::Request>>,
    ui_controls: Vec<Value>,
    workspace: Option<PathBuf>,
    capture: capture::Capture,
    rendered_frames: u64,
    #[cfg(feature="incoming-mcp")]
    incoming: incoming_mcp_ui::Incoming,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OutputTab { Output, Communication, Parameters, Problems }

impl Default for Editor {
    fn default() -> Self {
        Self {
            document: Workspace::default(),
            validation: validation_ui::installed(),
            execution: Execution::default(),
            output: "Open a Python file or start typing. Connect to the running CAD application.".into(),
            pending: None,
            trace: String::new(),
            trace_rows: Default::default(),
            live_trace: None,
            parameters: None,
            parameter_draft: None,
            pending_run_confirm: false,
            parameter_table: None,
            parameter_filter: Default::default(),
            output_tab: OutputTab::Output,
            editor_docked: true,
            dock_expanded: true,
            dock_height: 210.0,
            dock_preferred_height: 210.0,
            dark: true,
            close_prompt: false,
            close_approved: false,
            close_error: None,
            about_open: false,
            source_widget_id: None,
            source_selection: None,

            control: None,
            ui_controls: Vec::new(),
            workspace: None,
            capture: capture::Capture::default(),
            rendered_frames: 0,
            #[cfg(feature="incoming-mcp")]
            incoming: incoming_mcp_ui::Incoming::default(),
        }
    }
}

impl Editor {
    fn draft_dirty(&self) -> bool {
        self.parameter_draft.as_ref().is_some_and(Draft::dirty)
    }

    fn clear_parameters(&mut self) {
        self.parameters = None;
        self.parameter_draft = None;
        self.parameter_table = None;
        self.parameter_filter = Default::default();
    }

    fn enabled(&self, command: Command) -> bool {
        let idle = !self.execution.busy() && !self.close_prompt && !self.close_approved && !self.pending_run_confirm;
        match command {
            Command::Open | Command::New | Command::SelectTab | Command::CloseTab | Command::SetSource | Command::Connect | Command::Configure | Command::Mode => idle && !self.draft_dirty(),
            Command::Save | Command::SaveAs => idle,
            Command::Build => idle && !self.draft_dirty() && self.execution.connected() && self.document.can_build(),
            Command::Screenshot => !self.capture.busy(),
            _ => true,
        }
    }

    fn local_enabled(&self,command:Command)->bool{
        if self.pending_run_confirm{return false;}
        if command==Command::Build{
            !self.execution.busy()&&!self.close_prompt&&!self.close_approved&&self.execution.connected()&&self.document.can_build()
        }else{self.enabled(command)}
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
            Command::Info | Command::Source | Command::Tabs | Command::Connection => Self::read_command(&self.document,&self.execution,command),
            Command::Commands => Ok(json!(Command::ALL.map(|c| json!({
                "id":c.id(),"label":c.label(),"enabled":self.enabled(c),"remote":self.remote_enabled(c),"input_schema":c.schema()
            })))),
            Command::New | Command::SelectTab | Command::CloseTab => {
                match command {
                    Command::New => self.document.new_tab()?,
                    Command::SelectTab => self.document.select(params["id"].as_u64().ok_or("Missing tab ID")?)?,
                    Command::CloseTab => self.document.close(params["id"].as_u64().ok_or("Missing tab ID")?)?,
                    _ => unreachable!(),
                }
                self.clear_parameters();
                Ok(self.document.tab_list())
            }
            Command::Save => {
                let path = self.document.path().ok_or("Choose Save As for an untitled file")?.to_owned();
                self.document.save_as(path, true)?;
                self.output = "Saved local source.".into();
                Ok(self.document.snapshot())
            }
            Command::SetSource => {
                let source = params["source"].as_str().ok_or("Missing source")?;
                let revision = params["expected_revision"].as_u64().ok_or("Missing source revision")?;
                self.document.set_source(source, revision, params["replace_dirty"] == true)?;
                self.clear_parameters();
                Ok(json!({"revision":self.document.revision(),"dirty":self.document.dirty()}))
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
                    self.document.save_as(path, !remote)?;
                    self.output = "Saved local source.".into();
                } else {
                    self.document.open(path)?;
                    self.clear_parameters();
                    self.output = "Opened local source. No build executed.".into();
                }
                Ok(json!({"revision":self.document.revision(),"dirty":self.document.dirty()}))
            }
            Command::Connect => {
                let work = self.execution.begin_connect()?;
                self.output = "Connecting…".into();
                self.trace.clear(); self.trace_rows=Default::default();
                self.clear_parameters();
                self.output_tab = OutputTab::Output;
                self.start(work, ctx);
                Ok(json!({"state":"connecting"}))
            }
            Command::Build => {
                let (_run_id,work) = self.execution.begin_model_run(&self.document.active_model())?;
                self.output = "Running…".into();
                self.trace.clear(); self.trace_rows=Default::default();
                self.clear_parameters();
                self.output_tab = OutputTab::Output;
                self.start(work, ctx);
                Ok(self.execution.build_status())
            }
            Command::BuildStatus => Ok(self.execution.build_status()),
            Command::Mode => {
                let mode = if params["mode"] == "native" { Mode::Native } else { Mode::Plugin };
                self.execution.set_mode(mode)?;
                self.clear_parameters();
                self.output = if mode == Mode::Native { "Native mode selected; reconnect to SolidCraft." } else { "Plugin mode selected; requires matching experimental plugin API." }.into();
                Ok(json!({"mode":mode.name()}))
            }
            Command::Configure => {
                let cli = params["cli"].as_str().ok_or("Missing CLI")?.to_owned();
                let port = params["port"].as_u64().ok_or("Missing port")? as u16;
                self.execution.configure(cli, port)?;
                self.clear_parameters();
                Ok(json!({"port":port}))
            }
            Command::UiState => Ok(json!({"incoming_mcp":self.incoming_status(),"ai_origin":self.document.ai_origin(),"controls":self.ui_controls,"source_selection":self.source_selection.filter(|(tab,rev,_)|*tab==self.document.active_id()&&*rev==self.document.revision()).map(|(_,_,range)|json!({"anchor":usize::from(range.secondary.index),"cursor":usize::from(range.primary.index)})),"frame":self.rendered_frames,"dark":self.dark,
                "communication":self.trace,"communication_timeline":self.trace_rows.as_json(),"parameters":self.parameters,"parameter_table":self.parameter_table,
                "parameter_pending":self.parameter_draft.as_ref().map(Draft::pending),"pending_run_confirm":self.pending_run_confirm,
                "editor_docked":self.editor_docked,"dock_expanded":self.dock_expanded,"dock_height":self.dock_height,"close_prompt":self.close_prompt,"close_error":self.close_error,"about_open":self.about_open,
                "validation":validation_ui::snapshot(self.validation.as_ref(), &self.document),
                "output_tab":match self.output_tab { OutputTab::Output=>"output", OutputTab::Communication=>"communication", OutputTab::Parameters=>"parameters", OutputTab::Problems=>"problems" }})),
            Command::Screenshot => self.capture.start(ctx),
            Command::ScreenshotStatus => self.capture.status(params["capture_id"].as_u64().ok_or("Missing capture ID")?),
            Command::Theme => {
                self.dark = params["dark"].as_bool().ok_or("Missing theme")?;
                theme::apply(ctx,self.dark);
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
        let label = if command == Command::Connect && self.execution.connected() { "Reconnect" } else { command.label() };
        let enabled = self.local_enabled(command);
        let mut button = egui::Button::new(label);
        if command == Command::Build && enabled {
            let (fill, ink) = theme::run_colors(self.dark);
            button = egui::Button::new(egui::RichText::new(label).strong().color(ink))
                .fill(fill);
        }
        let response = ui.push_id(command.id(), |ui| ui.add_enabled(enabled, button)).inner;
        self.record_control(command, &response);
        if response.clicked() { self.local_file_action(command, ctx); }
    }

    fn local_file_action(&mut self, command: Command, ctx: &egui::Context) {
        if !self.local_enabled(command) { return; }
        if command==Command::Build&&self.draft_dirty(){
            self.pending_run_confirm=true;
            return;
        }
        if command == Command::Open {
            if let Some(paths) = rfd::FileDialog::new().add_filter("Python", &["py"]).pick_files() {
                for path in paths {
                    if let Some(name) = path.to_str() {
                        self.ui_command(Command::Open, json!({"path":name}), ctx);
                    } else { self.output = "Non-UTF-8 path is unsupported.".into(); }
                }
            }
        } else {
            if command == Command::SaveAs || (command == Command::Save && self.document.path().is_none()) {
                let dialog = rfd::FileDialog::new().add_filter("Python", &["py"]);
                let path = dialog.set_file_name("model.py").save_file();
                if let Some(path) = path {
                    if let Some(name) = path.to_str() { self.ui_command(if command == Command::Save {Command::SaveAs} else {command}, json!({"path":name}), ctx); }
                    else { self.output = "Non-UTF-8 path is unsupported.".into(); }
                }
            } else { self.ui_command(command, json!({}), ctx); }
        }
    }

    fn show_pending_run(&mut self,ctx:&egui::Context){
        if !self.pending_run_confirm{return;}
        if self.close_prompt||self.close_approved{
            self.pending_run_confirm=false;return;
        }
        let count=self.parameter_draft.as_ref().map_or(0,|d|d.pending().len());
        let response=egui::Modal::new(egui::Id::new("pending-parameter-run")).show(ctx,|ui|{
            ui.heading("Run Python source?");
            ui.label(format!("{count} unapplied parameter change(s). Run uses the Python source, not these temporary values."));
            ui.label("The current CAD design is not modified. To use the pending values instead, cancel and choose Apply to new CAD tab.");
            let mut action=0;
            ui.horizontal(|ui|{
                for (id,label,value) in [("ui.pending_run_cancel","Cancel",1),("ui.pending_run_discard","Discard changes and Run",2)]{
                    let r=ui.button(label);
                    self.ui_controls.push(json!({"command":id,"enabled":r.enabled(),
                        "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
                    if r.clicked(){action=value;}
                }
            });
            action
        });
        if response.inner!=0||response.should_close(){
            self.pending_run_confirm=false;
            if response.inner==2&&self.local_enabled(Command::Build){
                if let Some(draft)=self.parameter_draft.as_mut(){draft.revert();}
                self.ui_command(Command::Build,json!({}),ctx);
            }
        }
    }

    fn show_close_prompt(&mut self, ctx: &egui::Context) {
        if !self.close_prompt { return; }
        let busy = self.execution.busy();
        #[cfg(feature="incoming-mcp")]
        let busy = busy || self.incoming.assistant_busy();
        let dirty = self.document.any_dirty();
        let parameter_dirty = self.draft_dirty();
        let response = egui::Modal::new(egui::Id::new("close-application")).show(ctx, |ui| {
            ui.heading("Close Forge CAD Remote?");
            if busy {
                ui.label("An operation is still running. The CAD or Assistant worker must finish before closing.");
            } else if dirty {
                ui.label("One or more Python tabs contain unsaved changes.");
            } else {
                ui.label("The operation has finished. Close the application?");
            }
            if parameter_dirty { ui.label("Pending CAD edits have not been applied and will be discarded if you close."); }
            if let Some(error) = &self.close_error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            let mut action = 0;
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel");
                self.ui_controls.push(json!({"command":"ui.close_cancel","enabled":true,
                    "rect":{"x":cancel.rect.min.x,"y":cancel.rect.min.y,"width":cancel.rect.width(),"height":cancel.rect.height()}}));
                if cancel.clicked() { action = 1; }
                if !busy {
                    if dirty {
                        let save = ui.button("Save all and close");
                        self.ui_controls.push(json!({"command":"ui.close_save","enabled":true,
                            "rect":{"x":save.rect.min.x,"y":save.rect.min.y,"width":save.rect.width(),"height":save.rect.height()}}));
                        if save.clicked() { action = 2; }
                    }
                    let discard = ui.button(if dirty || parameter_dirty {"Discard and close"} else {"Close"});
                    self.ui_controls.push(json!({"command":"ui.close_discard","enabled":true,
                        "rect":{"x":discard.rect.min.x,"y":discard.rect.min.y,"width":discard.rect.width(),"height":discard.rect.height()}}));
                    if discard.clicked() { action = 3; }
                }
            });
            action
        });
        match response.inner {
            1 => { self.close_prompt = false; self.close_error = None; }
            2 => {
                match self.document.save_all(|id| rfd::FileDialog::new()
                    .add_filter("Python", &["py"]).set_file_name(format!("model-{id}.py")).save_file()) {
                    Ok(()) => self.approve_close(ctx),
                    Err(error) => self.close_error = Some(error),
                }
            }
            3 => self.approve_close(ctx),
            _ if response.should_close() => { self.close_prompt = false; self.close_error = None; }
            _ => {}
        }
    }

    fn approve_close(&mut self, ctx: &egui::Context) {
        self.close_approved = true;
        self.close_prompt = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn incoming_status(&self)->Value{
        #[cfg(feature="incoming-mcp")]
        { return self.incoming.status(); }
        #[cfg(not(feature="incoming-mcp"))]
        { Value::Null }
    }

    fn read_command(document:&Workspace,execution:&Execution,command:Command)->Result<Value,String>{
        match command{
            Command::Info=>Ok(json!({"name":"Forge CAD Remote","version":VERSION,"revision":REVISION,
                "control_version":1,"native_runtime":cfg!(feature="native-runtime"),
                "instance":std::process::id(),"build_identity":build_identity::metadata()})),
            Command::Source=>Ok(document.snapshot()),
            Command::Tabs=>Ok(document.tab_list()),
            Command::Connection=>Ok(execution.connection_status()),
            _=>Err("Not a read command".into()),
        }
    }

    #[cfg(feature="incoming-mcp")]
    fn poll_incoming(&mut self,ctx:&egui::Context){
        let blocked=!self.enabled(Command::SetSource);
        let before=self.document.revision();
        let execution=&self.execution;
        self.incoming.poll(&mut self.document,execution,blocked,self.validation.as_mut(),|document,command,_|Self::read_command(document,execution,command));
        if self.document.revision()!=before{self.clear_parameters();self.source_selection=None;}
        if self.incoming.proposal_mode()||self.incoming.lifecycle_busy(){ctx.request_repaint_after(std::time::Duration::from_millis(250));}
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

    fn show_parameters(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let binding = self.execution.parameter_binding(self.document.active_id(), self.document.revision());
        let enabled = !self.close_prompt && !self.close_approved && !self.execution.busy();
        if self.parameters.is_some()&&parameter_ui::refresh_button(ui,enabled&&!self.draft_dirty()&&self.execution.connected()&&self.execution.mode()==Mode::Native,&mut self.ui_controls){
            match self.execution.begin_parameter_refresh(){
                Ok(work)=>{
                    self.trace.clear();self.trace_rows=Default::default();
                    self.output="Reading current SolidCraft parameters…".into();self.start(work,ctx);
                    return;
                }
                Err(error)=>self.output=error,
            }
        }
        if let Some(draft) = self.parameter_draft.as_mut() {
            let action = parameter_ui::show(ui, draft, binding.as_ref(), enabled, &mut self.ui_controls,
                self.parameter_table.as_ref(), &mut self.parameter_filter);
            if action == parameter_ui::Action::Apply {
                let work = self.execution.begin_parameter_edit(draft, self.document.active_id(), self.document.revision());
                match work {
                    Ok(work) => {
                        self.clear_parameters();
                        self.trace.clear(); self.trace_rows=Default::default();
                        self.output = "Applying parameters to a new CAD tab…".into();
                        self.start(work, ctx);
                    }
                    Err(error) => self.output = error,
                }
            }
        } else {
            if self.execution.busy() { ui.label("CAD operation in progress…"); }
            else {
                if self.parameter_table.as_ref().is_some_and(|table|parameter_ui::show_read_only(ui,&mut self.ui_controls,table,&mut self.parameter_filter)){return;}
                if let Some(rows) = self.parameters.as_ref().and_then(Value::as_array) {
                            if rows.is_empty() { ui.label("No user parameters in the last generated design."); }
                            else {
                                egui::Grid::new("parameter_snapshot").striped(true).show(ui, |ui| {
                                    for heading in ["Name", "Expression", "Value", "Unit"] { ui.strong(heading); }
                                    ui.end_row();
                                    for row in rows {
                                        ui.label(row["name"].as_str().unwrap_or(""));
                                        ui.label(row["expression"].as_str().unwrap_or(""));
                                        ui.label(row["text"].as_str().map(str::to_owned).unwrap_or_else(||
                                            row["display_value"].as_f64().map(|v| v.to_string()).unwrap_or_else(|| "—".into())));
                                        ui.label(row["unit"].as_str().unwrap_or(""));
                                        ui.end_row();
                                    }
                                });
                            }
                        } else { ui.label("Run the current source to read the generated design's user parameters."); }
            }
        }
    }

    fn start(&mut self, work: Work, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let live=communication::LiveTrace::default();
        self.live_trace=Some(live.clone());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            communication::begin_live(live);
            let reply = work.run(&NativeBackend);
            let _ = tx.send((reply, communication::finish_snapshot()));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        if let Some(trace)=self.live_trace.as_ref().and_then(communication::LiveTrace::rows_snapshot){
            self.trace=trace.text(); self.trace_rows=trace;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((reply, trace)) => {
                    self.pending = None;
                    self.live_trace=None;
                    self.trace = trace.text(); self.trace_rows=trace;
                    let built = matches!(&reply, Reply::Built(_));
                    let refreshed=matches!(&reply,Reply::Refreshed(_));
                    if let Reply::Refreshed(Ok(observed))=&reply{
                        self.parameters=observed.table.as_array().map(|rows|Value::Array(rows.iter().filter(|r|r["source"]=="user").cloned().collect()));
                        self.parameter_table=Some(observed.table.clone());
                    }
                    if let Reply::Built(Ok(output)) = &reply {
                        self.parameters = output.result["parameters"].as_array().map(|_| output.result["parameters"].clone());
                        self.parameter_table = output.result["parameter_table"].as_array().map(|_| output.result["parameter_table"].clone());
                    }
                    let completed=self.execution.complete(reply);
                    if refreshed&&completed.is_err(){self.clear_parameters();}
                    self.output=completed.unwrap_or_else(|error|error);
                    if built||refreshed {
                        self.parameter_draft = self.execution.parameter_binding(self.document.active_id(), self.document.revision())
                            .and_then(|binding| self.parameters.as_ref().and_then(|rows| Draft::from_snapshot(binding, rows).ok()));
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.live_trace=None;
                    self.execution.worker_lost();
                    self.clear_parameters();
                    self.output = "Worker ended. Reconnect and verify the CAD document.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }
}

impl Editor {
    fn show_source(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,busy:bool){
        ui.horizontal(|ui|{
            ui.strong("ForgeScript Editor");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                let r=ui.button(if self.editor_docked{"Undock"}else{"Dock"});
                self.ui_controls.push(json!({"command":"ui.editor_dock_toggle","enabled":r.enabled(),
                    "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
                if r.clicked(){self.editor_docked=!self.editor_docked;}
            });
        });
        let tabs = self.document.tab_list();
        let active = self.document.active_id();
        egui::ScrollArea::horizontal().id_salt("source_tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for row in tabs["tabs"].as_array().expect("tabs") {
                    let id = row["id"].as_u64().expect("id");
                    let name = row["name"].as_str().unwrap_or("Untitled");
                    let dirty = row["dirty"] == true;
                    ui.push_id(id, |ui| {
                        let tab = ui.add_enabled(!busy, egui::Button::selectable(id == active, format!("{name}{}", if dirty {" *"} else {""})));
                        if tab.clicked() { self.ui_command(Command::SelectTab, json!({"id":id}), ctx); }
                        if ui.add_enabled(!busy, egui::Button::new("×")).on_hover_text("Close tab (save unsaved changes first)").clicked() {
                            self.ui_command(Command::CloseTab, json!({"id":id}), ctx);
                        }
                    });
                }
            });
        });
        ui.separator();
        let label = self.document.path().map(|p| p.display().to_string()).unwrap_or_else(|| "Untitled.py".into());
        // Keep the Problems entry visible even when the Assistant narrows
        // the editor or long model metadata occupies the header.
        ui.horizontal(|ui| {
            let status=validation_ui::snapshot(self.validation.as_ref(), &self.document);
            let r=ui.button(validation_ui::label(&status)).on_hover_text("Open Problems for this exact source revision; validation never runs CAD.");
            self.ui_controls.push(json!({"command":"ui.editor_validation_status","enabled":true,
                "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
            if r.clicked(){self.output_tab=OutputTab::Problems;self.dock_expanded=true;}
        });
        ui.horizontal_wrapped(|ui| {
            ui.strong(label);
            if self.document.dirty() { ui.label("Modified"); }
            if self.document.ai_origin(){ui.colored_label(ui.visuals().warn_fg_color,"AI-originated · Run blocked");}
            ui.label(format!("{} bytes", self.document.source().len()));
        });
        let mut line_action = None;
        ui.horizontal(|ui| {
            use forge_cad_remote::editor_comments::Action;
            for (id,label,action) in [("ui.editor_comment","Comment",Action::Comment),
                                     ("ui.editor_uncomment","Uncomment",Action::Uncomment)] {
                let response=ui.add_enabled(self.enabled(Command::SetSource) && !self.document.source().is_empty(),egui::Button::new(label))
                    .on_hover_text("Selected lines, or the current line");
                self.ui_controls.push(json!({"command":id,"enabled":response.enabled(),
                    "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                        "width":response.rect.width(),"height":response.rect.height()}}));
                if response.clicked(){line_action=Some(action);}
            }
        });
        let mut region_action=None;
        match forge_cad_remote::editor_regions::discover(self.document.source()){
            Ok(regions) if !regions.is_empty()=>{
                egui::ScrollArea::horizontal().id_salt("source_regions").show(ui,|ui|{
                    ui.horizontal(|ui|{
                        ui.label("Regions:");
                        for region in regions{
                            let mut enabled=region.enabled;
                            let response=ui.push_id((self.document.active_id(),region.start),|ui|
                                ui.add_enabled(self.enabled(Command::SetSource),
                                    egui::Checkbox::new(&mut enabled,region.name))).inner
                                .on_hover_text("Include or exclude this section in the saved Python source");
                            let id=format!("ui.region.{}",region.start);
                            if ui.is_rect_visible(response.rect){
                                self.ui_controls.push(json!({"command":id,"enabled":response.enabled(),
                                    "checked":region.enabled,"rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                                        "width":response.rect.width(),"height":response.rect.height()}}));
                            }
                            if response.changed(){
                                region_action=Some((region.start,enabled,self.document.revision()));
                            }
                        }
                    });
                });
            }
            Ok(_)=>{}
            Err(error)=>{ui.colored_label(ui.visuals().warn_fg_color,format!("Regions unavailable: {error}"));}
        }
        ui.separator();
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            let remembered=self.source_selection.filter(|(tab,rev,_)|*tab==self.document.active_id()&&*rev==self.document.revision()).map(|(_,_,range)|range);
            let mut draft = self.document.source().to_owned();
            let mut output = ui.push_id((Command::SetSource.id(), self.document.active_id()), |ui|
                ui.add_enabled_ui(self.enabled(Command::SetSource), |ui|
                    egui::TextEdit::multiline(&mut draft).id(egui::Id::new(("source_editor", self.document.active_id())))
                    .font(egui::TextStyle::Monospace).code_editor()
                    .desired_width(f32::INFINITY).desired_rows(25).show(ui)).inner).inner;
            let id=output.response.id;
            self.source_widget_id=Some(id);
            self.record_control(Command::SetSource,&output.response);
            if output.response.changed(){
                self.ui_command(Command::SetSource,json!({"source":draft,"expected_revision":self.document.revision(),"replace_dirty":true}),ctx);
            }
            if output.response.has_focus(){
                if let Some(range)=output.cursor_range.or_else(||output.state.cursor.char_range()){
                    self.source_selection=Some((self.document.active_id(),self.document.revision(),range));
                }
            }
            if line_action.is_some() || region_action.is_some(){
                use egui::text::{CCursor,CCursorRange};
                let count=self.document.source().chars().count();
                // A pointer click on a toolbar button can remove TextEdit focus.
                // Use the last focused selection for this exact tab/revision.
                let previous=remembered.or(output.cursor_range).or_else(||output.state.cursor.char_range())
                    .unwrap_or_else(||CCursorRange::one(CCursor::new(count)));
                let before=self.document.source().to_owned();
                let selection=CCursorRange::two(CCursor::new(usize::from(previous.secondary.index).min(count)),
                    CCursor::new(usize::from(previous.primary.index).min(count)));
                let anchor=selection.secondary.index.into();
                let cursor=selection.primary.index.into();
                let edit=if let Some(action)=line_action{
                    forge_cad_remote::editor_comments::transform(&before,anchor,cursor,action)
                }else if let Some((start,enabled,revision))=region_action{
                    if revision!=self.document.revision(){Err("Stale region source revision")}
                    else{forge_cad_remote::editor_regions::transform(&before,start,enabled,anchor,cursor)}
                }else{unreachable!()};
                match edit{
                    Ok(edit) if edit.source!=before=>{
                        let after=CCursorRange::two(CCursor::new(edit.anchor),CCursor::new(edit.cursor));
                        let params=json!({"source":edit.source,"expected_revision":self.document.revision(),"replace_dirty":true});
                        match self.execute(Command::SetSource,params,ctx,false){
                            Ok(_)=>{
                                let mut undo=output.state.undoer();
                                undo.add_undo(&(selection,before));
                                undo.add_undo(&(after,self.document.source().to_owned()));
                                output.state.set_undoer(undo);
                                output.state.cursor.set_char_range(Some(after));
                                self.source_selection=Some((self.document.active_id(),self.document.revision(),after));
                                output.state.store(ctx,id);
                                ctx.memory_mut(|m|m.request_focus(id));
                                ctx.request_repaint();
                            }
                            Err(error)=>self.output=error,
                        }
                    }
                    Ok(_)=>{ctx.memory_mut(|m|m.request_focus(id));}
                    Err(error)=>self.output=error.to_owned(),
                }
            }
        });
    }
}

impl eframe::App for Editor {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        if self.pending.is_some(){
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            #[cfg(feature="incoming-mcp")]
            self.incoming.close_requested();
            #[cfg(feature="incoming-mcp")]
            let assistant_busy=self.incoming.assistant_busy();
            #[cfg(not(feature="incoming-mcp"))]
            let assistant_busy=false;
            if !assistant_busy && (self.close_approved || (!self.close_prompt && !self.document.any_dirty() && !self.draft_dirty() && !self.execution.busy())) {
                return;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_prompt = true;
            ctx.request_repaint();
        }
        self.capture.poll();
        self.poll_control(ctx);
        #[cfg(feature="incoming-mcp")]
        self.poll_incoming(ctx);
        if let Some(service)=self.validation.as_mut(){
            service.poll(&self.document,std::time::Instant::now());
            if service.busy(){ctx.request_repaint_after(std::time::Duration::from_millis(50));}
        }
        // WGPU readback completes asynchronously; keep presenting while a real capture is pending.
        if self.capture.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.rendered_frames += 1;
        self.ui_controls.clear();
        let host = self.execution.host_build();
        let mut close_about = false;
        let controls = &mut self.ui_controls;
        egui::Window::new("About Forge CAD Remote").open(&mut self.about_open)
            .default_width(510.0).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .resizable(false).show(&ctx, |ui| {
                // Scroll only the metadata. The action buttons remain visible even on a short viewport.
                let height = (ctx.content_rect().height() - 150.0).clamp(100.0, 360.0);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| build_identity::about(ui, host));
                ui.separator();
                ui.horizontal(|ui| {
                    let copy = ui.button("Copy build information");
                    let close = ui.button("Close");
                    for (id, response) in [("ui.about_copy", &copy), ("ui.about_close", &close)] {
                        if ui.is_rect_visible(response.rect) {
                            controls.push(json!({"command":id,"enabled":response.enabled(),
                                "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                                    "width":response.rect.width(),"height":response.rect.height()}}));
                        }
                    }
                    if copy.clicked() { build_identity::copy_information(&ctx); }
                    close_about = close.clicked();
                });
            });
        if close_about { self.about_open = false; }
        let busy = self.execution.busy();
        if !busy && !self.close_prompt && !self.close_approved {
            for (key, modifiers, command) in [
                (egui::Key::N, egui::Modifiers::COMMAND, Command::New),
                (egui::Key::O, egui::Modifiers::COMMAND, Command::Open),
                (egui::Key::S, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Command::SaveAs),
                (egui::Key::S, egui::Modifiers::COMMAND, Command::Save),
            ] {
                if ctx.input_mut(|input| input.consume_key(modifiers,key)) {
                    self.local_file_action(command,&ctx);
                }
            }
        }
        egui::Panel::top("toolbar").resizable(false).show(root, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    self.command_button(ui, Command::New, &ctx);
                    self.command_button(ui, Command::Open, &ctx);
                    self.command_button(ui, Command::Save, &ctx);
                    self.command_button(ui, Command::SaveAs, &ctx);
                    ui.separator();
                    if ui.button("Exit").clicked() { ui.close(); ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
                });
                ui.menu_button("Edit", |ui| {
                    for (label, action) in [
                        ("Cut", egui::ViewportCommand::RequestCut),
                        ("Copy", egui::ViewportCommand::RequestCopy),
                        ("Paste", egui::ViewportCommand::RequestPaste),
                    ] {
                        if ui.add_enabled(!busy && self.source_widget_id.is_some(),egui::Button::new(label)).clicked() {
                            ui.close();
                            if let Some(id) = self.source_widget_id {
                                ctx.memory_mut(|memory| memory.request_focus(id));
                                ctx.send_viewport_cmd(action);
                            }
                        }
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui.button(if self.dock_expanded {"Collapse diagnostics"} else {"Expand diagnostics"}).clicked() {
                        self.dock_expanded = !self.dock_expanded;
                        ui.close();
                    }
                });
                let tools=ui.menu_button("Tools", |ui| {
                    self.command_button(ui, Command::Connect, &ctx);
                    self.command_button(ui, Command::Build, &ctx);
                    #[cfg(feature="incoming-mcp")]
                    if !self.close_prompt && !self.close_approved {
                        self.incoming.menu(ui,&mut self.ui_controls);
                    }
                }).response;
                self.ui_controls.push(json!({"command":"ui.tools_menu","enabled":tools.enabled(),
                    "rect":{"x":tools.rect.min.x,"y":tools.rect.min.y,"width":tools.rect.width(),"height":tools.rect.height()}}));
                let help = ui.menu_button("Help", |ui| {
                    ui.strong("Forge CAD Remote");
                    let about = ui.button("About…");
                    self.ui_controls.push(json!({"command":"ui.about","enabled":true,
                        "rect":{"x":about.rect.min.x,"y":about.rect.min.y,"width":about.rect.width(),"height":about.rect.height()}}));
                    if about.clicked() { self.about_open = true; ui.close(); }
                    ui.label("See user_manual.md and developer_manual.md in the portable folder.");
                }).response;
                self.ui_controls.push(json!({"command":"ui.help_menu","enabled":help.enabled(),
                    "rect":{"x":help.rect.min.x,"y":help.rect.min.y,"width":help.rect.width(),"height":help.rect.height()}}));
                ui.separator();
                let response = ui.push_id(Command::Theme.id(), |ui| ui.button(if self.dark { "Light" } else { "Dark" })).inner;
                self.record_control(Command::Theme, &response);
                if response.clicked() {
                    self.ui_command(Command::Theme, json!({"dark":!self.dark}), &ctx);
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label("SolidCraft CLI");
                let mut cli = self.execution.cli().to_owned();
                let mut port = self.execution.port();
                let mut cli_changed = ui.add_enabled(self.enabled(Command::Configure),
                    egui::TextEdit::singleline(&mut cli).desired_width(240.0)).changed();
                let browse = ui.add_enabled(self.enabled(Command::Configure), egui::Button::new("Browse…"))
                    .on_hover_text("Select the matching SolidCraft CLI executable");
                if browse.clicked() {
                    let dialog = rfd::FileDialog::new();
                    #[cfg(windows)]
                    let dialog = dialog.add_filter("Executable", &["exe"]);
                    if let Some(path) = dialog.pick_file() {
                        if let Some(name) = path.to_str() {
                            cli = name.to_owned();
                            cli_changed = true;
                        } else {
                            self.output = "Non-UTF-8 CLI path is unsupported.".into();
                        }
                    }
                }
                ui.label("Port");
                let port_changed = ui.add_enabled(self.enabled(Command::Configure), egui::DragValue::new(&mut port).range(1..=65535)).changed();
                if cli_changed || port_changed { self.ui_command(Command::Configure, json!({"cli":cli,"port":port}), &ctx); }
                self.command_button(ui, Command::Connect, &ctx);
                if busy { ui.spinner(); }
                else if self.execution.connected() {
                    ui.label("Connected").on_hover_text("Last verified desktop. Run rechecks its document and revision.");
                } else { ui.label("Disconnected"); }
            });
            ui.horizontal(|ui| {
                self.command_button(ui, Command::New, &ctx);
                self.command_button(ui, Command::Open, &ctx);
                self.command_button(ui, Command::Save, &ctx);
                self.command_button(ui, Command::SaveAs, &ctx);
                ui.separator();
                ui.label("Execution");
                let mut mode = self.execution.mode() == Mode::Native;
                let response = ui.add_enabled_ui(self.enabled(Command::Mode), |ui| {
                    egui::ComboBox::from_id_salt(Command::Mode.id()).selected_text(if mode {"Native"} else {"Plugin"}).show_ui(ui, |ui| {
                        ui.selectable_value(&mut mode, true, "Native");
                        ui.selectable_value(&mut mode, false, "Plugin (experimental)");
                    }).response
                }).inner;
                self.record_control(Command::Mode, &response);
                if mode != (self.execution.mode() == Mode::Native) {
                    self.ui_command(Command::Mode, json!({"mode":if mode {"native"} else {"plugin"}}), &ctx);
                }
                self.command_button(ui, Command::Build, &ctx);
            });
        });
        // A persistent status strip is separate from the resizable diagnostics dock.
        egui::Panel::bottom("status").resizable(false).show(root, |ui| {
            ui.horizontal(|ui| {
                let (color,label) = if busy {
                    (ui.visuals().warn_fg_color, "Working")
                } else if self.execution.connected() {
                    (theme::connected_color(self.dark), "Connected")
                } else { (ui.visuals().weak_text_color(), "Disconnected") };
                ui.colored_label(color, "●");
                ui.label(label);
                ui.separator();
                ui.label(format!("127.0.0.1:{}", self.execution.port()));
                ui.separator();
                // The floating Assistant can cover the editor header. Keep
                // revision-specific Problems reachable from the global status.
                let validation=validation_ui::snapshot(self.validation.as_ref(), &self.document);
                let r=ui.button(validation_ui::label(&validation))
                    .on_hover_text("Open Problems for the active model revision; validation never runs CAD.");
                self.ui_controls.push(json!({"command":"ui.validation_status","enabled":r.enabled(),
                    "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
                if r.clicked(){self.output_tab=OutputTab::Problems;self.dock_expanded=true;}
                if self.draft_dirty(){
                    let count=self.parameter_draft.as_ref().map_or(0,|d|d.pending().len());
                    ui.separator();
                    ui.colored_label(ui.visuals().warn_fg_color,format!("{count} pending parameter edit(s)"));
                    let r=ui.add_enabled(!busy&&!self.close_prompt&&!self.close_approved&&!self.pending_run_confirm,egui::Button::new("Revert pending"))
                        .on_hover_text("Discard unapplied parameter values and unlock source editing. No CAD changes.");
                    self.ui_controls.push(json!({"command":"ui.parameter_revert_global","enabled":r.enabled(),
                        "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
                    if r.clicked(){if let Some(draft)=self.parameter_draft.as_mut(){draft.revert();}}
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("v{} · Preview", env!("CARGO_PKG_VERSION")));
                });
            });
        });
        // Reserve the Assistant column before laying out document diagnostics.
        #[cfg(feature="incoming-mcp")]
        if !self.close_prompt && !self.close_approved {
            let blocked=!self.enabled(Command::SetSource);
            if let Some(id)=self.incoming.show(root,&ctx,&self.document,blocked,&mut self.ui_controls){
                let result=self.incoming.approve(id,&self.document,blocked)
                    .and_then(|(command,args)|self.execute(command,args,&ctx,false));
                if result.is_ok(){
                    self.document.mark_ai_origin();
                    self.output="AI-originated source applied without running. Run is blocked in this tab.".into();
                }else if let Err(error)=&result{self.output=error.clone();}
                self.incoming.applied(result.is_ok());
            }
        }
        let showing = self.dock_expanded;
        let mut toggle = false;
        let maximum = (root.available_height() - 150.0).max(155.0);
        let height = if showing {self.dock_preferred_height.clamp(155.0,maximum)} else {54.0};
        let panel = egui::Panel::bottom("diagnostics").resizable(false).exact_size(height).show(root, |ui| {
            let (grip, drag) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 12.0), egui::Sense::click_and_drag());
            let drag = drag.on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text("Drag to resize diagnostics; double-click to collapse or expand");
            if drag.double_clicked() { toggle = true; }
            if drag.dragged() {
                let delta = drag.drag_delta().y;
                if showing {
                    self.dock_preferred_height = (height-delta).clamp(155.0,maximum);
                } else if delta < -3.0 { toggle = true; }
                ctx.request_repaint();
            }
            let center = grip.center();
            for offset in [-2.0, 2.0] {
                ui.painter().line_segment([center+egui::vec2(-20.0,offset),center+egui::vec2(20.0,offset)],
                    egui::Stroke::new(1.0,ui.visuals().weak_text_color()));
            }
            self.ui_controls.push(json!({"command":"ui.dock_grip","enabled":true,
                "rect":{"x":grip.min.x,"y":grip.min.y,"width":grip.width(),"height":grip.height()}}));
            ui.horizontal_wrapped(|ui| {
                ui.strong("Diagnostics");
                for (tab, label, id) in [
                    (OutputTab::Output, "Run output", "ui.output_tab"),
                    (OutputTab::Communication, "Communication", "ui.communication_tab"),
                    (OutputTab::Parameters, "Parameters", "ui.parameters_tab"),
                    (OutputTab::Problems, "Problems", "ui.problems_tab"),
                ] {
                    let response = ui.selectable_value(&mut self.output_tab, tab, label);
                    self.ui_controls.push(json!({"command":id,"enabled":response.enabled(),
                        "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                            "width":response.rect.width(),"height":response.rect.height()}}));
                }
                if showing && matches!(self.output_tab, OutputTab::Output | OutputTab::Communication) {
                    let (label, id, text) = if self.output_tab == OutputTab::Output {
                        ("Copy output", "ui.copy_output", &self.output)
                    } else { ("Copy communication", "ui.copy_communication", &self.trace) };
                    let response = ui.button(label);
                    self.ui_controls.push(json!({"command":id,"enabled":response.enabled(),
                        "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                            "width":response.rect.width(),"height":response.rect.height()}}));
                    if response.clicked() { ctx.copy_text(text.clone()); }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let response = ui.button(if showing {"Collapse"} else {"Expand"});
                    self.ui_controls.push(json!({"command":"ui.dock_toggle","enabled":true,
                        "rect":{"x":response.rect.min.x,"y":response.rect.min.y,"width":response.rect.width(),"height":response.rect.height()}}));
                    toggle |= response.clicked();
                });
            });
            if showing {
            ui.separator();
            egui::ScrollArea::both().auto_shrink([false,false]).show(ui, |ui| {
                match self.output_tab {
                    OutputTab::Output => { ui.add(egui::Label::new(&self.output).selectable(true)); }
                    OutputTab::Communication => {
                        communication_ui::show(ui,&self.trace_rows);
                    }
                    OutputTab::Parameters => self.show_parameters(ui, &ctx),
                    OutputTab::Problems => {
                        let blocked=!self.enabled(Command::SetSource);
                        validation_ui::show(ui,&self.document,self.validation.as_mut(),blocked,&mut self.ui_controls);
                        if self.validation.as_ref().is_some_and(|s|s.busy()){
                            ctx.request_repaint_after(std::time::Duration::from_millis(50));
                        }
                    }
                }
            });
            ui.take_available_space();
            }
        });
        self.dock_height = panel.response.rect.height();
        self.dock_expanded = if toggle {!showing} else {showing};
        let docked=self.editor_docked;
        egui::CentralPanel::default().show(root, |ui| {
            if docked{
                self.show_source(ui,&ctx,busy);
            }else{
                ui.label("The ForgeScript Editor is floating.");
                let r=ui.button("Dock Editor");
                self.ui_controls.push(json!({"command":"ui.editor_restore","enabled":r.enabled(),
                    "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
                if r.clicked(){self.editor_docked=true;}
            }
        });
        if !docked{
            let mut floating=true;
            egui::Window::new("ForgeScript Editor").open(&mut floating).resizable(true)
                .default_width(650.0).default_height(440.0).min_width(300.0).min_height(240.0)
                .show(&ctx,|ui|self.show_source(ui,&ctx,busy));
            // Closing the floating editor restores its dock; it never closes
            // the active model or discards unsaved content.
            if !floating{self.editor_docked=true;}
        }
        #[cfg(feature="incoming-mcp")]
        {
            let blocked=!self.enabled(Command::SetSource);
            self.incoming.reconcile(&self.document,blocked);
        }
        self.show_pending_run(&ctx);
        self.show_close_prompt(&ctx);
    }
}

fn main() -> eframe::Result {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", build_identity::summary());
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--version-json") {
        println!("{}", build_identity::metadata());
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--features-json") {
        println!("{}",json!({"native_runtime":cfg!(feature="native-runtime"),"incoming_mcp":cfg!(feature="incoming-mcp"),
            "assistant_connect":cfg!(all(feature="incoming-mcp",any(target_os="linux",windows)))}));
        return Ok(());
    }
    #[cfg(all(feature="incoming-mcp",any(target_os="linux",windows)))]
    if std::env::args().nth(1).as_deref() == Some("--validation-identity-json") {
        println!("{}",json!(forge_cad_remote::validation_worker::packaged_identity()));
        return Ok(());
    }
    #[cfg(all(feature="incoming-mcp",any(target_os="linux",windows)))]
    if std::env::args().nth(1).as_deref() == Some("--validation-self-test") {
        match forge_cad_remote::validation_worker::self_test(){
            Ok(proof)=>println!("{proof}"),
            Err(error)=>{eprintln!("{error}");std::process::exit(1);}
        }
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--native-worker") {
        native::worker_main();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(format!("Forge CAD Remote {VERSION} · {REVISION}")).with_inner_size([1040.0, 700.0]).with_min_inner_size([720.0, 460.0]),
        ..Default::default()
    };
    eframe::run_native("Forge CAD Remote", options, Box::new(|cc| {
        theme::apply(&cc.egui_ctx,true);
        let mut editor = Editor::default();
        #[cfg(feature="incoming-mcp")]
        if std::env::args().nth(1).as_deref()==Some("--assistant-window"){
            editor.incoming.open_assistant_window();
        }
        let cli = std::env::var("FORGE_REMOTE_CLI").unwrap_or_else(|_| editor.execution.cli().to_owned());
        let port = std::env::var("FORGE_REMOTE_CAD_PORT").ok().and_then(|p| p.parse::<u16>().ok()).filter(|p| *p != 0).unwrap_or(editor.execution.port());
        if let Err(error) = editor.execution.configure(cli, port) { editor.output = error; }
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
        assert!(editor.enabled(Command::Open));
        let source = editor.execute(Command::Source, json!({}), &ctx, false).unwrap();
        assert_eq!(source["revision"], 1);
        assert_eq!(source["source"], "from forge import Box\n");
    }
}
