//! UI-owned, one-shot source proposal contract. Not exposed by MCP yet.
//! Submitting text never mutates the editor or executes code.
use crate::{commands::Command, mcp::MAX_SOURCE, mcp_server::SourceBinding, workspace::Workspace};
use serde_json::{Value,json};
use std::{marker::PhantomData, rc::Rc, time::{Duration,Instant}};

const MAX_PROPOSAL_BYTES:usize=32*1024;
pub(crate) const MAX_PROPOSAL_JSON:usize=60*1024;
const LIFETIME:Duration=Duration::from_secs(120);

/// Only a local UI action can create this handle; not a serializable credential.
#[derive(Clone,Copy,PartialEq,Eq)]
pub struct ProposalGrant(u64);

#[derive(Clone,Copy,PartialEq,Eq)]
pub struct SourceContext {
    binding:SourceBinding,
    dirty:bool,
    blocked:bool,
}

impl SourceContext {
    pub fn binding(self)->SourceBinding{self.binding}
    /// blocked includes running CAD, unapplied parameter edits and close prompt.
    pub fn from_workspace(workspace:&Workspace,blocked:bool)->Self{
        Self{binding:SourceBinding::from_workspace(workspace),dirty:workspace.dirty(),blocked}
    }
}

struct Pending {
    id:u64,
    replacement:String,
}

struct Active {
    grant:ProposalGrant,
    context:SourceContext,
    deadline:Instant,
    pending:Option<Pending>,
}

#[derive(Default)]
pub struct ProposalOwner{
    generation:u64,
    next_id:u64,
    active:Option<Active>,
    _owner:PhantomData<Rc<()>>,
}

/// Local UI review only. Never serialize this review into logs or control metadata.
pub struct Review<'a>{
    pub id:u64,
    pub original:&'a str,
    pub replacement:&'a str,
    pub dirty:bool,
}

impl ProposalOwner{
    /// Explicit local permission for one proposal on the exact current revision.
    pub fn enable(&mut self,context:SourceContext)->Result<ProposalGrant,String>{
        self.revoke();
        if context.blocked{return Err("Editor is not available for a proposal".into());}
        self.generation=self.generation.checked_add(1).ok_or("Proposal generation exhausted")?;
        let grant=ProposalGrant(self.generation);
        self.active=Some(Active{grant,context,deadline:Instant::now()+LIFETIME,pending:None});
        Ok(grant)
    }

    pub fn revoke(&mut self){ self.active=None; }

    pub fn pending(&self)->bool{self.active.as_ref().is_some_and(|active|active.pending.is_some())}

    pub fn granted(&self,current:SourceContext)->bool{
        self.active.as_ref().is_some_and(|active|valid(active,current))
    }

    /// Reconcile on every UI frame and before owner dispatch.
    pub fn reconcile(&mut self,current:SourceContext){
        if self.active.as_ref().is_some_and(|active|!valid(active,current)){
            self.revoke();
        }
    }

    /// Authenticated transport may eventually submit only this strict shape.
    /// No source is saved, changed or run. A second proposal cannot overwrite the first.
    pub fn submit(&mut self,grant:ProposalGrant,current:SourceContext,args:&Value)->Result<u64,String>{
        self.reconcile(current);
        let active=self.active.as_mut().ok_or("Proposal access not granted")?;
        if active.grant!=grant{return Err("Proposal grant changed".into());}
        if active.pending.is_some(){return Err("A proposal is already awaiting local review".into());}
        let object=args.as_object().ok_or("Proposal arguments must be an object")?;
        if object.len()!=3 || args["tab_id"].as_u64()!=Some(current.binding.tab_id)
            || args["revision"].as_u64()!=Some(current.binding.revision){
            return Err("Proposal requires the exact granted tab and revision".into());
        }
        let source=args["source"].as_str().ok_or("Proposal source must be a string")?;
        if source.len()>MAX_PROPOSAL_BYTES || source.len()>MAX_SOURCE
            || args.to_string().len()>MAX_PROPOSAL_JSON || source.contains('\0'){
            return Err("Proposal exceeds supported source bounds".into());
        }
        self.next_id=self.next_id.checked_add(1).ok_or("Proposal ID exhausted")?;
        active.pending=Some(Pending{id:self.next_id,replacement:source.to_owned()});
        Ok(self.next_id)
    }

