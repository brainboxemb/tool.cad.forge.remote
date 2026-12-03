//! Bounded transport-to-owner bridge for reads and optional source proposals. No network or GUI access.
use crate::{commands::Command, mcp_server::{ReadAccess, SourceBinding},
    mcp_proposal::{ProposalOwner, ProposalGrant, SourceContext, Review, MAX_PROPOSAL_JSON},workspace::Workspace,execution::Execution,forge_model::ModelId,model_access::{ModelGrant,MAX_MODEL_JSON,NAMES}};
use serde_json::{Value,json};
use std::{collections::VecDeque, marker::PhantomData, rc::Rc, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}, mpsc::{self, Receiver, SyncSender, TrySendError, TryRecvError}}, time::{Duration, Instant}};

const CAPACITY: usize = 8;
const MAX_ARGUMENT_BYTES: usize = 4096;
const MAX_TOOL_BYTES: usize = 64;
const MAX_WAIT: Duration = Duration::from_secs(5);
const PROPOSE:&str="editor_propose";
const ACTIVITY_CAPACITY:usize=64;

/// Local owner-dispatch metadata, never raw request/response data or wire traffic.
#[derive(Clone,Debug)]
pub struct Activity {
    pub sequence:u64,
    pub operation:&'static str,
    pub outcome:&'static str,
}

fn operation(kind:&Kind)->&'static str{
    match kind{
        Kind::Catalogue=>"tools/list",
        Kind::Call(name,_)=>match name.as_str(){
            "app_info"=>"app_info","editor_tabs"=>"editor_tabs","editor_read"=>"editor_read",
            "connection_status"=>"connection_status",PROPOSE=>"editor_propose",
            name=>NAMES.into_iter().find(|known|*known==name).unwrap_or("unknown tool"),
        },
    }
}

fn outcome(result:&ReadResult)->&'static str{
    match result{
        Ok(_)=>"Completed on owner",
        Err(BridgeError::Disabled)=>"Grant revoked",
        Err(BridgeError::Full)=>"Queue full",
        Err(BridgeError::Expired)=>"Expired",
        Err(BridgeError::Closed)=>"Closed",
        Err(BridgeError::Invalid)=>"Invalid",
        Err(BridgeError::Rejected)=>"Rejected",
        Err(BridgeError::Cancelled)=>"Cancelled",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeError { Disabled, Full, Expired, Closed, Invalid, Rejected, Cancelled }

pub type ReadResult = Result<Value, BridgeError>;

/// Single-writer (UI owner) atomic grant state. Readers take one coherent
/// generation/flags snapshot; no cross-thread mutex is needed for revocation.
#[derive(Default)]
struct State(AtomicU64);
impl State{
    const ENABLED:u64=1;
    const CLOSED:u64=2;
    fn check(&self,generation:u64)->Result<(),BridgeError>{
        let value=self.0.load(Ordering::Acquire);
        if value&Self::CLOSED!=0{return Err(BridgeError::Closed);}
        if value&Self::ENABLED==0||value>>2!=generation{return Err(BridgeError::Disabled);}
        Ok(())
    }
    fn enabled(&self)->bool{self.0.load(Ordering::Acquire)&3==Self::ENABLED}
    fn enable(&self)->Result<u64,BridgeError>{
        let value=self.0.load(Ordering::Acquire);
        if value&Self::CLOSED!=0{return Err(BridgeError::Closed);}
        self.0.store(value|Self::ENABLED,Ordering::Release);
        Ok(value>>2)
    }
    fn revoke(&self)->Result<(),BridgeError>{
        let value=self.0.load(Ordering::Acquire);
        if value&Self::CLOSED!=0{return Err(BridgeError::Closed);}
        let generation=value>>2;
        if generation==u64::MAX>>2{
            self.close();return Err(BridgeError::Closed);
        }
        self.0.store((generation+1)<<2,Ordering::Release);
        Ok(())
    }
    fn close(&self){
        let value=self.0.load(Ordering::Acquire);
        self.0.store((value&!Self::ENABLED)|Self::CLOSED,Ordering::Release);
    }
}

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
    proposals:bool,
    models:bool,
    state: Arc<State>,
    sender: SyncSender<Request>,
}

