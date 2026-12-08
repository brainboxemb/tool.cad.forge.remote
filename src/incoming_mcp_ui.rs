//! Local user grant controls for the optional MCP listener. No remote approval.
use crate::incoming_mcp::Server;
use eframe::egui;
use forge_cad_remote::{commands::Command,mcp_bridge::ReadOwner,mcp_server::SourceBinding,
    mcp_proposal::{SourceContext,Review},workspace::Workspace,execution::Execution};
use serde_json::{Value,json};

mod assistant_setup;
#[cfg(any(target_os="linux",windows))]
mod assistant_chat;

#[derive(Default)]
pub struct Incoming{
    owner:ReadOwner,
    assistant:assistant_setup::Setup,
    server:Option<Server>,
    #[cfg(any(target_os="linux",windows))]
    pending_launch:Option<forge_cad_remote::assistant::connection::Launch>,
    shared:Option<SourceBinding>,
    open:bool,
    share_source:bool,
    offer_proposal:bool,
    proposal_mode:bool,
    assistant_grant:bool,
    assistant_catalogue_seen:bool,
    assistant_tool_used:bool,
    model_mode:bool,
    message:Option<String>,
}

impl Incoming{
    pub(super) fn native_input(&self)->&Value{self.assistant.native_input()}
    pub(super) fn clear_native_input(&mut self){self.assistant.clear_native_input();}

    pub fn status(&self)->Value{
        json!({"assistant":self.assistant.status(),"enabled":self.server.as_ref().is_some_and(Server::ready),"lifecycle":self.lifecycle(),"sharing_source":self.shared.is_some(),"dialog_open":self.open,
            "assistant_grant":self.assistant_grant,"model_mode":self.model_mode,
            "assistant_tools":self.assistant_tools_state(),
            "proposal_mode":self.proposal_mode,"proposal_pending":self.owner.proposal_pending(),
            "granted_binding":self.shared.map(|b|json!({"tab_id":b.tab_id,"revision":b.revision})),
            "activity_count":self.owner.activity().len(),
            "activity":self.owner.activity().iter().map(|a|json!({"sequence":a.sequence,"operation":a.operation,"outcome":a.outcome})).collect::<Vec<_>>()})
    }

