//! File transactions run on an independent worker with an owned workspace snapshot.
//! No GUI, CAD, or transport access; only the owner commits the result.
use crate::{document_io,workspace::Workspace};
use serde_json::{Value,json};
use std::{collections::HashMap,path::PathBuf,sync::mpsc::{self,Receiver,TryRecvError},thread};

pub enum Action {
    Open(Vec<PathBuf>),
    Save { path:PathBuf, overwrite:bool, full_snapshot:bool },
    RemoteOpen { root:PathBuf, name:String },
    RemoteSave { root:PathBuf, name:String },
    SaveAll(HashMap<u64,PathBuf>),
}

impl Action {
    pub fn opens(&self)->bool {matches!(self,Self::Open(_)|Self::RemoteOpen{..})}
    fn run(self,workspace:&mut Workspace)->Result<Value,String>{
        match self {
            Self::Open(paths)=>{
                if paths.is_empty()||paths.len()>32{return Err("Select between one and 32 files".into());}
                let mut first_error=None;
                for path in paths {
                    if let Err(error)=workspace.open(path){
                        if first_error.is_none(){first_error=Some(error);}
                    }
                }
                if let Some(error)=first_error{return Err(error);}
            }
            Self::Save{path,overwrite,full_snapshot}=>{
                workspace.save_as(path,overwrite)?;
                if full_snapshot{return Ok(workspace.snapshot());}
            }
            Self::RemoteOpen{root,name}=>workspace.open(document_io::remote_path(&root,&name,false)?)?,
            Self::RemoteSave{root,name}=>workspace.save_as(document_io::remote_path(&root,&name,true)?,false)?,
            Self::SaveAll(mut paths)=>workspace.save_all(|id|paths.remove(&id))?,
        }
        Ok(json!({"revision":workspace.revision(),"dirty":workspace.dirty()}))
    }
}

/// A detached worker owns only the operation snapshot. It can never update the live editor.
pub struct Job{
    receiver:Receiver<Completion>,
}
pub struct Completion{
    baseline:Workspace,
    workspace:Workspace,
    result:Result<Value,String>,
    opens:bool,
}

impl Job{
    pub fn start(workspace:&Workspace,action:Action,wake:impl FnOnce()+Send+'static)->Result<Self,String>{
        let opens=action.opens();
        Self::spawn(workspace,opens,move|snapshot|action.run(snapshot),wake)
    }
    fn spawn(workspace:&Workspace,opens:bool,work:impl FnOnce(&mut Workspace)->Result<Value,String>+Send+'static,
        wake:impl FnOnce()+Send+'static)->Result<Self,String>{
        let baseline=workspace.clone();
        let mut snapshot=baseline.clone();
        let (sender,receiver)=mpsc::sync_channel(1);
        thread::Builder::new().name("editor-file-io".into()).spawn(move||{
            let result=work(&mut snapshot);
            let _=sender.send(Completion{baseline,workspace:snapshot,result,opens});
            wake();
        }).map_err(|error|format!("Cannot start file worker: {error}"))?;
        Ok(Self{receiver})
    }
    pub fn poll(&self)->Option<Result<Completion,String>>{
        match self.receiver.try_recv(){
            Ok(done)=>Some(Ok(done)),
            Err(TryRecvError::Empty)=>None,
            Err(TryRecvError::Disconnected)=>Some(Err("File worker ended; verify disk before retrying".into())),
        }
    }
}

