//! Independent source tabs with a workspace-wide active revision.
use crate::{document::Document,forge_model::{ForgeModel,ModelId,ModelSummary,Origin,validate_name}};
use serde_json::{Value,json};
use std::{path::{Path,PathBuf},collections::{BTreeMap,BTreeSet,HashSet}};

#[derive(Clone, PartialEq, Eq)]
pub struct Workspace {
    tabs: Vec<(u64,Document)>,
    active: usize,
    next_id: u64,
    revision: u64,
    ai_saved_paths:HashSet<PathBuf>,
}

impl Default for Workspace {
    fn default() -> Self {
        Self { tabs: vec![(1,Document::default())], active:0,next_id:2,revision:0,ai_saved_paths:HashSet::new() }
    }
}

impl Workspace {
    /// The model catalogue does not depend on the selected editor view.
    pub fn models(&self)->Vec<ModelSummary>{
        self.tabs.iter().map(|(id,doc)|summary(*id,doc)).collect()
    }
    pub fn model(&self,id:ModelId)->Option<ForgeModel>{
        let (_,doc)=self.tabs.iter().find(|(key,_)|*key==id.0)?;
        Some(snapshot(id.0,doc))
    }
    pub fn active_model(&self)->ForgeModel{snapshot(self.active_id(),self.current())}
    pub fn active_summary(&self)->ModelSummary{summary(self.active_id(),self.current())}

    /// In-memory creation; no tab selection, file I/O or implicit execution.
    /// Callers must enforce the session permission policy before invoking this operation.
    pub fn create_model(&mut self,name:&str,source:&str,origin:Origin)->Result<ModelId,String>{
        validate_name(name)?;
        let mut doc=Document::default();
        doc.set_model_name(name.to_owned());
        doc.set_source(source,0,false)?;
        if origin==Origin::Assistant{doc.mark_ai_origin();}
        self.append(doc).map(ModelId)
    }

    /// Update the exact model revision without changing editor selection.
    pub fn update_model(&mut self,id:ModelId,expected:u64,source:&str,origin:Origin)->Result<ForgeModel,String>{
        let (_,doc)=self.tabs.iter_mut().find(|(key,_)|*key==id.0).ok_or("Unknown model")?;
        let before=doc.revision();
        doc.set_source(source,expected,true)?;
        if doc.revision()!=before{
            if origin==Origin::Assistant{doc.mark_ai_origin();}
            self.revision+=1;
        }
        Ok(snapshot(id.0,doc))
    }

