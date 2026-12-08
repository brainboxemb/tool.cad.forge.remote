#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod capture;
mod build_identity;
mod theme;
mod parameter_ui;
mod validation_ui;
mod communication_ui;
mod file_ui;
mod explorer_ui;
mod project_ui;
mod execution_ui;
mod source_ui;
mod workbench_ui;
mod run_history_ui;
mod reference_ui;
#[cfg(feature="incoming-mcp")]
mod incoming_mcp;
#[cfg(feature="incoming-mcp")]
mod incoming_mcp_ui;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const REVISION: &str = match option_env!("FORGE_REMOTE_BUILD_REVISION") { Some(value) => value, None => "local build" };
mod control;

use forge_cad_remote::{commands::Command, workspace::Workspace, document_io, execution::{Execution, Mode}, execution_job::Job as ExecutionJob, native};
use serde_json::{Value, json};
use forge_cad_remote::communication;
use forge_cad_remote::{parameters::Draft, parameter_state::ParameterState, file_worker::Action as FileAction};

use eframe::egui;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

struct Editor {
    document: Workspace,
    validation: Option<forge_cad_remote::validation::ValidationService>,
    execution: Execution,
    #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
    wasm_backend:forge_cad_remote::wasm_preview::PreviewBackend,
    output: String,
    pending: Option<ExecutionJob>,
    file_pending: Option<file_ui::PendingFile>,
    explorer: explorer_ui::Explorer,
    project_panel: project_ui::ProjectPanel,
    trace: String,
    trace_rows: communication::Snapshot,
    parameter_state: ParameterState,
    pending_run_confirm: bool,
    parameter_filter: forge_cad_remote::parameters::table::Filter,
    output_tab: OutputTab,
    selected_run: Option<forge_cad_remote::forge_run::RunId>,
    reference: reference_ui::Browser,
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
    diagnostic_jump: Option<forge_cad_remote::diagnostic_navigation::Target>,

    control: Option<Receiver<control::Request>>,
    ui_controls: Vec<Value>,
    workspace: Option<PathBuf>,
    capture: capture::Capture,
    rendered_frames: u64,
    rendered_input: Value,
    run_input_history: RunInputHistory,
    #[cfg(feature="incoming-mcp")]
    incoming: incoming_mcp_ui::Incoming,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OutputTab { Output, Communication, Parameters, Problems, Runs }

// Test-control observation only: bounded, typed input transitions, never model data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
struct RunInputState {
    location: &'static str,
    phase: &'static str,
    enabled: bool,
    hovered: bool,
    clicked: bool,
    pointer_down: bool,
    validation_busy: bool,
    validation_in_flight: bool,
    execution_busy: bool,
    pending_run_confirm: bool,
}

#[derive(serde::Serialize)]
struct RunInputRow {
    frame: u64,
    state: RunInputState,
}

#[derive(Default)]
struct RunInputHistory {
    rows: VecDeque<RunInputRow>,
}

impl RunInputHistory {
    fn observe(&mut self, frame: u64, state: RunInputState) {
        // Menu and toolbar may both render; do not treat alternating location
        // observations with unchanged state as new input transitions.
        if self.rows.iter().rev().find(|row| row.state.location == state.location)
            .is_some_and(|row| row.state == state) {
            return;
        }
        if self.rows.len() == 32 { self.rows.pop_front(); }
        self.rows.push_back(RunInputRow { frame, state });
    }
}

impl Default for Editor {
    fn default() -> Self {
        #[cfg(all(feature="linked-validation",feature="wasm-run-preview",any(target_os="linux",windows)))]
        let runtime=forge_cad_remote::wasm_preview::PreviewBackend::default();
        Self {
            document: Workspace::default(),
            #[cfg(all(feature="linked-validation",feature="wasm-run-preview",any(target_os="linux",windows)))]
            validation: validation_ui::installed(runtime.clone()),
            #[cfg(not(all(feature="linked-validation",feature="wasm-run-preview",any(target_os="linux",windows))))]
            validation: validation_ui::installed(),
            execution: Execution::default(),
            #[cfg(all(feature="linked-validation",feature="wasm-run-preview",any(target_os="linux",windows)))]
            wasm_backend:runtime,
            #[cfg(all(not(feature="linked-validation"),feature="wasm-run-preview",any(target_os="linux",windows)))]
            wasm_backend:Default::default(),
            output: "Open a Python file or start typing. Connect to the running CAD application.".into(),
            pending: None,
            file_pending: None,
            explorer: Default::default(),
            project_panel: Default::default(),
            trace: String::new(),
            trace_rows: Default::default(),
            parameter_state: ParameterState::default(),
            pending_run_confirm: false,
            parameter_filter: Default::default(),
            output_tab: OutputTab::Output,
            selected_run: None,
            reference: reference_ui::Browser::default(),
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
            diagnostic_jump: None,

            control: None,
            ui_controls: Vec::new(),
            workspace: None,
            capture: capture::Capture::default(),
            rendered_frames: 0,
            rendered_input: json!({"pointer_down":false,"pointer_pos":null,"pixels_per_point":1.0}),
            run_input_history: Default::default(),
            #[cfg(feature="incoming-mcp")]
            incoming: incoming_mcp_ui::Incoming::default(),
        }
    }
}

// Input and control rectangles must describe the same completed UI frame.
fn frame_input(ctx: &egui::Context) -> Value {
    json!({"pointer_down":ctx.input(|i|i.pointer.primary_down()),
        "pointer_pos":ctx.input(|i|i.pointer.hover_pos().map(|p|[p.x,p.y])),
        "pixels_per_point":ctx.pixels_per_point()})
}

impl Editor {
    fn assistant_native_input(&self) -> Value {
        #[cfg(feature="incoming-mcp")]
        { self.incoming.native_input().clone() }
        #[cfg(not(feature="incoming-mcp"))]
        { Value::Null }
    }

