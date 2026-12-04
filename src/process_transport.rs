//! Bounded newline-framed child transport, shared by ACP and the fixed staging tests.
//! Protocol semantics and permissions belong to the caller.
use std::io::{Read,Write};
use std::process::{Child,Command,Stdio};
use std::sync::{Arc,Mutex,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender,TryRecvError,RecvTimeoutError}};
use std::thread::{self,JoinHandle};
use std::time::{Duration,Instant};

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(crate) enum Failure{Launch,Quarantined,RequestQuota,FrameQuota,TotalQuota,FrameCount,
    InvalidFrame,Truncated,Eof,Queue,UnexpectedFrame,Read,Write,WriteTimeout,ReadTimeout,
    StderrQuota,Cleanup,ChildExit,Protocol,RemoteError}
type Latch=Arc<Mutex<Option<Failure>>>;
static QUARANTINED:AtomicBool=AtomicBool::new(false);

#[derive(Clone,Copy)]
pub(crate) struct Limits {
    pub(crate) request:usize, pub(crate) reply:usize, pub(crate) total_in:usize,pub(crate) total_out:usize,
    pub(crate) stderr:usize, pub(crate) requests:usize,pub(crate) frames:usize,
    pub(crate) call:Duration,pub(crate) run:Duration,pub(crate) cleanup:Duration,
}
impl Default for Limits {
    fn default()->Self {Self{request:4096,reply:65536,total_in:8192,total_out:131072,
        stderr:16384,requests:2,frames:4,call:Duration::from_secs(2),
        run:Duration::from_secs(8),cleanup:Duration::from_secs(2)}}
}

struct Decoder {
    pending:Vec<u8>, total:usize,count:usize,limits:Limits,
}
impl Decoder {
    fn new(limits:Limits)->Self{Self{pending:Vec::new(),total:0,count:0,limits}}
    fn feed(&mut self,chunk:&[u8],mut emit:impl FnMut(Vec<u8>)->Result<(),Failure>)->Result<(),Failure>{
        for &byte in chunk {
            self.total=self.total.checked_add(1).ok_or(Failure::TotalQuota)?;
            if self.total>self.limits.total_out{return Err(Failure::TotalQuota);}
            if byte==b'\n' {
                self.count+=1;
                if self.count>self.limits.frames{return Err(Failure::FrameCount);}
                let mut frame=std::mem::take(&mut self.pending);
                if frame.last()==Some(&b'\r'){frame.pop();}
                if frame.is_empty() || frame.contains(&b'\r') || std::str::from_utf8(&frame).is_err(){
                    return Err(Failure::InvalidFrame);
                }
                emit(frame)?;
            }else{
                if self.pending.len()>=self.limits.reply{return Err(Failure::FrameQuota);}
                self.pending.push(byte);
            }
        }
        Ok(())
    }
    fn eof(&self)->Result<(),Failure>{
        if self.pending.is_empty(){Ok(())}else{Err(Failure::Truncated)}
    }
}

struct WriteJob{bytes:Vec<u8>,done:SyncSender<Result<(),Failure>>}
pub(crate) struct Peer {
    child:Child,
    group:bool,
    #[cfg(all(windows,any(feature="incoming-mcp",feature="wasm-staging")))]
    job:Option<subc_jobobject::JobObject>,
    cleanup_ok:bool,
    writer:Option<SyncSender<WriteJob>>,
    replies:Receiver<Vec<u8>>,
    workers:Vec<JoinHandle<()>>,
    failure:Latch,limits:Limits,
    reader_stop:Arc<AtomicBool>,
    started:Instant,requests:usize,total_in:usize,
    reaped:bool,joined:bool,closed:bool,
}
impl Peer{
    #[cfg(test)]
    fn launch(command:Command,limits:Limits)->Result<Self,Failure>{
        Self::launch_inner(command,limits,false,false)
    }

    #[cfg(any(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")),all(any(target_os="linux",windows),feature="incoming-mcp")))]
    pub(crate) fn launch_group(command:Command,limits:Limits)->Result<Self,Failure>{
        Self::launch_group_inner(command,limits,false)
    }

