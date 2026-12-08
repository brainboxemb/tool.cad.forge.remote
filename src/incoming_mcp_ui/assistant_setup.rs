//! Local Assistant picker and profile editor. No launch, network or tool authority.
use eframe::egui;
use forge_cad_remote::assistant::discovery::{self, Candidate};
use serde_json::{Value,json};
use std::sync::mpsc::{self,Receiver,TryRecvError};
use std::path::Path;

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum Kind { #[default] Installed, Custom, Endpoint }

#[derive(Clone,Default)]
struct Form {
    kind:Kind,
    agent:Option<&'static str>,
    name:String,
    executable:String,
    arguments:String,
}

struct Profile {
    id:u64,
    name:String,
    // These are inert local settings; never serialize them into diagnostics.
    executable:String,
    arguments:Vec<String>,
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum Placement { #[default] Docked, Native }

#[derive(Default)]
pub(super) struct Setup {
    pub(super) open:bool,
    placement:Placement,
    native_input:Value,
    rows:Option<Vec<Candidate>>,
    pending:Option<Receiver<Vec<Candidate>>>,
    failed:bool,
    selected:Option<String>,
    profiles:Vec<Profile>,
    next_id:u64,
    form:Option<Form>,
    #[cfg(any(target_os="linux",windows))]
    chat:super::assistant_chat::Chat,
}

impl super::Incoming {
    pub fn open_assistant_window(&mut self) {
        self.assistant.open=true;
        self.assistant.placement=Placement::Native;
    }
}

impl Setup {
    pub(super) fn native_input(&self)->&Value{&self.native_input}
    pub(super) fn clear_native_input(&mut self){self.native_input=Value::Null;}

    pub(super) fn status(&self)->Value {
        let mut result=json!({"open":self.open,"docked":self.placement==Placement::Docked,"scanning":self.pending.is_some(),
            "scanned":self.rows.is_some(),"failed":self.failed,
            "candidates":self.rows.as_deref().unwrap_or(&[]).iter().map(|r|
                json!({"id":r.id,"name":r.name,"found":r.found})).collect::<Vec<_>>(),
            "selected":self.selected,"profile_count":self.profiles.len(),
            "add_open":self.form.is_some(),"connect_available":false});
        #[cfg(any(target_os="linux",windows))]
        {
            result["chat"]=self.chat.status(self.form.is_none()&&self.selected_launch().is_some());
            result["connect_available"]=result["chat"]["connect_available"].clone();
        }
        result
    }

    pub(super) fn busy(&self)->bool{
        #[cfg(any(target_os="linux",windows))]
        {self.chat.active()}
        #[cfg(not(any(target_os="linux",windows)))]
        {false}
    }
    #[cfg(any(target_os="linux",windows))]
    pub(super) fn access_active(&self)->bool{self.chat.access_active()}
    #[cfg(any(target_os="linux",windows))]
    pub(super) fn take_connect(&mut self)->Option<(forge_cad_remote::assistant::connection::Launch,super::assistant_chat::GrantChoice)>{self.chat.take_request()}
    #[cfg(any(target_os="linux",windows))]
    pub(super) fn start_connect(&mut self,launch:forge_cad_remote::assistant::connection::Launch,
        grant:Result<Option<forge_cad_remote::assistant::grant::McpGrant>,String>){self.chat.start(launch,grant);}
    pub(super) fn close_requested(&mut self){
        self.open=false;self.form=None;
        #[cfg(any(target_os="linux",windows))]
        self.chat.disconnect();
    }
    #[cfg(any(target_os="linux",windows))]
    fn selected_launch(&self)->Option<(std::path::PathBuf,Vec<String>)>{
        let id=self.selected.as_deref()?;
        if let Some(p)=self.profiles.iter().find(|p|format!("profile:{}",p.id)==id){
            let path=std::path::PathBuf::from(&p.executable);
            return forge_cad_remote::assistant::connection::executable_supported(&path).then(||(path,p.arguments.clone()));
        }
        let row=self.rows.as_ref()?.iter().find(|r|r.id==id&&r.found)?;
        let path=row.executable.clone()?;
        forge_cad_remote::assistant::connection::executable_supported(&path).then(||(path,row.args.iter().map(|a|(*a).to_owned()).collect()))
    }

    pub(super) fn show(&mut self,root:&mut egui::Ui,ctx:&egui::Context,controls:&mut Vec<Value>,external_grant:bool,assistant_grant:bool,waiting:bool,model_mode:bool,tools_state:&str,block_reason:Option<&'static str>) {
        if let Some(rx)=&self.pending {
            match rx.try_recv(){
                Ok(rows)=>{
                    self.rows=Some(rows);self.pending=None;
                    if self.selected.as_ref().is_none_or(|id|!self.available(id)){
                        self.selected=self.rows.as_ref().and_then(|r|r.iter().find(|r|r.found)).map(|r|r.id.to_owned());
                    }
                }
                Err(TryRecvError::Disconnected)=>{self.pending=None;self.failed=true;}
                Err(TryRecvError::Empty)=>ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        #[cfg(any(target_os="linux",windows))]
        self.chat.repaint(ctx);
        if !self.open{self.close_requested();return;}
        // Unsupported native viewport backends keep the document unobscured.
        let native_supported=!ctx.embed_viewports();
        if !native_supported{
            self.placement=Placement::Docked;
        }
        let active=self.busy();
        let mut open=self.open;
        let mut refresh=false;
        let mut close=false;
        let mut add=false;
        let mut remove=None;
        let placement=self.placement;
        let mut next_placement=placement;
        let was_native=placement==Placement::Native;
        let native_controls_start=controls.len();
        let mut native_input=Value::Null;
        // The same Setup and Chat state render in exactly one container.
        let mut body=|ui:&mut egui::Ui|{
            ui.horizontal(|ui|{
                let selected_name=self.rows.as_ref().and_then(|rows|rows.iter().find(|r|Some(r.id)==self.selected.as_deref())).map(|r|r.name)
                    .or_else(||self.profiles.iter().find(|p|self.selected.as_deref()==Some(format!("profile:{}",p.id).as_str())).map(|p|p.name.as_str()))
                    .unwrap_or("Choose agent");
                ui.strong(selected_name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    let button=ui.button("Close");
                    super::record(controls,"ui.assistant_close",&button);
                    close=button.clicked();
                    let dock=ui.add_enabled(native_supported,
                        egui::Button::new(if was_native{"Dock"}else{"Undock"}))
                        .on_hover_text(if native_supported{"Move the Assistant between the document and its own window"}
                            else{"Separate OS windows are unavailable on this backend"});
                    super::record(controls,"ui.assistant_dock_toggle",&dock);
                    if dock.clicked(){
                        next_placement=if was_native{Placement::Docked}else{Placement::Native};
                    }
                });
            });
            if !active {
            ui.horizontal_wrapped(|ui|{
                ui.strong("Agent");
                let button=ui.add_enabled(self.profiles.len()<32,egui::Button::new("Add agent…"));
                super::record(controls,"ui.assistant_add",&button);
                add=button.clicked();
                let button=ui.add_enabled(self.pending.is_none(),egui::Button::new("Refresh"));
                super::record(controls,"ui.assistant_refresh",&button);
                refresh=button.clicked();
            });
            if self.pending.is_some(){ui.spinner();ui.label("Scanning…");}
            else if self.failed{ui.label("Discovery failed; refresh to retry.");}
            else if let Some(rows)=&self.rows{
                for row in rows.iter().filter(|r|r.found){
                    let response=ui.selectable_label(self.selected.as_deref()==Some(row.id),row.name);
                    super::record(controls,&format!("ui.assistant_agent.{}",row.id),&response);
                    if response.clicked(){self.selected=Some(row.id.into());}
                }
                egui::CollapsingHeader::new("Not installed").default_open(false).show(ui,|ui|{
                    for row in rows.iter().filter(|r|!r.found){
                        ui.label(row.name);ui.monospace(row.install);
                    }
                });
                ui.small("Detected files are unverified; Refresh does not start agents.");
            }else{ui.label("Refresh to find installed agents. Nothing starts automatically.");}
            for p in &self.profiles{
                let id=format!("profile:{}",p.id);
                ui.horizontal(|ui|{
                    let response=ui.selectable_label(self.selected.as_deref()==Some(id.as_str()),&p.name)
                        .on_hover_text(format!("{} · {} arguments",p.executable,p.arguments.len()));
                    super::record(controls,&format!("ui.assistant_profile.{}",p.id),&response);
                    if response.clicked(){self.selected=Some(id);}
                    let button=ui.small_button("Remove");
                    super::record(controls,&format!("ui.assistant_remove.{}",p.id),&button);
                    if button.clicked(){remove=Some(p.id);}
                });
            }
            ui.small("Profiles are kept for this application session only.");
            }
            ui.separator();
            #[cfg(any(target_os="linux",windows))]
            {
                let selected=if self.form.is_none()&&!waiting{self.selected_launch()}else{None};
                if waiting{ui.label("Waiting for MCP lifecycle…");}
                #[cfg(windows)]
                if !waiting&&self.selected.is_some()&&selected.is_none(){ui.label("Select an .exe or an explicit executable profile; .cmd/.bat adapters are not launched through a shell.");}
                self.chat.show_connect(ui,controls,selected,external_grant,assistant_grant,model_mode,tools_state,block_reason);
            }
            #[cfg(not(any(target_os="linux",windows)))]
            {
                let connect=ui.add_enabled(false,egui::Button::new("Connect"));
                super::record(controls,"ui.assistant_connect",&connect);
                ui.label("Agent connection is not available on this platform yet.");
            }
            #[cfg(any(target_os="linux",windows))]
            self.chat.show(ui,controls);
            if was_native {
                self.show_form(&ui.ctx().clone(),controls);
            }

        };
        if placement==Placement::Docked{
            let max=assistant_max_width(root.available_width());
            egui::Panel::right("assistant_dock").resizable(true).default_size(420.0_f32.min(max))
                .size_range(300.0..=max).show(root,|ui|{
                    if active{body(ui);}else{
                        egui::ScrollArea::vertical().id_salt("assistant_docked_setup").show(ui,|ui|body(ui));
                    }
                });
        }else{
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("forge-script-assistant"),
                egui::ViewportBuilder::default().with_title("ForgeScript Assistant")
                    .with_inner_size([560.0,580.0]).with_min_inner_size([360.0,400.0]),
                |ui,_class|{
                    native_input=crate::frame_input(ui.ctx());
                    if ui.input(|input|input.viewport().close_requested()){
                        open=false;
                        return;
                    }
                    if active{body(ui);}else{
                        egui::ScrollArea::vertical().id_salt("assistant_native_setup")
                            .show(ui,|ui|body(ui));
                    }
                });
        }
        drop(body);
        self.native_input=native_input;
        if was_native{
            for control in &mut controls[native_controls_start..]{
                control["viewport"]=json!("assistant-native");
            }
        }
        if next_placement!=placement || add{
            ctx.request_repaint();
        }
        self.placement=next_placement;
        self.open=open&&!close;
        if !self.open{self.close_requested();return;}
        if let Some(id)=remove{
            self.profiles.retain(|p|p.id!=id);
            if self.selected.as_deref()==Some(format!("profile:{id}").as_str()){self.selected=None;}
        }
        if add&&self.form.is_none(){
            let row=self.rows.as_ref().and_then(|rows|rows.iter().find(|r|r.found&&self.selected.as_deref()==Some(r.id))
                .or_else(||rows.iter().find(|r|r.found)));
            self.form=Some(row.map(form_for).unwrap_or(Form{kind:Kind::Custom,..Form::default()}));
        }
        if refresh&&self.pending.is_none(){
            self.rows=None;self.failed=false;
            let (tx,rx)=mpsc::channel();let repaint=ctx.clone();
            if std::thread::Builder::new().name("assistant-discovery".into()).spawn(move||{
                let _=tx.send(discovery::scan());repaint.request_repaint();
            }).is_ok(){self.pending=Some(rx);}else{self.failed=true;}
        }
        if !was_native{self.show_form(ctx,controls);}
    }

    fn available(&self,id:&str)->bool{
        self.profiles.iter().any(|p|format!("profile:{}",p.id)==id)||
            self.rows.as_ref().is_some_and(|rows|rows.iter().any(|r|r.found&&r.id==id))
    }

    fn show_form(&mut self,ctx:&egui::Context,controls:&mut Vec<Value>){
        let Some(form)=self.form.as_mut() else{return};
        let mut open=true;let mut save=false;let mut cancel=false;
        let rows=self.rows.as_deref().unwrap_or(&[]);
        egui::Window::new("Add agent").open(&mut open).resizable(true).default_width(490.0)
            .anchor(egui::Align2::CENTER_CENTER,egui::Vec2::ZERO).show(ctx,|ui|{
            ui.horizontal_wrapped(|ui|{
                for (kind,label,id) in [(Kind::Installed,"Installed agent","installed"),
                    (Kind::Custom,"Custom command","custom"),(Kind::Endpoint,"API endpoint","endpoint")]{
                    let r=ui.selectable_label(form.kind==kind,label);
                    super::record(controls,&format!("ui.assistant_kind.{id}"),&r);
                    if r.clicked()&&form.kind!=kind{
                        *form=if kind==Kind::Installed{rows.iter().find(|r|r.found).map(form_for).unwrap_or_default()}
                            else{Form{kind,..Form::default()}};
                    }
                }
            });
            if form.kind==Kind::Installed{
                let mut selected=form.agent;
                egui::ComboBox::from_id_salt("assistant_profile_agent").selected_text(
                    rows.iter().find(|r|Some(r.id)==selected).map(|r|r.name).unwrap_or("Choose agent"))
                    .show_ui(ui,|ui|{
                        for row in rows.iter().filter(|r|r.found){
                            ui.selectable_value(&mut selected,Some(row.id),row.name);
                        }
                    });
                if selected!=form.agent{
                    if let Some(row)=rows.iter().find(|r|Some(r.id)==selected&&r.found){*form=form_for(row);}
                }
            }
            if form.kind==Kind::Endpoint{
                ui.label("API endpoint setup requires the endpoint backend and secure credential storage; not available yet.");
            }else{
                ui.label("Name");
                let r=ui.add(egui::TextEdit::singleline(&mut form.name).char_limit(80).desired_width(f32::INFINITY));
                super::record(controls,"ui.assistant_profile_name",&r);
                ui.label("Agent executable");
                ui.add(egui::TextEdit::singleline(&mut form.executable).char_limit(2048).desired_width(f32::INFINITY));
                ui.label("Arguments (one per line, not a shell command)");
                ui.add(egui::TextEdit::multiline(&mut form.arguments).char_limit(4096).desired_rows(3).desired_width(f32::INFINITY));
                ui.small("Do not enter passwords or tokens. Adding a profile does not start it.");
                if form.kind==Kind::Installed{
                    ui.small("Detected agents already appear automatically; use a profile for other arguments.");
                    egui::CollapsingHeader::new("Not installed").show(ui,|ui|{
                        for row in rows.iter().filter(|r|!r.found){ui.label(row.name);ui.monospace(row.install);}
                    });
                }
            }
            ui.horizontal(|ui|{
                let r=ui.button("Cancel");super::record(controls,"ui.assistant_add_cancel",&r);cancel=r.clicked();
                let r=ui.add_enabled(valid(form)&&self.profiles.len()<32,egui::Button::new("Add"));
                super::record(controls,"ui.assistant_add_save",&r);save=r.clicked();
            });
        });
        if save&&valid(form)&&self.profiles.len()<32{
            self.next_id+=1;
            self.profiles.push(Profile{id:self.next_id,name:form.name.trim().into(),
                executable:form.executable.clone(),arguments:form.arguments.lines().filter(|s|!s.is_empty()).map(str::to_owned).collect()});
            self.selected=Some(format!("profile:{}",self.next_id));self.form=None;
        }else if cancel||!open{self.form=None;}
    }
}

fn form_for(row:&Candidate)->Form{
    Form{kind:Kind::Installed,agent:Some(row.id),name:format!("{} (copy)",row.name),
        executable:row.executable.as_ref().and_then(|p|p.to_str()).unwrap_or("").into(),
        arguments:row.args.join("\n")}
}

fn valid(form:&Form)->bool{
    form.kind!=Kind::Endpoint&&(form.kind!=Kind::Installed||form.agent.is_some())&&
        !form.name.trim().is_empty()&&!form.name.chars().any(char::is_control)&&
        Path::new(&form.executable).is_absolute()&&!form.executable.chars().any(char::is_control)&&
        form.arguments.lines().count()<=64&&!form.arguments.chars().any(|c|c.is_control()&&c!='\n')
}

// Reserve a usable document column at the supported minimum window size.
fn assistant_max_width(available: f32) -> f32 {
    (available - 400.0).max(300.0)
}

#[cfg(test)]
mod workbench_tests {
    use super::assistant_max_width;
    #[test]
    fn assistant_preserves_document_width_at_supported_sizes() {
        for available in [720.0, 1040.0, 1600.0] {
            let max = assistant_max_width(available);
            assert!(max >= 300.0);
            assert!(available - max >= 400.0);
        }
        assert_eq!(assistant_max_width(600.0), 300.0);
    }
}