    fn assistant_tools_state(&self)->&'static str{
        if !self.assistant_grant{"off"}
        else if self.assistant_tool_used{"used"}
        else if self.assistant_catalogue_seen{"discovered"}
        else{"unverified"}
    }

    fn lifecycle(&self)->&'static str{
        match &self.server{None=>"off",Some(s) if s.stopping()=>"stopping",Some(s) if s.ready()=>"ready",Some(_)=>"starting"}
    }

    pub fn menu(&mut self,ui:&mut egui::Ui,controls:&mut Vec<Value>){
        let response=ui.button("MCP Server…");
        record(controls,"ui.mcp_dialog",&response);
        if response.clicked(){self.open=true;ui.close();}
        let assistant=ui.button("Assistant…");
        record(controls,"ui.assistant_dialog",&assistant);
        if assistant.clicked(){self.assistant.open=true;ui.close();}
    }

    /// Returns an approval ID only from a deliberate local pointer action.
    pub fn show(&mut self,root:&mut egui::Ui,ctx:&egui::Context,workspace:&Workspace,block_reason:Option<&'static str>,
        controls:&mut Vec<Value>)->Option<u64>{
        let blocked=block_reason.is_some();
        self.reconcile(workspace,blocked);
        if let Some(review)=self.owner.proposal_review(workspace,blocked){
            self.open=true;
            let id=review.id;
            let action=review_window(ctx,review,controls);
            match action{
                1=>return Some(id),
                2=>{
                    let _=self.owner.reject_proposal(id,SourceContext::from_workspace(workspace,blocked));
                    self.stop();self.message=Some("Proposal rejected; access revoked.".into());
                }
                _=>{}
            }
            return None;
        }
        let waiting=self.lifecycle()=="starting"||self.lifecycle()=="stopping";
        let tools_state=self.assistant_tools_state();
        self.assistant.show(root,ctx,controls,self.server.is_some()&&!self.assistant_grant,self.assistant_grant,waiting,self.model_mode,tools_state,block_reason);
        #[cfg(any(target_os="linux",windows))]
        if let Some((launch,grant))=self.assistant.take_connect(){
            use assistant_chat::GrantChoice;
            if grant==GrantChoice::None{self.assistant.start_connect(launch,Ok(None));}
            else if self.server.is_some(){self.assistant.start_connect(launch,Err("MCP lifecycle already active".into()));}
            else if grant==GrantChoice::Models&&blocked{self.assistant.start_connect(launch,Err(block_reason.unwrap_or("Model authoring unavailable.").into()));}
            else{
                self.model_mode=grant==GrantChoice::Models;
                self.share_source=grant==GrantChoice::ReadCurrent;self.offer_proposal=false;
                self.start(ctx,workspace,blocked);
                if self.server.is_some(){self.pending_launch=Some(launch);}
                else{self.assistant.start_connect(launch,Err("Could not establish session MCP grant".into()));}
            }
        }
        self.reconcile(workspace,blocked);
        if !self.open { return None; }
        let mut open=self.open;
        let mut action=0;
        egui::Window::new("MCP Server (local)").open(&mut open).resizable(true).default_width(430.0)
            .anchor(egui::Align2::CENTER_CENTER,egui::Vec2::ZERO).show(ctx,|ui|{
            ui.label("External MCP clients • local only");
            ui.label("Use your existing agent directly. Assistant chat is optional and is not required.");
            ui.label("Execution: unavailable. Proposals require local review.");
            ui.separator();
            if let Some(server)=self.server.as_ref().filter(|s|s.ready()){
                ui.strong("Enabled");
                ui.monospace(server.url());
                if self.assistant_grant{ui.label(if self.model_mode{"Session-owned model grant; disconnect to revoke."}else{"Session-owned read-only grant; disconnect or edit source to revoke."});}
                ui.label(if self.model_mode{"Model authoring only; no execution"}else if self.proposal_mode{"One source proposal; local review required"}
                    else if self.shared.is_some(){"Sharing the exact active source revision"}else{"Metadata only"});
                if let Some(binding)=self.shared{
                    ui.monospace(format!("Tab {} · revision {}",binding.tab_id,binding.revision));
                }
                let copy=ui.add_enabled(!self.assistant_grant,egui::Button::new("Copy connection details"));
                record(controls,"ui.mcp_copy",&copy);
                if copy.clicked(){ctx.copy_text(server.connection_details());}
                ui.horizontal_wrapped(|ui|{
                    let codex=ui.add_enabled(!self.assistant_grant,egui::Button::new("Copy Codex TOML"));
                    record(controls,"ui.mcp_copy_codex",&codex);
                    if codex.clicked(){ctx.copy_text(server.codex_config());}
                    let claude=ui.add_enabled(!self.assistant_grant,egui::Button::new("Copy Claude JSON"));
                    record(controls,"ui.mcp_copy_claude",&claude);
                    if claude.clicked(){ctx.copy_text(server.claude_config());}
                    let token=ui.add_enabled(!self.assistant_grant,egui::Button::new("Copy token"));
                    record(controls,"ui.mcp_copy_token",&token);
                    if token.clicked(){ctx.copy_text(server.copy_token());}
                });
                ui.label("Templates use FORGE_REMOTE_MCP_TOKEN. Set it in the local client environment. Never commit or share the token; restart/reconfigure after a new grant.");
                let stop=ui.button("Stop and revoke");
                record(controls,"ui.mcp_stop",&stop);
                if stop.clicked(){action=2;}
            }else if self.server.is_some(){
                ui.strong(if self.lifecycle()=="stopping"{"Stopping…"}else{"Starting…"});
                let stop=ui.add_enabled(self.lifecycle()=="starting",egui::Button::new("Stop and revoke"));
                record(controls,"ui.mcp_stop",&stop);
                if stop.clicked(){action=2;}
            }else{
                ui.strong("Off");
                let share=ui.checkbox(&mut self.share_source,"Also share the current source revision");
                record(controls,"ui.mcp_share",&share);
                if !self.share_source{self.offer_proposal=false;}
                let proposal=ui.add_enabled(self.share_source && !blocked,
                    egui::Checkbox::new(&mut self.offer_proposal,"Allow one source proposal for local review"));
                record(controls,"ui.mcp_proposal",&proposal);
                ui.label("A source edit or tab change automatically stops a source-sharing server.");
                let start=ui.add_enabled(!self.offer_proposal || !blocked,egui::Button::new("Enable local MCP"));
                record(controls,"ui.mcp_enable",&start);
                if start.clicked(){action=1;}
            }
            if let Some(message)=&self.message{ui.label(message);}
            ui.separator();
            ui.horizontal(|ui|{
                ui.strong("Agent activity");
                let clear=ui.button("Clear");
                record(controls,"ui.mcp_clear_activity",&clear);
                if clear.clicked(){self.owner.clear_activity();}
            });
            ui.label("Owner-dispatched operations only, not a network capture.");
            egui::ScrollArea::vertical().id_salt("mcp_agent_activity").max_height(145.0)
                .stick_to_bottom(true).show(ui,|ui|{
                    egui::Grid::new("mcp_agent_activity_grid").striped(true).show(ui,|ui|{
                        for heading in ["#","Operation","Outcome"]{ui.strong(heading);}
                        ui.end_row();
                        for row in self.owner.activity(){
                            ui.label(row.sequence.to_string());ui.label(row.operation);ui.label(row.outcome);ui.end_row();
                        }
                    });
                });
            let close=ui.button("Close");
            record(controls,"ui.mcp_close",&close);
            if close.clicked(){action=3;}
        });
        self.open=open;
        match action{
            1=>self.start(ctx,workspace,blocked),
            2=>{self.stop();self.message=Some("Access revoked.".into());},
            3=>self.open=false,
            _=>{}
        }
        None
    }

    /// Local review action only. Consume and stop the grant before returning
    /// the exact existing editor command to its owner for synchronous dispatch.
    pub fn approve(&mut self,id:u64,workspace:&Workspace,blocked:bool)->Result<(Command,Value),String>{
        let mut prepared=None;
        let result=self.owner.approve_proposal(id,SourceContext::from_workspace(workspace,blocked),|command,args|{
            prepared=Some((command,args));Ok(Value::Null)
        });
        self.stop();
        result.map_err(|_|"Proposal no longer available".to_owned())?;
        prepared.ok_or_else(||"Proposal was not prepared".into())
    }

    pub fn applied(&mut self,success:bool){
        self.message=Some(if success{"Proposal applied without running; access revoked."}
            else{"Proposal not applied; access revoked."}.into());
    }

    pub fn stop(&mut self){
        if self.owner.enabled(){let _=self.owner.disable();}
        self.shared=None;
        if let Some(server)=self.server.as_mut(){server.shutdown();}
        #[cfg(any(target_os="linux",windows))]
        {self.pending_launch=None;}
        self.share_source=false;
        self.offer_proposal=false;
        self.proposal_mode=false;
        self.assistant_grant=false;
        self.assistant_catalogue_seen=false;
        self.assistant_tool_used=false;
        self.model_mode=false;
    }

    pub fn close_requested(&mut self){
        self.stop();
        self.open=false;
        self.assistant.close_requested();
    }

    pub fn assistant_busy(&self)->bool{self.assistant.busy()||self.server.is_some()}
    pub fn lifecycle_busy(&self)->bool{self.server.as_ref().is_some_and(|s|s.stopping()||!s.ready())}

    pub fn reconcile(&mut self,workspace:&Workspace,blocked:bool){
        if self.server.is_none(){return;}
        if self.server.as_ref().is_some_and(Server::stopping){
            if self.server.as_ref().is_some_and(Server::finished){self.server=None;}
            return;
        }
        #[cfg(any(target_os="linux",windows))]
        if self.pending_launch.is_some()&&!self.assistant.open{
            self.stop();self.message=Some("Assistant closed; MCP access revoked.".into());return;
        }
        #[cfg(any(target_os="linux",windows))]
        if self.assistant_grant&&!self.assistant.access_active(){
            self.stop();self.message=Some("Assistant session ended; MCP access revoked.".into());return;
        }
        let active=SourceBinding::from_workspace(workspace);
        let proposal_ok=!self.proposal_mode ||
            self.owner.reconcile_proposals(SourceContext::from_workspace(workspace,blocked));
        if !proposal_ok || !self.owner.enabled() || self.shared.is_some_and(|binding|binding!=active){
            self.stop();
            self.message=Some("Source or grant changed; access revoked.".into());
            return;
        }
        let result=self.server.as_mut().expect("server").poll();
        if result.is_err()||!self.server.as_ref().is_some_and(Server::running){
            #[cfg(any(target_os="linux",windows))]
            let launch=self.pending_launch.take();
            let error=result.err().unwrap_or_else(||"MCP listener stopped; access revoked.".into());
            self.stop();
            #[cfg(any(target_os="linux",windows))]
            if let Some(launch)=launch{self.assistant.start_connect(launch,Err(error.clone()));}
            self.message=Some(error);
            return;
        }
        #[cfg(any(target_os="linux",windows))]
        if self.server.as_ref().is_some_and(Server::ready){
            if let Some(launch)=self.pending_launch.take(){
                let grant=self.server.as_ref().and_then(|server|server.assistant_grant(self.model_mode));
                if let Some(grant)=grant{
                    self.assistant_grant=true;
                    self.assistant.start_connect(launch,Ok(Some(grant)));
                }else{self.stop();self.assistant.start_connect(launch,Err("Could not establish session MCP grant".into()));}
            }
        }
    }

    pub fn poll(&mut self,workspace:&mut Workspace,execution:&Execution,blocked:bool,mut validation:Option<&mut forge_cad_remote::validation::ValidationService>,mut read:impl FnMut(&Workspace,Command,Value)->Result<Value,String>){
        self.reconcile(workspace,blocked);
        if !self.server.as_ref().is_some_and(Server::ready){return;}
        let current=SourceContext::from_workspace(workspace,blocked);
        for _ in 0..8{
            let polled=if self.model_mode{self.owner.poll_models_with_validation(workspace,execution,blocked,validation.as_deref_mut())}
                else if self.proposal_mode{self.owner.poll_with_proposals(current,|c,v|read(workspace,c,v))}
                else{self.owner.poll(current.binding(),|c,v|read(workspace,c,v))};
            if !polled{break;}
            if self.assistant_grant{
                if let Some(row)=self.owner.activity().back().filter(|row|row.outcome=="Completed on owner"){
                    if row.operation=="tools/list"{self.assistant_catalogue_seen=true;}
                    else{self.assistant_tool_used=true;}
                }
            }
        }
        self.reconcile(workspace,blocked);
        if self.owner.proposal_pending(){self.open=true;}
    }

    pub fn proposal_mode(&self)->bool{self.proposal_mode}

    fn start(&mut self,ctx:&egui::Context,workspace:&Workspace,blocked:bool){
        if self.server.is_some(){return;}
        let binding=self.share_source.then(||SourceBinding::from_workspace(workspace));
        let proposal=self.share_source && self.offer_proposal;
        let result=(||{
            let client=if self.model_mode{self.owner.enable_models(workspace.active_model().summary.id)}else if proposal{self.owner.enable_proposals(SourceContext::from_workspace(workspace,blocked))}
                else{self.owner.enable(binding)}.map_err(|_|"Could not grant MCP access")?;
            let catalogue=self.owner.catalogue().map_err(|_|"Could not prepare MCP catalogue")?;
            Server::start(client,catalogue,ctx.clone())
        })();
        match result{
            Ok(server)=>{self.server=Some(server);self.shared=binding;self.proposal_mode=proposal;self.message=None;}
            Err(error)=>{let _=self.owner.disable();self.stop();self.message=Some(error);}
        }
    }
}

