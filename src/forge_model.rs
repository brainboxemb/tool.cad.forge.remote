//! Backend- and presentation-independent ForgeScript domain values.
//! Workspace owns the only mutable source. These values are immutable observations.
use std::fmt;
use serde_json::{Value,json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelId(pub(crate) u64);

impl fmt::Display for ModelId{
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"model-{}",self.0)}
}
impl ModelId{
    pub fn parse(value:&str)->Result<Self,String>{
        let id=value.strip_prefix("model-").and_then(|s|s.parse::<u64>().ok())
            .filter(|id|*id>0).ok_or("Invalid model ID")?;
        let result=Self(id);
        if result.to_string()!=value{return Err("Invalid model ID".into());}
        Ok(result)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin{Local,Assistant}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSummary{
    pub id:ModelId,
    pub name:String,
    pub revision:u64,
}

impl ModelSummary{
    pub fn as_json(&self)->Value{
        json!({"model_id":self.id.to_string(),"name":self.name,"revision":self.revision})
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForgeModel{
    pub summary:ModelSummary,
    pub source:String,
    pub(crate) runnable:bool,
}

impl ForgeModel{
    pub fn can_run(&self)->bool{self.runnable}
    /// Source size is not a trust grant. Only an explicit local isolated Run may use this.
    pub fn bounded_source(&self)->bool{!self.source.trim().is_empty()&&self.source.len()<=crate::mcp::MAX_SOURCE}
    pub fn as_json(&self)->Value{
        let mut result=self.summary.as_json();
        result["source"]=json!(self.source);
        result
    }
}

pub(crate) fn validate_name(name:&str)->Result<(),String>{
    if name.trim().is_empty()||name.trim()!=name||name.len()>128||name.chars().any(char::is_control){
        return Err("Model name must contain 1–128 UTF-8 bytes without control characters or surrounding whitespace".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn ids_are_canonical_and_names_are_bounded(){
        assert_eq!(ModelId::parse("model-19").unwrap().to_string(),"model-19");
        for bad in ["19","model-0","model-01","model-+1","model--1","model-18446744073709551616"]{
            assert!(ModelId::parse(bad).is_err());
        }
        assert!(validate_name("Montagebeugel").is_ok());
        assert!(validate_name(" café ").is_err());
        assert!(validate_name(&"é".repeat(65)).is_err());
    }
}
