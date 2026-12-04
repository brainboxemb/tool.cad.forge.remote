//! Local, opt-in ACP conversation worker. This is not a security sandbox.
//! The selected agent executes with the owner's OS permissions.
use super::{ConfigStatus, Event, Phase, Session, attachments::{Attachment,Kind}, wire::ConfigOption,grant::McpGrant};
use crate::process_transport::{Limits, Peer, strict_rpc::strict_json};
use std::{cell::RefCell,path::PathBuf};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::{self, SyncSender, TryRecvError}};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const WRITE:Duration=Duration::from_secs(2);
const HANDSHAKE:Duration=Duration::from_secs(30);
// The fixture observes both protocol handshake phases, never extending
// the production deadline or masking a failed connection.
#[cfg(all(test,windows))]
pub(super) const FIXTURE_READY_BUDGET:Duration=Duration::from_secs(2*HANDSHAKE.as_secs()+5);
const TURN:Duration=Duration::from_secs(180);
const CANCEL:Duration=Duration::from_secs(10);
const LIFETIME:Duration=Duration::from_secs(1800);
const MAX_TURNS:usize=8;

pub struct Launch {
    pub executable:PathBuf,
    pub arguments:Vec<String>,
    /// Empty selects the existing application executable directory; an override is explicit.
    pub directory:PathBuf,
}
pub enum Command {
    Prompt(String),
    Config(String,String),
    Attach(Kind,PathBuf),
    Remove(usize),
    Cancel,
}
#[derive(Clone)]
pub struct Turn {
    pub user:String,
    pub events:Vec<Event>,
    pub started:Instant,
    pub finished:Option<Instant>,
}
#[derive(Clone,Default)]
pub struct Snapshot {
    pub phase:Phase,
    pub error:Option<String>,
    pub config:Vec<ConfigOption>,
    pub config_status:ConfigStatus,
    pub attachments:Vec<Attachment>,
    pub turns:Vec<Turn>,
    pub acknowledged:Option<(u64,bool)>,
}
pub struct Connection {
    commands:SyncSender<(u64,Command)>,
    stop:Arc<AtomicBool>,
    snapshot:Arc<Mutex<Arc<Snapshot>>>,
    cached:RefCell<Arc<Snapshot>>,
    worker:JoinHandle<()>,
    sequence:u64,
}
impl Connection {
    pub fn start(launch:Launch)->Result<Self,String>{Self::start_with_grant(launch,None)}
    pub fn start_with_grant(launch:Launch,grant:Option<McpGrant>)->Result<Self,String>{
        if !executable_supported(&launch.executable)||!launch.executable.is_absolute()||(!launch.directory.as_os_str().is_empty()&&!launch.directory.is_absolute())||launch.arguments.len()>64
            ||launch.arguments.iter().any(|a|a.len()>4096||a.chars().any(char::is_control)){
            return Err("Select an absolute executable and, if specified, an absolute working directory.".into());
        }
        let (commands,rx)=mpsc::sync_channel(4);
        let stop=Arc::new(AtomicBool::new(false));
        let initial=Arc::new(Snapshot{phase:Phase::Initializing,..Snapshot::default()});
        let cached=RefCell::new(initial.clone());
        let snapshot=Arc::new(Mutex::new(initial));
        let shared=snapshot.clone();
        let flag=stop.clone();
        let worker=thread::Builder::new().name("assistant-acp".into()).spawn(move||{
            let mut state=Snapshot{phase:Phase::Initializing,..Snapshot::default()};
            let result=run(launch,grant,rx,&flag,&shared,&mut state);
            flag.store(true,Ordering::Release);
            state.attachments.clear();state.config.clear();
            match result{
                Ok(())=>{state.phase=Phase::Disconnected;state.error=None;}
                Err(error)=>{state.phase=Phase::Failed;state.error=Some(error);}
            }
            publish(&shared,&state);
        }).map_err(|_|"Could not start Assistant worker".to_owned())?;
        Ok(Self{commands,stop,snapshot,cached,worker,sequence:0})
    }
    /// UI reads the latest immutable view or the previous view without waiting.
    pub fn snapshot(&self)->Arc<Snapshot>{
        read_snapshot(&self.snapshot,&self.cached)
    }
    pub fn submit(&mut self,command:Command)->Result<u64,String>{
        if self.stop.load(Ordering::Acquire)||self.finished(){return Err("Agent is disconnected".into());}
        let id=self.sequence.checked_add(1).ok_or("Assistant command limit")?;
        self.commands.try_send((id,command)).map_err(|_|"Assistant is busy".to_owned())?;
        self.sequence=id;Ok(id)
    }
    pub fn disconnect(&self){self.stop.store(true,Ordering::Release);}
    pub fn finished(&self)->bool{self.worker.is_finished()}
    pub fn access_active(&self)->bool{!self.stop.load(Ordering::Acquire)&&!self.finished()}
}
impl Drop for Connection{fn drop(&mut self){self.disconnect();}}

