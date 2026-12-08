//! File operation presentation adapter. Actual IO and snapshot validation live in file_worker.
use super::{Editor,FileAction};
use forge_cad_remote::{commands::Command,file_worker::Job as FileJob};
use eframe::egui;
use serde_json::{Value,json};
use std::{path::PathBuf,sync::mpsc::SyncSender};

pub(super) struct PendingFile {
    job:FileJob,
    reply:Option<SyncSender<Result<Value,String>>>,
    close_after:bool,
    opening:bool,
}

impl Editor {
    pub(super) fn begin_file_command(&mut self,command:Command,params:Value,remote:bool,
        reply:Option<SyncSender<Result<Value,String>>>,ctx:&egui::Context)->Result<(),String>{
        self.require_command(command,&params,remote)?;
        let action=match command {
            Command::Save=>FileAction::Save{path:self.document.path().ok_or("Choose Save As for an untitled file")?.to_owned(),overwrite:true,full_snapshot:true},
            Command::Open|Command::SaveAs=>{
                let name=params["path"].as_str().ok_or("Missing path")?.to_owned();
                if remote {
                    let root=self.workspace.clone().ok_or("No workspace grant")?;
                    if command==Command::Open { FileAction::RemoteOpen{root,name} }
                    else { FileAction::RemoteSave{root,name} }
                } else if command==Command::Open { FileAction::Open(vec![PathBuf::from(name)]) }
                else { FileAction::Save{path:PathBuf::from(name),overwrite:true,full_snapshot:false} }
            }
            _=>return Err("Not a file command".into()),
        };
        self.start_file(action,reply,false,ctx)
    }

    pub(super) fn start_file(&mut self,action:FileAction,reply:Option<SyncSender<Result<Value,String>>>,
        close_after:bool,ctx:&egui::Context)->Result<(),String>{
        if self.operation_busy() { return Err("A conflicting operation is running".into()); }
        let opening=action.opens();
        let wake=ctx.clone();
        let job=FileJob::start(&self.document,action,move||wake.request_repaint())?;
        self.file_pending=Some(PendingFile{job,reply,close_after,opening});
        self.output=if opening {"Opening source…"} else {"Saving source…"}.into();
        ctx.request_repaint();
        Ok(())
    }

    pub(super) fn poll_file(&mut self,ctx:&egui::Context){
        let Some(done)=self.file_pending.as_ref().and_then(|pending|pending.job.poll()) else{return;};
        let pending=self.file_pending.take().expect("polled file job");
        let result=match done.and_then(|completion|completion.commit(&mut self.document)) {
            Ok((changed,result))=>{
                if changed {self.clear_parameters();self.source_selection=None;}
                result
            }
            Err(error)=>Err(error),
        };
        match &result {
            Ok(_)=>self.output=if pending.opening {"Opened local source. No build executed."} else {"Saved local source."}.into(),
            Err(error)=>{
                self.output=error.clone();
                if pending.close_after&&self.close_prompt {self.close_error=Some(error.clone());}
            }
        }
        let close=pending.close_after&&self.close_prompt&&result.is_ok();
        if let Some(reply)=pending.reply {let _=reply.try_send(result);}
        if close {self.approve_close(ctx);}
    }

    fn cancel_close(&mut self){
        if let Some(pending)=self.file_pending.as_mut(){pending.close_after=false;}
        self.close_prompt=false;
        self.close_error=None;
    }

    pub(super) fn show_close_prompt(&mut self, ctx: &egui::Context) {
        if !self.close_prompt { return; }
        let busy = self.operation_busy() || self.project_busy();
        #[cfg(feature="incoming-mcp")]
        let busy = busy || self.incoming.assistant_busy();
        let dirty = self.document.any_dirty();
        let project_dirty = self.project_dirty();
        let parameter_dirty = self.draft_dirty();
        let response = egui::Modal::new(egui::Id::new("close-application")).show(ctx, |ui| {
            ui.heading("Close Forge CAD Remote?");
            if busy {
                ui.label("An operation is still running. The CAD, file or Assistant worker must finish before closing.");
            } else if dirty || project_dirty {
                if dirty { ui.label("One or more Python tabs contain unsaved changes."); }
                if project_dirty { ui.label("Project settings have unsaved changes. Cancel and save them in Project Settings, or discard them."); }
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
                self.ui_controls.push(json!({"command":"ui.close_cancel","enabled":true,"hovered":cancel.hovered(),
                    "rect":{"x":cancel.rect.min.x,"y":cancel.rect.min.y,"width":cancel.rect.width(),"height":cancel.rect.height()}}));
                if cancel.clicked() { action = 1; }
                if !busy {
                    if dirty && !project_dirty {
                        let save = ui.button("Save all and close");
                        self.ui_controls.push(json!({"command":"ui.close_save","enabled":true,"hovered":save.hovered(),
                            "rect":{"x":save.rect.min.x,"y":save.rect.min.y,"width":save.rect.width(),"height":save.rect.height()}}));
                        if save.clicked() { action = 2; }
                    }
                    let discard = ui.button(if dirty || project_dirty || parameter_dirty {"Discard and close"} else {"Close"});
                    self.ui_controls.push(json!({"command":"ui.close_discard","enabled":true,"hovered":discard.hovered(),
                        "rect":{"x":discard.rect.min.x,"y":discard.rect.min.y,"width":discard.rect.width(),"height":discard.rect.height()}}));
                    if discard.clicked() { action = 3; }
                }
            });
            action
        });
        match response.inner {
            1 => self.cancel_close(),
            2 => {
                let mut paths=std::collections::HashMap::new();
                for id in self.document.untitled_dirty_tabs() {
                    let Some(path)=rfd::FileDialog::new().add_filter("Python",&["py"])
                        .set_file_name(format!("model-{id}.py")).save_file() else {
                        self.close_error=Some("Save cancelled; unsaved tabs remain open.".into());
                        return;
                    };
                    paths.insert(id,path);
                }
                if let Err(error)=self.start_file(FileAction::SaveAll(paths),None,true,ctx) {
                    self.close_error=Some(error);
                }
            }
            3 => self.approve_close(ctx),
            _ if response.should_close() => self.cancel_close(),
            _ => {}
        }
    }

    fn approve_close(&mut self, ctx: &egui::Context) {
        self.close_approved = true;
        self.close_prompt = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

}