pub struct PendingRead {
    deadline: Instant,
    generation: u64,
    state: Arc<State>,
    cancelled: Arc<AtomicBool>,
    receiver: Receiver<ReadResult>,
}

impl PendingRead {
    pub fn wait(self) -> ReadResult {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() { return Err(BridgeError::Expired); }
        self.state.check(self.generation)?;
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
        if let Err(error)=self.state.check(self.generation){return Some(Err(error));}
        match self.receiver.try_recv() {
            Ok(result) => Some(self.deliver(result)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(BridgeError::Closed)),
        }
    }

    fn deliver(&self, result: ReadResult) -> ReadResult {
        if Instant::now() >= self.deadline { return Err(BridgeError::Expired); }
        self.state.check(self.generation)?;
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
        if name==PROPOSE && !self.proposals {return Err(BridgeError::Rejected);}
        if NAMES.contains(&name)&&!self.models{return Err(BridgeError::Rejected);}
        let limit=if name==PROPOSE {MAX_PROPOSAL_JSON} else if self.models&&NAMES.contains(&name){MAX_MODEL_JSON}else{MAX_ARGUMENT_BYTES};
        if name.len() > MAX_TOOL_BYTES || arguments.to_string().len() > limit {
            return Err(BridgeError::Invalid);
        }
        self.submit(Kind::Call(name.to_owned(), arguments), timeout)
    }

    fn submit(&self, kind: Kind, timeout: Duration) -> Result<PendingRead, BridgeError> {
        if timeout.is_zero() || timeout > MAX_WAIT { return Err(BridgeError::Invalid); }
        let deadline = Instant::now() + timeout;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.state.check(self.generation)?;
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
    state: Arc<State>,
    sender: SyncSender<Request>,
    receiver: Receiver<Request>,
    access: ReadAccess,
    proposals:ProposalOwner,
    proposal_grant:Option<ProposalGrant>,
    model_grant:Option<ModelGrant>,
    activity:VecDeque<Activity>,
    sequence:u64,
    _owner: PhantomData<Rc<()>>,
}

impl Default for ReadOwner {
    fn default() -> Self {
        let (sender, receiver) = mpsc::sync_channel(CAPACITY);
        Self { state:Arc::new(State::default()), sender, receiver,
            access:ReadAccess::default(), proposals:ProposalOwner::default(),proposal_grant:None,model_grant:None,activity:VecDeque::with_capacity(ACTIVITY_CAPACITY),sequence:0,_owner:PhantomData }
    }
}

impl ReadOwner {
    /// Explicit UI action; invalidates all existing transport handles.
    pub fn enable(&mut self, source: Option<SourceBinding>) -> Result<ReadClient, BridgeError> {
        self.disable()?;
        self.access.enable(source).map_err(|_| BridgeError::Closed)?;
        let generation=self.state.enable()?;
        Ok(ReadClient {generation,proposals:false,models:false,state:self.state.clone(),sender:self.sender.clone()})
    }

    /// Local UI explicitly grants one proposal alongside access to the exact source.
    pub fn enable_proposals(&mut self,current:SourceContext)->Result<ReadClient,BridgeError>{
        let mut client=self.enable(Some(current.binding()))?;
        match self.proposals.enable(current) {
            Ok(grant)=>{self.proposal_grant=Some(grant);client.proposals=true;Ok(client)}
            Err(_)=>{let _=self.disable();Err(BridgeError::Rejected)}
        }
    }

    /// Separate explicit session grant, independent of the active editor after Connect.
    pub fn enable_models(&mut self,current:ModelId)->Result<ReadClient,BridgeError>{
        let mut client=self.enable(None)?;
        self.model_grant=Some(ModelGrant::new(current));
        client.models=true;
        Ok(client)
    }

    pub fn enabled(&self)->bool{
        self.state.enabled()
    }

    pub fn proposal_pending(&self)->bool{self.proposals.pending()}

    pub fn activity(&self)->&VecDeque<Activity>{&self.activity}
    pub fn clear_activity(&mut self){self.activity.clear();}

    pub fn catalogue(&self) -> ReadResult {
        if !self.enabled(){return Err(BridgeError::Disabled);}
        if let Some(grant)=&self.model_grant{return Ok(grant.catalogue());}
        let mut catalogue=self.access.catalogue().map_err(|_|BridgeError::Disabled)?;
        if self.proposal_grant.is_some(){
            catalogue["tools"].as_array_mut().ok_or(BridgeError::Rejected)?.push(proposal_tool());
        }
        Ok(catalogue)
    }

