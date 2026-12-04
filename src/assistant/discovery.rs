//! Filesystem-only ACP adapter discovery, adapted from SolidCraft discover.rs (MIT).
//! Upstream: tangency-labs/solidcraft 30cb37341da7f449eaa1e6c42f7ba6585467d1c7.
//! Copyright (c) 2026 SolidCraft contributors. See LICENSES/solidcraft-MIT.txt.
//! No process, version probes, login inspection or credential access.
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const MAX_DIRS: usize = 128;
#[cfg(any(windows,test))]
mod npm;

struct Known {
    id: &'static str,
    name: &'static str,
    programs: &'static [&'static str],
    args: &'static [&'static str],
    install: &'static str,
}

// Initial candidates from upstream. Discovery does not imply compatibility.
const KNOWN: &[Known] = &[
    Known { id: "claude", name: "Claude Code", programs: &["claude-agent-acp", "claude-code-acp"], args: &[], install: "npm install -g @agentclientprotocol/claude-agent-acp" },
    Known { id: "codex", name: "Codex", programs: &["codex-acp"], args: &[], install: "npm install -g @agentclientprotocol/codex-acp" },
    Known { id: "opencode", name: "OpenCode", programs: &["opencode"], args: &["acp"], install: "npm install -g opencode-ai" },
    Known { id: "copilot", name: "GitHub Copilot CLI", programs: &["copilot"], args: &["--acp"], install: "npm install -g @github/copilot" },
];

/// Local discovery data. Never serialize executable paths or arguments in control state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: &'static str,
    pub name: &'static str,
    pub found: bool,
    pub executable: Option<PathBuf>,
    pub args: Vec<String>,
    pub install: &'static str,
}

/// Run only on an explicit local request, off the window thread.
pub fn scan() -> Vec<Candidate> {
    let dirs = search_dirs_in(&|name| std::env::var_os(name), cfg!(windows));
    detect_in(&dirs)
}

fn search_dirs_in(var: &dyn Fn(&str) -> Option<OsString>, windows: bool) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = var("PATH").map(|p| std::env::split_paths(&p).take(MAX_DIRS).collect()).unwrap_or_default();
    if let Some(prefix) = var("NPM_CONFIG_PREFIX").map(PathBuf::from) {
        dirs.push(if windows { prefix } else { prefix.join("bin") });
    }
    if let Some(home) = var(if windows { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).filter(|p| p.is_absolute()) {
        for dir in [".local/bin", ".npm-global/bin", ".npm-packages/bin", ".volta/bin", ".bun/bin", ".cargo/bin", "bin"] {
            dirs.push(home.join(dir));
        }
    }
    if windows {
        if let Some(appdata) = var("APPDATA") { dirs.push(PathBuf::from(appdata).join("npm")); }
        for name in ["ProgramFiles", "ProgramFiles(x86)"] {
            dirs.extend(var(name).map(|p| PathBuf::from(p).join("nodejs")));
        }
        dirs.extend(var("NVM_SYMLINK").map(PathBuf::from));
    } else {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/home/linuxbrew/.linuxbrew/bin", "/usr/bin"] {
            dirs.push(PathBuf::from(dir));
        }
    }
    // No current-directory lookup, recursive nvm scan, network paths or unbounded list.
    let mut seen = HashSet::new();
    dirs.retain(|d| d.is_absolute() && local_directory(d) && seen.insert(d.clone()));
    dirs.truncate(MAX_DIRS);
    dirs
}

fn local_directory(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
    }
    #[cfg(not(windows))]
    { let _ = path; true }
}

fn detect_in(dirs: &[PathBuf]) -> Vec<Candidate> {
    KNOWN.iter().map(|k| {
        let executable=k.programs.iter().find_map(|program| find_in(program, dirs));
        let args=k.args.iter().map(|a|(*a).to_owned()).collect::<Vec<_>>();
        #[cfg(windows)]
        let (executable,args)=match executable.as_ref().and_then(|path|npm::resolve(k.id,path,dirs)){
            Some((node,script))=>{
                let mut launch_args=vec![script];
                launch_args.extend(args);
                (Some(node),launch_args)
            }
            None=>(executable,args),
        };
        Candidate { id:k.id,name:k.name,found:executable.is_some(),executable,args,install:k.install }
    }).collect()
}

fn find_in(program: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let names = names_for(program, cfg!(windows));
    dirs.iter().take(MAX_DIRS).filter(|d| d.is_absolute() && local_directory(d))
        .flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| candidate_file(p))
}