    /// ACP streaming notifications may arrive in bursts. Preserve the same
    /// queue and frame quotas, but apply bounded, cancellation-aware backpressure.
    #[cfg(all(any(target_os="linux",windows),feature="incoming-mcp"))]
    pub(crate) fn launch_streaming(command:Command,limits:Limits)->Result<Self,Failure>{
        Self::launch_group_inner(command,limits,true)
    }

    #[cfg(any(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")),all(any(target_os="linux",windows),feature="incoming-mcp")))]
    fn launch_group_inner(mut command:Command,limits:Limits,streaming:bool)->Result<Self,Failure>{
        #[cfg(target_os="linux")]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        Self::launch_inner(command,limits,true,streaming)
    }

    fn launch_inner(mut command:Command,limits:Limits,group:bool,streaming:bool)->Result<Self,Failure>{
        if QUARANTINED.load(Ordering::Acquire){return Err(Failure::Quarantined);}
        let started=Instant::now();
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(all(windows,any(feature="incoming-mcp",feature="wasm-staging")))]
        let (mut child,job)=if group{
            let contained=subc_jobobject::spawn_contained(&mut command).map_err(|_|Failure::Launch)?;
            (contained.child,Some(contained.job))
        }else{(command.spawn().map_err(|_|Failure::Launch)?,None)};
        #[cfg(not(all(windows,any(feature="incoming-mcp",feature="wasm-staging"))))]
        let mut child=command.spawn().map_err(|_|Failure::Launch)?;
        // All three handles were explicitly piped. Any internal inconsistency is a
        // prototype failure, never a successful exchange.
        let mut input=child.stdin.take().expect("piped stdin");
        let mut output=child.stdout.take().expect("piped stdout");
        let mut errors=child.stderr.take().expect("piped stderr");
        let failure=Arc::new(Mutex::new(None));
        let (writer,jobs)=mpsc::sync_channel::<WriteJob>(1);
        let (frames,replies)=mpsc::sync_channel::<Vec<u8>>(if group {128} else {4});
        let w_latch=failure.clone();
        let write=thread::spawn(move||{
            while let Ok(job)=jobs.recv(){
                if current(&w_latch).is_some(){break;}
                let result=input.write_all(&job.bytes).and_then(|_|input.flush()).map_err(|_|Failure::Write);
                if let Err(reason)=result{latch(&w_latch,reason);}
                let _=job.done.send(result);
                if result.is_err(){break;}
            }
        });
        let r_latch=failure.clone();
        let reader_stop=Arc::new(AtomicBool::new(false));
        let stop=reader_stop.clone();
        let read=thread::spawn(move||{
            let mut decoder=Decoder::new(limits);
            let mut buf=[0u8;4096];
            loop{
                if streaming&&stop.load(Ordering::Acquire){break;}
                let result=match output.read(&mut buf){
                    Ok(0)=>{if let Err(reason)=decoder.eof(){latch(&r_latch,reason);}break;}
                    Ok(n)=>decoder.feed(&buf[..n],|frame|{
                        if streaming{
                            enqueue_stream(&frames,frame,&r_latch,&stop,(Instant::now()+limits.call).min(started+limits.run))
                        }else{frames.try_send(frame).map_err(|_|Failure::Queue)}
                    }),
                    Err(e) if e.kind()==std::io::ErrorKind::Interrupted=>continue,
                    Err(_)=>Err(Failure::Read),
                };
                if let Err(reason)=result{latch(&r_latch,reason);break;}
            }
        });
        let e_latch=failure.clone();
        let stderr=thread::spawn(move||{
            let mut total=0usize;
            let mut buf=[0u8;4096];
            loop{
                match errors.read(&mut buf){
                    Ok(0)=>break,
                    Ok(n)=>{total=total.saturating_add(n);if total>limits.stderr{latch(&e_latch,Failure::StderrQuota);break;}}
                    Err(e) if e.kind()==std::io::ErrorKind::Interrupted=>continue,
                    Err(_)=>{latch(&e_latch,Failure::Read);break;}
                }
            }
        });
        Ok(Self{child,group,cleanup_ok:true,
            #[cfg(all(windows,any(feature="incoming-mcp",feature="wasm-staging")))]
            job,
            writer:Some(writer),replies,workers:vec![write,read,stderr],
            failure,limits,reader_stop,started,requests:0,total_in:0,reaped:false,joined:false,closed:false})
    }

    pub(crate) fn exchange(&mut self,request:&[u8])->Result<Vec<u8>,Failure>{
        if let Some(reason)=current(&self.failure){self.shutdown(true);return Err(reason);}
        if self.closed{return Err(Failure::Cleanup);}
        let result=self.exchange_inner(request);
        if let Err(reason)=result{
            latch(&self.failure,reason);
            self.shutdown(true);
            return Err(current(&self.failure).unwrap_or(reason));
        }
        result
    }

    fn abort(&mut self, reason:Failure)->Failure{
        latch(&self.failure,reason);
        self.shutdown(true);
        current(&self.failure).unwrap_or(reason)
    }

    fn exchange_inner(&mut self,request:&[u8])->Result<Vec<u8>,Failure>{
        // One deadline for both the pipe write and the reply, including queueing.
        let deadline=(Instant::now()+self.limits.call).min(self.started+self.limits.run);
        match self.replies.try_recv(){
            Ok(_)=>return Err(Failure::UnexpectedFrame),
            Err(TryRecvError::Disconnected)=>return Err(Failure::Eof),
            Err(TryRecvError::Empty)=>{}
        }
        self.send_frame(request,deadline)?;
        self.read_frame(deadline)
    }

    // Shared by the fixed staging exchange and the test-only ACP streaming
    // driver. The latter admits multiple updates before a final response.
    pub(crate) fn send_frame(&mut self,request:&[u8],deadline:Instant)->Result<(),Failure>{
        if self.closed{return Err(Failure::Cleanup);}
        if let Some(reason)=current(&self.failure){return Err(reason);}
        if Instant::now()>=deadline{return Err(Failure::WriteTimeout);}
        if request.is_empty()||request.len()>self.limits.request||self.requests>=self.limits.requests{
            return Err(Failure::RequestQuota);
        }
        if request.contains(&b'\n')||request.contains(&b'\r')||std::str::from_utf8(request).is_err(){
            return Err(Failure::InvalidFrame);
        }
        let bytes=request.len().checked_add(1).ok_or(Failure::RequestQuota)?;
        self.total_in=self.total_in.checked_add(bytes).ok_or(Failure::RequestQuota)?;
        if self.total_in>self.limits.total_in{return Err(Failure::RequestQuota);}
        let mut payload=request.to_vec();payload.push(b'\n');
        let (done,ack)=mpsc::sync_channel(1);
        self.requests+=1;
        self.writer.as_ref().ok_or(Failure::Write)?.try_send(WriteJob{bytes:payload,done})
            .map_err(|_|Failure::Write)?;
        recv_until(&ack,&self.failure,deadline,Failure::WriteTimeout,Failure::Write)??;
        Ok(())
    }

    #[cfg(all(any(target_os="linux",windows),feature="incoming-mcp"))]
    pub(crate) fn try_read(&mut self)->Result<Option<Vec<u8>>,Failure>{
        if self.closed{return Err(Failure::Cleanup);}
        if let Some(reason)=current(&self.failure){return Err(reason);}
        match self.replies.try_recv(){
            Ok(frame)=>Ok(Some(frame)),
            Err(TryRecvError::Empty)=>Ok(None),
            Err(TryRecvError::Disconnected)=>Err(Failure::Eof),
        }
    }

    pub(crate) fn read_frame(&mut self,deadline:Instant)->Result<Vec<u8>,Failure>{
        if self.closed{return Err(Failure::Cleanup);}
        let reply=recv_until(&self.replies,&self.failure,deadline,Failure::ReadTimeout,Failure::Eof)?;
        if let Some(reason)=current(&self.failure){return Err(reason);}
        Ok(reply)
    }

    fn finish(&mut self)->Result<(),Failure>{
        self.shutdown(current(&self.failure).is_some());
        // After the process is reaped and readers have joined, no late duplicate
        // can arrive. A completed raw exchange is not publication authorization.
        if self.replies.try_recv().is_ok(){latch(&self.failure,Failure::UnexpectedFrame);}
        match current(&self.failure){Some(reason)=>Err(reason),None=>Ok(())}
    }

    #[cfg(any(all(any(target_os="linux",windows),feature="incoming-mcp"),all(windows,feature="wasm-staging")))]
    pub(crate) fn close_group(&mut self)->Result<(),Failure>{
        self.shutdown(true);
        if self.reaped&&self.joined&&self.cleanup_ok{Ok(())}else{Err(Failure::Cleanup)}
    }

    fn shutdown(&mut self,force:bool){
        if self.closed{return;}
        self.closed=true;
        if force{self.reader_stop.store(true,Ordering::Release);}
        self.writer.take(); // close input after the current write exits
        let now=Instant::now();
        let deadline=now+self.limits.cleanup;
        let grace=if force{now}else{now+self.limits.cleanup/2};
        let mut killed=false;
        // Reserve the leader PID until the final group signal. Do not reap first:
        // a surviving descendant could still own our pipes. No sandbox claim.
        #[cfg(all(target_os="linux",any(test,feature="incoming-mcp",feature="wasm-staging")))]
        if self.group {
            use nix::{errno::Errno,sys::signal::{killpg,Signal},unistd::Pid};
            let pid=i32::try_from(self.child.id()).ok().filter(|p|*p>1);
            let signal=|sig|pid.is_some_and(|p|matches!(killpg(Pid::from_raw(p),sig),Ok(())|Err(Errno::ESRCH)));
            let term=signal(Signal::SIGTERM);
            thread::sleep(Duration::from_millis(100));
            let kill=signal(Signal::SIGKILL);
            if !term||!kill {self.cleanup_ok=false;latch(&self.failure,Failure::Cleanup);QUARANTINED.store(true,Ordering::Release);let _=self.child.kill();}
            killed=true;
        }
        #[cfg(all(windows,any(feature="incoming-mcp",feature="wasm-staging")))]
        if let Some(job)=self.job.as_ref(){
            if job.terminate().is_err(){self.cleanup_ok=false;}
            killed=true;
        }
        loop {
            match self.child.try_wait(){
                Ok(Some(status))=>{
                    self.reaped=true;
                    if !force&&!killed&&!status.success(){latch(&self.failure,Failure::ChildExit);}
                    break;
                }
                Err(_)=>{self.cleanup_ok=false;latch(&self.failure,Failure::Cleanup);break;}
                Ok(None)=>{}
            }
            if Instant::now()>=grace&&!killed{
                if !force{latch(&self.failure,Failure::Cleanup);}
                let _=self.child.kill();killed=true;
            }
            if Instant::now()>=deadline{break;}
            thread::sleep(Duration::from_millis(5));
        }
        #[cfg(all(windows,any(feature="incoming-mcp",feature="wasm-staging")))]
        if let Some(job)=self.job.as_ref(){
            loop{
                match job.process_count(){
                    Ok(0)=>break,
                    Ok(_) if Instant::now()<deadline=>thread::sleep(Duration::from_millis(5)),
                    _=>{self.cleanup_ok=false;break;}
                }
            }
        }
        #[cfg(all(windows,any(feature="incoming-mcp",feature="wasm-staging")))]
        self.job.take();
        while self.workers.iter().any(|w|!w.is_finished())&&Instant::now()<deadline{
            thread::sleep(Duration::from_millis(5));
        }
        self.joined=self.workers.iter().all(JoinHandle::is_finished);
        for worker in self.workers.drain(..){
            if worker.is_finished(){if worker.join().is_err(){self.joined=false;}}
            // Never join an unconfirmed worker on the deadline path.
        }
        if !self.reaped||!self.joined||!self.cleanup_ok{
            self.cleanup_ok=false;
            latch(&self.failure,Failure::Cleanup);
            QUARANTINED.store(true,Ordering::Release);
        }
    }
}
impl Drop for Peer{fn drop(&mut self){self.shutdown(true);}}