    fn draft_dirty(&self) -> bool {
        self.parameter_state.dirty()
    }

    fn clear_parameters(&mut self) {
        self.parameter_state.clear();
        self.parameter_filter = Default::default();
    }

    fn command_availability(&self) -> forge_cad_remote::commands::Availability {
        forge_cad_remote::commands::Availability {
            execution_busy: self.execution.busy(),
            shared_runtime_busy: cfg!(all(feature="linked-validation",feature="wasm-run-preview"))
                && self.execution.mode().uses_staged_run()
                && self.validation.as_ref().is_some_and(|service|service.is_in_flight()),
            file_busy: self.file_pending.is_some() || self.project_busy(),
            close_prompt: self.close_prompt,
            close_approved: self.close_approved,
            pending_run_confirm: self.pending_run_confirm,
            parameter_draft_dirty: self.draft_dirty(),
            connected: self.execution.connected(),
            can_build: self.document.can_build(),
            capture_busy: self.capture.busy(),
            workspace_granted: self.workspace.is_some(),
        }
    }

    fn enabled(&self, command: Command) -> bool {
        self.command_availability().enabled(command)
    }

    fn local_enabled(&self, command: Command) -> bool {
        self.command_availability().local_enabled(command)
    }

    fn remote_enabled(&self, command: Command) -> bool {
        #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
        if command==Command::Mode||self.execution.mode().uses_staged_run()&&matches!(command,Command::Connect|Command::Build){
            return false;
        }
        self.command_availability().remote_enabled(command)
    }

    fn operation_busy(&self) -> bool {
        self.execution.busy() || self.file_pending.is_some() || self.project_busy()
    }

    fn require_command(&self, command: Command, params: &Value, remote: bool) -> Result<(), String> {
        command.validate(params)?;
        if remote && !self.remote_enabled(command) { return Err("Command requires a local action or an explicit workspace grant".into()); }
        if !self.enabled(command) {
            return Err(format!("Command disabled: {}", command.id()));
        }
        Ok(())
    }