    /// Local project input only. Capture visible buffers and provenance; the shared
    /// Runtime resolves the actual dependencies. Never expose this via control/MCP.
    pub(crate) fn project_buffers(&self,root:&Path)->(BTreeMap<PathBuf,String>,BTreeSet<PathBuf>){
        let mut buffers=BTreeMap::new();
        let mut restricted=self.ai_saved_paths.iter().filter(|path|path.starts_with(root)).cloned().collect::<BTreeSet<_>>();
        for (_,doc) in &self.tabs{
            if let Some(path)=doc.path().filter(|path|path.starts_with(root)){
                buffers.insert(path.to_owned(),doc.source().to_owned());
                if doc.ai_origin(){restricted.insert(path.to_owned());}
            }
        }
        (buffers,restricted)
    }
    pub fn source(&self) -> &str { self.current().source() }
    pub fn path(&self) -> Option<&Path> { self.current().path() }
    pub fn revision(&self) -> u64 { self.revision }
    pub fn dirty(&self) -> bool { self.current().dirty() }
    pub fn can_build(&self) -> bool { self.current().can_build() }
    pub fn ai_origin(&self)->bool{self.current().ai_origin()}
    pub fn mark_ai_origin(&mut self){self.current_mut().mark_ai_origin();}
    pub fn untitled_dirty_tabs(&self)->Vec<u64>{
        self.tabs.iter().filter(|(_,doc)|doc.dirty()&&doc.path().is_none()).map(|(id,_)|*id).collect()
    }
    pub fn any_dirty(&self) -> bool { self.tabs.iter().any(|(_,d)| d.dirty()) }
    pub fn active_id(&self) -> u64 { self.tabs[self.active].0 }
    pub fn snapshot(&self) -> Value {
        json!({"source":self.source(),"revision":self.revision,"dirty":self.dirty()})
    }
    pub fn tab_list(&self) -> Value {
        json!({"active":self.active_id(),"tabs":self.tabs.iter().map(|(id,d)| json!({
            "id":id,"name":d.model_name().map(str::to_owned).or_else(||d.path().and_then(Path::file_name).map(|s|s.to_string_lossy().into_owned())).unwrap_or_else(||format!("Untitled-{id}.py")),
            "dirty":d.dirty()
        })).collect::<Vec<_>>()})
    }
    pub fn set_source(&mut self, source:&str, expected:u64, replace_dirty:bool) -> Result<(),String> {
        if expected != self.revision { return Err("Stale active source revision".into()); }
        let old = self.current().revision();
        self.current_mut().set_source(source,old,replace_dirty)?;
        if self.current().revision()!=old { self.revision+=1; }
        Ok(())
    }
    pub fn new_tab(&mut self) -> Result<(),String> { self.insert(Document::default()) }
    pub fn open(&mut self,path:PathBuf) -> Result<(),String> {
        let path=path.canonicalize().map_err(|e|format!("Open failed: {e}"))?;
        if let Some(index)=self.tabs.iter().position(|(_,d)|d.path()==Some(path.as_path())) {
            return self.select(self.tabs[index].0);
        }
        let ai_origin=self.ai_saved_paths.contains(&path);
        // Keep the existing identity/revision monotonic for the initial unnamed placeholder.
        if self.tabs.len()==1 && self.path().is_none() && self.source().is_empty() && !self.dirty()
            && self.current().model_name().is_none() && !self.ai_origin(){
            self.current_mut().open(path)?;
            if ai_origin{self.current_mut().mark_ai_origin();}
            self.revision+=1;
            return Ok(());
        }
        let mut doc=Document::default();
        doc.open(path)?;
        if ai_origin{doc.mark_ai_origin();}
        self.insert(doc)
    }
    pub fn select(&mut self,id:u64) -> Result<(),String> {
        let index=self.tabs.iter().position(|(key,_)|*key==id).ok_or("Unknown tab")?;
        if index!=self.active { self.active=index; self.revision+=1; }
        Ok(())
    }
    pub fn close(&mut self,id:u64) -> Result<(),String> {
        let index=self.tabs.iter().position(|(key,_)|*key==id).ok_or("Unknown tab")?;
        if self.tabs[index].1.dirty() { return Err("Unsaved tab; save before closing".into()); }
        let previous=self.active_id();
        self.tabs.remove(index);
        if self.tabs.is_empty() { self.active=0; return self.new_tab(); }
        self.active=self.tabs.iter().position(|(key,_)|*key==previous).unwrap_or(index.min(self.tabs.len()-1));
        self.revision+=1;
        Ok(())
    }
    /// Save dirty tabs explicitly; leave cancelled/failed tabs dirty and restore active selection.
    pub fn save_all(&mut self, mut choose_path: impl FnMut(u64) -> Option<PathBuf>) -> Result<(),String> {
        let original = self.active_id();
        let dirty: Vec<u64> = self.tabs.iter().filter(|(_, d)| d.dirty()).map(|(id, _)| *id).collect();
        let result = (|| {
            for id in dirty {
                self.select(id)?;
                let (path, overwrite) = match self.path() {
                    Some(path) => (path.to_owned(), true),
                    None => (choose_path(id).ok_or("Save cancelled; unsaved tabs remain open.")?, false),
                };
                self.save_as(path, overwrite)?;
            }
            Ok(())
        })();
        self.select(original)?;
        result
    }
    pub fn save_as(&mut self,path:PathBuf,overwrite:bool) -> Result<(),String> {
        let parent=path.parent().ok_or("Missing destination directory")?;
        let name=path.file_name().ok_or("Missing file name")?;
        let destination=parent.canonicalize().map_err(|e|e.to_string())?.join(name);
        let identity=destination.canonicalize().unwrap_or_else(|_|destination.clone());
        if self.tabs.iter().enumerate().any(|(i,(_,d))|i!=self.active && d.path()==Some(identity.as_path())) {
            return Err("Destination is already open in another tab".into());
        }
        self.current_mut().save_as(destination.clone(),overwrite)?;
        if self.ai_origin(){self.ai_saved_paths.insert(destination.canonicalize().unwrap_or(destination));}
        Ok(())
    }
    fn current(&self)->&Document { &self.tabs[self.active].1 }
    fn current_mut(&mut self)->&mut Document { &mut self.tabs[self.active].1 }
    fn insert(&mut self,doc:Document)->Result<(),String> {
        self.append(doc)?;
        self.active=self.tabs.len()-1;
        Ok(())
    }
    fn append(&mut self,doc:Document)->Result<u64,String>{
        if self.tabs.len()>=32{return Err("Maximum of 32 models".into());}
        let id=self.next_id;
        self.next_id=id.checked_add(1).ok_or("Model ID exhausted")?;
        self.tabs.push((id,doc));
        self.revision+=1;
        Ok(id)
    }
}

