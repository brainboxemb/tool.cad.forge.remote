//! Local Assistant view. Transcript, paths and provider options stay in the window.
use eframe::egui;
use forge_cad_remote::assistant::{ConfigStatus,Phase,attachments::Kind,
    connection::{Command,Connection,Launch,Snapshot},grant::McpGrant};
use serde_json::{Value,json};
use std::path::PathBuf;
use std::time::Duration;
#[path="assistant_transcript.rs"]
mod transcript;

#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum GrantChoice{None,ReadCurrent,Models}

#[derive(Default)]
pub(super) struct Chat {
    connection:Option<Connection>,
    requested:Option<(Launch,GrantChoice)>,
    session_choice:Option<GrantChoice>,
    directory:String,
    prompt:String,
    pending:Option<(u64,bool)>,
    message:Option<String>,
}
impl Chat {
    pub(super) fn active(&self)->bool{
        self.connection.as_ref().is_some_and(|c|!c.finished())
    }
    pub(super) fn access_active(&self)->bool{
        self.connection.as_ref().is_some_and(Connection::access_active)
    }
    pub(super) fn take_request(&mut self)->Option<(Launch,GrantChoice)>{
        let requested=self.requested.take();
        if let Some((_,choice))=&requested{self.session_choice=Some(*choice);}
        requested
    }
    pub(super) fn start(&mut self,launch:Launch,grant:Result<Option<McpGrant>,String>){
        match grant.and_then(|grant|Connection::start_with_grant(launch,grant)){
            Ok(connection)=>{self.connection=Some(connection);self.pending=None;self.message=None;}
            Err(error)=>self.message=Some(error),
        }
    }
    pub(super) fn disconnect(&self){
        if let Some(c)=&self.connection{c.disconnect();}
    }
    pub(super) fn repaint(&self,ctx:&egui::Context){
        if self.active(){ctx.request_repaint_after(Duration::from_millis(50));}
    }
    pub(super) fn available(&self,selected:bool)->bool{
        selected&&!self.active()&&(self.directory.is_empty()||std::path::Path::new(&self.directory).is_absolute())
    }
    pub(super) fn status(&self,selected:bool)->Value{
        let snap=self.snapshot();
        json!({"active":self.active(),"phase":format!("{:?}",snap.phase),
            "turn_count":snap.turns.len(),
            "event_count":snap.turns.last().map_or(0,|t|t.events.len()),
            "config_count":snap.config.len(),
            "config_status":format!("{:?}",snap.config_status),
            "attachment_count":snap.attachments.len(),
            "connect_available":self.available(selected),
            "acknowledged":snap.acknowledged,
            "has_error":snap.error.is_some()||self.message.is_some()})
    }
    pub(super) fn show_connect(&mut self,ui:&mut egui::Ui,controls:&mut Vec<Value>,
        selected:Option<(PathBuf,Vec<String>)>,external_grant:bool,assistant_grant:bool,model_mode:bool,tools_state:&str,block_reason:Option<&'static str>){
        if self.active(){
            if assistant_grant{
                let scope=if model_mode{"ForgeScript model access"}else{"Read-only source access"};
                let state=match tools_state{"used"=>"tools used","discovered"=>"tools discovered",_=>"awaiting tool discovery"};
                ui.label(format!("{scope} · {state}"));
            }else if matches!(self.session_choice,Some(GrantChoice::Models|GrantChoice::ReadCurrent)){
                ui.colored_label(ui.visuals().warn_fg_color,"Model access revoked · reconnect to restore");
            }else{
                ui.label("Chat only · no model access");
            }
            return;
        }
        ui.strong("Agent connection");
        ui.label("Connect the selected agent to create and edit in-memory models.");
        let available=self.available(selected.is_some());
        if let Some(reason)=block_reason{ui.colored_label(ui.visuals().warn_fg_color,reason);}
        let enabled=available&&!external_grant&&block_reason.is_none();
        let mut button=egui::Button::new("Connect selected agent");
        if enabled{
            let (fill,ink)=crate::theme::run_colors(ui.visuals().dark_mode);
            button=egui::Button::new(egui::RichText::new("Connect selected agent").strong().color(ink)).fill(fill);
        }
        let r=ui.add_enabled(enabled,button);
        super::record(controls,"ui.assistant_connect",&r);
        if r.clicked(){
            if let Some((executable,arguments))=selected.clone(){
                self.requested=Some((Launch{executable,arguments,directory:PathBuf::from(&self.directory)},GrantChoice::Models));
            }
        }
        if external_grant{ui.label("Stop the external MCP server before connecting with model access.");}
        let advanced=egui::CollapsingHeader::new("Advanced connection").id_salt("assistant_advanced")
            .default_open(false).show(ui,|ui|{
            ui.small("Agents run with your OS permissions, not in a sandbox. No CAD execution or model file save is granted.");
            ui.horizontal(|ui|{
                let r=ui.add(egui::TextEdit::singleline(&mut self.directory)
                    .hint_text("Optional absolute working directory").char_limit(4096).desired_width(270.0));
                super::record(controls,"ui.assistant_directory",&r);
                if ui.button("Browse…").clicked(){
                    if let Some(path)=rfd::FileDialog::new().pick_folder(){
                        if let Some(text)=path.to_str(){self.directory=text.into();}
                    }
                }
            });
            for (name,label,choice,enabled) in [
                ("ui.assistant_share_source","Connect read-only",GrantChoice::ReadCurrent,available&&!external_grant),
                ("ui.assistant_chat_only","Connect chat only",GrantChoice::None,available),
            ]{
                let r=ui.add_enabled(enabled,egui::Button::new(label));
                super::record(controls,name,&r);
                if r.clicked(){
                    if let Some((executable,arguments))=selected.clone(){
                        self.requested=Some((Launch{executable,arguments,directory:PathBuf::from(&self.directory)},choice));
                    }
                }
            }
        }).header_response.on_hover_text("Optional working directory and alternative connection modes");
        super::record(controls,"ui.assistant_advanced",&advanced);
    }
    pub(super) fn show(&mut self,ui:&mut egui::Ui,controls:&mut Vec<Value>){
        self.repaint(ui.ctx());
        let snap=self.snapshot();
        if let Some((id,clear))=self.pending{
            if let Some((ack,ok))=snap.acknowledged{
                if ack==id{
                    self.pending=None;
                    if ok&&clear{self.prompt.clear();}
                }
            }
            if !self.active(){self.pending=None;}
        }
        let active=self.active();
        ui.separator();
        let mut command=None;
        ui.horizontal(|ui|{
            let label=match snap.phase{Phase::Prompting=>"Working",Phase::Ready=>"Ready",Phase::Failed=>"Connection failed",Phase::Cancelling=>"Stopping",Phase::Configuring=>"Updating settings",Phase::Disconnected=>"Disconnected",_=>"Connecting"};
            ui.label(label);
            let r=ui.add_enabled(active,egui::Button::new("Disconnect"));
            super::record(controls,"ui.assistant_disconnect",&r);
            if r.clicked(){self.disconnect();}
        });
        if let Some(error)=snap.error.as_ref().or(self.message.as_ref()){
            ui.colored_label(ui.visuals().error_fg_color,error);
        }
        if self.connection.is_none(){return;}
        let ready=active&&snap.phase==Phase::Ready&&self.pending.is_none();
        if !snap.config.is_empty(){
            ui.add_enabled_ui(ready,|ui|ui.horizontal_wrapped(|ui|{
                for (i,option) in snap.config.iter().enumerate(){
                    let name=option.options.iter().find(|c|c.value==option.current_value)
                        .map(|c|c.name.as_str()).unwrap_or(&option.current_value);
                    let r=egui::ComboBox::from_id_salt(("assistant_config",i))
                        .width(140.0).selected_text(format!("{} · {}",option.name,name))
                        .show_ui(ui,|ui|{
                            for (j,choice) in option.options.iter().enumerate(){
                                let r=ui.selectable_label(choice.value==option.current_value,&choice.name)
                                    .on_hover_text(&choice.description);
                                super::record(controls,&format!("ui.assistant_choice.{i}.{j}"),&r);
                                if r.clicked()&&choice.value!=option.current_value{
                                    command=Some(Command::Config(option.id.clone(),choice.value.clone()));
                                }
                            }
                        }).response.on_hover_text(format!("{} · {}\n{}",option.name,name,option.description));
                    super::record(controls,&format!("ui.assistant_config.{i}"),&r);
                }
            }));
            if snap.config_status==ConfigStatus::Pending{ui.small("Waiting for agent confirmation…");}
            if snap.config_status==ConfigStatus::Rejected{ui.small("Agent did not accept the requested setting.");}
        }
        // Like SolidCraft, the composer occupies a bottom panel; only the
        // conversation scrolls. A resize changes available transcript height.
        egui::Panel::bottom("assistant_composer").resizable(false).show(ui,|ui|{
            if !snap.attachments.is_empty(){
                egui::ScrollArea::vertical().id_salt("assistant_attachments").max_height(75.0).show(ui,|ui|{
                    for (i,item) in snap.attachments.iter().enumerate(){
                        ui.horizontal_wrapped(|ui|{
                            ui.label(format!("{:?}: {}",item.kind,item.path().display()));
                            let r=ui.add_enabled(ready,egui::Button::new("Remove"));
                            super::record(controls,&format!("ui.assistant_attachment_remove.{i}"),&r);
                            if r.clicked(){command=Some(Command::Remove(i));}
                        });
                    }
                });
            }
            let r=ui.add_enabled(ready,egui::TextEdit::multiline(&mut self.prompt).font(egui::FontId::proportional(15.0))
                .desired_rows(3).desired_width(f32::INFINITY).char_limit(4096).hint_text("Message the Assistant…"));
            super::record(controls,"ui.assistant_prompt",&r);
            let shortcut=r.has_focus()&&ui.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::Enter));
            let can_send=ready&&(!self.prompt.trim().is_empty()||!snap.attachments.is_empty());
            ui.horizontal(|ui|{
                ui.add_enabled_ui(ready,|ui|{
                    ui.menu_button("+",|ui|{
                        let r=ui.button("Attach file…");
                        super::record(controls,"ui.assistant_attach_file",&r);
                        if r.clicked(){
                            ui.close();
                            if let Some(path)=rfd::FileDialog::new().pick_file(){command=Some(Command::Attach(Kind::File,path));}
                        }
                        let r=ui.button("Attach folder…");
                        super::record(controls,"ui.assistant_attach_folder",&r);
                        if r.clicked(){
                            ui.close();
                            if let Some(path)=rfd::FileDialog::new().pick_folder(){command=Some(Command::Attach(Kind::Folder,path));}
                        }
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if snap.phase==Phase::Prompting||snap.phase==Phase::Cancelling{
                        let r=ui.add_enabled(active&&snap.phase==Phase::Prompting&&self.pending.is_none(),egui::Button::new("Stop"));
                        super::record(controls,"ui.assistant_stop",&r);
                        if r.clicked(){command=Some(Command::Cancel);}
                    }else{
                        let r=ui.add_enabled(can_send,egui::Button::new("Send"));
                        super::record(controls,"ui.assistant_send",&r);
                        if r.clicked()||(can_send&&shortcut){command=Some(Command::Prompt(self.prompt.clone()));}
                    }
                });
            });
        });
        transcript::show(ui,&snap,controls);
        if let Some(command)=command{
            let clear=matches!(&command,Command::Prompt(_));
            if let Some(connection)=self.connection.as_mut(){
                match connection.submit(command){
                    Ok(id)=>{self.pending=Some((id,clear));self.message=None;}
                    Err(error)=>self.message=Some(error),
                }
            }
        }
    }
    fn snapshot(&self)->std::sync::Arc<Snapshot>{
        self.connection.as_ref().map(Connection::snapshot).unwrap_or_default()
    }
}
