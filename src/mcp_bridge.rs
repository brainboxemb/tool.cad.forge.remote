//! Bounded transport-to-owner bridge for read-only MCP. No network or GUI access.
use crate::{commands::Command, mcp_server::{ReadAccess, SourceBinding}};
use serde_json::Value;
use std::{marker::PhantomData, rc::Rc, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::{self, Receiver, SyncSender, TrySendError, TryRecvError}}, time::{Duration, Instant}};

const CAPACITY: usize = 8;
const MAX_ARGUMENT_BYTES: usize = 4096;
const MAX_TOOL_BYTES: usize = 64;
const MAX_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeError { Disabled, Full, Expired, Closed, Invalid, Rejected, Cancelled }

pub type ReadResult = Result<Value, BridgeError>;

#[derive(Default)]
struct State { generation: u64, enabled: bool, closed: bool }

struct Request {
    generation: u64,
    deadline: Instant,
    kind: Kind,
    reply: SyncSender<ReadResult>,
    cancelled: Arc<AtomicBool>,
}
enum Kind { Catalogue, Call(String, Value) }

/// A transport holds a handle for exactly one grant. It cannot renew that grant.
#[derive(Clone)]
pub struct ReadClient {
    generation: u64,
    state: Arc<Mutex<State>>,
    sender: SyncSender<Request>,
}

pub struct PendingRead {
    deadline: Instant,
    generation: u64,
    state: Arc<Mutex<State>>,
    cancelled: Arc<AtomicBool>,
    receiver: Receiver<ReadResult>,
}

impl PendingRead {
    pub fn wait(self) -> ReadResult {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() { return Err(BridgeError::Expired); }
        match self.receiver.recv_timeout(remaining) {
            Ok(result) if Instant::now() < self.deadline => {
                self.deliver(result)
            },
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => Err(BridgeError::Expired),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(BridgeError::Closed),
        }
    }

    /// Nonblocking receive for an async transport. Dropping the handle cancels
    /// undispatched work; never keep a blocking worker alive after disconnect.
    pub fn try_wait(&self) -> Option<ReadResult> {
        if Instant::now() >= self.deadline { return Some(Err(BridgeError::Expired)); }
        match self.receiver.try_recv() {
            Ok(result) => Some(self.deliver(result)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(BridgeError::Closed)),
        }
    }

    fn deliver(&self, result: ReadResult) -> ReadResult {
        if Instant::now() >= self.deadline { return Err(BridgeError::Expired); }
        let state = self.state.lock().map_err(|_| BridgeError::Closed)?;
        if state.closed { return Err(BridgeError::Closed); }
        if !state.enabled || state.generation != self.generation { return Err(BridgeError::Disabled); }
        result
    }
}

impl Drop for PendingRead {
    fn drop(&mut self) { self.cancelled.store(true, Ordering::Release); }
}

impl ReadClient {
    pub fn catalogue(&self, timeout: Duration) -> Result<PendingRead, BridgeError> {
        self.submit(Kind::Catalogue, timeout)
    }

    pub fn call(&self, name: &str, arguments: Value, timeout: Duration) -> Result<PendingRead, BridgeError> {
        if name.len() > MAX_TOOL_BYTES || arguments.to_string().len() > MAX_ARGUMENT_BYTES {
            return Err(BridgeError::Invalid);
        }
        self.submit(Kind::Call(name.to_owned(), arguments), timeout)
    }

    fn submit(&self, kind: Kind, timeout: Duration) -> Result<PendingRead, BridgeError> {
        if timeout.is_zero() || timeout > MAX_WAIT { return Err(BridgeError::Invalid); }
        let deadline = Instant::now() + timeout;
        let (reply, receiver) = mpsc::sync_channel(1);
        let state = self.state.lock().map_err(|_| BridgeError::Closed)?;
        if state.closed { return Err(BridgeError::Closed); }
        if !state.enabled || state.generation != self.generation { return Err(BridgeError::Disabled); }
        let cancelled = Arc::new(AtomicBool::new(false));
        let request = Request { generation:self.generation, deadline, kind, reply, cancelled:cancelled.clone() };
        match self.sender.try_send(request) {
            Ok(()) => Ok(PendingRead {deadline, receiver, generation:self.generation,state:self.state.clone(),cancelled}),
            Err(TrySendError::Full(_)) => Err(BridgeError::Full),
            Err(TrySendError::Disconnected(_)) => Err(BridgeError::Closed),
        }
    }
}

