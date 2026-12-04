//! Headless asynchronous CAD work. Execution owns semantic state; the job owns
//! the single bounded reply and best-effort live trace, never a document or GUI.
use crate::{communication::{self, LiveTrace, Snapshot}, execution::{Backend, Reply, Work}};
use std::{sync::mpsc::{self, Receiver, TryRecvError}, thread};

pub enum Event {
    Pending(Option<Snapshot>),
    Completed(Reply, Snapshot),
    Lost(Option<Snapshot>),
}

pub struct Job {
    receiver: Receiver<(Reply, Snapshot)>,
    live: LiveTrace,
}

impl Job {
    pub fn start(work: Work, backend: impl Backend + Send + 'static,
                 wake: impl FnOnce() + Send + 'static) -> Result<Self, String> {
        let (sender, receiver) = mpsc::sync_channel(1);
        let live = LiveTrace::default();
        let worker_trace = live.clone();
        thread::Builder::new().name("cad-execution".into()).spawn(move || {
            communication::begin_live(worker_trace);
            let reply = work.run(&backend);
            let _ = sender.send((reply, communication::finish_snapshot()));
            wake();
        }).map_err(|error| format!("Cannot start CAD worker: {error}"))?;
        Ok(Self { receiver, live })
    }

    /// The owner polls without waiting; drop this job after a terminal event.
    /// A final reply carries the authoritative bounded trace.
    pub fn poll(&self) -> Event {
        match self.receiver.try_recv() {
            Ok((reply, trace)) => Event::Completed(reply, trace),
            Err(TryRecvError::Empty) => Event::Pending(self.live.rows_snapshot()),
            Err(TryRecvError::Disconnected) => Event::Lost(self.live.rows_snapshot()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{execution::{BuildOutput, Execution, Mode}, mcp::Token};
    use std::{sync::mpsc::SyncSender, time::{Duration, Instant}};

    struct Delayed {
        entered: SyncSender<()>,
        release: Receiver<()>,
    }

    impl Backend for Delayed {
        fn connect(&self, _: Mode, _: &str, _: u16) -> Result<Token, String> {
            communication::record("connect started");
            self.entered.send(()).unwrap();
            self.release.recv_timeout(Duration::from_secs(5)).unwrap();
            communication::record("connect completed");
            Ok(Token { document_id: "fixture".into(), revision: "1".into(), host_build: None })
        }
        fn build(&self, _: Mode, _: &str, _: u16, _: &str, _: &Token) -> Result<BuildOutput, String> {
            unreachable!("connect test only")
        }
    }

    #[test]
    fn delayed_backend_exposes_live_trace_and_one_authoritative_reply() {
        let mut execution = Execution::default();
        let (entered_tx, entered_rx) = mpsc::sync_channel(1);
        let (release_tx, release_rx) = mpsc::sync_channel(1);
        let (wake_tx, wake_rx) = mpsc::sync_channel(1);
        let job = Job::start(execution.begin_connect().unwrap(),
            Delayed { entered: entered_tx, release: release_rx },
            move || wake_tx.send(()).unwrap()).unwrap();
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        match job.poll() {
            Event::Pending(Some(trace)) => assert_eq!(trace.text(), "connect started"),
            _ => panic!("worker must still be pending"),
        }
        assert!(execution.busy());
        assert!(!execution.connected());
        assert!(wake_rx.try_recv().is_err());
        release_tx.send(()).unwrap();
        wake_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        match job.poll() {
            Event::Completed(reply, trace) => {
                assert_eq!(trace.text(), "connect started\nconnect completed");
                execution.complete(reply).unwrap();
            }
            _ => panic!("expected terminal reply"),
        }
        assert!(execution.connected());
        assert!(!execution.busy());
        assert!(wake_rx.try_recv().is_err());
    }

    struct Failing { panic: bool }

    impl Backend for Failing {
        fn connect(&self, _: Mode, _: &str, _: u16) -> Result<Token, String> {
            communication::record("fixture failure");
            if self.panic { panic!("fixture worker panic"); }
            Err("fixture connection refused".into())
        }
        fn build(&self, _: Mode, _: &str, _: u16, _: &str, _: &Token) -> Result<BuildOutput, String> {
            unreachable!()
        }
    }

    #[test]
    fn backend_error_remains_a_normal_reply() {
        let mut execution = Execution::default();
        let (wake_tx, wake_rx) = mpsc::sync_channel(1);
        let job = Job::start(execution.begin_connect().unwrap(), Failing { panic: false },
            move || wake_tx.send(()).unwrap()).unwrap();
        wake_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        match job.poll() {
            Event::Completed(reply, trace) => {
                assert_eq!(trace.text(), "fixture failure");
                assert!(execution.complete(reply).unwrap_err().contains("fixture connection refused"));
            }
            _ => panic!("expected error reply, not lost worker"),
        }
        assert!(!execution.busy() && !execution.connected());
    }

    #[test]
    fn disconnected_worker_never_becomes_a_success() {
        let mut execution = Execution::default();
        let job = Job::start(execution.begin_connect().unwrap(), Failing { panic: true }, || {}).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match job.poll() {
                Event::Lost(trace) => {
                    if let Some(trace) = trace { assert_eq!(trace.text(), "fixture failure"); }
                    execution.worker_lost();
                    break;
                }
                Event::Completed(..) => panic!("lost worker returned a reply"),
                Event::Pending(_) => {
                    assert!(Instant::now() < deadline, "worker did not terminate");
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
        assert!(!execution.busy() && !execution.connected());
    }
}