    /// UI reads the original from the actual current workspace, not client input.
    pub fn review<'a>(&'a self,workspace:&'a Workspace,blocked:bool)->Option<Review<'a>>{
        let active=self.active.as_ref()?;
        if !valid(active,SourceContext::from_workspace(workspace,blocked)){return None;}
        let pending=active.pending.as_ref()?;
        Some(Review{id:pending.id,original:workspace.source(),replacement:&pending.replacement,dirty:workspace.dirty()})
    }

    /// Only a deliberate local Apply action calls this method; no transport tool.
    /// Caller invokes the existing Editor dispatcher synchronously on the UI thread.
    /// The one-shot grant is consumed even if that dispatcher refuses the edit.
    pub fn approve(&mut self,id:u64,current:SourceContext,
                   invoke:impl FnOnce(Command,Value)->Result<Value,String>)->Result<Value,String>{
        self.reconcile(current);
        let active=self.active.as_ref().ok_or("Proposal expired or revoked")?;
        if active.pending.as_ref().map(|pending|pending.id)!=Some(id){
            return Err("Unknown proposal".into());
        }
        let active=self.active.take().expect("checked active");
        let pending=active.pending.expect("checked pending");
        let args=json!({"source":pending.replacement,"expected_revision":current.binding.revision,
            "replace_dirty":current.dirty});
        Command::SetSource.validate(&args)?;
        invoke(Command::SetSource,args)
    }

    /// Reject is also one-shot. Unknown IDs cannot discard a different proposal.
    pub fn reject(&mut self,id:u64,current:SourceContext)->Result<(),String>{
        self.reconcile(current);
        if self.active.as_ref().and_then(|active|active.pending.as_ref()).map(|pending|pending.id)!=Some(id){
            return Err("Unknown proposal".into());
        }
        self.revoke();
        Ok(())
    }
}

fn valid(active:&Active,current:SourceContext)->bool{
    !current.blocked && active.context==current && Instant::now()<active.deadline
}

#[cfg(test)]
mod tests{
    use super::*;
    fn context(w:&Workspace)->SourceContext{SourceContext::from_workspace(w,false)}
    fn args(w:&Workspace,source:&str)->Value{
        json!({"tab_id":w.active_id(),"revision":w.revision(),"source":source})
    }
    fn apply(w:&mut Workspace,command:Command,params:Value)->Result<Value,String>{
        assert_eq!(command,Command::SetSource);
        w.set_source(params["source"].as_str().unwrap(),params["expected_revision"].as_u64().unwrap(),
            params["replace_dirty"].as_bool().unwrap())?;
        Ok(w.snapshot())
    }

    #[test]
    fn actual_workspace_changes_only_on_local_approval(){
        let mut w=Workspace::default();
        w.set_source("private",0,false).unwrap();
        w.new_tab().unwrap();
        w.set_source("original",w.revision(),false).unwrap();
        let initial=w.snapshot();
        let mut owner=ProposalOwner::default();
        assert!(owner.submit(ProposalGrant(0),context(&w),&args(&w,"candidate")).is_err());
        let grant=owner.enable(context(&w)).unwrap();
        let id=owner.submit(grant,context(&w),&args(&w,"# café\nfrom forge import Box")).unwrap();
        assert_eq!(w.snapshot(),initial);
        assert!(owner.submit(grant,context(&w),&args(&w,"overwrite")).is_err());
        let review=owner.review(&w,false).unwrap();
        assert_eq!(review.original,"original");
        assert!(review.dirty);
        assert_eq!(review.id,id);
        assert!(owner.approve(id+1,context(&w),|_,_|panic!("Wrong proposal")).is_err());
        owner.approve(id,context(&w),|command,params|apply(&mut w,command,params)).unwrap();
        assert_eq!(w.source(),"# café\nfrom forge import Box");
        assert!(w.dirty());
        assert!(owner.review(&w,false).is_none());
        assert!(owner.submit(grant,context(&w),&args(&w,"replay")).is_err());
        w.select(1).unwrap();
        assert_eq!(w.source(),"private");
    }