    /// The caller must stop its listener if a proposal grant expires or becomes stale.
    pub fn reconcile_proposals(&mut self,current:SourceContext)->bool{
        if self.proposal_grant.is_some() && !self.proposals.granted(current){
            let _=self.disable();
            return false;
        }
        true
    }

    pub fn proposal_review<'a>(&'a self,workspace:&'a Workspace,blocked:bool)->Option<Review<'a>>{
        self.proposals.review(workspace,blocked)
    }

    /// Local action only: consume the grant before invoking the real editor.
    pub fn approve_proposal(&mut self,id:u64,current:SourceContext,
        invoke:impl FnOnce(Command,Value)->Result<Value,String>)->ReadResult{
        if !self.reconcile_proposals(current){return Err(BridgeError::Disabled);}
        let mut prepared=None;
        self.proposals.approve(id,current,|command,args|{
            prepared=Some((command,args));Ok(Value::Null)
        }).map_err(|_|BridgeError::Rejected)?;
        self.disable()?;
        let (command,args)=prepared.ok_or(BridgeError::Rejected)?;
        invoke(command,args).map_err(|_|BridgeError::Rejected)
    }

    pub fn reject_proposal(&mut self,id:u64,current:SourceContext)->Result<(),BridgeError>{
        if !self.reconcile_proposals(current){return Err(BridgeError::Disabled);}
        self.proposals.reject(id,current).map_err(|_|BridgeError::Rejected)?;
        self.disable()
    }

    pub fn disable(&mut self) -> Result<(), BridgeError> {
        self.proposals.revoke();
        self.proposal_grant=None;
        self.model_grant=None;
        let revoked=self.state.revoke();
        self.access.disable().map_err(|_| BridgeError::Closed)?;
        self.reject_queued(BridgeError::Disabled);
        revoked
    }

    pub fn close(&mut self) {
        self.proposals.revoke();
        self.proposal_grant=None;
        self.model_grant=None;
        self.state.close();
        let _ = self.access.disable();
        self.reject_queued(BridgeError::Closed);
    }

    /// Nonblocking, at most one bounded semantic operation per call. Call only
    /// on the owner thread, with the actual current active source binding.
    pub fn poll(&mut self, active: SourceBinding,
                invoke: impl FnMut(Command, Value) -> Result<Value, String>) -> bool {
        if self.proposal_grant.is_some()||self.model_grant.is_some(){let _=self.disable();return false;}
        self.poll_inner(active,None,invoke)
    }

    pub fn poll_with_proposals(&mut self,current:SourceContext,
                invoke:impl FnMut(Command,Value)->Result<Value,String>)->bool{
        if self.model_grant.is_some(){let _=self.disable();return false;}
        if !self.reconcile_proposals(current){return false;}
        self.poll_inner(current.binding(),Some(current),invoke)
    }

    /// Nonblocking owner dispatch. Mutations may have committed if delivery fails;
    /// creation request IDs and revision checks allow explicit reconciliation.
    pub fn poll_models(&mut self,workspace:&mut Workspace,execution:&Execution,blocked:bool)->bool{
        self.poll_models_with_validation(workspace,execution,blocked,None)
    }

    pub fn poll_models_with_validation(&mut self,workspace:&mut Workspace,execution:&Execution,blocked:bool,
        validation:Option<&mut crate::validation::ValidationService>)->bool{
        if self.model_grant.is_none(){return false;}
        let request=match self.receiver.try_recv(){Ok(r)=>r,Err(_)=>return false};
        let result=(||{
            if request.cancelled.load(Ordering::Acquire){return Err(BridgeError::Cancelled);}
            if Instant::now()>=request.deadline{return Err(BridgeError::Expired);}
            self.state.check(request.generation)?;
            match &request.kind{
                Kind::Catalogue=>self.catalogue(),
                Kind::Call(name,args)=>self.model_grant.as_mut().ok_or(BridgeError::Disabled)?
                    .call_with_validation(name,args,workspace,execution,blocked,validation).map_err(|_|BridgeError::Rejected),
            }
        })();
        let state=outcome(&result);
        let sent=request.reply.try_send(result).is_ok();
        self.record_activity(operation(&request.kind),if sent{state}else{"Reply receiver closed; verify model state"});
        true
    }