fn enqueue_stream(sender:&SyncSender<Vec<u8>>,mut frame:Vec<u8>,failure:&Latch,stop:&AtomicBool,deadline:Instant)->Result<(),Failure>{
    loop{
        // During forced shutdown, abandon the pending display frame so the
        // reader can join even if the owner no longer drains the queue.
        if stop.load(Ordering::Acquire){return Ok(());}
        if let Some(reason)=current(failure){return Err(reason);}
        if Instant::now()>=deadline{return Err(Failure::Queue);}
        match sender.try_send(frame){
            Ok(())=>return Ok(()),
            Err(mpsc::TrySendError::Full(value))=>{
                frame=value;
                thread::sleep(Duration::from_millis(1));
            }
            Err(mpsc::TrySendError::Disconnected(_))=>return Err(Failure::Queue),
        }
    }
}

fn latch(value:&Latch,reason:Failure){
    let mut slot=value.lock().expect("prototype latch");
    if slot.is_none(){*slot=Some(reason);}
}
fn current(value:&Latch)->Option<Failure>{*value.lock().expect("prototype latch")}
fn recv_until<T>(rx:&Receiver<T>,failure:&Latch,deadline:Instant,timeout:Failure,closed:Failure)->Result<T,Failure>{
    loop{
        if let Some(reason)=current(failure){return Err(reason);}
        let left=deadline.saturating_duration_since(Instant::now());
        if left.is_zero(){return Err(timeout);}
        match rx.recv_timeout(left.min(Duration::from_millis(10))){
            Ok(value)=>return current(failure).map_or(Ok(value),Err),
            Err(RecvTimeoutError::Disconnected)=>return Err(current(failure).unwrap_or(closed)),
            Err(RecvTimeoutError::Timeout)=>{}
        }
    }
}

