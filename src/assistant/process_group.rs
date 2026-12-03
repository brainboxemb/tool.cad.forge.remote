//! Linux process-group feasibility for a fixed test fixture, not an agent launcher.
//! Inspired by SolidCraft agent_chat/process.rs (MIT, see LICENSES/solidcraft-MIT.txt).
//! Keep the group leader unreaped until after the final group signal to reserve
//! its identity. Group cleanup is not a security sandbox: a helper can escape.
use nix::{errno::Errno, sys::signal::{killpg, Signal}, unistd::Pid};
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const GRACE: Duration = Duration::from_millis(100);
const DEADLINE: Duration = Duration::from_secs(3);

struct Group {
    child: Child,
    final_signal_sent: bool,
    reaped: bool,
}

impl Group {
    fn spawn(mut command: Command) -> std::io::Result<Self> {
        command.process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let child = command.spawn()?;
        Ok(Self { child, final_signal_sent: false, reaped: false })
    }

    fn signal(&self, signal: Signal) -> Result<(), Errno> {
        // Only address the group created by our own still-unreaped child.
        let pid = i32::try_from(self.child.id()).map_err(|_| Errno::EINVAL)?;
        if pid <= 1 || self.reaped || self.final_signal_sent { return Err(Errno::EINVAL); }
        match killpg(Pid::from_raw(pid), signal) {
            Ok(()) | Err(Errno::ESRCH) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn stop(&mut self) -> Result<(), String> {
        if self.reaped { return Ok(()); }
        self.child.stdin.take();
        if !self.final_signal_sent {
            // Do not call try_wait or wait here: even an exited leader must
            // remain unreaped while we signal possible surviving group members.
            let term = self.signal(Signal::SIGTERM);
            thread::sleep(GRACE);
            let kill = self.signal(Signal::SIGKILL);
            self.final_signal_sent = true;
            if term.is_err() || kill.is_err() {
                let _ = self.child.kill();
                return Err("group signal failed".into());
            }
        }
        let deadline = Instant::now() + DEADLINE;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => { self.reaped = true; return Ok(()); }
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                Ok(None) => return Err("child reap deadline".into()),
                Err(error) => return Err(format!("child reap failed: {error}")),
            }
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) { let _ = self.stop(); }
}

/// Linux proc stat identity: starttime (field 22) plus process state.
/// A zombie is not executing. A reused PID is a different process.
fn identity(pid: u32) -> Option<(String, String)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields = stat.rsplit_once(") ")?.1.split_whitespace().collect::<Vec<_>>();
    Some((fields.get(19)?.to_string(), fields.first()?.to_string()))
}

#[test]
#[ignore = "requires Python stdio fixture; run the stub action"]
fn bounded_assistant_process_group() {
    let python = std::env::var("FORGE_TEST_PYTHON").expect("stub action supplies Python");
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acp_tree_peer.py");
    for scenario in ["normal", "leader-exits", "ignore-term"] {
        let mut command = crate::process::quiet_command(&python);
        command.arg("-u").arg(&script).arg(scenario);
        let mut group = Group::spawn(command).unwrap();
        let stdout = group.child.stdout.take().unwrap();
        let (info_tx, info_rx) = mpsc::sync_channel(1);
        let (eof_tx, eof_rx) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut bytes = Vec::new();
            let result = (&mut reader).take(256).read_until(b'\n', &mut bytes);
            if result.is_ok() && bytes.last() == Some(&b'\n') {
                let _ = info_tx.send(bytes);
            }
            // The helper inherits this pipe. EOF must follow group cleanup.
            let mut scratch = [0; 256];
            loop {
                match reader.read(&mut scratch) {
                    Ok(0) => { let _ = eof_tx.send(true); break; }
                    Ok(_) => { let _ = eof_tx.send(false); break; }
                    Err(_) => { let _ = eof_tx.send(false); break; }
                }
            }
        });
        let info = info_rx.recv_timeout(DEADLINE).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&info).unwrap();
        let helper = u32::try_from(v["helper"].as_u64().unwrap()).unwrap();
        assert_eq!(v["group"].as_u64(), Some(u64::from(group.child.id())));
        let (start, state) = identity(helper).expect("live helper identity");
        assert_ne!(state, "Z");
        assert_ne!(state, "X");
        if scenario == "leader-exits" {
            // Observe exit without reaping; group identity must stay reserved.
            let deadline = Instant::now() + DEADLINE;
            while identity(group.child.id()).is_some_and(|(_, state)| state != "Z") {
                assert!(Instant::now() < deadline, "leader did not exit");
                thread::sleep(Duration::from_millis(10));
            }
            assert!(identity(group.child.id()).is_some_and(|(_, state)| state == "Z"));
        }
        group.stop().unwrap();
        assert!(group.reaped);
        assert!(eof_rx.recv_timeout(DEADLINE).unwrap(), "{scenario} pipe EOF");
        worker.join().unwrap();
        let deadline = Instant::now() + DEADLINE;
        while identity(helper).is_some_and(|(current, state)| current == start && state != "Z" && state != "X") {
            assert!(Instant::now() < deadline, "{scenario} live helper after stop");
            thread::sleep(Duration::from_millis(10));
        }
        println!("ACP group cleanup verified: {scenario}");
    }
}
