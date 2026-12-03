//! Local Assistant view. Transcript, paths and provider options stay in the window.
use eframe::egui;
use forge_cad_remote::assistant::{ConfigStatus,Event,Phase,attachments::Kind,
    connection::{Command,Connection,Launch,Snapshot},grant::McpGrant};
use serde_json::{Value,json};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum GrantChoice{None,ReadCurrent,Models}

#[derive(Default)]
pub(super) struct Chat {
    connection:Option<Connection>,
    requested:Option<(Launch,GrantChoice)>,
    share_source:bool,
    share_models:bool,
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
    pub(super) fn take_request(&mut self)->Option<(Launch,GrantChoice)>{self.requested.take()}
    pub(super) fn start(&mut self,launch:Launch,grant:Result<Option<McpGrant>,String>){
        match grant.and_then(|grant|Connection::start_with_grant(launch,grant)){
            Ok(connection)=>{self.connection=Some(connection);self.pending=None;self.message=None;}
            Err(error)=>self.message=Some(error),
        }
        self.share_source=false;
        self.share_models=false;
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
        selected:Option<(PathBuf,Vec<String>)>,external_grant:bool,assistant_grant:bool,model_mode:bool){
        ui.label("Working directory is optional. By default the agent starts in the application directory.");
        ui.small("Agents run with your OS permissions, not in a sandbox.");
        ui.small("The agent uses its existing sign-in. CAD execution is not granted.");
        if !self.active(){
            if external_grant{self.share_source=false;self.share_models=false;}
            let r=ui.add_enabled(!external_grant,egui::Checkbox::new(&mut self.share_source,"Share current source (read-only) via MCP"));
            super::record(controls,"ui.assistant_share_source",&r);
            if r.changed()&&self.share_source{self.share_models=false;}
            let r=ui.add_enabled(!external_grant,egui::Checkbox::new(&mut self.share_models,"Allow model authoring (current + new models)"));
            super::record(controls,"ui.assistant_share_models",&r);
            if r.changed()&&self.share_models{self.share_source=false;}
            if self.share_models{ui.small("The agent may create and edit these in-memory models. No disk save or CAD execution.");}
            if external_grant{ui.small("Stop the external MCP grant before sharing with this session.");}
        }else{
            ui.label(if assistant_grant&&model_mode{"MCP: model authoring granted"}else if assistant_grant{"MCP: current source revision shared"}else{"MCP: no session grant"});
        }
        ui.horizontal(|ui|{
            let r=ui.add_enabled(!self.active(),egui::TextEdit::singleline(&mut self.directory)
                .hint_text("Optional absolute working directory").char_limit(4096).desired_width(270.0));
            super::record(controls,"ui.assistant_directory",&r);
            let r=ui.add_enabled(!self.active(),egui::Button::new("Browse…"));
            if r.clicked(){
                if let Some(path)=rfd::FileDialog::new().pick_folder(){
                    if let Some(text)=path.to_str(){self.directory=text.into();}
                }
            }
        });
        let r=ui.add_enabled(self.available(selected.is_some()),egui::Button::new("Connect"));
        super::record(controls,"ui.assistant_connect",&r);
        if r.clicked(){
            if let Some((executable,arguments))=selected{
                self.requested=Some((Launch{executable,arguments,directory:PathBuf::from(&self.directory)},if self.share_models{GrantChoice::Models}else if self.share_source{GrantChoice::ReadCurrent}else{GrantChoice::None}));
            }
        }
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
            ui.strong(format!("Agent: {:?}",snap.phase));
            // Stop stays at the top even as the transcript grows.
            let r=ui.add_enabled(active&&snap.phase==Phase::Prompting&&self.pending.is_none(),egui::Button::new("Stop"));
            super::record(controls,"ui.assistant_stop",&r);
            if r.clicked(){command=Some(Command::Cancel);}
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
            ui.add_enabled_ui(ready,|ui|{
                for (i,option) in snap.config.iter().enumerate(){
                    ui.horizontal_wrapped(|ui|{
                        ui.label(&option.name);
                        let name=option.options.iter().find(|c|c.value==option.current_value)
                            .map(|c|c.name.as_str()).unwrap_or(&option.current_value);
                        let r=egui::ComboBox::from_id_salt(("assistant_config",i))
                            .selected_text(name).show_ui(ui,|ui|{
                                for (j,choice) in option.options.iter().enumerate(){
                                    let r=ui.selectable_label(choice.value==option.current_value,&choice.name);
                                    super::record(controls,&format!("ui.assistant_choice.{i}.{j}"),&r);
                                    if r.clicked()&&choice.value!=option.current_value{
                                        command=Some(Command::Config(option.id.clone(),choice.value.clone()));
                                    }
                                }
                            }).response;
                        super::record(controls,&format!("ui.assistant_config.{i}"),&r);
                    });
                }
            });
            if snap.config_status==ConfigStatus::Pending{ui.small("Waiting for agent confirmation…");}
            if snap.config_status==ConfigStatus::Rejected{ui.small("Agent did not accept the requested setting.");}
        }
        egui::ScrollArea::vertical().id_salt("assistant_transcript").max_height(180.0).min_scrolled_height(80.0)
            .stick_to_bottom(true).show(ui,|ui|{
                for turn in &snap.turns{
                    ui.strong("You");
                    ui.label(if turn.user.trim().is_empty(){"(attached references)"}else{&turn.user});
                    ui.strong("Agent");
                    let mut text=String::new();
                    for event in &turn.events{
                        if let Event::Text(chunk)=event{text.push_str(chunk);continue;}
                        if !text.is_empty(){ui.label(std::mem::take(&mut text));}
                        match event{
                            Event::Tool{title,status,..}=>{ui.label(format!("{status:?}: {}",if title.is_empty(){"Tool activity"}else{title}));}
                            Event::PermissionDenied=>{ui.small("Permission request cancelled; no Remote tools granted.");}
                            Event::Ended=>{ui.small("Turn finished.");}
                            Event::Text(_)=>{}
                        }
                    }
                    if !text.is_empty(){ui.label(text);}
                    ui.separator();
                }
            });
        for (i,item) in snap.attachments.iter().enumerate(){
            ui.horizontal_wrapped(|ui|{
                ui.label(format!("{:?}: {}",item.kind,item.path().display()));
                let r=ui.add_enabled(ready,egui::Button::new("Remove"));
                super::record(controls,&format!("ui.assistant_attachment_remove.{i}"),&r);
                if r.clicked(){command=Some(Command::Remove(i));}
            });
        }
        ui.horizontal(|ui|{
            let r=ui.add_enabled(ready,egui::Button::new("Attach file…"));
            super::record(controls,"ui.assistant_attach_file",&r);
            if r.clicked(){
                if let Some(path)=rfd::FileDialog::new().pick_file(){command=Some(Command::Attach(Kind::File,path));}
            }
            let r=ui.add_enabled(ready,egui::Button::new("Attach folder…"));
            super::record(controls,"ui.assistant_attach_folder",&r);
            if r.clicked(){
                if let Some(path)=rfd::FileDialog::new().pick_folder(){command=Some(Command::Attach(Kind::Folder,path));}
            }
        });
        let r=ui.add_enabled(ready,egui::TextEdit::multiline(&mut self.prompt).desired_rows(3)
            .desired_width(f32::INFINITY).char_limit(4096).hint_text("Message the agent"));
        super::record(controls,"ui.assistant_prompt",&r);
        ui.horizontal(|ui|{
            let r=ui.add_enabled(ready&&(!self.prompt.trim().is_empty()||!snap.attachments.is_empty()),
                egui::Button::new("Send"));
            super::record(controls,"ui.assistant_send",&r);
            if r.clicked(){command=Some(Command::Prompt(self.prompt.clone()));}
        });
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
