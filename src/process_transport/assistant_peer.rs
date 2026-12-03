//! Scripted ACP peer only, inspired by SolidCraft's examples/acp_test_agent.rs.
//! Reuse the already qualified direct-child transport; no arbitrary process launch.
use super::{Failure, Limits, Peer, strict_rpc::strict_json};
use crate::assistant::{ConfigStatus, Event, Phase, Session, ToolStatus};
use serde_json::Value;
use std::time::{Duration, Instant};

struct Fixture {
    peer: Peer,
    session: Session,
}

impl Fixture {
    fn open(scenario: &str) -> Self {
        let python = std::env::var("FORGE_TEST_PYTHON").expect("stub action supplies Python");
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acp_peer.py");
        let mut command = crate::process::quiet_command(&python);
        command.arg("-u").arg(script).arg(scenario);
        let limits = Limits { requests: 8, frames: 12, total_in: 32768,
            total_out: 131072, call: Duration::from_secs(3), run: Duration::from_secs(10),
            ..Limits::default() };
        Self { peer: Peer::launch(command, limits).unwrap(), session: Session::default() }
    }

    fn send(&mut self, message: Value, deadline: Instant) -> Result<(), Failure> {
        let result = self.peer.send_frame(message.to_string().as_bytes(), deadline);
        result.map_err(|reason| self.peer.abort(reason))
    }

    fn receive(&mut self, deadline: Instant) -> Result<(), Failure> {
        let result = (|| {
            let frame = self.peer.read_frame(deadline)?;
            let message = strict_json(&frame)?;
            if let Some(reply) = self.session.receive(&message).map_err(|_| Failure::Protocol)? {
                self.peer.send_frame(reply.to_string().as_bytes(), deadline)?;
            }
            Ok(())
        })();
        result.map_err(|reason| self.peer.abort(reason))
    }

    fn initialize(&mut self, timeout: Duration) -> Result<(), Failure> {
        let deadline = self.deadline(timeout);
        let init = self.session.initialize("fixture").unwrap();
        self.send(init, deadline)?;
        self.receive(deadline)
    }

    fn deadline(&self, timeout: Duration) -> Instant {
        (Instant::now() + timeout).min(self.peer.started + self.peer.limits.run)
    }
}

pub(super) fn qualify() {
    let mut f = Fixture::open("stream");
    f.initialize(Duration::from_secs(3)).unwrap();
    let deadline = f.deadline(Duration::from_secs(3));
    let new = f.session.new_session("/fixture-only").unwrap();
    f.send(new, deadline).unwrap();
    f.receive(deadline).unwrap();
    assert_eq!(f.session.phase(), Phase::Ready);

    let prompt = f.session.prompt("fixed fixture").unwrap();
    f.send(prompt, deadline).unwrap();
    // The fixture will not finish the prompt until we explicitly cancel.
    f.receive(deadline).unwrap();
    assert_eq!(f.session.phase(), Phase::Prompting);
    assert_eq!(f.session.events(), &[Event::Text("Working".into())]);
    f.receive(deadline).unwrap();
    assert!(matches!(f.session.events().last(), Some(Event::Tool { status: ToolStatus::InProgress, .. })));
    f.receive(deadline).unwrap(); // permission denied reply
    assert_eq!(f.session.events().last(), Some(&Event::PermissionDenied));
    let cancel = f.session.cancel().unwrap();
    f.send(cancel, deadline).unwrap();
    f.receive(deadline).unwrap(); // late text during cancel, ignored
    f.receive(deadline).unwrap(); // final response
    assert_eq!(f.session.phase(), Phase::Ready);
    assert_eq!(f.session.events().last(), Some(&Event::Ended));
    assert!(!f.session.events().iter().any(|e| matches!(e, Event::Text(s) if s.contains("late"))));
    // One turn per fixture process. Never reuse an undrained stream.
    f.peer.finish().unwrap();
    assert!(f.peer.reaped && f.peer.joined);
    println!("ACP scripted peer verified: stream-before-completion, permission denied, cancel, cleanup");

    qualify_config();
    qualify_attachments();

    for (scenario, reason) in [
        ("duplicate", Failure::Protocol), ("wrong-id", Failure::Protocol),
        ("malformed", Failure::Protocol), ("oversize", Failure::FrameQuota),
        ("timeout", Failure::ReadTimeout),
    ] {
        let mut f = Fixture::open(scenario);
        let timeout = if scenario == "timeout" { Duration::from_millis(700) } else { Duration::from_secs(3) };
        assert_eq!(f.initialize(timeout), Err(reason), "{scenario}");
        assert!(f.peer.reaped && f.peer.joined, "{scenario} cleanup");
        println!("ACP scripted peer verified: {scenario}");
    }
    let mut fresh = Fixture::open("initialize-only");
    fresh.initialize(Duration::from_secs(3)).unwrap();
    assert_eq!(fresh.session.phase(), Phase::CreatingSession);
    fresh.peer.finish().unwrap();
    assert!(fresh.peer.reaped && fresh.peer.joined);
    println!("ACP scripted peer verified: independent recovery");
}