#[cfg(test)]
pub(crate) fn qualify(){
    let python=std::env::var("FORGE_TEST_PYTHON").expect("stub action supplies Python");
    let script=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/staged_peer.py");
    let open=|scenario:&str,limits:Limits|{
        let mut command=crate::process::quiet_command(&python);
        command.arg("-u").arg(&script).arg(scenario);
        Peer::launch(command,limits).unwrap()
    };
    let mut good=open("success",Limits::default());
    assert_eq!(good.exchange(b"first").unwrap(),b"reply:first");
    assert_eq!(good.exchange(b"second").unwrap(),b"reply:second");
    good.finish().unwrap();
    assert!(good.reaped&&good.joined);
    println!("Bounded staging peer verified: two-request-clean-shutdown");
    for (name,reason,limits,request) in [
        ("blocked-stdin",Failure::WriteTimeout,Limits{request:1024*1024,total_in:1024*1024+1,call:Duration::from_millis(700),..Limits::default()},vec![b'x';1024*1024]),
        ("delayed",Failure::ReadTimeout,Limits{call:Duration::from_millis(500),..Limits::default()},b"ping".to_vec()),
        ("oversize",Failure::FrameQuota,Limits{reply:32,..Limits::default()},b"ping".to_vec()),
        ("truncated",Failure::Truncated,Limits::default(),b"ping".to_vec()),
        ("utf8",Failure::InvalidFrame,Limits::default(),b"ping".to_vec()),
        ("total",Failure::TotalQuota,Limits{reply:128,total_out:16,..Limits::default()},b"ping".to_vec()),
        ("stderr",Failure::StderrQuota,Limits{stderr:32,..Limits::default()},b"ping".to_vec()),
        ("exit",Failure::Eof,Limits::default(),b"ping".to_vec()),
    ]{
        let mut peer=open(name,limits);
        assert_eq!(peer.exchange(&request),Err(reason),"{name}");
        assert_eq!(peer.exchange(b"again"),Err(reason),"{name} must latch");
        assert!(peer.reaped&&peer.joined,"{name} cleanup");
        println!("Bounded staging peer verified: {name}");
    }
    // A reader may fail before the owner admits the first exchange.
    let mut early=open("early-oversize",Limits{reply:32,..Limits::default()});
    let until=Instant::now()+Duration::from_secs(2);
    while current(&early.failure).is_none()&&Instant::now()<until{thread::sleep(Duration::from_millis(5));}
    assert_eq!(current(&early.failure),Some(Failure::FrameQuota));
    assert_eq!(early.exchange(b"never-sent"),Err(Failure::FrameQuota));
    assert!(early.reaped&&early.joined);
    println!("Bounded staging peer verified: early-reader-failure");
    let mut duplicate=open("duplicate",Limits::default());
    assert_eq!(duplicate.exchange(b"ping").unwrap(),b"reply");
    assert_eq!(duplicate.finish(),Err(Failure::UnexpectedFrame));
    assert!(duplicate.reaped&&duplicate.joined);
    assert_eq!(duplicate.exchange(b"again"),Err(Failure::UnexpectedFrame));
    println!("Bounded staging peer verified: duplicate");
    let mut fresh=open("success",Limits::default());
    assert_eq!(fresh.exchange(b"fresh").unwrap(),b"reply:fresh");
    fresh.finish().unwrap();
    assert!(fresh.reaped&&fresh.joined);
    assert!(!QUARANTINED.load(Ordering::Acquire));
    println!("Bounded staging peer verified: fresh-recovery");
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn decoder_handles_split_crlf_and_multiple_frames(){
        let mut d=Decoder::new(Limits::default());
        let mut rows=Vec::new();
        d.feed(b"caf\xc3",|v|{rows.push(v);Ok(())}).unwrap();
        d.feed(b"\xa9\r",|v|{rows.push(v);Ok(())}).unwrap();
        d.feed(b"\nnext\n",|v|{rows.push(v);Ok(())}).unwrap();
        assert_eq!(rows,vec!["café".as_bytes().to_vec(),b"next".to_vec()]);
        assert_eq!(d.eof(),Ok(()));
    }
    #[test]
    fn decoder_rejects_bounds_before_unbounded_allocation(){
        let mut d=Decoder::new(Limits{reply:4,..Limits::default()});
        assert_eq!(d.feed(b"12345",|_|Ok(())),Err(Failure::FrameQuota));
        assert_eq!(d.pending.len(),4);
        let mut d=Decoder::new(Limits{total_out:3,..Limits::default()});
        assert_eq!(d.feed(b"x\ny\n",|_|Ok(())),Err(Failure::TotalQuota));
        let mut d=Decoder::new(Limits{frames:1,..Limits::default()});
        assert_eq!(d.feed(b"x\ny\n",|_|Ok(())),Err(Failure::FrameCount));
    }
    #[test]
    fn decoder_rejects_invalid_and_partial_frames(){
        for raw in [b"\n".as_slice(),b"\xff\n",b"a\rb\n"]{
            let mut d=Decoder::new(Limits::default());
            assert_eq!(d.feed(raw,|_|Ok(())),Err(Failure::InvalidFrame));
        }
        let mut d=Decoder::new(Limits::default());
        d.feed(b"partial",|_|Ok(())).unwrap();
        assert_eq!(d.eof(),Err(Failure::Truncated));
    }
}