fn summary(id:u64,doc:&Document)->ModelSummary{
    let name=doc.model_name().map(str::to_owned)
        .or_else(||doc.path().and_then(Path::file_name).map(|s|s.to_string_lossy().into_owned()))
        .unwrap_or_else(||format!("Model-{id}"));
    ModelSummary{id:ModelId(id),name,revision:doc.revision()}
}

fn snapshot(id:u64,doc:&Document)->ForgeModel{
    ForgeModel{summary:summary(id,doc),source:doc.source().to_owned(),runnable:doc.can_build()}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_operations_share_gui_state_but_do_not_select_or_touch_files(){
        let mut w=Workspace::default();
        w.set_source("local source",0,false).unwrap();
        let original=w.active_model();
        let id=w.create_model("Bracket","Box(1,2,3)",Origin::Assistant).unwrap();
        assert_ne!(id,original.summary.id);
        assert_eq!(w.active_model(),original);
        let first=w.model(id).unwrap();
        assert_eq!(first.summary.name,"Bracket");
        assert!(!first.can_run());
        assert!(w.update_model(id,first.summary.revision+1,"stale",Origin::Assistant).is_err());
        let next=w.update_model(id,first.summary.revision,"Box(2,3,4)",Origin::Assistant).unwrap();
        assert!(next.summary.revision>first.summary.revision);
        assert_eq!(w.active_model(),original);
        assert_eq!(w.models().len(),2);
        assert!(w.update_model(id,first.summary.revision,"old",Origin::Assistant).is_err());
        w.select(id.0).unwrap();
        assert_eq!(w.source(),next.source);
        assert!(w.path().is_none()&&!w.can_build());
        w.set_source("locally edited",w.revision(),true).unwrap();
        assert_eq!(w.model(id).unwrap().source,"locally edited");
        assert!(!w.model(id).unwrap().can_run());
        assert!(!next.as_json().to_string().contains("tab_id"));
        assert!(!next.as_json().to_string().contains("path"));
    }

    #[test]
    fn model_revision_is_independent_of_selection_and_initial_open_does_not_reset_it(){
        let temp=tempfile::tempdir().unwrap();
        let path=temp.path().join("input.py");
        std::fs::write(&path,"loaded").unwrap();
        let mut w=Workspace::default();
        let id=w.active_model().summary.id;
        w.set_source("changed",0,false).unwrap();
        w.set_source("",w.revision(),true).unwrap();
        let before=w.model(id).unwrap();
        w.open(path).unwrap();
        let loaded=w.model(id).unwrap();
        assert!(loaded.summary.revision>before.summary.revision);
        assert!(w.update_model(id,before.summary.revision,"stale",Origin::Local).is_err());
        w.new_tab().unwrap();
        w.select(id.0).unwrap();
        assert_eq!(w.model(id).unwrap(),loaded);
        w.close(id.0).unwrap();
        assert!(w.model(id).is_none());
        let new=w.create_model("Fresh","",Origin::Local).unwrap();
        assert_ne!(new,id);
    }

    #[test]
    fn model_input_limits_are_checked_before_mutation(){
        let mut w=Workspace::default();
        let before=w.models();
        assert!(w.create_model("","x",Origin::Assistant).is_err());
        assert!(w.create_model("Valid",&"x".repeat(crate::mcp::MAX_SOURCE+1),Origin::Assistant).is_err());
        assert_eq!(w.models(),before);
        for i in 1..32{w.create_model(&format!("Model {i}"),"",Origin::Local).unwrap();}
        assert!(w.create_model("Too many","",Origin::Local).is_err());
        assert_eq!(w.models().len(),32);
    }

    #[test]
    fn dirty_tabs_and_stale_edits() {
        let mut w=Workspace::default();
        w.set_source("first",0,false).unwrap();
        let old=w.revision();
        w.new_tab().unwrap();
        assert!(w.set_source("stale",old,true).is_err());
        w.set_source("second",w.revision(),false).unwrap();
        assert!(w.close(1).is_err());
        w.select(1).unwrap();
        assert_eq!(w.source(),"first");
        assert!(w.any_dirty());
        assert!(w.set_source("stale",old,true).is_err());
    }
    #[test]
    fn save_all_never_discards_cancelled_or_failed_tabs() {
        let root = tempfile::tempdir().unwrap();
        let mut w = Workspace::default();
        w.set_source("first",0,false).unwrap();
        w.save_as(root.path().join("first.py"),false).unwrap();
        w.set_source("updated",w.revision(),false).unwrap();
        w.new_tab().unwrap();
        w.set_source("second",w.revision(),false).unwrap();
        let active = w.active_id();
        assert!(w.save_all(|_| None).is_err());
        assert_eq!(std::fs::read_to_string(root.path().join("first.py")).unwrap(),"updated");
        assert_eq!(w.active_id(),active);
        assert!(w.dirty());
        assert!(w.save_all(|_| Some(root.path().join("first.py"))).is_err());
        assert!(w.any_dirty());
        w.save_all(|_| Some(root.path().join("second.py"))).unwrap();
        assert!(!w.any_dirty());
        assert_eq!(w.active_id(),active);
        assert_eq!(std::fs::read_to_string(root.path().join("second.py")).unwrap(),"second");
    }

    #[test]
    fn independent_files_and_duplicate_open() {
        let root=tempfile::tempdir().unwrap();
        let a=root.path().join("a.py");
        let b=root.path().join("b.py");
        std::fs::write(&a,"a").unwrap();
        std::fs::write(&b,"b").unwrap();
        let mut w=Workspace::default();
        w.open(a.clone()).unwrap();
        w.set_source("modified",w.revision(),false).unwrap();
        w.open(b.clone()).unwrap();
        assert_eq!(w.source(),"b");
        assert!(w.save_as(a.clone(),true).is_err());
        w.open(a).unwrap();
        assert_eq!(w.source(),"modified");
        assert_eq!(w.tab_list()["tabs"].as_array().unwrap().len(),2);
        w.close(2).unwrap();
        assert_eq!(w.source(),"modified");
    }
    #[test]
    fn ai_origin_blocks_live_tab_and_session_saved_path(){
        let root=tempfile::tempdir().unwrap();
        let path=root.path().join("proposal.py");
        let mut w=Workspace::default();
        w.set_source("from cbpf import Box",0,false).unwrap();
        assert!(w.can_build());
        w.mark_ai_origin();
        assert!(!w.can_build());
        w.set_source("# locally edited",w.revision(),true).unwrap();
        assert!(w.ai_origin() && !w.can_build());
        w.save_as(path.clone(),false).unwrap();
        assert!(!w.can_build());
        let id=w.active_id();
        w.new_tab().unwrap();
        w.set_source("# local source",w.revision(),false).unwrap();
        assert!(w.can_build());
        w.close(id).unwrap();
        w.open(path).unwrap();
        assert!(w.ai_origin() && !w.can_build());
    }

}
