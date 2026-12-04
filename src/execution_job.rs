//! Headless asynchronous CAD work. Execution owns semantic state; the job owns
//! the single bounded reply and best-effort live trace, never a document or GUI.
use crate::{communication::{self, LiveTrace, Snapshot}, execution::{Backend, Reply, Work}};
use std::{sync::mpsc::{self, Receiver, TryRecvError}, thread};
#[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
use crate::{execution::{StageRequest,StageTicket,AuthorizedPublication},forge_run::RunId,
    process_transport::solidcraft_stage::VerifiedNamedStage};
#[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
use std::time::Instant;

pub enum Event {
    Pending(Option<Snapshot>),
    Completed(Reply, Snapshot),
    Lost(Option<Snapshot>),
    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    StageReady(RunId,VerifiedNamedStage,Option<Snapshot>),
    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    StageFailed(RunId,String,Snapshot),
}

// A single bounded event channel for both ordinary and staged work.
enum Message {
    Completed(Reply,Snapshot),
    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    StageReady(RunId,VerifiedNamedStage),
    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    StageFailed(RunId,String,Snapshot),
}

pub struct Job {
    receiver: Receiver<Message>,
    live: LiveTrace,
    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    permit:Option<(StageTicket,mpsc::SyncSender<AuthorizedPublication>)>,
}

impl Job {
    pub fn start(work: Work, backend: impl Backend + Send + 'static,
                 wake: impl FnOnce() + Send + 'static) -> Result<Self, String> {
        let (sender, receiver) = mpsc::sync_channel(1);
        let live = LiveTrace::default();
        let worker_trace = live.clone();
        let mut builder=thread::Builder::new().name("cad-execution".into());
        if matches!(&work,Work::Connect{mode,..} if mode.uses_staged_run()){
            builder=builder.stack_size(32*1024*1024);
        }
        builder.spawn(move || {
            communication::begin_live(worker_trace);
            let reply = work.run(&backend);
            let _ = sender.send(Message::Completed(reply, communication::finish_snapshot()));
            wake();
        }).map_err(|error| format!("Cannot start CAD worker: {error}"))?;
        Ok(Self { receiver, live,
            #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
            permit:None })
    }

    /// One worker thread stages, hands an opaque result to the UI owner,
    /// waits only until the original Run deadline, then publishes on that same
    /// thread. No second Run or trace reset. Dropping Job closes the permit channel.
    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    pub fn start_staged(request:StageRequest,
                        stage:impl FnOnce(StageRequest)->Result<VerifiedNamedStage,String>+Send+'static,
                        wake:impl Fn()+Send+'static)->Result<Self,String>{
        let id=request.run_id();
        let deadline=request.deadline();
        let ticket=request.ticket();
        let worker_ticket=request.ticket();
        let (sender,receiver)=mpsc::sync_channel(1);
        let (permit_tx,permit_rx)=mpsc::sync_channel::<AuthorizedPublication>(1);
        let live=LiveTrace::default();
        let worker_trace=live.clone();
        thread::Builder::new().name("cad-execution".into()).stack_size(32*1024*1024).spawn(move||{
            communication::begin_live(worker_trace);
            let verified=match stage(request){
                Ok(stage)=>stage,
                Err(error)=>{
                    let _=sender.send(Message::StageFailed(id,error,communication::finish_snapshot()));
                    wake();
                    return;
                }
            };
            communication::record("Private CAD stage verified; awaiting Run owner");
            if sender.send(Message::StageReady(id,verified)).is_err(){return;}
            wake();
            let permit=permit_rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
            match permit{
                Ok(permit) if permit.matches(&worker_ticket)=>{
                    communication::record("Run owner authorized desktop publication");
                    let reply=permit.publish();
                    let _=sender.send(Message::Completed(reply,communication::finish_snapshot()));
                }
                Ok(_)|Err(mpsc::RecvTimeoutError::Timeout)=>{
                    let _=sender.send(Message::StageFailed(id,"Staged publication authorization expired or mismatched".into(),
                        communication::finish_snapshot()));
                }
                Err(mpsc::RecvTimeoutError::Disconnected)=>return,
            }
            wake();
        }).map_err(|error|format!("Cannot start CAD worker: {error}"))?;
        Ok(Self{receiver,live,permit:Some((ticket,permit_tx))})
    }

    /// The only handoff into the worker: exact owner-issued permit, once.
    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    pub fn authorize(&mut self,permit:AuthorizedPublication)->Result<(),String>{
        let (ticket,sender)=self.permit.as_ref().ok_or("Job is not awaiting a stage permit")?;
        if !permit.matches(ticket){return Err("Publication permit belongs to another job".into());}
        sender.try_send(permit).map_err(|_|"Staged worker no longer accepts authorization".to_owned())?;
        self.permit=None;
        Ok(())
    }

    /// The owner polls without waiting; drop this job after a terminal event.
    /// A final reply carries the authoritative bounded trace.
    pub fn poll(&self) -> Event {
        match self.receiver.try_recv() {
            Ok(Message::Completed(reply, trace)) => Event::Completed(reply, trace),
            #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
            Ok(Message::StageReady(id,stage))=>Event::StageReady(id,stage,self.live.rows_snapshot()),
            #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
            Ok(Message::StageFailed(id,error,trace))=>Event::StageFailed(id,error,trace),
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

    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    #[test]
    fn staged_error_reaches_existing_owner_without_a_final_success(){
        use crate::{workspace::Workspace,forge_run::RunState};
        let mut workspace=Workspace::default();
        workspace.set_source("model = Box(1,2,3)",workspace.revision(),true).unwrap();
        let mut execution=Execution::default();
        execution.begin_connect().unwrap();
        execution.complete(Reply::Connected(Ok(Token{document_id:"doc".into(),revision:"7".into(),host_build:None}))).unwrap();
        let (id,request)=execution.begin_staged_model_run(&workspace.active_model()).unwrap();
        let (wake_tx,wake_rx)=mpsc::sync_channel(1);
        let job=Job::start_staged(request,|_|{
            communication::record("fixture stage rejected");
            Err("fixture denial".into())
        },move||{let _=wake_tx.try_send(());}).unwrap();
        wake_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        match job.poll(){
            Event::StageFailed(rejected,error,trace)=>{
                assert_eq!(id,rejected);
                assert_eq!(trace.text(),"fixture stage rejected");
                assert!(execution.reject_staging(rejected,&error).is_err());
            }
            _=>panic!("Expected staged denial"),
        }
        assert!(!execution.busy());
        assert_eq!(execution.model_run(id).unwrap().state,RunState::UnknownOrFailed);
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
                #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
                Event::StageReady(..)|Event::StageFailed(..)=>panic!("ordinary worker returned a staged event"),
                Event::Pending(_) => {
                    assert!(Instant::now() < deadline, "worker did not terminate");
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
        assert!(!execution.busy() && !execution.connected());
    }
}