pub(crate) mod strict_rpc;

#[cfg(test)]
pub(crate) fn qualify_rpc(){strict_rpc::qualify();}

#[cfg(test)]
mod assistant_peer;

#[cfg(test)]
pub(crate) fn qualify_assistant(){assistant_peer::qualify();}

#[cfg(all(test,windows,any(feature="incoming-mcp",feature="wasm-staging")))]
mod windows_tests{
    use super::*;
    #[test]
    #[ignore="requires Windows Python subprocess; run mcp-windows-test"]
    fn windows_job_tree_and_pipes(){
        let python=std::env::var("FORGE_TEST_PYTHON").expect("runner supplies Python");
        let script=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acp_windows_tree.py");
        for scenario in ["normal","leader-exits","blocked","oversize"]{
            let temp=tempfile::tempdir().unwrap();
            let marker=temp.path().join("helper.pid");
            let mut command=crate::process::quiet_command(&python);
            command.arg("-u").arg(&script).arg(scenario).arg(&marker);
            let limits=Limits{request:1024*1024,total_in:1024*1024+1,cleanup:Duration::from_secs(5),..Limits::default()};
            let mut peer=Peer::launch_group(command,limits).unwrap();
            let leader=peer.child.id();
            let deadline=Instant::now()+Duration::from_secs(10);
            let helper=loop{
                if let Ok(pid)=std::fs::read_to_string(&marker){
                    if let Ok(pid)=pid.trim().parse::<u32>(){break pid;}
                }
                assert!(Instant::now()<deadline,"helper did not start: {scenario}");
                thread::sleep(Duration::from_millis(10));
            };
            assert!(subc_jobobject::process_exists(helper));
            assert!(peer.job.as_ref().unwrap().process_count().unwrap()>=1);
            if scenario=="leader-exits"{
                while peer.child.try_wait().unwrap().is_none(){
                    assert!(Instant::now()<deadline,"leader did not exit");
                    thread::sleep(Duration::from_millis(10));
                }
                assert!(subc_jobobject::process_exists(helper));
            }
            if scenario=="blocked"{
                assert_eq!(peer.send_frame(&vec![b'x';1024*1024],Instant::now()+Duration::from_millis(700)),Err(Failure::WriteTimeout));
            }
            if scenario=="oversize"{
                while current(&peer.failure).is_none(){
                    assert!(Instant::now()<deadline,"missing oversized-frame failure");
                    thread::sleep(Duration::from_millis(10));
                }
                assert_eq!(current(&peer.failure),Some(Failure::FrameQuota));
            }
            peer.close_group().unwrap();
            assert!(peer.reaped&&peer.joined&&peer.job.is_none());
            drop(peer);
            assert!(subc_jobobject::wait_for_process_exit(helper,Duration::from_secs(5)));
            assert!(subc_jobobject::wait_for_process_exit(leader,Duration::from_secs(5)));
            println!("Windows ACP Job Object verified: {scenario}");
        }
        assert!(!QUARANTINED.load(Ordering::Acquire));
    }
}

