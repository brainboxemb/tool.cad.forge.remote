//! Explicit local file/folder references for a coding agent, not file contents or authority.
use std::path::{Path,PathBuf};
use serde_json::json;
use super::Error;

const MAX_ITEMS:usize=32;
const MAX_PATH:usize=2048;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Kind { File, Folder }

#[derive(Clone,PartialEq,Eq)]
pub struct Attachment {
    pub kind:Kind,
    path:PathBuf,
}

impl Attachment {
    pub fn path(&self)->&Path { &self.path }
}

#[derive(Default)]
pub(super) struct Draft {
    items:Vec<Attachment>,
}

impl Draft {
    pub fn items(&self)->&[Attachment] { &self.items }

    pub fn add(&mut self,kind:Kind,path:&Path)->Result<(),Error>{
        let text=path.to_str().ok_or(Error::Unsupported)?;
        if !path.is_absolute()||text.is_empty()||text.chars().any(char::is_control){
            return Err(Error::Unsupported);
        }
        if text.len()>MAX_PATH{return Err(Error::Limit);}
        if let Some(item)=self.items.iter().find(|x|x.path==path){
            return if item.kind==kind{Ok(())}else{Err(Error::Unsupported)};
        }
        if self.items.len()>=MAX_ITEMS{return Err(Error::Limit);}
        self.items.push(Attachment{kind,path:path.into()});
        Ok(())
    }

    pub fn remove(&mut self,index:usize)->Result<(),Error>{
        if index>=self.items.len(){return Err(Error::Unsupported);}
        self.items.remove(index);Ok(())
    }

    pub fn clear(&mut self){self.items.clear();}

    /// Delimited data, never shell syntax or automatic file I/O. Use JSON string escaping
    /// so spaces, quotes and Windows separators survive exactly.
    pub fn compose(&self,text:&str,max:usize)->Result<String,Error>{
        if text.len()>max{return Err(Error::Limit);}
        let mut prompt=text.to_owned();
        if !self.items.is_empty(){
            let refs=self.items.iter().map(|a|json!({
                "kind":match a.kind{Kind::File=>"file",Kind::Folder=>"folder"},
                "path":a.path.to_str().expect("validated UTF-8")
            })).collect::<Vec<_>>();
            prompt.push_str("\n\nExplicitly attached local references (JSON; use your own file tools if permitted):\n");
            prompt.push_str(&serde_json::to_string(&refs).map_err(|_|Error::Protocol)?);
        }
        if prompt.len()>max||prompt.trim().is_empty(){return Err(Error::Limit);}
        Ok(prompt)
    }
}
