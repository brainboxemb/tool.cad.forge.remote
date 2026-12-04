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
