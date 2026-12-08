//! Main document window and frame/owner-loop integration.
use super::{Editor, OutputTab, build_identity, communication_ui, theme, validation_ui};
use eframe::egui;
use forge_cad_remote::{commands::Command, execution::Mode};
use serde_json::json;

impl eframe::App for Editor {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.poll_file(ctx);
        if self.pending.is_some() || self.file_pending.is_some() || self.project_busy(){
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            #[cfg(feature="incoming-mcp")]
            self.incoming.close_requested();
            #[cfg(feature="incoming-mcp")]
            let assistant_busy=self.incoming.assistant_busy();
            #[cfg(not(feature="incoming-mcp"))]
            let assistant_busy=false;
            if !assistant_busy && self.file_pending.is_none() && !self.project_busy() && (self.close_approved || (!self.close_prompt && !self.document.any_dirty() && !self.project_dirty() && !self.draft_dirty() && !self.execution.busy())) {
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
        let allow_validation_dispatch=!(cfg!(all(feature="linked-validation",feature="wasm-run-preview"))
            && self.execution.mode().uses_staged_run() && self.execution.busy());
        if let Some(service)=self.validation.as_mut(){
            service.poll_with_dispatch(&self.document,std::time::Instant::now(),allow_validation_dispatch);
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
        #[cfg(feature="incoming-mcp")]
        self.incoming.clear_native_input();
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
                            controls.push(json!({"command":id,"enabled":response.enabled(),"hovered":response.hovered(),
                                "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                                    "width":response.rect.width(),"height":response.rect.height()}}));
                        }
                    }
                    if copy.clicked() { build_identity::copy_information(&ctx); }
                    close_about = close.clicked();
                });
            });
        if close_about { self.about_open = false; }
        self.reference.show(&ctx,&mut self.ui_controls);
        let busy = self.operation_busy();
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
        let bar_frame = egui::Frame::side_top_panel(root.style()).fill(theme::bar_color(self.dark));
        egui::Panel::top("toolbar").resizable(false).frame(bar_frame).show(root, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    self.command_button(ui, Command::New, &ctx);
                    self.command_button(ui, Command::Open, &ctx);
                    if ui.add_enabled(self.enabled(Command::Open), egui::Button::new("Open Folder…")).clicked() {
                        ui.close();
                        self.open_explorer_folder(&ctx);
                    }
                    if ui.add_enabled(self.enabled(Command::Open), egui::Button::new("Open Project…")).clicked() {
                        ui.close();
                        self.open_project_dialog(&ctx);
                    }
                    if ui.add_enabled(self.enabled(Command::Open) && self.document.path().is_some(), egui::Button::new("Create Project…")).clicked() {
                        ui.close();
                        self.create_active_project(&ctx);
                    }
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
                    if ui.button("Toggle Explorer").clicked() { self.toggle_explorer(); ui.close(); }
                    if ui.button("Project Settings…").clicked() { self.open_active_project_settings(&ctx); ui.close(); }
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
                self.ui_controls.push(json!({"command":"ui.tools_menu","enabled":tools.enabled(),"hovered":tools.hovered(),
                    "rect":{"x":tools.rect.min.x,"y":tools.rect.min.y,"width":tools.rect.width(),"height":tools.rect.height()}}));
                let help = ui.menu_button("Help", |ui| {
                    ui.strong("Forge CAD Remote");
                    let reference = ui.button("Forge API reference…");
                    self.ui_controls.push(json!({"command":"ui.reference_open","enabled":reference.enabled(),"hovered":reference.hovered(),
                        "rect":{"x":reference.rect.min.x,"y":reference.rect.min.y,"width":reference.rect.width(),"height":reference.rect.height()}}));
                    if reference.clicked() { self.reference.open(); ui.close(); }
                    let about = ui.button("About…");
                    self.ui_controls.push(json!({"command":"ui.about","enabled":true,"hovered":about.hovered(),
                        "rect":{"x":about.rect.min.x,"y":about.rect.min.y,"width":about.rect.width(),"height":about.rect.height()}}));
                    if about.clicked() { self.about_open = true; ui.close(); }
                    ui.label("See user_manual.md and developer_manual.md in the portable folder.");
                }).response;
                self.ui_controls.push(json!({"command":"ui.help_menu","enabled":help.enabled(),"hovered":help.hovered(),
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
                let mut mode=self.execution.mode();
                let response=ui.add_enabled_ui(self.enabled(Command::Mode),|ui|{
                    egui::ComboBox::from_id_salt(Command::Mode.id()).selected_text(mode.label()).show_ui(ui,|ui|{
                        for &candidate in Mode::choices(){
                            let label=if candidate==Mode::Plugin{"Plugin (experimental)"}else{candidate.label()};
                            let response=ui.selectable_value(&mut mode,candidate,label);
                            if ui.is_rect_visible(response.rect){
                                self.ui_controls.push(json!({"command":format!("ui.execution_mode.{}",candidate.name()),
                                    "enabled":response.enabled(),"hovered":response.hovered(),"rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                                    "width":response.rect.width(),"height":response.rect.height()}}));
                            }
                        }
                    }).response
                }).inner;
                self.record_control(Command::Mode,&response);
                if mode!=self.execution.mode(){
                    self.ui_command(Command::Mode,json!({"mode":mode.name()}),&ctx);
                }
                self.command_button(ui, Command::Build, &ctx);
            });
        });
        // A persistent status strip is separate from the resizable diagnostics dock.
        let bar_frame = egui::Frame::side_top_panel(root.style()).fill(theme::bar_color(self.dark));
        egui::Panel::bottom("status").resizable(false).frame(bar_frame).show(root, |ui| {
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
                let project_configured = matches!(self.project_context(), Some(Ok(Some(_)) | Err(_)));
                let validation_label = if project_configured { validation_ui::project_label(self.validation.as_ref(),&self.document) } else { validation_ui::label(&validation) };
                // Keep the project action ahead of the variable-width validation label.
                if let Some(Ok(Some(path))) = self.project_context() {
                    let settings = ui.add_enabled(self.enabled(Command::Open) && !self.project_busy(),egui::Button::new("Project settings")).on_hover_text(path.display().to_string());
                    if ui.is_rect_visible(settings.rect) {
                        self.ui_controls.push(json!({"command":"ui.project_settings","enabled":settings.enabled(),"hovered":settings.hovered(),
                            "rect":{"x":settings.rect.min.x,"y":settings.rect.min.y,"width":settings.rect.width(),"height":settings.rect.height()}}));
                    }
                    if settings.clicked() { self.open_active_project_settings(&ctx); }
                }
                let r=ui.button(validation_label)
                    .on_hover_text("Open Problems for the active model revision; validation never runs CAD.");
                self.ui_controls.push(json!({"command":"ui.validation_status","enabled":r.enabled(),"hovered":r.hovered(),
                    "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
                if r.clicked(){self.output_tab=OutputTab::Problems;self.dock_expanded=true;}
                if self.draft_dirty(){
                    let count=self.parameter_state.draft().map_or(0,|d|d.pending().len());
                    ui.separator();
                    let review=ui.button(egui::RichText::new(format!("{count} pending parameter edit(s)")).color(ui.visuals().warn_fg_color))
                        .on_hover_text("Open Parameters to inspect and apply the pending values.");
                    self.ui_controls.push(json!({"command":"ui.parameter_review_global","enabled":review.enabled(),"hovered":review.hovered(),
                        "rect":{"x":review.rect.min.x,"y":review.rect.min.y,"width":review.rect.width(),"height":review.rect.height()}}));
                    if review.clicked(){self.output_tab=OutputTab::Parameters;self.dock_expanded=true;}
                    let r=ui.add_enabled(!busy&&!self.close_prompt&&!self.close_approved&&!self.pending_run_confirm,egui::Button::new("Revert pending"))
                        .on_hover_text("Discard unapplied parameter values and unlock source editing. No CAD changes.");
                    self.ui_controls.push(json!({"command":"ui.parameter_revert_global","enabled":r.enabled(),"hovered":r.hovered(),
                        "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
                    if r.clicked(){self.parameter_state.revert();}
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("v{} · Preview", env!("CARGO_PKG_VERSION")));
                });
            });
        });
        // Reserve the Assistant column before laying out document diagnostics.
        #[cfg(feature="incoming-mcp")]
        if !self.close_prompt && !self.close_approved {
            let block_reason=self.command_availability().source_block_reason();
            let blocked=block_reason.is_some();
            if let Some(id)=self.incoming.show(root,&ctx,&self.document,block_reason,&mut self.ui_controls){
                let result=self.incoming.approve(id,&self.document,blocked)
                    .and_then(|(command,args)|self.execute(command,args,&ctx,false));
                if result.is_ok(){
                    self.document.mark_ai_origin();
                    self.output="AI-originated source applied without running. Run is blocked in this tab.".into();
                }else if let Err(error)=&result{self.output=error.clone();}
                self.incoming.applied(result.is_ok());
            }
        }
        self.show_explorer(root, &ctx);
        self.show_project(&ctx);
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
            self.ui_controls.push(json!({"command":"ui.dock_grip","enabled":true,"hovered":drag.hovered(),
                "rect":{"x":grip.min.x,"y":grip.min.y,"width":grip.width(),"height":grip.height()}}));
            ui.horizontal_wrapped(|ui| {
                ui.strong("Diagnostics");
                for (tab, label, id) in [
                    (OutputTab::Output, "Run output", "ui.output_tab"),
                    (OutputTab::Communication, "Communication", "ui.communication_tab"),
                    (OutputTab::Parameters, "Parameters", "ui.parameters_tab"),
                    (OutputTab::Problems, "Problems", "ui.problems_tab"),
                    (OutputTab::Runs, "Runs", "ui.runs_tab"),
                ] {
                    let response = ui.selectable_value(&mut self.output_tab, tab, label);
                    self.ui_controls.push(json!({"command":id,"enabled":response.enabled(),"hovered":response.hovered(),
                        "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                            "width":response.rect.width(),"height":response.rect.height()}}));
                }
                if showing && matches!(self.output_tab, OutputTab::Output | OutputTab::Communication) {
                    let (label, id, text) = if self.output_tab == OutputTab::Output {
                        ("Copy output", "ui.copy_output", &self.output)
                    } else { ("Copy communication", "ui.copy_communication", &self.trace) };
                    let response = ui.button(label);
                    self.ui_controls.push(json!({"command":id,"enabled":response.enabled(),"hovered":response.hovered(),
                        "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                            "width":response.rect.width(),"height":response.rect.height()}}));
                    if response.clicked() { ctx.copy_text(text.clone()); }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let response = ui.button(if showing {"Collapse"} else {"Expand"});
                    self.ui_controls.push(json!({"command":"ui.dock_toggle","enabled":true,"hovered":response.hovered(),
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
                    OutputTab::Runs => super::run_history_ui::show(ui, &self.document, &self.execution,
                        &mut self.selected_run, &mut self.ui_controls),
                    OutputTab::Problems => {
                        let project_blocked = matches!(self.project_context(), Some(Ok(Some(_)) | Err(_)));
                        if project_blocked {
                            let blocked=!self.enabled(Command::SetSource)||self.project_busy()||self.project_dirty();
                            if let Some(target)=validation_ui::show_project(ui,&self.document,self.explorer.root(),self.validation.as_mut(),blocked,&mut self.ui_controls){
                                self.diagnostic_jump=Some(target);
                            }
                        } else {
                        let blocked=!self.enabled(Command::SetSource);
                        if let Some(target)=validation_ui::show(ui,&self.document,self.validation.as_mut(),blocked,&mut self.ui_controls){
                            self.diagnostic_jump=Some(target);
                        }
                        }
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
        // The primary OS window is the document workbench, never a drawing canvas.
        egui::CentralPanel::default().show(root, |ui| self.show_source(ui,&ctx,busy));
        #[cfg(feature="incoming-mcp")]
        {
            let blocked=!self.enabled(Command::SetSource);
            self.incoming.reconcile(&self.document,blocked);
        }
        self.show_pending_run(&ctx);
        self.show_close_prompt(&ctx);
        self.rendered_input = super::frame_input(&ctx);
    }
}