/// Created and kept by the UI thread; deliberately !Send and !Sync.
pub struct ReadOwner {
    state: Arc<Mutex<State>>,
    sender: SyncSender<Request>,
    receiver: Receiver<Request>,
    access: ReadAccess,
    _owner: PhantomData<Rc<()>>,
}

impl Default for ReadOwner {
    fn default() -> Self {
        let (sender, receiver) = mpsc::sync_channel(CAPACITY);
        Self { state:Arc::new(Mutex::new(State::default())), sender, receiver,
            access:ReadAccess::default(), _owner:PhantomData }
    }
}

impl ReadOwner {
    /// Explicit UI action; invalidates all existing transport handles.
    pub fn enable(&mut self, source: Option<SourceBinding>) -> Result<ReadClient, BridgeError> {
        self.disable()?;
        self.access.enable(source).map_err(|_| BridgeError::Closed)?;
        let mut state = self.state.lock().map_err(|_| BridgeError::Closed)?;
        if state.closed { return Err(BridgeError::Closed); }
        state.enabled = true;
        Ok(ReadClient {generation:state.generation,state:self.state.clone(),sender:self.sender.clone()})
    }

    pub fn catalogue(&self) -> ReadResult {
        self.access.catalogue().map_err(|_| BridgeError::Disabled)
    }

    pub fn disable(&mut self) -> Result<(), BridgeError> {
        {
            let mut state = self.state.lock().map_err(|_| BridgeError::Closed)?;
            state.enabled = false;
            state.generation = state.generation.checked_add(1).ok_or(BridgeError::Closed)?;
        }
        self.access.disable().map_err(|_| BridgeError::Closed)?;
        self.reject_queued(BridgeError::Disabled);
        Ok(())
    }

    pub fn close(&mut self) {
        if let Ok(mut state) = self.state.lock() { state.closed = true; state.enabled = false; }
        let _ = self.access.disable();
        self.reject_queued(BridgeError::Closed);
    }

    /// Nonblocking, at most one bounded semantic operation per call. Call only
    /// on the owner thread, with the actual current active source binding.
    pub fn poll(&self, active: SourceBinding,
                invoke: impl FnMut(Command, Value) -> Result<Value, String>) -> bool {
        let request = match self.receiver.try_recv() {
            Ok(request) => request,
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => return false,
        };
        let result = self.dispatch(&request, active, invoke);
        // No blocking even if the caller cancelled or its deadline elapsed.
        let _ = request.reply.try_send(result);
        true
    }

    fn dispatch(&self, request: &Request, active: SourceBinding,
                invoke: impl FnMut(Command, Value) -> Result<Value, String>) -> ReadResult {
        if request.cancelled.load(Ordering::Acquire) { return Err(BridgeError::Cancelled); }
        if Instant::now() >= request.deadline { return Err(BridgeError::Expired); }
        {
            let state = self.state.lock().map_err(|_| BridgeError::Closed)?;
            if state.closed { return Err(BridgeError::Closed); }
            if !state.enabled || request.generation != state.generation { return Err(BridgeError::Disabled); }
        }
        let result = match &request.kind {
            Kind::Catalogue => self.access.catalogue(),
            Kind::Call(name, args) => self.access.prepare(name, args)
                .and_then(|prepared| self.access.dispatch(prepared, active, invoke)),
        }.map_err(|_| BridgeError::Rejected)?;
        if Instant::now() >= request.deadline { return Err(BridgeError::Expired); }
        if request.cancelled.load(Ordering::Acquire) { return Err(BridgeError::Cancelled); }
        Ok(result)
    }

    fn reject_queued(&self, error: BridgeError) {
        while let Ok(request) = self.receiver.try_recv() {
            let _ = request.reply.try_send(Err(error));
        }
    }
}