fn qualify_config() {
    let mut f=Fixture::open("config");
    f.initialize(Duration::from_secs(3)).unwrap();
    let deadline=f.deadline(Duration::from_secs(3));
    let new=f.session.new_session("/fixture-only").unwrap();
    f.send(new,deadline).unwrap();f.receive(deadline).unwrap();
    assert_eq!(f.session.config()[0].current_value,"fast");
    let change=f.session.set_config("model","smart").unwrap();
    f.send(change,deadline).unwrap();
    f.receive(deadline).unwrap(); // stale session notification
    f.receive(deadline).unwrap(); // same session notification, not acknowledgement
    assert_eq!(f.session.config_status(),ConfigStatus::Pending);
    assert_eq!(f.session.config()[0].current_value,"fast");
    f.receive(deadline).unwrap(); // rejected
    assert_eq!(f.session.config_status(),ConfigStatus::Rejected);
    assert_eq!(f.session.config()[0].current_value,"fast");
    let change=f.session.set_config("model","smart").unwrap();
    f.send(change,deadline).unwrap();f.receive(deadline).unwrap();
    assert_eq!(f.session.config_status(),ConfigStatus::Confirmed);
    assert_eq!(f.session.config()[0].current_value,"smart");
    assert_eq!(f.session.config()[1].current_value,"high");
    f.receive(deadline).unwrap(); // authoritative idle notification
    assert_eq!(f.session.config()[1].current_value,"medium");
    f.peer.finish().unwrap();assert!(f.peer.reaped&&f.peer.joined);
    println!("ACP scripted peer verified: model config confirmation, rejection and dependent choices");
}

fn qualify_attachments(){
    use crate::assistant::attachments::Kind;
    let mut f=Fixture::open("attachments");
    f.initialize(Duration::from_secs(3)).unwrap();
    let deadline=f.deadline(Duration::from_secs(3));
    let new=f.session.new_session("/fixture-only").unwrap();
    f.send(new,deadline).unwrap();f.receive(deadline).unwrap();
    let base=std::env::temp_dir();
    f.session.attach(Kind::File,&base.join("fixture drawing.pdf")).unwrap();
    f.session.attach(Kind::Folder,&base.join("fixture project")).unwrap();
    f.session.attach(Kind::File,&base.join("removed.txt")).unwrap();
    f.session.remove_attachment(2).unwrap();
    let prompt=f.session.prompt("").unwrap();
    f.send(prompt,deadline).unwrap();f.receive(deadline).unwrap();
    assert_eq!(f.session.phase(),Phase::Ready);
    assert!(f.session.attachments().is_empty());
    f.peer.finish().unwrap();assert!(f.peer.reaped&&f.peer.joined);
    println!("ACP scripted peer verified: explicitly attached file and folder references");
}
