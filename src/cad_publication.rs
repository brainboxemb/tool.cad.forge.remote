//! Host-owned staged design publication. No Forge interpreter or guest dependency.
use crate::{execution::BuildOutput, mcp::{HostBuild, Session, Token}};
use serde_json::{Value, json};
use std::{io::Read, path::{Path, PathBuf}, sync::Arc};

pub(crate) const MAX_EDIT_SNAPSHOT: u64 = 16 * 1024 * 1024;

/// Observe, never mutate or activate, the exact previously bound native document.
pub(crate) fn refresh_parameters(cli:&str,port:u16,expected:&Token)->Result<crate::execution::ParameterRefresh,String>{
    let mut desktop=Session::desktop(cli,port,None,&["execute"])?;
    observe_parameters(&mut desktop,expected)
}

fn observe_parameters(desktop:&mut Session,expected:&Token)->Result<crate::execution::ParameterRefresh,String>{
    let before=desktop.native_token()?;
    if before.document_id!=expected.document_id{return Err("Active CAD document changed; reconnect before Run. No document modified.".into());}
    // Keep an observed backend binding when one was available at Connect.
    // These are host observations, never guest callbacks.
    let check_build=|desktop:&mut Session|->Result<Option<HostBuild>,String>{
        let Some(expected_build)=&expected.host_build else{return Ok(None);};
        let observed=desktop.app_build().ok_or("Desktop version unavailable during parameter refresh")?;
        if !verified_build_matches(&observed,expected,&expected_build.version){
            return Err("Desktop build changed during parameter refresh; reconnect.".into());
        }
        Ok(Some(observed))
    };
    check_build(desktop)?;
    let result=desktop.native_call("parameters.list",json!({"filter":"all"}))?;
    let observed_build=check_build(desktop)?;
    let mut after=desktop.native_token()?;
    if after.document_id!=before.document_id||after.revision!=before.revision{
        return Err("CAD document changed while reading parameters; reconnect. No document modified.".into());
    }
    let table=result["parameters"].clone();
    crate::parameters::table::Table::from_snapshot(&table)?;
    after.host_build=observed_build;
    Ok(crate::execution::ParameterRefresh{token:after,table})
}


pub(crate) fn publish_stage(cli: &str, port: u16, expected: &Token, stage: tempfile::TempDir,
                 workspace: &Path, output: &Path, result: Value, operation: &str)
                 -> Result<BuildOutput, String> {
    publish(cli,port,expected,stage,workspace,output,result,operation,None)
}

// The experimental named path uses the same desktop publisher, but only
// after an independently reopened private stage and owner authorization.
#[cfg(any(test,all(any(target_os="linux",windows),feature="wasm-staging")))]
pub(crate) fn publish_verified_stage(cli:&str,port:u16,expected:&Token,stage:tempfile::TempDir,
    workspace:&Path,output:&Path,result:Value,bytes:&[u8],version:&str,deadline:std::time::Instant,active:&dyn Fn()->bool)
    ->Result<BuildOutput,String>{
    publish(cli,port,expected,stage,workspace,output,result,"build",Some(Verification{bytes,version,deadline,active}))
}

struct Verification<'a>{bytes:&'a [u8],version:&'a str,deadline:std::time::Instant,active:&'a dyn Fn()->bool}