#[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
pub(crate) mod solidcraft_stage;

#[cfg(test)]
mod stream_queue_tests{
    use super::*;
    #[test]
    fn bounded_stream_queue_drains_in_order_and_cancels(){
        let (tx,rx)=mpsc::sync_channel(1);
        let failure=Arc::new(Mutex::new(None));
        let stop=Arc::new(AtomicBool::new(false));
        tx.send(vec![1]).unwrap();
        let worker=thread::spawn({
            let failure=failure.clone();let stop=stop.clone();let tx=tx.clone();
            move||enqueue_stream(&tx,vec![2],&failure,&stop,Instant::now()+Duration::from_secs(2))
        });
        assert_eq!(rx.recv().unwrap(),vec![1]);
        assert_eq!(worker.join().unwrap(),Ok(()));
        assert_eq!(rx.recv().unwrap(),vec![2]);
        tx.send(vec![3]).unwrap();
        assert_eq!(enqueue_stream(&tx,vec![4],&failure,&stop,Instant::now()+Duration::from_millis(10)),Err(Failure::Queue));
        stop.store(true,Ordering::Release);
        assert_eq!(enqueue_stream(&tx,vec![4],&failure,&stop,Instant::now()+Duration::from_secs(1)),Ok(()));
        assert_eq!(rx.recv().unwrap(),vec![3]);
        assert!(rx.try_recv().is_err());
    }
}
