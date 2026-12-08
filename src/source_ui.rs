//! Source tab and editor presentation; semantic mutations use the owner command path.
use super::{Editor, OutputTab, validation_ui};
use eframe::egui;
use forge_cad_remote::commands::Command;
use serde_json::json;

impl Editor {
    pub(super) fn show_source(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,busy:bool){
        ui.strong("ForgeScript Editor");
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
            self.ui_controls.push(json!({"command":"ui.editor_validation_status","enabled":true,"hovered":r.hovered(),
                "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
            if r.clicked(){self.output_tab=OutputTab::Problems;self.dock_expanded=true;}
        });
        ui.horizontal_wrapped(|ui| {
            ui.strong(label);
            if self.document.dirty() { ui.label("Modified"); }
            if self.document.ai_origin(){
                let label=if self.execution.mode().uses_staged_run(){
                    "AI-originated · Local isolated Run"
                }else{"AI-originated · Select WASM and Connect to Run"};
                ui.colored_label(ui.visuals().warn_fg_color,label).on_hover_text(
                    "Review the source, then click Run yourself. Native and automatic Assistant execution remain blocked. Assistant-authored projects are not yet supported.");
            }
            ui.label(format!("{} bytes", self.document.source().len()));
        });
        let mut line_action = None;
        ui.horizontal(|ui| {
            use forge_cad_remote::editor_comments::Action;
            for (id,label,action) in [("ui.editor_comment","Comment",Action::Comment),
                                     ("ui.editor_uncomment","Uncomment",Action::Uncomment)] {
                let response=ui.add_enabled(self.enabled(Command::SetSource) && !self.document.source().is_empty(),egui::Button::new(label))
                    .on_hover_text("Selected lines, or the current line");
                self.ui_controls.push(json!({"command":id,"enabled":response.enabled(),"hovered":response.hovered(),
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
                                self.ui_controls.push(json!({"command":id,"enabled":response.enabled(),"hovered":response.hovered(),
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
            if let Some(target)=self.diagnostic_jump.take(){
                // Resolve again after rendering/possible edits; never navigate a stale tab.
                if self.enabled(Command::SetSource){
                    if let Some((start,end))=target.resolve(&self.document){
                        use egui::text::{CCursor,CCursorRange};
                        let range=CCursorRange::two(CCursor::new(start),CCursor::new(end));
                        output.state.cursor.set_char_range(Some(range));
                        output.state.store(ctx,id);
                        self.source_selection=Some((self.document.active_id(),self.document.revision(),range));
                        ctx.memory_mut(|m|m.request_focus(id));
                        let rect=output.galley.pos_from_cursor(range.primary).translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(rect,Some(egui::Align::Center));
                        ctx.request_repaint();
                        // This read-only action consumed TextEditState; do not also edit lines.
                        return;
                    }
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