fn publish(cli:&str,port:u16,expected:&Token,stage:tempfile::TempDir,workspace:&Path,
    output:&Path,result:Value,operation:&str,verification:Option<Verification<'_>>)
    ->Result<BuildOutput,String>{
    publish_with_sessions(expected,stage,workspace,output,result,operation,verification,
        |root,required| Session::desktop(cli,port,root,required))
}

fn publish_with_sessions(expected:&Token,stage:tempfile::TempDir,workspace:&Path,
    output:&Path,result:Value,operation:&str,verification:Option<Verification<'_>>,
    mut connect:impl FnMut(Option<&Path>,&[&str])->Result<Session,String>)
    ->Result<BuildOutput,String>{
    // Capture before the desktop opens the file; never use a mutable path for a later edit.
    if verification.as_ref().is_some_and(|verified|!(verified.active)()){
        return Err("Staged publication authorization expired or was revoked".into());
    }
    let snapshot = if verification.is_none(){capture_snapshot(output)}else{None};
    let mut desktop = connect(Some(workspace), &["execute", "open", "documents"])?;
    // SolidCraft 0.57 confines both document.revision and version (ui.help)
    // to the active design. The publisher may open its own file in a new tab,
    // but cannot read metadata until that tab is active. Observe the existing
    // design and exact app build through the established trusted read route.
    // Never add the previous design directory to the publisher's grant.
    {
        let required:&[&str]=if verification.is_some(){&["execute","version"]}else{&["execute"]};
        let mut observer=connect(None,required)?;
        if let Some(verified)=&verification{
            let observed=observer.app_build().ok_or("Desktop version unavailable from observer before publication")?;
            if !verified_build_matches(&observed,expected,verified.version){
                return Err("Desktop build changed before publication".into());
            }
        }
        check_token(&mut observer,expected)?;
    }
    if let Some(verified)=&verification{
        if !verified_bytes_match(output,verified.bytes){
            return Err("Verified stage bytes changed before publication".into());
        }
        if std::time::Instant::now()>=verified.deadline||!(verified.active)(){
            return Err("Staged publication authorization expired or was revoked".into());
        }
    }
    // From here the desktop may have opened the file even if its reply is lost. Keep it.
    let _retained_directory = stage.keep();
    let path = output.to_str().ok_or("Non-UTF-8 generated design path")?;
    let opened = desktop.tool("open", json!({"path":path,"new_tab":true}))
        .map_err(|e| format!("Build staged at {path}, but desktop open failed or outcome is unknown: {e}"))?;
    // Publication already succeeded. An observation failure must not turn it into
    // a failed/retried build. Only retain a connection to a newly observed tab.
    let mut reply = json!({"mode":if verification.is_some(){"wasm"}else{"native"},"operation":operation,"design_path":path,"build":result,"desktop_open":opened});
    match desktop.native_token() {
        Ok(current) if current.document_id != expected.document_id && published_tab(&mut desktop, &current, path) => {
            let parameters = desktop.native_call("parameters.list", json!({"filter":"user"}));
            let table = desktop.native_call("parameters.list", json!({"filter":"all"}));
            // Measure only the exact published design, never a later active-document fallback.
            let measurement = if operation=="build"{desktop.native_call("inspect.measure",json!({})).ok()
                .and_then(|value|crate::forge_run::normalize_measurement(&value))}else{None};
            let observed_build = desktop.app_build();
            let build_matches = verification.as_ref().is_none_or(|verified|
                observed_build.as_ref().is_some_and(|observed|
                    verified_build_matches(observed,expected,verified.version)));
            let host_build = observed_build.map(|value| value.as_json());
            match desktop.native_token() {
                Ok(confirmed) if build_matches && confirmed.document_id == current.document_id && confirmed.revision == current.revision => {
                    reply["connection"] = json!({"document_id": confirmed.document_id,
                        "revision": confirmed.revision.parse::<u64>().expect("native revision is numeric"),
                        "host_build": host_build});
                    if let Ok(value) = table {
                        if crate::parameters::table::Table::from_snapshot(&value["parameters"]).is_ok() {
                            reply["parameter_table"] = value["parameters"].clone();
                        }
                    }
                    if let Some(value)=measurement{reply["geometry_measurement"]=value;}
                    match parameters {
                        Ok(value) if value["parameters"].is_array() => reply["parameters"] = value["parameters"].clone(),
                        Ok(_) => reply["parameter_warning"] = json!("Unexpected parameter response"),
                        Err(error) => reply["parameter_warning"] = json!(error),
                    }
                }
                _ => reply["connection_warning"] = json!("Desktop changed after publication; reconnect before next Run."),
            }
        }
        _ => reply["connection_warning"] = json!("Published design, but could not verify new active tab; reconnect."),
    }
    // Named WASM publication does not grant native parameter editing.
    let snapshot = if verification.is_none() && reply["connection"].is_object() && reply["parameters"].is_array() { snapshot } else { None };
    Ok(BuildOutput { result: reply, snapshot })
}

fn verified_build_matches(observed:&HostBuild,expected:&Token,version:&str)->bool{
    observed.version==version && expected.host_build.as_ref().is_some_and(|build|
        build.version==observed.version && build.commit==observed.commit)
}

fn verified_bytes_match(path:&Path,bytes:&[u8])->bool{
    capture_snapshot(path).as_deref()==Some(bytes)
}

fn capture_snapshot(path: &Path) -> Option<Arc<[u8]>> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_EDIT_SNAPSHOT + 1).read_to_end(&mut bytes).ok()?;
    (!bytes.is_empty() && bytes.len() as u64 <= MAX_EDIT_SNAPSHOT).then(||Arc::from(bytes))
}

// Bind the refreshed token to the exact staged file, not just any other active tab.
fn published_tab(session: &mut Session, token: &Token, path: &str) -> bool {
    let Ok(list) = session.native_call("document.list", json!({})) else { return false; };
    active_tab_matches(&list, token, path)
}

