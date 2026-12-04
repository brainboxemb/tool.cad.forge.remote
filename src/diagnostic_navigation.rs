//! Read-only location selection against the exact active validation revision.
use crate::{forge_model::ModelId,workspace::Workspace};
use serde_json::Value;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Target {
    model:ModelId,
    model_revision:u64,
    workspace_revision:u64,
    line:usize,
}

impl Target {
    /// Only actual invalid observations with a valid source line are actionable.
    pub fn from_row(workspace:&Workspace,status:&Value,index:usize)->Option<Self>{
        let active=workspace.active_summary();
        if status["status"]!="invalid" || status["model_id"]!=active.id.to_string()
            || status["revision"].as_u64()!=Some(active.revision){return None;}
        let line=usize::try_from(status["diagnostics"].as_array()?.get(index)?["line"].as_u64()?).ok()?;
        let target=Self{model:active.id,model_revision:active.revision,
            workspace_revision:workspace.revision(),line};
        target.resolve(workspace)?;
        Some(target)
    }

    /// Character indices, not UTF-8 bytes. No column guess and no clamping.
    pub fn resolve(&self,workspace:&Workspace)->Option<(usize,usize)>{
        let active=workspace.active_summary();
        if active.id!=self.model||active.revision!=self.model_revision
            ||workspace.revision()!=self.workspace_revision{return None;}
        line_range(workspace.source(),self.line)
    }
}

fn line_range(source:&str,line:usize)->Option<(usize,usize)>{
    if line==0{return None;}
    let mut start=0;
    for (index,text) in source.split('\n').enumerate(){
        let len=text.chars().count();
        if index+1==line{
            let end=if text.ends_with('\r'){len-1}else{len};
            return Some((start,start+end));
        }
        start+=len+1;
    }
    None
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]
    fn line_selection_is_unicode_safe_and_excludes_line_endings(){
        assert_eq!(line_range("é🙂\r\nαβ\n\n",1),Some((0,2)));
        assert_eq!(line_range("é🙂\r\nαβ\n\n",2),Some((4,6)));
        assert_eq!(line_range("é🙂\r\nαβ\n\n",3),Some((7,7)));
        assert_eq!(line_range("é🙂\r\nαβ\n\n",4),Some((8,8)));
        assert_eq!(line_range("a",0),None);
        assert_eq!(line_range("a",2),None);
    }
    #[test]
    fn target_requires_exact_active_model_and_workspace_revision(){
        let mut w=Workspace::default();
        w.set_source("# café\nx = )\n",w.revision(),true).unwrap();
        let active=w.active_summary();
        let mut status=json!({"status":"invalid","model_id":active.id.to_string(),
            "revision":active.revision,"diagnostics":[{"line":2,"column":999},{"line":99},{"line":null}]});
        let target=Target::from_row(&w,&status,0).unwrap();
        assert_eq!(target.resolve(&w),Some((7,12)));
        assert!(Target::from_row(&w,&status,1).is_none());
        assert!(Target::from_row(&w,&status,2).is_none());
        status["revision"]=json!(active.revision+1);
        assert!(Target::from_row(&w,&status,0).is_none());
        status["revision"]=json!(active.revision);
        status["model_id"]=json!("model-999");
        assert!(Target::from_row(&w,&status,0).is_none());
        w.create_model("Other","x = 1",crate::forge_model::Origin::Local).unwrap();
        // Non-active creation alone need not invalidate; an actual source edit does.
        w.set_source("x = 1",w.revision(),true).unwrap();
        assert!(target.resolve(&w).is_none());
    }
}
