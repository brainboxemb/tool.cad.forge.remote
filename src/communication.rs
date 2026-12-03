//! Bounded diagnostic metadata; no request/response payloads or credentials.
use serde_json::{Value,json};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const LIMIT: usize = 200;
const LINE_LIMIT: usize = 240;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Link {
    pub scope: &'static str,
    pub session: u64,
}

#[derive(Clone,Copy,Debug)]
pub enum RpcEvent {
    Attempt,
    Result { failed: bool, duration_ms: u64 },
    Unknown { duration_ms: u64 },
}

#[derive(Clone,Debug)]
pub struct Row {
    pub elapsed_ms: u64,
    pub link: Option<Link>,
    pub id: Option<u64>,
    pub direction: &'static str,
    pub operation: String,
    pub status: &'static str,
    pub duration_ms: Option<u64>,
    line: String,
}

#[derive(Clone,Default)]
pub struct Snapshot {
    pub rows: VecDeque<Row>,
    pub dropped: u64,
}

impl Snapshot {
    pub fn text(&self) -> String {
        self.rows.iter().map(|r|r.line.as_str()).collect::<Vec<_>>().join("\n")
    }

    pub fn as_json(&self) -> Value {
        json!({"dropped":self.dropped,"rows":self.rows.iter().map(|r|json!({
            "elapsed_ms":r.elapsed_ms,"scope":r.link.map(|l|l.scope),"session":r.link.map(|l|l.session),
            "id":r.id,"direction":r.direction,"operation":r.operation,"status":r.status,
            "duration_ms":r.duration_ms
        })).collect::<Vec<_>>()})
    }
}

/// Nonblocking best-effort live snapshot. The final bounded ring is authoritative.
#[derive(Clone, Default)]
pub struct LiveTrace(Arc<Mutex<Snapshot>>);

impl LiveTrace {
    pub fn snapshot(&self) -> Option<String> { self.0.try_lock().ok().map(|v|v.text()) }
    pub fn rows_snapshot(&self) -> Option<Snapshot> { self.0.try_lock().ok().map(|v|v.clone()) }
}

struct Trace {
    started: Instant,
    next_session: u64,
    snapshot: Snapshot,
    live: Option<LiveTrace>,
    stream: Option<fn(&Row)>,
}

thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub fn begin() { begin_with(None,None); }
pub fn begin_live(live: LiveTrace) { begin_with(Some(live),None); }
/// A child worker may forward bounded metadata to its parent on every row.
#[cfg(feature="native-runtime")]
pub(crate) fn begin_stream(stream:fn(&Row)){begin_with(None,Some(stream));}

/// Allocate a logical MCP connection identity within the current operation.
pub fn new_link(scope: &'static str) -> Link {
    TRACE.with(|trace| {
        let session=trace.borrow_mut().as_mut().map_or(0,|t|{
            t.next_session=t.next_session.saturating_add(1);t.next_session
        });
        Link{scope,session}
    })
}

pub fn record(message: &str) {
    let line=bounded(message);
    push(Row{elapsed_ms:0,link:None,id:None,direction:"Note",
        operation:line.clone(),status:"",duration_ms:None,line});
}

pub fn record_rpc(link: Link, id: u64, operation: &str, event: RpcEvent) {
    let operation=bounded(operation);
    let (direction,status,duration_ms,line)=match event{
        RpcEvent::Attempt=>("TX attempt","pending",None,format!("→ {operation}")),
        RpcEvent::Result{failed,duration_ms}=>{
            let status=if failed{"error"}else{"ok"};
            ("RX result",status,Some(duration_ms),format!("← {operation} — {status} ({duration_ms} ms)"))
        }
        // The wrapper cannot prove whether an error was a transport failure or
        // a JSON-RPC error response. Do not label it a captured inbound frame.
        RpcEvent::Unknown{duration_ms}=>("Outcome","error/unknown",Some(duration_ms),
            format!("← {operation} — error ({duration_ms} ms)")),
    };
    push(Row{elapsed_ms:0,link:Some(link),id:Some(id),direction,operation,status,
        duration_ms,line:line.chars().take(LINE_LIMIT).collect()});
}

