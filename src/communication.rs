//! Per-operation, bounded diagnostic metadata. Never record request/response payloads or credentials.
use std::cell::RefCell;
use std::collections::VecDeque;

const LIMIT: usize = 200;
const LINE_LIMIT: usize = 240;

thread_local! {
    static TRACE: RefCell<Option<VecDeque<String>>> = const { RefCell::new(None) };
}

pub fn begin() {
    TRACE.with(|trace| *trace.borrow_mut() = Some(VecDeque::new()));
}

pub fn record(message: &str) {
    TRACE.with(|trace| {
        if let Some(lines) = trace.borrow_mut().as_mut() {
            if lines.len() == LIMIT {
                lines.pop_front();
            }
            lines.push_back(redact_stderr(message).chars().take(LINE_LIMIT).collect());
        }
    });
}

pub fn finish() -> Vec<String> {
    TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default().into_iter().collect())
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