    fn poll_inner(&mut self,active:SourceBinding,current:Option<SourceContext>,
                invoke:impl FnMut(Command,Value)->Result<Value,String>)->bool{
        let request = match self.receiver.try_recv() {
            Ok(request) => request,
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => return false,
        };
        let is_proposal=matches!(&request.kind,Kind::Call(name,_) if name==PROPOSE);
        let result=self.dispatch(&request,active,current,invoke);
        let staged=is_proposal && result.is_ok();
        let state=outcome(&result);
        let sent=request.reply.try_send(result).is_ok();
        self.record_activity(operation(&request.kind),if sent{state}else{"Reply receiver closed"});
        if !sent && staged {let _=self.disable();}
        true
    }

    fn record_activity(&mut self,operation:&'static str,outcome:&'static str){
        self.sequence=self.sequence.saturating_add(1);
        if self.activity.len()==ACTIVITY_CAPACITY{self.activity.pop_front();}
        self.activity.push_back(Activity{sequence:self.sequence,operation,outcome});
    }

    fn dispatch(&mut self, request: &Request, active: SourceBinding,current:Option<SourceContext>,
                invoke: impl FnMut(Command, Value) -> Result<Value, String>) -> ReadResult {
        if request.cancelled.load(Ordering::Acquire) { return Err(BridgeError::Cancelled); }
        if Instant::now() >= request.deadline { return Err(BridgeError::Expired); }
        self.state.check(request.generation)?;
        let is_proposal=matches!(&request.kind,Kind::Call(name,_) if name==PROPOSE);
        let result = match &request.kind {
            Kind::Catalogue => self.catalogue()?,
            Kind::Call(name,args) if name==PROPOSE=>{
                let grant=self.proposal_grant.ok_or(BridgeError::Rejected)?;
                let current=current.ok_or(BridgeError::Rejected)?;
                let id=self.proposals.submit(grant,current,args).map_err(|_|BridgeError::Rejected)?;
                json!({"proposal_id":id,"state":"pending_local_review"})
            }
            Kind::Call(name, args) => self.access.prepare(name, args)
                .and_then(|prepared| self.access.dispatch(prepared, active, invoke))
                .map_err(|_| BridgeError::Rejected)?,
        };
        if Instant::now() >= request.deadline {
            if is_proposal {let _=self.disable();}
            return Err(BridgeError::Expired);
        }
        if request.cancelled.load(Ordering::Acquire) {
            if is_proposal {let _=self.disable();}
            return Err(BridgeError::Cancelled);
        }
        Ok(result)
    }

