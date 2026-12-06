//! Thin owner adapter for the headless execution job.
use super::Editor;
use eframe::egui;
use forge_cad_remote::{communication::Snapshot, execution::Work,
    execution_job::{Event, Job}};
#[cfg(not(all(any(target_os="linux",windows),feature="wasm-run-preview")))]
use forge_cad_remote::execution::NativeBackend;

impl Editor {
    pub(super) fn start(&mut self, work: Work, ctx: &egui::Context) -> Result<(), String> {
        if self.pending.is_some() { return Err("A CAD worker is already running".into()); }
        let wake = ctx.clone();
        #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
        let backend=self.wasm_backend.clone();
        #[cfg(not(all(any(target_os="linux",windows),feature="wasm-run-preview")))]
        let backend=NativeBackend;
        match Job::start(work, backend, move || wake.request_repaint()) {
            Ok(job) => {
                self.pending = Some(job);
                Ok(())
            }
            Err(error) => {
                self.execution.worker_lost();
                self.clear_parameters();
                self.output = error.clone();
                Err(error)
            }
        }
    }

    pub(super) fn prepare_run(&mut self,id:forge_cad_remote::forge_run::RunId){
        self.selected_run=Some(id);
        self.output="Running…".into();
        self.trace.clear();self.trace_rows=Default::default();
        self.clear_parameters();
        self.output_tab=super::OutputTab::Output;
    }

    #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
    pub(super) fn start_staged(&mut self,request:forge_cad_remote::execution::StageRequest,ctx:&egui::Context)->Result<(),String>{
        if self.pending.is_some(){self.execution.worker_lost();return Err("A CAD worker is already running".into());}
        let wake=ctx.clone();
        let backend=self.wasm_backend.clone();
        match Job::start_staged(request,move|request|backend.stage(request),move||wake.request_repaint()){
            Ok(job)=>{self.pending=Some(job);Ok(())}
            Err(error)=>{
                self.execution.worker_lost();self.clear_parameters();self.output=error.clone();Err(error)
            }
        }
    }

    pub(super) fn poll(&mut self, _ctx:&egui::Context) {
        let Some(event) = self.pending.as_ref().map(Job::poll) else { return; };
        match event {
            Event::Pending(trace) => {
                if let Some(trace) = trace { self.set_trace(trace); }
            }
            Event::Completed(reply, trace) => {
                self.pending = None;
                self.set_trace(trace);
                let completed = self.parameter_state.complete(&mut self.execution, reply,
                    self.document.active_id(), self.document.revision());
                if completed.is_err() { self.parameter_filter = Default::default(); }
                self.output = completed.unwrap_or_else(|error| error);
            }
            #[cfg(all(any(target_os="linux",windows),feature="wasm-staging"))]
            Event::StageReady(id,stage,trace)=>{
                if let Some(trace)=trace{self.set_trace(trace);}
                let result=if self.close_prompt||self.close_approved||_ctx.input(|i|i.viewport().close_requested()){
                    Err("Run publication cancelled by window close".into())
                }else{
                    self.execution.authorize_staged_project_publication(stage,&self.document.active_model(),self.document.revision(),self.explorer.root())
                        .and_then(|permit|self.pending.as_mut().expect("active job").authorize(permit))
                };
                if let Err(error)=result{
                    self.pending=None;
                    let _=self.execution.reject_staging(id,&error);
                    if self.execution.busy(){self.execution.worker_lost();}
                    self.clear_parameters();
                    self.output=error;
                }
            }
            #[cfg(all(any(target_os="linux",windows),feature="wasm-staging"))]
            Event::StageFailed(id,error,trace)=>{
                self.pending=None;
                self.set_trace(trace);
                let _=self.execution.reject_staging(id,&error);
                if self.execution.busy(){self.execution.worker_lost();}
                self.clear_parameters();
                self.output=error;
            }
            Event::Lost(trace) => {
                self.pending = None;
                if let Some(trace) = trace { self.set_trace(trace); }
                self.execution.worker_lost();
                self.clear_parameters();
                self.output = "Worker ended. Reconnect and verify the CAD document.".into();
            }
        }
    }

    fn set_trace(&mut self, trace: Snapshot) {
        self.trace = trace.text();
        self.trace_rows = trace;
    }
}
