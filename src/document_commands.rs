//! In-memory document commands shared by the presentation/control dispatch.
//! The caller owns authorization, UI enablement and presentation side effects.
use crate::{commands::Command,workspace::Workspace};
use serde_json::{Value,json};

/// Validate and apply a document edit without UI, runtime, file IO or CAD.
/// Existing workspace semantics remain authoritative.
pub fn apply(document: &mut Workspace, command: Command, params: &Value) -> Result<Value, String> {
    command.validate(params)?;
    match command {
        Command::New => document.new_tab()?,
        Command::SelectTab => document.select(params["id"].as_u64().ok_or("Missing tab ID")?)?,
        Command::CloseTab => document.close(params["id"].as_u64().ok_or("Missing tab ID")?)?,
        Command::SetSource => {
            let source = params["source"].as_str().ok_or("Missing source")?;
            let revision = params["expected_revision"].as_u64().ok_or("Missing source revision")?;
            document.set_source(source, revision, params["replace_dirty"] == true)?;
            return Ok(json!({"revision":document.revision(),"dirty":document.dirty()}));
        }
        _ => return Err("Not an in-memory document edit".into()),
    }
    Ok(document.tab_list())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_commands_preserve_revision_and_dirty_guards() {
        let mut document = Workspace::default();
        let set = |revision, replace_dirty| json!({"source":"from forge import Box\n","expected_revision":revision,"replace_dirty":replace_dirty});
        assert_eq!(apply(&mut document,Command::SetSource,&set(0,false)).unwrap(),json!({"revision":1,"dirty":true}));
        let before = document.snapshot();
        assert!(apply(&mut document,Command::SetSource,&set(0,true)).is_err());
        assert!(apply(&mut document,Command::SetSource,&set(1,false)).is_err());
        assert!(apply(&mut document,Command::SetSource,&json!({"source":"missing revision"})).is_err());
        assert_eq!(document.snapshot(),before);
        assert_eq!(document.source(),"from forge import Box\n");
    }

    #[test]
    fn tab_commands_do_not_discard_dirty_source_or_mutate_on_error() {
        let mut document = Workspace::default();
        document.set_source("first",0,false).unwrap();
        let first = document.active_id();
        let tabs = apply(&mut document,Command::New,&json!({})).unwrap();
        let second = document.active_id();
        assert_ne!(first,second);
        assert_eq!(tabs,document.tab_list());
        let before = document.snapshot();
        assert!(apply(&mut document,Command::CloseTab,&json!({"id":first})).is_err());
        assert!(apply(&mut document,Command::SelectTab,&json!({"id":999})).is_err());
        assert!(apply(&mut document,Command::New,&json!({"unexpected":true})).is_err());
        assert!(apply(&mut document,Command::Build,&json!({})).is_err());
        assert_eq!(document.snapshot(),before);
        assert_eq!(document.tab_list(),tabs);
        let selected = apply(&mut document,Command::SelectTab,&json!({"id":first})).unwrap();
        assert_eq!(selected["active"],first);
        assert_eq!(document.source(),"first");
        let closed = apply(&mut document,Command::CloseTab,&json!({"id":second})).unwrap();
        assert_eq!(closed["tabs"].as_array().unwrap().len(),1);
        assert_eq!(document.source(),"first");
    }
}