/// Windows batch wrappers are not executable profiles: no implicit cmd.exe.
pub fn executable_supported(path:&std::path::Path)->bool{
    #[cfg(windows)]
    {path.is_absolute()&&path.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case("exe"))}
    #[cfg(not(windows))]
    {path.is_absolute()}
}
#[cfg(windows)]
fn ordinary_drive_path(path:PathBuf)->Result<PathBuf,String>{
    use std::path::{Component,Prefix};
    match path.components().next(){
        Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_))=>Ok(path),
        Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::VerbatimDisk(_))=>{
            let text=path.to_str().ok_or("Working directory is not UTF-8")?;
            Ok(PathBuf::from(text.strip_prefix(r"\\?\").ok_or("Invalid drive path")?))
        }
        _=>Err("Select a local drive working directory".into()),
    }
}

fn read_snapshot(shared:&Mutex<Arc<Snapshot>>,cached:&RefCell<Arc<Snapshot>>)->Arc<Snapshot>{
    if let Ok(value)=shared.try_lock(){
        let next=Arc::clone(&value);
        drop(value);
        *cached.borrow_mut()=next;
    }
    Arc::clone(&cached.borrow())
}
fn publish(shared:&Mutex<Arc<Snapshot>>,state:&Snapshot){
    // Build the view before acquiring the lock; drop the old Arc after releasing it.
    let next=Arc::new(state.clone());
    let previous={let mut slot=shared.lock().unwrap_or_else(|e|e.into_inner());std::mem::replace(&mut *slot,next)};
    drop(previous);
}
fn sync(state:&mut Snapshot,session:&Session){
    state.phase=session.phase();
    state.config=session.config().to_vec();
    state.config_status=session.config_status();
    state.attachments=session.attachments().to_vec();
    if let Some(last)=state.turns.last_mut(){
        last.events=session.events().to_vec();
        if last.finished.is_none()&&last.events.contains(&Event::Ended){last.finished=Some(Instant::now());}
    }
}
fn working_directory(override_path:&std::path::Path)->Result<PathBuf,String>{
    // ACP requires a real cwd even when the user has no filesystem project.
    // Never create a directory, use the shell's inherited cwd, or fall back to home.
    let directory=if override_path.as_os_str().is_empty(){
        let executable=std::env::current_exe().map_err(|_|"Application directory unavailable")?;
        executable.parent().ok_or("Application directory unavailable")?.to_owned()
    }else{
        if !override_path.is_absolute(){return Err("Working directory must be absolute".into());}
        override_path.to_owned()
    };
    let cwd=directory.canonicalize().map_err(|_|"Working directory is unavailable")?;
    #[cfg(windows)]
    let cwd=ordinary_drive_path(cwd)?;
    if !cwd.is_dir(){return Err("Working directory is not a directory".into());}
    Ok(cwd)
}

fn run(launch:Launch,grant:Option<McpGrant>,rx:mpsc::Receiver<(u64,Command)>,stop:&AtomicBool,
    shared:&Mutex<Arc<Snapshot>>,state:&mut Snapshot)->Result<(),String>{
    let cwd=working_directory(&launch.directory)?;
    let cwd_text=cwd.to_str().ok_or("Working directory is not UTF-8")?;
    if stop.load(Ordering::Acquire){return Ok(());}
    let mut command=crate::process::quiet_command(&launch.executable);
    command.args(&launch.arguments).current_dir(&cwd)
        .env_remove("FORGE_REMOTE_CONTROL_TOKEN")
        .env_remove("FORGE_REMOTE_CONTROL_PORT")
        .env_remove("FORGE_REMOTE_MCP_TOKEN");
    let limits=Limits{request:32*1024,reply:64*1024,total_in:2*1024*1024,total_out:16*1024*1024,
        stderr:1024*1024,requests:512,frames:8192,call:WRITE,run:LIFETIME,cleanup:Duration::from_secs(3)};
    let mut peer=Peer::launch_streaming(command,limits).map_err(|e|format!("Agent launch failed: {e:?}"))?;
    let result=conversation(&mut peer,cwd_text,grant.as_ref(),rx,stop,shared,state);
    stop.store(true,Ordering::Release);
    peer.close_group().map_err(|_|"Agent process or pipe cleanup could not be verified; restart Remote before reconnecting".to_owned())?;
    result
}
fn send(peer:&mut Peer,message:serde_json::Value)->Result<(),String>{
    peer.send_frame(message.to_string().as_bytes(),Instant::now()+WRITE)
        .map_err(|e|format!("Agent transport write failed: {e:?}"))
}
fn conversation(peer:&mut Peer,cwd:&str,grant:Option<&McpGrant>,rx:mpsc::Receiver<(u64,Command)>,stop:&AtomicBool,
    shared:&Mutex<Arc<Snapshot>>,state:&mut Snapshot)->Result<(),String>{
    let mut session=Session::default();
    let init=session.initialize(env!("CARGO_PKG_VERSION")).map_err(|_|"Could not initialize ACP")?;
    send(peer,init)?;
    let end=Instant::now()+LIFETIME;
    let mut deadline=Some(Instant::now()+HANDSHAKE);
    loop{
        if stop.load(Ordering::Acquire){return Ok(());}
        if Instant::now()>=end||deadline.is_some_and(|d|Instant::now()>=d){
            return Err("Agent deadline expired; reconnect explicitly".into());
        }
        match rx.try_recv(){
            Ok((id,command))=>{
                let mut accepted=true;
                match command{
                    Command::Prompt(text)=>{
                        match session.prompt(&text){
                            Ok(message)=>{
                                send(peer,message)?;
                                if state.turns.len()>=MAX_TURNS{state.turns.remove(0);}
                                state.turns.push(Turn{user:text,events:Vec::new(),started:Instant::now(),finished:None});
                                deadline=Some(Instant::now()+TURN);
                            }
                            Err(_)=>{accepted=false;}
                        }
                    }
                    Command::Config(id,value)=>match session.set_config(&id,&value){
                        Ok(message)=>{send(peer,message)?;deadline=Some(Instant::now()+HANDSHAKE);}
                        Err(_)=>{accepted=false;}
                    },
                    Command::Attach(kind,path)=>{accepted=session.attach(kind,&path).is_ok();}
                    Command::Remove(index)=>{accepted=session.remove_attachment(index).is_ok();}
                    Command::Cancel=>match session.cancel(){
                        Ok(message)=>{send(peer,message)?;deadline=Some(Instant::now()+CANCEL);}
                        Err(_)=>{accepted=false;}
                    },
                }
                state.acknowledged=Some((id,accepted));
                state.error=if accepted{None}else{Some("Command not accepted in this session or exceeds its limits.".into())};
                sync(state,&session);publish(shared,state);
            }
            Err(TryRecvError::Disconnected)=>return Ok(()),
            Err(TryRecvError::Empty)=>{}
        }
        match peer.try_read().map_err(|e|format!("Agent transport ended: {e:?}"))?{
            Some(frame)=>{
                let message=strict_json(&frame).map_err(|_|"Invalid ACP JSON frame")?;
                if grant.is_some_and(|g|g.echoed(&message)){return Err("Agent echoed a private MCP credential; access revoked".into());}
                let before=session.phase();
                if let Some(reply)=session.receive(&message).map_err(|e|format!("Agent protocol rejected: {e:?}"))?{
                    send(peer,reply)?;
                }
                // Streaming may split a bearer across two frames. Check coalesced text
                // before publishing the new snapshot as well as each decoded message.
                if grant.is_some_and(|g|session.events().iter().any(|e|matches!(e,Event::Text(t) if g.echoed_text(t)))){
                    return Err("Agent echoed a private MCP credential; access revoked".into());
                }
                if before==Phase::Initializing&&session.phase()==Phase::CreatingSession{
                    let new=session.new_session_with_mcp(cwd,grant).map_err(|e|if e==super::Error::Unsupported{"Selected agent does not advertise ACP HTTP MCP support"}else{"Could not create ACP session"})?;
                    send(peer,new)?;deadline=Some(Instant::now()+HANDSHAKE);
                }
                if session.phase()==Phase::Ready{deadline=None;}
                sync(state,&session);publish(shared,state);
            }
            None=>thread::sleep(Duration::from_millis(10)),
        }
    }
}

#[cfg(test)]
mod snapshot_tests{
    use super::*;
    #[test]
    fn contended_snapshot_read_returns_previous_arc_and_recovers_final_state(){
        let initial=Arc::new(Snapshot{phase:Phase::Initializing,..Snapshot::default()});
        let shared=Mutex::new(initial.clone());
        let cache=RefCell::new(initial.clone());
        let mut writer=shared.lock().unwrap();
        *writer=Arc::new(Snapshot{phase:Phase::Ready,..Snapshot::default()});
        // Holding the lock on this same thread makes any blocking read deadlock.
        assert!(Arc::ptr_eq(&read_snapshot(&shared,&cache),&initial));
        drop(writer);
        let ready=read_snapshot(&shared,&cache);
        assert_eq!(ready.phase,Phase::Ready);
        assert!(Arc::ptr_eq(&ready,&read_snapshot(&shared,&cache)));
        publish(&shared,&Snapshot{phase:Phase::Failed,error:Some("fixture".into()),..Snapshot::default()});
        let final_state=read_snapshot(&shared,&cache);
        assert_eq!(final_state.phase,Phase::Failed);
        assert_eq!(final_state.error.as_deref(),Some("fixture"));
    }
}

#[cfg(all(test,windows))]
mod windows_tests{
    use super::*;
    fn wait(c:&Connection,check:impl Fn(&Snapshot)->bool)->Arc<Snapshot>{
        wait_within(c,Duration::from_secs(15),check)
    }
    fn wait_within(c:&Connection,budget:Duration,check:impl Fn(&Snapshot)->bool)->Arc<Snapshot>{
        let deadline=Instant::now()+budget;
        loop{
            let state=c.snapshot();
            assert_ne!(state.phase,Phase::Failed,"Windows fixture connection failed: {:?}",state.error);
            if check(&state){return state;}
            assert!(Instant::now()<deadline,"Windows fixture phase timeout: {:?}",state.phase);
            thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    #[ignore="requires Windows Python subprocess; run mcp-windows-test"]
    fn windows_chat_connection(){
        let tmp=tempfile::tempdir().unwrap();
        let script=tmp.path().join("peer.py");
        std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acp_chat_peer.py"),&script).unwrap();
        let python=PathBuf::from(std::env::var_os("FORGE_TEST_PYTHON").unwrap());
        assert!(executable_supported(&python));
        assert!(!executable_supported(&tmp.path().join("agent.cmd")));
        let mut c=Connection::start(Launch{executable:python,arguments:vec![script.to_str().unwrap().into()],directory:tmp.path().into()}).unwrap();
        wait_within(&c,FIXTURE_READY_BUDGET,|s|s.phase==Phase::Ready);
        c.submit(Command::Config("model".into(),"smart".into())).unwrap();
        wait(&c,|s|s.config_status==ConfigStatus::Confirmed);
        c.submit(Command::Prompt("first turn".into())).unwrap();
        wait(&c,|s|s.phase==Phase::Prompting&&s.turns.last().is_some_and(|t|!t.events.is_empty()));
        let first=wait(&c,|s|s.phase==Phase::Ready&&s.turns.len()==1);
        assert_eq!(first.turns[0].events,vec![Event::Text("First response".into()),
            Event::Tool{id:"streamed-tool".into(),title:"Inspect model".into(),status:super::super::ToolStatus::Completed},Event::Ended]);
        c.submit(Command::Prompt("second turn".into())).unwrap();
        wait(&c,|s|s.phase==Phase::Prompting&&s.turns.last().is_some_and(|t|t.events.contains(&Event::PermissionDenied)));
        c.submit(Command::Cancel).unwrap();
        let done=wait(&c,|s|s.phase==Phase::Ready&&s.turns.len()==2);
        assert_eq!(done.turns[1].events,vec![Event::Text("Second response".into()),Event::PermissionDenied,Event::Ended]);
        let deadline=Instant::now()+Duration::from_secs(5);
        while !script.with_extension("complete").is_file(){
            assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(10));
        }
        let pids:serde_json::Value=serde_json::from_slice(&std::fs::read(script.with_extension("launched")).unwrap()).unwrap();
        c.disconnect();
        wait(&c,|s|s.phase==Phase::Disconnected);
        let deadline=Instant::now()+Duration::from_secs(5);
        while !c.finished(){assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(10));}
        drop(c);
        for name in ["pid","helper"]{
            assert!(subc_jobobject::wait_for_process_exit(pids[name].as_u64().unwrap() as u32,Duration::from_secs(5)));
        }
        println!("Windows ACP chat verified: actual subprocess, model choice, two turns, stream, cancel and cleanup");
    }
}

#[cfg(test)]
mod directory_tests{
    use super::*;
    #[test]
    fn cwd_default_is_existing_application_directory_and_override_is_explicit(){
        let exe=std::env::current_exe().unwrap();
        let default=working_directory(std::path::Path::new("")).unwrap();
        assert_eq!(default.canonicalize().unwrap(),exe.parent().unwrap().canonicalize().unwrap());
        let tmp=tempfile::tempdir().unwrap();
        let explicit=working_directory(tmp.path()).unwrap();
        assert_eq!(explicit.canonicalize().unwrap(),tmp.path().canonicalize().unwrap());
        let missing=tmp.path().join("not-created");
        assert!(working_directory(&missing).is_err());
        assert!(!missing.exists());
        assert!(working_directory(std::path::Path::new("relative")).is_err());
    }
}