impl Completion{
    /// Partial successful saves/opens are reflected even if a later item failed.
    /// A stale result must never overwrite a newer editor; writes may already be on disk.
    /// Compare complete owner state, including path/dirty/origin changes that do not bump revision.
    pub fn commit(self,owner:&mut Workspace)->Result<(bool,Result<Value,String>),String>{
        if *owner!=self.baseline{
            return Err("File result no longer matches editor; verify disk before retrying".into());
        }
        let changed=self.opens&&(self.result.is_ok()||self.workspace.revision()!=self.baseline.revision());
        *owner=self.workspace;
        Ok((changed,self.result))
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::time::{Duration,Instant};
    fn wait(job:&Job)->Completion{
        let deadline=Instant::now()+Duration::from_secs(5);
        loop{
            if let Some(done)=job.poll(){return done.unwrap();}
            assert!(Instant::now()<deadline,"file worker timeout");
            thread::sleep(Duration::from_millis(5));
        }
    }
    #[test]
    fn delayed_io_does_not_wait_on_owner_and_stale_completion_is_rejected(){
        let mut workspace=Workspace::default();
        workspace.set_source("original",0,false).unwrap();
        let (release,gate)=mpsc::channel();
        let job=Job::spawn(&workspace,false,move|snapshot|{
            gate.recv_timeout(Duration::from_secs(5)).unwrap();
            snapshot.set_source("worker",snapshot.revision(),true)?;
            Ok(Value::Null)
        },||{}).unwrap();
        assert!(job.poll().is_none());
        assert_eq!(workspace.source(),"original");
        workspace.set_source("new owner",workspace.revision(),true).unwrap();
        release.send(()).unwrap();
        assert!(wait(&job).commit(&mut workspace).is_err());
        assert_eq!(workspace.source(),"new owner");
    }
    #[test]
    fn unchanged_revision_does_not_hide_origin_or_save_metadata_changes(){
        let temp=tempfile::tempdir().unwrap();
        let mut owner=Workspace::default();
        owner.set_source("original",0,false).unwrap();
        let revision=owner.revision();
        let job=Job::spawn(&owner,false,|_|Ok(Value::Null),||{}).unwrap();
        owner.mark_ai_origin();
        assert_eq!(owner.revision(),revision);
        assert!(wait(&job).commit(&mut owner).is_err());
        assert!(owner.ai_origin()&&!owner.can_build());
        let job=Job::spawn(&owner,false,|_|Ok(Value::Null),||{}).unwrap();
        let path=temp.path().join("saved.py");
        owner.save_as(path.clone(),false).unwrap();
        assert_eq!(owner.revision(),revision);
        assert!(wait(&job).commit(&mut owner).is_err());
        assert!(!owner.dirty());
        assert_eq!(owner.path(),Some(path.canonicalize().unwrap().as_path()));
        assert!(owner.ai_origin()&&!owner.can_build());
    }

    #[test]
    fn remote_file_io_preserves_no_clobber_and_ai_origin(){
        let temp=tempfile::tempdir().unwrap();
        let root=document_io::workspace(temp.path()).unwrap();
        let mut owner=Workspace::default();
        owner.set_source("# café\r\n",0,false).unwrap();
        owner.mark_ai_origin();
        let job=Job::start(&owner,Action::RemoteSave{root:root.clone(),name:"model.py".into()},||{}).unwrap();
        assert!(wait(&job).commit(&mut owner).unwrap().1.is_ok());
        assert!(!owner.dirty()&&!owner.can_build());
        let job=Job::start(&owner,Action::RemoteSave{root:root.clone(),name:"model.py".into()},||{}).unwrap();
        assert!(wait(&job).commit(&mut owner).unwrap().1.is_err());
        assert_eq!(std::fs::read(root.join("model.py")).unwrap(),"# café\r\n".as_bytes());
        let saved=owner.active_id();
        owner.new_tab().unwrap();
        owner.close(saved).unwrap();
        let job=Job::start(&owner,Action::RemoteOpen{root,name:"model.py".into()},||{}).unwrap();
        let (opened,result)=wait(&job).commit(&mut owner).unwrap();
        assert!(opened&&result.is_ok()&&owner.ai_origin()&&!owner.can_build());
    }
    #[test]
    fn partial_save_all_updates_only_successful_tabs(){
        let temp=tempfile::tempdir().unwrap();
        let mut owner=Workspace::default();
        owner.set_source("first",0,false).unwrap();
        let first=owner.active_id();
        owner.new_tab().unwrap();
        owner.set_source("second",owner.revision(),false).unwrap();
        let second=owner.active_id();
        let paths=HashMap::from([(first,temp.path().join("first.py")),(second,temp.path().join("missing/second.py"))]);
        let job=Job::start(&owner,Action::SaveAll(paths),||{}).unwrap();
        assert!(wait(&job).commit(&mut owner).unwrap().1.is_err());
        assert_eq!(owner.active_id(),second);
        assert!(owner.dirty());
        owner.select(first).unwrap();
        assert!(!owner.dirty());
        assert_eq!(std::fs::read_to_string(temp.path().join("first.py")).unwrap(),"first");
    }
}