impl Drop for ReadOwner {
    fn drop(&mut self) { self.close(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Workspace;
    use serde_json::json;
    const WAIT: Duration = Duration::from_secs(2);
    fn binding() -> SourceBinding { SourceBinding {tab_id:1,revision:0} }

    #[test]
    fn bounded_queue_and_invalid_requests() {
        let mut owner = ReadOwner::default();
        let client = owner.enable(None).unwrap();
        assert!(matches!(client.call("app_info",json!({"x":"x".repeat(4096)}),WAIT),Err(BridgeError::Invalid)));
        assert!(matches!(client.catalogue(Duration::ZERO),Err(BridgeError::Invalid)));
        assert!(matches!(client.catalogue(Duration::from_secs(6)),Err(BridgeError::Invalid)));
        let pending: Vec<_> = (0..CAPACITY).map(|_| client.catalogue(WAIT).unwrap()).collect();
        assert!(matches!(client.catalogue(WAIT),Err(BridgeError::Full)));
        for p in pending {
            assert!(owner.poll(binding(),|_,_|panic!("catalogue cannot dispatch")));
            assert!(p.wait().is_ok());
        }
        assert!(!owner.poll(binding(),|_,_|panic!("empty queue")));
    }

    #[test]
    fn expiry_and_revocation_never_dispatch() {
        let mut owner = ReadOwner::default();
        let client = owner.enable(Some(binding())).unwrap();
        let expired = client.call("editor_read",json!({"tab_id":1,"revision":0}),Duration::from_millis(1)).unwrap();
        std::thread::sleep(Duration::from_millis(10));
        assert!(owner.poll(binding(),|_,_|panic!("expired request")));
        assert_eq!(expired.wait(),Err(BridgeError::Expired));
        let queued = client.call("app_info",json!({}),WAIT).unwrap();
        let next = owner.enable(None).unwrap();
        assert_eq!(queued.wait(),Err(BridgeError::Disabled));
        assert!(matches!(client.catalogue(WAIT),Err(BridgeError::Disabled)));
        assert!(!owner.poll(binding(),|_,_|panic!("revoked request")));
        let queued = next.catalogue(WAIT).unwrap();
        owner.close();
        assert_eq!(queued.wait(),Err(BridgeError::Closed));
        assert!(matches!(next.catalogue(WAIT),Err(BridgeError::Closed)));
        assert!(owner.enable(None).is_err());
    }

    #[test]
    fn actual_workspace_reads_only_on_owner() {
        let mut workspace = Workspace::default();
        workspace.set_source("shared",0,false).unwrap();
        let active = SourceBinding::from_workspace(&workspace);
        let mut owner = ReadOwner::default();
        let client = owner.enable(Some(active)).unwrap();
        let worker = std::thread::spawn(move || {
            client.call("editor_read",json!({"tab_id":active.tab_id,"revision":active.revision}),WAIT).unwrap()
        });
        let pending = worker.join().unwrap();
        assert!(owner.poll(active,|command,_|{
            assert_eq!(command,Command::Source);
            Ok(workspace.snapshot())
        }));
        assert_eq!(pending.wait().unwrap()["source"],"shared");
        let client = owner.enable(Some(active)).unwrap();
        let pending = client.call("editor_read",json!({"tab_id":active.tab_id,"revision":active.revision}),WAIT).unwrap();
        workspace.set_source("private",workspace.revision(),true).unwrap();
        assert!(owner.poll(SourceBinding::from_workspace(&workspace),|_,_|panic!("stale source")));
        assert_eq!(pending.wait(),Err(BridgeError::Rejected));
    }

    #[test]
    fn cancelled_and_buffered_old_generation_are_not_disclosed() {
        let mut owner = ReadOwner::default();
        let client = owner.enable(Some(binding())).unwrap();
        let pending = client.call("editor_read",json!({"tab_id":1,"revision":0}),WAIT).unwrap();
        drop(pending);
        assert!(owner.poll(binding(),|_,_|panic!("Cancelled request dispatched")));
        let pending = client.call("editor_read",json!({"tab_id":1,"revision":0}),WAIT).unwrap();
        assert!(owner.poll(binding(),|_,_|Ok(json!({"source":"previous grant","revision":0,"dirty":false}))));
        owner.enable(None).unwrap();
        assert_eq!(pending.wait(),Err(BridgeError::Disabled));
    }

    #[test]
    fn dropping_owner_closes_transport() {
        let mut owner = ReadOwner::default();
        let client = owner.enable(None).unwrap();
        let pending = client.catalogue(WAIT).unwrap();
        drop(owner);
        assert_eq!(pending.wait(),Err(BridgeError::Closed));
        assert!(matches!(client.catalogue(WAIT),Err(BridgeError::Closed)));
    }
}
