//! Source document state shared by GUI and remote command execution.
use crate::{document_io, mcp::MAX_SOURCE};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Document {
    source: String,
    model_name:Option<String>,
    saved: String,
    path: Option<PathBuf>,
    revision: u64,
    ai_origin:bool,
}

impl Document {
    pub(crate) fn model_name(&self)->Option<&str>{self.model_name.as_deref()}
    pub(crate) fn set_model_name(&mut self,name:String){self.model_name=Some(name);}
    pub fn source(&self) -> &str { &self.source }
    pub fn path(&self) -> Option<&Path> { self.path.as_deref() }
    pub fn revision(&self) -> u64 { self.revision }
    pub fn dirty(&self) -> bool { self.source != self.saved }
    pub fn ai_origin(&self)->bool{self.ai_origin}
    pub fn mark_ai_origin(&mut self){self.ai_origin=true;}
    pub fn can_build(&self) -> bool {
        !self.ai_origin && !self.source.trim().is_empty() && self.source.len() <= MAX_SOURCE
    }
    pub fn snapshot(&self) -> Value {
        json!({"source":self.source,"revision":self.revision,"dirty":self.dirty()})
    }
    pub fn set_source(&mut self, source: &str, expected: u64, replace_dirty: bool) -> Result<(), String> {
        if expected != self.revision { return Err("Stale source revision".into()); }
        if self.dirty() && !replace_dirty { return Err("Unsaved source; explicit replacement required".into()); }
        if source.len() > MAX_SOURCE { return Err("Source exceeds 64 KiB".into()); }
        if self.source != source {
            self.source = source.to_owned();
            self.revision += 1;
        }
        Ok(())
    }
    pub fn open(&mut self, path: PathBuf) -> Result<(), String> {
        if self.dirty() { return Err("Unsaved source; save before opening".into()); }
        let source = document_io::read(&path)?;
        self.revision += 1;
        self.saved = source.clone();
        self.source = source;
        self.path = Some(path);
        Ok(())
    }
    pub fn save_as(&mut self, path: PathBuf, overwrite: bool) -> Result<(), String> {
        document_io::save(&path, &self.source, overwrite)?;
        self.saved.clone_from(&self.source);
        self.path = Some(path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revisions_dirty_and_limits() {
        let mut d = Document::default();
        assert!(!d.can_build());
        d.set_source("Box(1,2,3)", 0, false).unwrap();
        assert!(d.dirty() && d.can_build());
        assert!(d.set_source("other", 0, true).is_err());
        assert!(d.set_source("other", 1, false).is_err());
        assert!(d.set_source(&"x".repeat(MAX_SOURCE + 1), 1, true).is_err());
        assert_eq!(d.revision(), 1);
        assert_eq!(d.source(), "Box(1,2,3)");
    }
    #[test]
    fn failed_io_does_not_change_document() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("model.py");
        let mut d = Document::default();
        d.set_source("# café\r\n", 0, false).unwrap();
        assert!(d.open(path.clone()).is_err());
        d.save_as(path.clone(), false).unwrap();
        d.open(path.clone()).unwrap();
        assert_eq!(d.revision(), 2);
        d.set_source("new", 2, false).unwrap();
        assert!(d.save_as(path.clone(), false).is_err());
        assert!(d.dirty());
        assert_eq!(std::fs::read(path).unwrap(), "# café\r\n".as_bytes());
    }
}