fn names_for(program: &str, windows: bool) -> Vec<String> {
    if windows { [".exe", ".cmd", ".bat"].iter().map(|e| format!("{program}{e}")).collect() }
    else { vec![program.to_string()] }
}

fn candidate_file(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else { return false };
    if !meta.is_file() { return false; }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    { true }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_adapters_only_and_no_launch() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(if cfg!(windows) { "codex-acp.cmd" } else { "codex-acp" });
        std::fs::write(&path, "not a runnable program").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(!detect_in(&[temp.path().into()]).iter().any(|c| c.found));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let candidates = detect_in(&[temp.path().into()]);
        assert_eq!(candidates.iter().filter(|c| c.found).map(|c| c.id).collect::<Vec<_>>(), vec!["codex"]);
        assert!(!detect_in(&[PathBuf::from(".")]).iter().any(|c| c.found));
        assert_eq!(names_for("codex-acp", true), vec!["codex-acp.exe", "codex-acp.cmd", "codex-acp.bat"]);
    }

    #[test]
    fn search_dirs_are_absolute_bounded_and_unique() {
        let temp = tempfile::tempdir().unwrap();
        let path = std::env::join_paths([PathBuf::from("."), temp.path().into(), temp.path().into()]).unwrap();
        let dirs = search_dirs_in(&|name| match name { "PATH" => Some(path.clone()), _ => None }, cfg!(windows));
        assert!(dirs.iter().all(|d| d.is_absolute()));
        assert!(dirs.len() <= MAX_DIRS);
        assert_eq!(dirs.iter().filter(|d| d.as_path() == temp.path()).count(), 1);
    }
}

#[cfg(all(test,windows,feature="incoming-mcp"))]
mod windows_tests{
    use super::*;
    use crate::assistant::{Phase,Event,connection::{Command,Connection,Launch,Snapshot,FIXTURE_READY_BUDGET}};
    use std::{thread,time::{Duration,Instant}};
    fn wait(c:&Connection,check:impl Fn(&Snapshot)->bool){
        wait_within(c,Duration::from_secs(15),check)
    }
    fn wait_within(c:&Connection,budget:Duration,check:impl Fn(&Snapshot)->bool){
        let deadline=Instant::now()+budget;
        loop{
            let state=c.snapshot();
            assert_ne!(state.phase,Phase::Failed,"Node ACP fixture failed: {:?}",state.error);
            if check(&state){return;}
            assert!(Instant::now()<deadline,"Node fixture timeout: {:?}",state.phase);
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    #[ignore="requires Windows Node executable; run mcp-windows-test"]
    fn windows_npm_adapter_launch(){
        let dir=tempfile::tempdir().unwrap();
        let prefix=dir.path().join("npm with spaces");
        let package=prefix.join("node_modules/@agentclientprotocol/codex-acp");
        std::fs::create_dir_all(package.join("dist")).unwrap();
        std::fs::write(prefix.join("codex-acp.cmd"),"@echo off\r\nexit /b 91\r\n").unwrap();
        std::fs::write(package.join("package.json"),r#"{"name":"@agentclientprotocol/codex-acp","bin":{"codex-acp":"dist/index.js"}}"#).unwrap();
        std::fs::write(package.join("dist/index.js"),include_str!("../../tests/fixtures/acp_node_peer.js")).unwrap();
        let mut dirs=vec![prefix.clone()];
        dirs.extend(search_dirs_in(&|name|std::env::var_os(name),true));
        let candidate=detect_in(&dirs).into_iter().find(|c|c.id=="codex").unwrap();
        let executable=candidate.executable.unwrap();
        assert!(executable.file_name().unwrap().to_string_lossy().eq_ignore_ascii_case("node.exe"));
        assert_eq!(candidate.args.len(),1);
        assert!(Path::new(&candidate.args[0]).is_absolute());
        let mut c=Connection::start(Launch{executable,arguments:candidate.args,directory:dir.path().into()}).unwrap();
        wait_within(&c,FIXTURE_READY_BUDGET,|s|s.phase==Phase::Ready);
        c.submit(Command::Prompt("node fixture".into())).unwrap();
        wait(&c,|s|s.phase==Phase::Ready&&s.turns.len()==1);
        assert_eq!(c.snapshot().turns[0].events,vec![Event::Text("Node adapter works".into()),Event::Ended]);
        c.disconnect();
        wait(&c,|s|s.phase==Phase::Disconnected);
        let deadline=Instant::now()+Duration::from_secs(5);
        while !c.finished(){assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(10));}
        println!("Windows ACP npm adapter verified: discovered Node executable and absolute script argument");
    }
}
