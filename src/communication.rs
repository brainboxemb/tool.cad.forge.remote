//! Per-operation, bounded diagnostic metadata. Never record request/response payloads or credentials.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

const LIMIT: usize = 200;
const LINE_LIMIT: usize = 240;

/// A bounded, best-effort live snapshot. The final trace remains authoritative.
/// Neither the CAD worker nor the GUI waits for the other to release a lock.
#[derive(Clone, Default)]
pub struct LiveTrace(Arc<Mutex<VecDeque<String>>>);

impl LiveTrace {
    pub fn snapshot(&self) -> Option<String> {
        self.0.try_lock().ok().map(|lines|lines.iter().map(String::as_str).collect::<Vec<_>>().join("\n"))
    }
}

struct Trace {
    lines: VecDeque<String>,
    live: Option<LiveTrace>,
}

thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub fn begin() {
    begin_with(None);
}

pub fn begin_live(live: LiveTrace) {
    begin_with(Some(live));
}

fn begin_with(live: Option<LiveTrace>) {
    TRACE.with(|trace| *trace.borrow_mut() = Some(Trace{lines:VecDeque::new(),live}));
}

pub fn record(message: &str) {
    TRACE.with(|trace| {
        if let Some(trace) = trace.borrow_mut().as_mut() {
            if trace.lines.len() == LIMIT {
                trace.lines.pop_front();
            }
            trace.lines.push_back(redact_stderr(message).chars().take(LINE_LIMIT).collect());
            // Copy only the bounded retained history; contention can skip a
            // snapshot, never a request or a final trace entry.
            if let Some(live) = &trace.live {
                if let Ok(mut snapshot)=live.0.try_lock(){
                    snapshot.clone_from(&trace.lines);
                }
            }
        }
    });
}

pub fn finish() -> Vec<String> {
    TRACE.with(|trace| trace.borrow_mut().take().map(|t|t.lines.into_iter().collect()).unwrap_or_default())
}

pub fn redact_stderr(text: &str) -> String {
    // SolidCraft control credentials are hex strings. Remove long hex runs, and
    // remove explicitly supplied credentials even if their format changes.
    let mut redacted = text.to_owned();
    for key in ["SOLIDCRAFT_CONTROL_TOKEN", "FORGE_REMOTE_CONTROL_TOKEN"] {
        if let Ok(value) = std::env::var(key) {
            if !value.is_empty() {
                redacted = redacted.replace(&value, "[redacted]");
            }
        }
    }
    let mut output = String::new();
    let mut run = String::new();
    let flush = |run: &mut String, output: &mut String| {
        if run.len() >= 32 {
            output.push_str("[redacted]");
        } else {
            output.push_str(run);
        }
        run.clear();
    };
    for ch in redacted.chars() {
        if ch.is_ascii_hexdigit() {
            run.push(ch);
        } else {
            flush(&mut run, &mut output);
            output.push(ch);
        }
    }
    flush(&mut run, &mut output);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_snapshot_is_bounded_and_contention_does_not_block_worker(){
        let live=LiveTrace::default();
        begin_live(live.clone());
        record("request");
        assert_eq!(live.snapshot().as_deref(),Some("request"));
        {
            let _guard=live.0.lock().unwrap();
            record("response while GUI holds snapshot");
        }
        record("next");
        assert!(live.snapshot().unwrap().contains("response while GUI holds snapshot"));
        for n in 0..250{record(&format!("event {n}"));}
        assert_eq!(live.snapshot().unwrap().lines().count(),200);
        assert_eq!(finish().len(),200);
    }

    #[test]
    fn trace_is_bounded_and_scoped() {
        begin();
        for n in 0..250 {
            record(&format!("event {n}"));
        }
        let trace = finish();
        assert_eq!(trace.len(), 200);
        assert_eq!(trace[0], "event 50");
        assert!(finish().is_empty());
    }
    #[test]
    fn stderr_preserves_reason_but_not_hex_credentials() {
        let secret = "a".repeat(64);
        let text = redact_stderr(&format!("Authentication failed: token={secret}; port 27878"));
        assert!(!text.contains(&secret));
        assert!(text.contains("Authentication failed"));
        assert!(text.contains("port 27878"));
    }
}