pub fn finish_snapshot() -> Snapshot {
    TRACE.with(|trace|trace.borrow_mut().take().map(|t|t.snapshot).unwrap_or_default())
}

/// Legacy worker summary remains text-only until native child streaming is qualified.
pub fn finish() -> Vec<String> {
    finish_snapshot().rows.into_iter().map(|r|r.line).collect()
}

fn begin_with(live: Option<LiveTrace>,stream:Option<fn(&Row)>) {
    TRACE.with(|trace|*trace.borrow_mut()=Some(Trace{started:Instant::now(),
        next_session:0,snapshot:Snapshot::default(),live,stream}));
}

fn bounded(text:&str)->String {redact_stderr(text).chars().take(LINE_LIMIT).collect()}

fn push(mut row:Row) {
    TRACE.with(|trace| {
        if let Some(trace)=trace.borrow_mut().as_mut(){
            row.elapsed_ms=trace.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
            if trace.snapshot.rows.len()==LIMIT{
                trace.snapshot.rows.pop_front();
                trace.snapshot.dropped=trace.snapshot.dropped.saturating_add(1);
            }
            if let Some(stream)=trace.stream{stream(&row);}
            trace.snapshot.rows.push_back(row);
            if let Some(live)=&trace.live{
                if let Ok(mut snapshot)=live.0.try_lock(){snapshot.clone_from(&trace.snapshot);}
            }
        }
    });
}

/// Private child protocol contains metadata only. The parent assigns new link IDs.
#[cfg(feature="native-runtime")]
pub(crate) mod child_stream{
    use super::*;
    use serde::{Serialize,Deserialize};
    use std::{collections::HashMap,io::Write};
    pub const MAX_FRAME:u64=4096;
    pub const MAX_EVENTS:usize=100_000;