fn active_tab_matches(list: &Value, token: &Token, path: &str) -> bool {
    list["active_document_id"] == token.document_id &&
        list["documents"].as_array().is_some_and(|rows| rows.iter().any(|row|
            row["document_id"] == token.document_id && row["active"] == true &&
            row["path"].as_str().is_some_and(|reported| Path::new(reported) == Path::new(path))))
}

/// Resolve the existing directory itself, never a not-yet-created output file.
/// SolidCraft rejects DOS short names and Windows device namespaces in agent paths.
/// Canonicalize first (expands aliases), then express a local disk path in ordinary syntax.
/// This does not bypass SolidCraft's path authorization or add any other allowed directory.
pub(crate) fn canonical_workspace(path: &Path) -> Result<PathBuf, String> {
    let resolved = path.canonicalize().map_err(|e| format!("Cannot resolve staging workspace: {e}"))?;
    if !resolved.is_dir() {
        return Err("Staging workspace is not a directory.".into());
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let prefix = match resolved.components().next() {
            Some(Component::Prefix(prefix)) => prefix.kind(),
            _ => return Err("Staging workspace has no Windows drive.".into()),
        };
        match prefix {
            Prefix::VerbatimDisk(_) => {
                let text = resolved.to_str().ok_or("Non-UTF-8 workspace")?;
                let ordinary = text.strip_prefix(r"\\?\").ok_or("Invalid canonical drive path")?;
                return Ok(PathBuf::from(ordinary));
            }
            Prefix::Disk(_) => return Ok(resolved),
            _ => return Err("Native staging requires a local Windows drive.".into()),
        }
    }
    #[cfg(not(windows))]
    Ok(resolved)
}

pub(crate) fn check_token(session: &mut Session, expected: &Token) -> Result<(), String> {
    let actual = session.native_token()?;
    if !binding_matches(&actual, expected) {
        return Err("Desktop design changed; reconnect before building. No design replaced.".into());
    }
    Ok(())
}

fn binding_matches(actual: &Token, expected: &Token) -> bool {
    actual.document_id == expected.document_id && actual.revision == expected.revision
}

// Exercise the actual publisher through two deterministic stdio sessions.
// This is a control/permission regression, not evidence of CAD geometry.
#[cfg(test)]
pub(crate) fn qualify_publication(open:impl Fn(&str)->Session){
    let expected=Token{document_id:"stub-native".into(),revision:"7".into(),
        host_build:Some(HostBuild{version:"0.53.0-fixture".into(),commit:Some("fixture-commit".into())})};
    // The host observation is shared by Native and WASM, without Python.
    let mut observer=open("native-refresh-ok");
    let refreshed=observe_parameters(&mut observer,&expected).unwrap();
    assert_eq!(refreshed.token.document_id,expected.document_id);
    assert_eq!(refreshed.token.revision,"7");
    assert_eq!(refreshed.table,json!([]));
    let old=Token{revision:"6".into(),..expected.clone()};
    assert_eq!(observe_parameters(&mut open("native-refresh-ok"),&old).unwrap().token.revision,"7");
    assert!(observe_parameters(&mut open("native-refresh-stale"),&expected).is_err());
    assert!(observe_parameters(&mut open("native-refresh-invalid"),&expected).is_err());
    assert!(observe_parameters(&mut open("native-refresh-changed-build"),&expected).is_err());
    assert!(observe_parameters(&mut open("native-refresh-missing-version"),&expected).is_err());
    let foreign=Token{document_id:"foreign".into(),..expected.clone()};
    assert!(observe_parameters(&mut open("native-refresh-ok"),&foreign).is_err());

    for (scenario,observer,revision,bytes,active,error) in [
        ("native-publication-scoped","native-success","7",b"verified".as_slice(),true,None),
        ("native-publication-scoped","native-success","8",b"verified".as_slice(),true,Some("Desktop design changed")),
        ("native-publication-scoped","native-bad-version","7",b"verified".as_slice(),true,Some("Desktop version unavailable")),
        ("native-publication-scoped","native-success","7",b"changed".as_slice(),true,Some("Verified stage bytes changed")),
        ("native-publication-scoped","native-success","7",b"verified".as_slice(),false,Some("authorization expired")),
        ("native-publication-changed-build","native-success","7",b"verified".as_slice(),true,None),
    ] {
        let stage=tempfile::tempdir().unwrap();
        let workspace=stage.path().to_path_buf();
        let output=workspace.join("model.sc");
        std::fs::write(&output,b"verified").unwrap();
        let expected=Token{revision:revision.into(),..expected.clone()};
        let mut calls=0;
        let result=publish_with_sessions(&expected,stage,&workspace,&output,json!({}),"build",
            Some(Verification{bytes,version:"0.53.0-fixture",
                deadline:std::time::Instant::now()+std::time::Duration::from_secs(30),active:&||active}),
            |root,required|{
                calls+=1;
                if calls==1 {
                    assert_eq!(root,Some(workspace.as_path()));
                    assert_eq!(required,&["execute","open","documents"]);
                    Ok(open(scenario))
                }else{
                    assert_eq!(calls,2);
                    assert!(root.is_none());
                    assert_eq!(required,&["execute","version"]);
                    Ok(open(observer))
                }
            });
        if let Some(error)=error{
            assert!(result.err().expect("publication must fail").contains(error));
            assert!(!workspace.exists(),"denied stage must not be retained");
            assert_eq!(calls,if active{2}else{0});
        }else{
            let reply=result.expect("publication must succeed").result;
            assert_eq!(calls,2);
            assert_eq!(reply["desktop_open"]["opened"],true);
            if scenario=="native-publication-changed-build"{
                assert!(reply["connection"].is_null());
                assert!(reply["connection_warning"].is_string());
            }else{
                assert_eq!(reply["connection"]["document_id"],"stub-published");
                assert_eq!(reply["connection"]["host_build"]["commit"],"fixture-commit");
            }
            assert_eq!(std::fs::read(&output).unwrap(),b"verified");
            std::fs::remove_dir_all(&workspace).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_token_must_name_the_generated_file() {
        let token = Token { document_id: "new".into(), revision: "7".into(), host_build: None };
        let mut list = json!({"active_document_id":"new","documents":[
            {"document_id":"new","active":true,"path":"stage/model.sc"}
        ]});
        assert!(active_tab_matches(&list, &token, "stage/model.sc"));
        assert!(!active_tab_matches(&list, &token, "other/model.sc"));
        list["documents"][0]["active"] = json!(false);
        assert!(!active_tab_matches(&list, &token, "stage/model.sc"));
        list["documents"][0]["active"] = json!(true);
        list["documents"][0]["path"] = Value::Null;
        assert!(!active_tab_matches(&list, &token, "stage/model.sc"));
        list["active_document_id"] = json!("other");
        assert!(!active_tab_matches(&list, &token, "stage/model.sc"));
    }

    #[test]
    fn staging_workspace_resolves_existing_directory() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("Forge staging café");
        std::fs::create_dir(&nested).unwrap();
        let resolved = canonical_workspace(&nested.join("..").join("Forge staging café")).unwrap();
        assert!(resolved.is_absolute());
        assert_eq!(resolved.canonicalize().unwrap(), nested.canonicalize().unwrap());
        assert!(canonical_workspace(&nested.join("absent")).is_err());
        let file = nested.join("file");
        std::fs::write(&file, b"test").unwrap();
        assert!(canonical_workspace(&file).is_err());
        #[cfg(windows)]
        {
            assert!(matches!(resolved.components().next(), Some(std::path::Component::Prefix(p))
                if matches!(p.kind(), std::path::Prefix::Disk(_))));
            assert!(!resolved.to_string_lossy().starts_with(r"\\?\"));
        }
    }

    #[test]
    fn exact_binding_requires_document_and_revision() {
        let expected = Token { document_id:"original".into(), revision:"7".into(), host_build:None };
        let mut actual = expected.clone();
        assert!(binding_matches(&actual, &expected));
        actual.revision = "8".into();
        assert!(!binding_matches(&actual, &expected));
        actual.revision = expected.revision.clone();
        actual.document_id = "other".into();
        assert!(!binding_matches(&actual, &expected));
    }

    #[test]
    fn snapshot_is_bounded_and_independent_of_later_file_edits() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("model.sc");
        assert!(capture_snapshot(&path).is_none());
        std::fs::write(&path, b"").unwrap();
        assert!(capture_snapshot(&path).is_none());
        std::fs::write(&path, b"verified").unwrap();
        let captured = capture_snapshot(&path).unwrap();
        std::fs::write(&path, b"changed").unwrap();
        assert_eq!(&*captured, b"verified");
        assert!(!verified_bytes_match(&path,&captured));
        assert!(verified_bytes_match(&path,b"changed"));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_EDIT_SNAPSHOT + 1).unwrap();
        drop(file);
        assert!(capture_snapshot(&path).is_none());
    }
}
