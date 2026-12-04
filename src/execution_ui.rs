//! Thin owner adapter for the headless execution job.
use super::Editor;
use eframe::egui;
use forge_cad_remote::{communication::Snapshot, execution::{NativeBackend, Work},
    execution_job::{Event, Job}};

impl Editor {
    pub(super) fn start(&mut self, work: Work, ctx: &egui::Context) -> Result<(), String> {
        if self.pending.is_some() { return Err("A CAD worker is already running".into()); }
        let wake = ctx.clone();
        match Job::start(work, NativeBackend, move || wake.request_repaint()) {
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

    pub(super) fn poll(&mut self) {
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
            #[cfg(all(target_os="linux",feature="wasm-staging"))]
            Event::StageReady(id,stage,trace)=>{
                if let Some(trace)=trace{self.set_trace(trace);}
                let result=if self.close_prompt||self.close_approved{
                    Err("Run publication cancelled by window close".into())
                }else{
                    self.execution.authorize_staged_publication(stage,&self.document.active_model())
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
            #[cfg(all(target_os="linux",feature="wasm-staging"))]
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