fn review_window(ctx:&egui::Context,review:Review<'_>,controls:&mut Vec<Value>)->u8{
    let mut open=true;
    let mut action=0;
    egui::Window::new("Review MCP source proposal").open(&mut open).resizable(false)
        .anchor(egui::Align2::CENTER_CENTER,egui::Vec2::ZERO).default_width(620.0)
        .show(ctx,|ui|{
            ui.strong("Review before applying. This does not run or save code.");
            ui.label("Accepted AI-originated source cannot be run in this tab until isolated execution is available.");
            if review.dirty{ui.strong("Applying replaces unsaved source in the active tab.");}
            let height=((ctx.content_rect().height()-270.0)/2.0).clamp(64.0,170.0);
            for (id,label,source) in [("proposal-original","Current source",review.original),
                ("proposal-replacement","Proposed replacement",review.replacement)]{
                ui.label(label);
                egui::ScrollArea::both().id_salt(id).max_height(height).max_width(600.0)
                    .auto_shrink([false,true]).show(ui,|ui|{
                        ui.label(egui::RichText::new(source).monospace());
                    });
            }
            ui.separator();
            ui.horizontal(|ui|{
                let reject=ui.button("Reject and revoke");
                record(controls,"ui.mcp_reject",&reject);
                if reject.clicked(){action=2;}
                let apply=ui.button("Apply without running");
                record(controls,"ui.mcp_apply",&apply);
                if apply.clicked(){action=1;}
            });
        });
    if !open{2}else{action}
}

fn record(controls:&mut Vec<Value>,name:&str,response:&egui::Response){
    controls.push(json!({"command":name,"enabled":response.enabled(),"hovered":response.hovered(),
        "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
        "width":response.rect.width(),"height":response.rect.height()}}));
}
