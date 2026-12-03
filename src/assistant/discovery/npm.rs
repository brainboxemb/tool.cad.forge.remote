//! Resolve known npm bin metadata, never a batch file or arbitrary command.
use std::io::Read;
use std::path::{Path,PathBuf};
const MAX_MANIFEST:u64=64*1024;

pub(super) fn resolve(id:&str,shim:&Path,dirs:&[PathBuf])->Option<(PathBuf,String)>{
    let program=match id{"codex"=>"codex-acp","claude"=>"claude-agent-acp",_=>return None};
    if !shim.extension().and_then(|x|x.to_str()).is_some_and(|x|x.eq_ignore_ascii_case("cmd")||x.eq_ignore_ascii_case("bat")){return None;}
    let prefix=local_canonical(shim.parent()?)?;
    let package=local_canonical(&prefix.join("node_modules").join("@agentclientprotocol").join(program))?;
    if !package.is_dir()||!package.starts_with(&prefix){return None;}
    let manifest=local_canonical(&package.join("package.json"))?;
    if !manifest.is_file()||!manifest.starts_with(&package){return None;}
    let mut bytes=Vec::new();
    std::fs::File::open(manifest).ok()?.take(MAX_MANIFEST+1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64>MAX_MANIFEST{return None;}
    let value:serde_json::Value=serde_json::from_slice(&bytes).ok()?;
    if value["name"].as_str()!=Some(&format!("@agentclientprotocol/{program}"))||
        value["bin"][program].as_str()!=Some("dist/index.js"){return None;}
    let script=local_canonical(&package.join("dist").join("index.js"))?;
    if !script.is_file()||!script.starts_with(&package){return None;}
    let node=std::iter::once(prefix).chain(dirs.iter().take(super::MAX_DIRS).cloned())
        .filter_map(|dir|local_canonical(&dir.join("node.exe")))
        .find(|path|path.is_file()&&path.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case("exe")))?;
    Some((node,script.to_str()?.to_owned()))
}

fn local_canonical(path:&Path)->Option<PathBuf>{
    if !path.is_absolute(){return None;}
    #[cfg(windows)]
    if !local_drive(path){return None;}
    let resolved=path.canonicalize().ok()?;
    #[cfg(windows)]
    {
        if !local_drive(&resolved){return None;}
        if let Some(text)=resolved.to_str().and_then(|s|s.strip_prefix(r"\\?\")){
            return Some(PathBuf::from(text));
        }
    }
    Some(resolved)
}
#[cfg(windows)]
fn local_drive(path:&Path)->bool{
    use std::path::{Component,Prefix};
    matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]
    fn known_manifest_resolves_node_without_interpreting_shim(){
        let dir=tempfile::tempdir().unwrap();
        let prefix=dir.path().join("npm with spaces");
        let node_dir=dir.path().join("node with spaces");
        std::fs::create_dir_all(&node_dir).unwrap();
        for (id,program) in [("codex","codex-acp"),("claude","claude-agent-acp")]{
            let package=prefix.join("node_modules").join("@agentclientprotocol").join(program);
            std::fs::create_dir_all(package.join("dist")).unwrap();
            let shim=prefix.join(format!("{program}.cmd"));
            std::fs::write(&shim,"this is never executed").unwrap();
            let entry=package.join("dist/index.js");
            std::fs::write(&entry,"// fixture, not executed").unwrap();
            let manifest=package.join("package.json");
            let write_manifest=|name:&str,bin:&str|{
                std::fs::write(&manifest,json!({"name":name,"bin":{(program):bin}}).to_string()).unwrap();
            };
            let name=format!("@agentclientprotocol/{program}");
            write_manifest(&name,"dist/index.js");
            let node=node_dir.join("node.exe");
            let _=std::fs::remove_file(&node);
            assert!(resolve(id,&shim,std::slice::from_ref(&node_dir)).is_none());
            std::fs::write(&node,"fixture").unwrap();
            let resolved=resolve(id,&shim,std::slice::from_ref(&node_dir)).unwrap();
            assert_eq!(resolved.0,local_canonical(&node).unwrap());
            assert_eq!(Path::new(&resolved.1),local_canonical(&entry).unwrap());
            write_manifest("unexpected","dist/index.js");
            assert!(resolve(id,&shim,std::slice::from_ref(&node_dir)).is_none());
            write_manifest(&name,"../escape.js");
            assert!(resolve(id,&shim,std::slice::from_ref(&node_dir)).is_none());
            std::fs::write(&manifest,vec![b'x';MAX_MANIFEST as usize+1]).unwrap();
            assert!(resolve(id,&shim,std::slice::from_ref(&node_dir)).is_none());
            write_manifest(&name,"dist/index.js");
            #[cfg(unix)]
            {
                let outside=dir.path().join("outside.js");
                std::fs::write(&outside,"// outside").unwrap();
                std::fs::remove_file(&entry).unwrap();
                std::os::unix::fs::symlink(&outside,&entry).unwrap();
                assert!(resolve(id,&shim,std::slice::from_ref(&node_dir)).is_none());
            }
        }
        assert!(resolve("opencode",&prefix.join("opencode.cmd"),&[node_dir]).is_none());
    }
}
