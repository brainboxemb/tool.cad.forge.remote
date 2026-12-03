//! Local user grant controls for the optional read-only MCP listener.
use crate::incoming_mcp::Server;
use eframe::egui;
use forge_cad_remote::{commands::Command,mcp_bridge::ReadOwner,mcp_server::SourceBinding,workspace::Workspace};
use serde_json::{Value,json};

#[derive(Default)]
pub struct Incoming{
    owner:ReadOwner,
    server:Option<Server>,
    shared:Option<SourceBinding>,
    open:bool,
    share_source:bool,
    message:Option<String>,
}

impl Incoming{
    pub fn status(&self)->Value{
        json!({"enabled":self.server.is_some(),"sharing_source":self.shared.is_some(),"dialog_open":self.open})
    }

    pub fn menu(&mut self,ui:&mut egui::Ui,controls:&mut Vec<Value>){
        let response=ui.button("MCP Server…");
        record(controls,"ui.mcp_dialog",&response);
        if response.clicked(){self.open=true;ui.close();}
    }

    pub fn show(&mut self,ctx:&egui::Context,workspace:&Workspace,controls:&mut Vec<Value>){
        // A dismissed grant must not create another floating window/layer.
        if !self.open { return; }
        let mut open=self.open;
        let mut action=0;
        egui::Window::new("MCP Server (read only)").open(&mut open).resizable(false)
            .anchor(egui::Align2::CENTER_CENTER,egui::Vec2::ZERO).show(ctx,|ui|{
            ui.label("Local clients only. This server cannot edit or run models.");
            if let Some(server)=&self.server{
                ui.strong("Enabled");
                ui.monospace(server.url());
                ui.label(if self.shared.is_some(){"Sharing the exact active source revision"}else{"Metadata only"});
                let copy=ui.button("Copy connection details");
                record(controls,"ui.mcp_copy",&copy);
                if copy.clicked(){ctx.copy_text(server.connection_details());}
                let stop=ui.button("Stop and revoke");
                record(controls,"ui.mcp_stop",&stop);
                if stop.clicked(){action=2;}
            }else{
                ui.strong("Off");
                let share=ui.checkbox(&mut self.share_source,"Also share the current source revision");
                record(controls,"ui.mcp_share",&share);
                ui.label("A source edit or tab change automatically stops a source-sharing server.");
                let start=ui.button("Enable local MCP");
                record(controls,"ui.mcp_enable",&start);
                if start.clicked(){action=1;}
            }
            if let Some(message)=&self.message{ui.label(message);}
            let close=ui.button("Close");
            record(controls,"ui.mcp_close",&close);
            if close.clicked(){action=3;}
        });
        self.open=open;
        match action{
            1=>self.start(ctx,workspace),
            2=>{self.stop();self.message=Some("Access revoked.".into());},
            3=>self.open=false,
            _=>{}
        }
    }

    pub fn stop(&mut self){
        if self.server.is_some() || self.shared.is_some(){let _=self.owner.disable();}
        self.shared=None;
        self.server=None;
        self.share_source=false;
    }

    /// A native close request revokes access and dismisses the grant dialog.
    pub fn close_requested(&mut self){
        self.stop();
        self.open=false;
    }

    pub fn reconcile(&mut self,workspace:&Workspace){
        if self.server.is_none(){return;}
        let active=SourceBinding::from_workspace(workspace);
        if self.shared.is_some_and(|binding|binding!=active){
            self.stop();
            self.message=Some("Source changed; access revoked.".into());
            return;
        }
        if !self.server.as_ref().is_some_and(Server::running){
            self.stop();
            self.message=Some("MCP listener stopped; access revoked.".into());
            return;
        }
    }

    pub fn poll(&mut self,workspace:&Workspace,mut read:impl FnMut(Command,Value)->Result<Value,String>){
        self.reconcile(workspace);
        if self.server.is_none(){return;}
        let active=SourceBinding::from_workspace(workspace);
        for _ in 0..8{
            if !self.owner.poll(active,&mut read){break;}
        }
    }

    fn start(&mut self,ctx:&egui::Context,workspace:&Workspace){
        if self.server.is_some(){return;}
        let binding=self.share_source.then(||SourceBinding::from_workspace(workspace));
        let result=(||{
            let client=self.owner.enable(binding).map_err(|_|"Could not grant MCP access")?;
            let catalogue=self.owner.catalogue().map_err(|_|"Could not prepare MCP catalogue")?;
            Server::start(client,catalogue,ctx.clone())
        })();
        match result{
            Ok(server)=>{self.server=Some(server);self.shared=binding;self.message=None;}
            Err(error)=>{let _=self.owner.disable();self.stop();self.message=Some(error);}
        }
    }
}

fn record(controls:&mut Vec<Value>,name:&str,response:&egui::Response){
    controls.push(json!({"command":name,"enabled":response.enabled(),
        "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
        "width":response.rect.width(),"height":response.rect.height()}}));
}