    /// Synchronous semantic commands. File commands use the same guard before deferred dispatch.
    fn execute(&mut self, command: Command, params: Value, ctx: &egui::Context, remote: bool) -> Result<Value, String> {
        self.require_command(command, &params, remote)?;
        match command {
            Command::Info | Command::Source | Command::Tabs | Command::Connection => Self::read_command(&self.document,&self.execution,command),
            Command::Commands => Ok(json!(Command::ALL.map(|c| json!({
                "id":c.id(),"label":c.label(),"enabled":self.enabled(c),"remote":self.remote_enabled(c),"input_schema":c.schema()
            })))),
            Command::New | Command::SelectTab | Command::CloseTab | Command::SetSource => {
                let result = forge_cad_remote::document_commands::apply(&mut self.document, command, &params)?;
                self.clear_parameters();
                Ok(result)
            }
            Command::Open | Command::Save | Command::SaveAs => Err("File commands require deferred dispatch".into()),
            Command::Connect => {
                let work = self.execution.begin_connect()?;
                self.output = "Connecting…".into();
                self.trace.clear(); self.trace_rows=Default::default();
                self.clear_parameters();
                self.output_tab = OutputTab::Output;
                self.start(work, ctx)?;
                Ok(json!({"state":"connecting"}))
            }
            Command::Build => {
                #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
                if self.execution.mode().uses_staged_run(){
                    if remote{return Err("Isolated project Run requires local action".into());}
                    let project=self.capture_project_run()?;
                    let model=self.document.active_model();
                    let (run_id,request)=match project{
                        Some(project)=>self.execution.begin_staged_project_run(&model,project)?,
                        None=>self.execution.begin_staged_model_run(&model)?,
                    };
                    self.prepare_run(run_id);
                    self.start_staged(request,ctx)?;
                    return Ok(self.execution.build_status());
                }
                self.project_runtime_ready()?;
                let (run_id,work) = self.execution.begin_model_run(&self.document.active_model())?;
                self.prepare_run(run_id);
                self.start(work, ctx)?;
                Ok(self.execution.build_status())
            }
            Command::BuildStatus => Ok(self.execution.build_status()),
            Command::Mode => {
                let mode=Mode::from_name(params["mode"].as_str().ok_or("Missing mode")?).ok_or("Unavailable execution mode")?;
                self.execution.set_mode(mode)?;
                self.clear_parameters();
                self.output = if mode.uses_staged_run(){"Experimental WASM mode selected; connect to the qualified SolidCraft desktop. Only Box/Sphere subset; no native fallback."}else if mode == Mode::Native { "Native mode selected; reconnect to SolidCraft." } else { "Plugin mode selected; requires matching experimental plugin API." }.into();
                Ok(json!({"mode":mode.name()}))
            }
            Command::Configure => {
                let cli = params["cli"].as_str().ok_or("Missing CLI")?.to_owned();
                let port = params["port"].as_u64().ok_or("Missing port")? as u16;
                self.execution.configure(cli, port)?;
                self.clear_parameters();
                Ok(json!({"port":port}))
            }
            Command::UiState => Ok(json!({"incoming_mcp":self.incoming_status(),"ai_origin":self.document.ai_origin(),"controls":self.ui_controls,"source_selection":self.source_selection.filter(|(tab,rev,_)|*tab==self.document.active_id()&&*rev==self.document.revision()).map(|(_,_,range)|json!({"anchor":usize::from(range.secondary.index),"cursor":usize::from(range.primary.index)})),"frame":self.rendered_frames,"pointer_down":self.rendered_input["pointer_down"],"pointer_pos":self.rendered_input["pointer_pos"],"pixels_per_point":self.rendered_input["pixels_per_point"],"assistant_native_input":self.assistant_native_input(),"dark":self.dark,"file_busy":self.file_pending.is_some(),
                "communication":self.trace,"communication_timeline":self.trace_rows.as_json(),"parameters":self.parameter_state.rows(),"parameter_table":self.parameter_state.table(),
                "parameter_pending":self.parameter_state.draft().map(Draft::pending),"pending_run_confirm":self.pending_run_confirm,
                "editor_docked":true,"dock_expanded":self.dock_expanded,"dock_height":self.dock_height,"close_prompt":self.close_prompt,"close_error":self.close_error,"about_open":self.about_open,
                "validation":validation_ui::snapshot(self.validation.as_ref(), &self.document),
                "validation_busy":self.validation.as_ref().is_some_and(|service|service.busy()),
                "run_input_history":self.run_input_history.rows,
                "run_history":run_history_ui::snapshot(&self.document, &self.execution, self.selected_run),
                "reference_browser":self.reference.snapshot(),
                "project":self.project_ui_state(),
                "explorer":self.explorer.snapshot(),
                "output_tab":match self.output_tab { OutputTab::Output=>"output", OutputTab::Communication=>"communication", OutputTab::Parameters=>"parameters", OutputTab::Problems=>"problems", OutputTab::Runs=>"runs" }})),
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
        let result=if command.file_io() {
            self.begin_file_command(command,params,false,None,ctx)
        } else {
            self.execute(command,params,ctx,false).map(|_|())
        };
        if let Err(error)=result { self.output=error; }
    }

    fn record_control(&mut self, command: Command, response: &egui::Response) {
        self.ui_controls.push(json!({"command":command.id(),"enabled":response.enabled(),"hovered":response.hovered(),
            "rect":{"x":response.rect.min.x,"y":response.rect.min.y,"width":response.rect.width(),"height":response.rect.height()}}));
    }

    fn observe_run_input(&mut self, response: &egui::Response, ctx: &egui::Context,
        location: &'static str, phase: &'static str) {
        if self.control.is_none() { return; }
        self.run_input_history.observe(self.rendered_frames, RunInputState {
            location, phase, enabled: response.enabled(), hovered: response.hovered(),
            clicked: response.clicked(), pointer_down: ctx.input(|i|i.pointer.primary_down()),
            validation_busy: self.validation.as_ref().is_some_and(|service|service.busy()),
            validation_in_flight: self.validation.as_ref().is_some_and(|service|service.is_in_flight()),
            execution_busy: self.execution.busy(), pending_run_confirm: self.pending_run_confirm,
        });
    }

    fn command_button(&mut self, ui: &mut egui::Ui, command: Command, ctx: &egui::Context,
        location: &'static str) {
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
        if command == Command::Build { self.observe_run_input(&response, ctx, location, "response"); }
        if response.clicked() {
            self.local_file_action(command, ctx);
            if command == Command::Build { self.observe_run_input(&response, ctx, location, "after_dispatch"); }
        }
    }

    fn local_file_action(&mut self, command: Command, ctx: &egui::Context) {
        if !self.local_enabled(command) { return; }
        if command==Command::Build&&self.draft_dirty(){
            self.pending_run_confirm=true;
            return;
        }
        if command == Command::Open {
            if let Some(paths) = rfd::FileDialog::new().add_filter("Python", &["py"]).pick_files() {
                if paths.iter().any(|path|path.to_str().is_none()) {
                    self.output="Non-UTF-8 path is unsupported.".into();
                } else if let Err(error)=self.start_file(FileAction::Open(paths),None,false,ctx) {
                    self.output=error;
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
        let count=self.parameter_state.draft().map_or(0,|d|d.pending().len());
        let response=egui::Modal::new(egui::Id::new("pending-parameter-run")).show(ctx,|ui|{
            ui.heading("Run Python source?");
            ui.label(format!("{count} unapplied parameter change(s). Run uses the Python source, not these temporary values."));
            ui.label("The current CAD design is not modified. To use the pending values instead, cancel and choose Apply to new CAD tab.");
            let mut action=0;
            ui.horizontal(|ui|{
                for (id,label,value) in [("ui.pending_run_cancel","Cancel",1),("ui.pending_run_discard","Discard changes and Run",2)]{
                    let r=ui.button(label);
                    self.ui_controls.push(json!({"command":id,"enabled":r.enabled(),"hovered":r.hovered(),
                        "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
                    if r.clicked(){action=value;}
                }
            });
            action
        });
        if response.inner!=0||response.should_close(){
            self.pending_run_confirm=false;
            if response.inner==2&&self.local_enabled(Command::Build){
                self.parameter_state.revert();
                self.ui_command(Command::Build,json!({}),ctx);
            }
        }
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
                let _ = request.reply.try_send(Err("Request expired before dispatch".into()));
                continue;
            }
            if request.command.file_io() {
                if let Err(error)=self.begin_file_command(request.command,request.params,true,Some(request.reply.clone()),ctx) {
                    let _=request.reply.try_send(Err(error));
                }
            } else {
                let result = self.execute(request.command, request.params, ctx, true);
                let _ = request.reply.try_send(result);
            }
        }
    }

    fn show_parameters(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let binding = self.execution.parameter_binding(self.document.active_id(), self.document.revision());
        let enabled = !self.close_prompt && !self.close_approved && !self.operation_busy();
        if self.parameter_state.rows().is_some()&&parameter_ui::refresh_button(ui,enabled&&!self.draft_dirty()&&self.execution.connected()&&self.execution.mode().supports_parameter_refresh(),&mut self.ui_controls){
            match self.execution.begin_parameter_refresh(){
                Ok(work)=>{
                    self.trace.clear();self.trace_rows=Default::default();
                    self.output="Reading current SolidCraft parameters…".into();
                    if let Err(error)=self.start(work,ctx) {self.output=error;}
                    return;
                }
                Err(error)=>self.output=error,
            }
        }
        let (rows, table, draft) = self.parameter_state.view_mut();
        if let Some(draft) = draft {
            let action = parameter_ui::show(ui, draft, binding.as_ref(), enabled, &mut self.ui_controls,
                table, &mut self.parameter_filter);
            if action == parameter_ui::Action::Apply {
                let work = self.execution.begin_parameter_edit(draft, self.document.active_id(), self.document.revision());
                match work {
                    Ok(work) => {
                        self.clear_parameters();
                        self.trace.clear(); self.trace_rows=Default::default();
                        self.output = "Applying parameters to a new CAD tab…".into();
                        if let Err(error)=self.start(work,ctx) {self.output=error;}
                    }
                    Err(error) => self.output = error,
                }
            }
        } else {
            if self.file_pending.is_some() { ui.label("File operation in progress…"); }
            else if self.execution.busy() { ui.label("CAD operation in progress…"); }
            else {
                if table.is_some_and(|table|parameter_ui::show_read_only(ui,&mut self.ui_controls,table,&mut self.parameter_filter)){return;}
                if let Some(rows) = rows.and_then(Value::as_array) {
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
    #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
    if std::env::args().nth(1).as_deref()==Some("--wasm-identity-json"){
        println!("{}",forge_cad_remote::wasm_preview::packaged_identity().expect("qualified identity"));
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
    fn run_input_history_keeps_only_recent_real_transitions_per_location() {
        let state = RunInputState {
            location: "toolbar", phase: "response", enabled: true, hovered: false,
            clicked: false, pointer_down: false, validation_busy: false,
            validation_in_flight: false, execution_busy: false, pending_run_confirm: false,
        };
        let menu = RunInputState { location: "menu", ..state };
        let mut history = RunInputHistory::default();
        for frame in 1..=4 {
            history.observe(frame, state);
            history.observe(frame, menu);
        }
        assert_eq!(history.rows.len(), 2);
        for frame in 5..=44 {
            history.observe(frame, RunInputState { pointer_down: frame % 2 == 0, ..state });
        }
        let clicked = RunInputState { clicked: true, ..state };
        history.observe(45, clicked);
        history.observe(45, RunInputState { phase: "after_dispatch", execution_busy: true, ..clicked });
        assert_eq!(history.rows.len(), 32);
        assert!(history.rows.front().unwrap().frame > 5);
        assert!(history.rows[30].state.clicked);
        assert_eq!(history.rows[31].state.phase, "after_dispatch");
        assert!(history.rows[31].state.execution_busy);
    }

    #[test]
    fn source_commands_share_revision_and_dirty_guards() {
        let mut editor = Editor::default();
        let ctx = egui::Context::default();
        let set = |revision, replace_dirty| json!({"source":"from cbpf import Box\n","expected_revision":revision,"replace_dirty":replace_dirty});
        assert!(editor.execute(Command::Build, json!({}), &ctx, false).is_err());
        assert!(editor.execute(Command::SetSource, set(0, false), &ctx, false).is_ok());
        assert!(editor.execute(Command::SetSource, set(0, true), &ctx, false).is_err());
        assert!(editor.execute(Command::SetSource, set(1, false), &ctx, false).is_err());
        assert!(editor.enabled(Command::Open));
        let source = editor.execute(Command::Source, json!({}), &ctx, false).unwrap();
        assert_eq!(source["revision"], 1);
        assert_eq!(source["source"], "from cbpf import Box\n");
    }
}