    fn reject_queued(&self, error: BridgeError) {
        // A producer may have passed its generation check just before revoke.
        // Drain at most one queue capacity; late arrivals fail dispatch/delivery.
        for _ in 0..CAPACITY {
            let Ok(request)=self.receiver.try_recv() else{break;};
            let _=request.reply.try_send(Err(error));
        }
    }
}

impl Drop for ReadOwner {
    fn drop(&mut self) { self.close(); }
}

fn proposal_tool()->Value{
    json!({"name":PROPOSE,"description":"Stage one source replacement for explicit local review. Does not edit, save or run the model.",
        "inputSchema":{"type":"object","properties":{
            "tab_id":{"type":"integer","minimum":1},"revision":{"type":"integer","minimum":0},
            "source":{"type":"string","maxLength":32768}},
            "required":["tab_id","revision","source"],"additionalProperties":false}})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Workspace;
    use serde_json::json;
    const WAIT: Duration = Duration::from_secs(2);
    fn binding() -> SourceBinding { SourceBinding {tab_id:1,revision:0} }

    #[test]
    fn model_grant_is_separate_and_revocation_rejects_queued_mutation(){
        let mut workspace=Workspace::default();
        let execution=Execution::default();
        let mut owner=ReadOwner::default();
        let legacy=owner.enable(None).unwrap();
        assert!(matches!(legacy.call("model_list",json!({}),WAIT),Err(BridgeError::Rejected)));
        let client=owner.enable_models(workspace.active_model().summary.id).unwrap();
        assert_eq!(owner.catalogue().unwrap()["tools"].as_array().unwrap().len(),11);
        let pending=client.call("model_create",json!({"name":"Created","source":"Box(1,2,3)","request_id":"request-1"}),WAIT).unwrap();
        owner.poll_models(&mut workspace,&execution,false);
        let created=pending.wait().unwrap();
        assert_eq!(created["name"],"Created");
        let pending=client.call("model_update",json!({"model_id":created["model_id"],"revision":created["revision"],"source":"stale queued"}),WAIT).unwrap();
        owner.disable().unwrap();
        assert_eq!(pending.wait(),Err(BridgeError::Disabled));
        assert_eq!(workspace.model(ModelId::parse(created["model_id"].as_str().unwrap()).unwrap()).unwrap().source,"Box(1,2,3)");
        let _new=owner.enable_models(workspace.active_model().summary.id).unwrap();
        assert!(matches!(client.call("model_list",json!({}),WAIT),Err(BridgeError::Disabled)));
    }

    #[test]
    fn activity_bounded_and_never_contains_untrusted_strings(){
        let mut owner=ReadOwner::default();
        let client=owner.enable(None).unwrap();
        for _ in 0..70{
            let pending=client.call("secret-untrusted-name",json!({"secret":"private payload"}),WAIT).unwrap();
            assert!(owner.poll(binding(),|_,_|panic!("unknown tool")));
            assert_eq!(pending.wait(),Err(BridgeError::Rejected));
        }
        assert_eq!(owner.activity().len(),64);
        assert_eq!(owner.activity()[0].sequence,7);
        assert_eq!(owner.activity()[63].sequence,70);
        assert!(owner.activity().iter().all(|a|a.operation=="unknown tool"&&a.outcome=="Rejected"));
        owner.disable().unwrap();
        assert_eq!(owner.activity().len(),64);
        owner.clear_activity();
        assert!(owner.activity().is_empty());
        let client=owner.enable(None).unwrap();
        let pending=client.catalogue(WAIT).unwrap();
        owner.poll(binding(),|_,_|panic!("catalogue"));
        pending.wait().unwrap();
        assert_eq!(owner.activity()[0].sequence,71);
        assert_eq!(owner.activity()[0].operation,"tools/list");
    }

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
    fn delayed_old_producer_cannot_dispatch_after_new_grant(){
        let mut owner=ReadOwner::default();
        let old=owner.enable(Some(binding())).unwrap();
        // Simulate a producer preempted immediately after its admission check.
        old.state.check(old.generation).unwrap();
        let new=owner.enable(None).unwrap();
        let (reply,receiver)=mpsc::sync_channel(1);
        let deadline=Instant::now()+WAIT;
        let cancelled=Arc::new(AtomicBool::new(false));
        old.sender.try_send(Request{generation:old.generation,deadline,
            kind:Kind::Call("editor_read".into(),json!({"tab_id":1,"revision":0})),
            reply,cancelled:cancelled.clone()}).unwrap();
        assert!(owner.poll(binding(),|_,_|panic!("old grant dispatched")));
        assert_eq!(receiver.try_recv().unwrap(),Err(BridgeError::Disabled));
        let current=new.catalogue(WAIT).unwrap();
        assert!(owner.poll(binding(),|_,_|panic!("catalogue")));
        assert!(current.wait().is_ok());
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
    #[test]
    fn proposal_mode_is_distinct_and_local_review_is_required(){
        let mut w=Workspace::default();
        w.set_source("original",0,false).unwrap();
        let current=SourceContext::from_workspace(&w,false);
        let args=json!({"tab_id":w.active_id(),"revision":w.revision(),"source":"# candidate"});
        let mut owner=ReadOwner::default();
        let read=owner.enable(Some(current.binding())).unwrap();
        assert!(!owner.catalogue().unwrap()["tools"].as_array().unwrap().iter().any(|t|t["name"]==PROPOSE));
        assert!(matches!(read.call(PROPOSE,args.clone(),WAIT),Err(BridgeError::Rejected)));
        let client=owner.enable_proposals(current).unwrap();
        assert!(owner.catalogue().unwrap()["tools"].as_array().unwrap().iter().any(|t|t["name"]==PROPOSE));
        let peer=client.clone();
        let pending=std::thread::spawn(move||peer.call(PROPOSE,args,WAIT).unwrap()).join().unwrap();
        assert!(owner.poll_with_proposals(current,|_,_|panic!("Proposal dispatched a command")));
        let reply=pending.wait().unwrap();
        assert_eq!(reply["state"],"pending_local_review");
        assert_eq!(w.source(),"original");
        let id=reply["proposal_id"].as_u64().unwrap();
        assert_eq!(owner.proposal_review(&w,false).unwrap().replacement,"# candidate");
        let unauthorized=client.call("editor_approve",json!({"proposal_id":id}),WAIT).unwrap();
        owner.poll_with_proposals(current,|_,_|panic!("Remote approval"));
        assert_eq!(unauthorized.wait(),Err(BridgeError::Rejected));
        let queued=client.catalogue(WAIT).unwrap();
        owner.approve_proposal(id,current,|command,params|{
            assert_eq!(command,Command::SetSource);
            assert!(matches!(client.catalogue(WAIT),Err(BridgeError::Disabled)));
            w.set_source(params["source"].as_str().unwrap(),params["expected_revision"].as_u64().unwrap(),params["replace_dirty"].as_bool().unwrap())?;
            Ok(w.snapshot())
        }).unwrap();
        assert_eq!(queued.wait(),Err(BridgeError::Disabled));
        assert_eq!(w.source(),"# candidate");
    }

    #[test]
    fn proposal_cancel_expire_stale_and_reject_do_not_mutate(){
        let mut w=Workspace::default();
        let current=SourceContext::from_workspace(&w,false);
        let args=json!({"tab_id":1,"revision":0,"source":"candidate"});
        let mut owner=ReadOwner::default();
        let client=owner.enable_proposals(current).unwrap();
        let pending=client.call(PROPOSE,args.clone(),WAIT).unwrap();
        drop(pending);
        assert!(owner.poll_with_proposals(current,|_,_|panic!("Cancelled proposal")));
        assert!(owner.proposal_review(&w,false).is_none());
        let pending=client.call(PROPOSE,args.clone(),Duration::from_millis(1)).unwrap();
        std::thread::sleep(Duration::from_millis(10));
        assert!(owner.poll_with_proposals(current,|_,_|panic!("Expired proposal")));
        assert_eq!(pending.wait(),Err(BridgeError::Expired));
        assert!(owner.proposal_review(&w,false).is_none());
        let pending=client.call(PROPOSE,args.clone(),WAIT).unwrap();
        owner.poll_with_proposals(current,|_,_|panic!("Unexpected command"));
        let id=pending.wait().unwrap()["proposal_id"].as_u64().unwrap();
        owner.reject_proposal(id,current).unwrap();
        assert!(matches!(client.call(PROPOSE,args.clone(),WAIT),Err(BridgeError::Disabled)));
        assert_eq!(w.source(),"");
        let client=owner.enable_proposals(current).unwrap();
        let pending=client.call(PROPOSE,args,WAIT).unwrap();
        w.set_source("local edit",0,false).unwrap();
        assert!(!owner.poll_with_proposals(SourceContext::from_workspace(&w,false),|_,_|panic!("Stale proposal")));
        assert_eq!(pending.wait(),Err(BridgeError::Disabled));
        assert!(owner.proposal_review(&w,false).is_none());
        assert_eq!(w.source(),"local edit");
    }

    #[test]
    fn proposal_argument_budget_does_not_expand_read_tools(){
        let w=Workspace::default();
        let current=SourceContext::from_workspace(&w,false);
        let mut owner=ReadOwner::default();
        let client=owner.enable_proposals(current).unwrap();
        let args=json!({"tab_id":1,"revision":0,"source":"x".repeat(8192)});
        assert!(matches!(client.call("editor_read",args.clone(),WAIT),Err(BridgeError::Invalid)));
        let pending=client.call(PROPOSE,args,WAIT).unwrap();
        assert!(owner.poll_with_proposals(current,|_,_|panic!("No command")));
        assert!(pending.wait().is_ok());
        assert_eq!(owner.proposal_review(&w,false).unwrap().replacement.len(),8192);
        owner.close();
        assert!(owner.proposal_review(&w,false).is_none());
    }

}