    #[test]
    fn strict_schema_and_bounded_text(){
        let w=Workspace::default();
        let mut owner=ProposalOwner::default();
        let grant=owner.enable(context(&w)).unwrap();
        for bad in [json!({"tab_id":2,"revision":0,"source":"x"}),
            json!({"tab_id":1,"revision":1,"source":"x"}),
            json!({"tab_id":1,"revision":0,"source":"x","replace_dirty":true}),
            json!({"tab_id":1,"revision":0,"source":false}),
            args(&w,&"é".repeat(MAX_PROPOSAL_BYTES)),
            args(&w,&"\\\"".repeat(MAX_PROPOSAL_BYTES/2)),
            args(&w,"a\0b")]{
            assert!(owner.submit(grant,context(&w),&bad).is_err());
        }
        assert!(owner.review(&w,false).is_none());
        assert!(owner.submit(grant,context(&w),&args(&w,&"x".repeat(MAX_PROPOSAL_BYTES))).is_ok());
    }

    #[test]
    fn stale_rejected_expired_or_busy_never_dispatch(){
        let mut w=Workspace::default();
        let mut owner=ProposalOwner::default();
        let grant=owner.enable(context(&w)).unwrap();
        let id=owner.submit(grant,context(&w),&args(&w,"candidate")).unwrap();
        w.set_source("local edit",0,false).unwrap();
        assert!(owner.approve(id,context(&w),|_,_|panic!("Stale proposal")).is_err());
        assert_eq!(w.source(),"local edit");
        let grant=owner.enable(context(&w)).unwrap();
        let id=owner.submit(grant,context(&w),&args(&w,"candidate")).unwrap();
        let busy=SourceContext::from_workspace(&w,true);
        assert!(owner.approve(id,busy,|_,_|panic!("Busy proposal")).is_err());
        assert!(owner.enable(busy).is_err());
        let grant=owner.enable(context(&w)).unwrap();
        let id=owner.submit(grant,context(&w),&args(&w,"candidate")).unwrap();
        owner.active.as_mut().unwrap().deadline=Instant::now();
        assert!(owner.approve(id,context(&w),|_,_|panic!("Expired proposal")).is_err());
        let grant=owner.enable(context(&w)).unwrap();
        let id=owner.submit(grant,context(&w),&args(&w,"candidate")).unwrap();
        owner.reject(id,context(&w)).unwrap();
        assert!(owner.approve(id,context(&w),|_,_|panic!("Rejected proposal")).is_err());
        assert_eq!(w.source(),"local edit");
    }

    #[test]
    fn regrant_tab_switch_save_and_dispatch_failure(){
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("model.py");
        let mut w=Workspace::default();
        w.set_source("original",0,false).unwrap();
        let mut owner=ProposalOwner::default();
        let old=owner.enable(context(&w)).unwrap();
        let id=owner.submit(old,context(&w),&args(&w,"candidate")).unwrap();
        w.save_as(path.clone(),false).unwrap();
        assert!(owner.approve(id,context(&w),|_,_|panic!("Dirty state changed")).is_err());
        let grant=owner.enable(context(&w)).unwrap();
        assert!(owner.submit(old,context(&w),&args(&w,"old")).is_err());
        let id=owner.submit(grant,context(&w),&args(&w,"new")).unwrap();
        w.new_tab().unwrap();
        assert!(owner.approve(id,context(&w),|_,_|panic!("Wrong tab")).is_err());
        w.select(1).unwrap();
        let grant=owner.enable(context(&w)).unwrap();
        let id=owner.submit(grant,context(&w),&args(&w,"new")).unwrap();
        assert!(owner.approve(id,context(&w),|_,_|Err("Dispatcher refused".into())).is_err());
        assert!(owner.submit(grant,context(&w),&args(&w,"retry")).is_err());
        assert_eq!(w.source(),"original");
        assert_eq!(std::fs::read_to_string(path).unwrap(),"original");
    }
}