    #[derive(Debug,Serialize,Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Frame{
        version:u8,
        scope:Option<String>,
        session:Option<u64>,
        id:Option<u64>,
        direction:String,
        operation:String,
        status:String,
        duration_ms:Option<u64>,
    }

    pub fn write_row(row:&Row){
        let frame=Frame{version:1,scope:row.link.map(|l|l.scope.to_owned()),
            session:row.link.map(|l|l.session),id:row.id,direction:row.direction.into(),
            operation:row.operation.clone(),status:row.status.into(),duration_ms:row.duration_ms};
        let mut out=std::io::stderr().lock();
        // A broken pipe is detected by the parent deadline/process contract.
        if serde_json::to_writer(&mut out,&frame).is_ok(){
            let _=out.write_all(b"\n");
            let _=out.flush();
        }
    }

    #[derive(Default)]
    pub struct Import{
        links:HashMap<u64,Link>,
        count:usize,
    }
    impl Import{
        pub fn frame(&mut self,bytes:&[u8])->Result<(),String>{
            if bytes.len() as u64>MAX_FRAME||self.count>=MAX_EVENTS{
                return Err("Native trace limit exceeded".into());
            }
            let frame:Frame=serde_json::from_slice(bytes).map_err(|_|"Invalid native trace frame")?;
            self.count+=1;
            if frame.version!=1||frame.operation.chars().count()>LINE_LIMIT||
                frame.operation.contains(['\n','\r','\0']){
                return Err("Invalid native trace metadata".into());
            }
            match (frame.scope.as_deref(),frame.session,frame.id,frame.direction.as_str(),frame.status.as_str(),frame.duration_ms){
                (None,None,None,"Note","",None)=>record(&frame.operation),
                (Some("Staging"),Some(session),Some(id),direction,status,duration) if session>0&&session<=1024&&id>0=>{
                    let event=match (direction,status,duration){
                        ("TX attempt","pending",None)=>RpcEvent::Attempt,
                        ("RX result","ok",Some(duration_ms))=>RpcEvent::Result{failed:false,duration_ms},
                        ("RX result","error",Some(duration_ms))=>RpcEvent::Result{failed:true,duration_ms},
                        ("Outcome","error/unknown",Some(duration_ms))=>RpcEvent::Unknown{duration_ms},
                        _=>return Err("Invalid native trace event".into()),
                    };
                    let link=*self.links.entry(session).or_insert_with(||new_link("Staging"));
                    record_rpc(link,id,&frame.operation,event);
                }
                _=>return Err("Invalid native trace link".into()),
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests{
        use super::*;
        #[test]
        fn imports_staging_ids_without_colliding_with_parent_and_rejects_bad_metadata(){
            begin();
            let desktop=new_link("Desktop");
            record_rpc(desktop,1,"initialize",RpcEvent::Attempt);
            let mut import=Import::default();
            let mut frame=json!({"version":1,"scope":"Staging","session":1,"id":1,
                "direction":"TX attempt","operation":"tools/list","status":"pending","duration_ms":null});
            import.frame(&serde_json::to_vec(&frame).unwrap()).unwrap();
            frame["direction"]=json!("RX result");frame["status"]=json!("ok");frame["duration_ms"]=json!(7);
            import.frame(&serde_json::to_vec(&frame).unwrap()).unwrap();
            frame["scope"]=json!("Desktop");
            assert!(import.frame(&serde_json::to_vec(&frame).unwrap()).is_err());
            assert!(import.frame(b"not json").is_err());
            assert!(import.frame(&vec![b'x';MAX_FRAME as usize+1]).is_err());
            let snapshot=finish_snapshot();
            assert_eq!(snapshot.rows.len(),3);
            assert_eq!(snapshot.rows[0].link,Some(desktop));
            assert_ne!(snapshot.rows[1].link,Some(desktop));
            assert_eq!(snapshot.rows[1].link,snapshot.rows[2].link);
            assert_eq!(snapshot.rows[2].duration_ms,Some(7));
        }
    }
}

pub fn redact_stderr(text: &str) -> String {
    // SolidCraft control credentials are hex strings. Remove long hex runs, and
    // remove explicitly supplied credentials even if their format changes.
    let mut redacted = text.to_owned();
    for key in ["SOLIDCRAFT_CONTROL_TOKEN", "FORGE_REMOTE_CONTROL_TOKEN", "FORGE_REMOTE_MCP_TOKEN"] {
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
        let snapshot=live.rows_snapshot().unwrap();
        assert_eq!(snapshot.rows.len(),200);
        assert_eq!(snapshot.dropped,53);
        assert_eq!(finish().len(),200);
    }

    #[test]
    fn trace_is_bounded_and_scoped() {
        begin();
        for n in 0..250 { record(&format!("event {n}")); }
        let trace=finish();
        assert_eq!(trace.len(),200);
        assert_eq!(trace[0],"event 50");
        assert!(finish().is_empty());
    }

    #[test]
    fn request_ids_are_correlated_by_session_and_uncertain_outcomes_not_rx(){
        begin();
        let a=new_link("Desktop");let b=new_link("Desktop");
        assert_ne!(a,b);
        record_rpc(a,1,"initialize",RpcEvent::Attempt);
        record_rpc(a,1,"initialize",RpcEvent::Result{failed:false,duration_ms:2});
        record_rpc(b,1,"tools/list",RpcEvent::Attempt);
        record_rpc(b,1,"tools/list",RpcEvent::Unknown{duration_ms:10});
        let s=finish_snapshot();
        assert_eq!(s.rows[0].link,s.rows[1].link);
        assert_ne!(s.rows[0].link,s.rows[2].link);
        assert_eq!(s.rows[0].id,Some(1));
        assert_eq!(s.rows[1].direction,"RX result");
        assert_eq!(s.rows[3].direction,"Outcome");
        assert_eq!(s.rows[3].status,"error/unknown");
        assert!(s.text().contains("← initialize — ok (2 ms)"));
        assert_eq!(s.as_json()["rows"][2]["session"],2);
        assert!(s.rows.iter().zip(s.rows.iter().skip(1)).all(|(a,b)|a.elapsed_ms<=b.elapsed_ms));
    }

    #[test]
    fn stderr_preserves_reason_but_not_hex_credentials() {
        let secret="a".repeat(64);
        let text=redact_stderr(&format!("Authentication failed: token={secret}; port 27878"));
        assert!(!text.contains(&secret));
        assert!(text.contains("Authentication failed"));
        assert!(text.contains("port 27878"));
    }
}
