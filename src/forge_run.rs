//! Bounded in-memory history of source runs, independent of the CAD document or view.
use crate::{execution::BuildOutput,forge_model::{ModelId,ModelSummary}};
use serde_json::{Value,json};
use std::{collections::VecDeque,time::Instant};

const MAX_RUNS:usize=32;
const MAX_OUTPUT_CHARS:usize=16_384;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct RunId(pub(crate) u64);
impl std::fmt::Display for RunId{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"run-{}",self.0)}
}

impl RunId{
    pub fn parse(value:&str)->Result<Self,String>{
        let id=value.strip_prefix("run-").and_then(|s|s.parse::<u64>().ok())
            .filter(|id|*id>0).ok_or("Invalid run ID")?;
        let result=Self(id);
        if result.to_string()!=value{return Err("Invalid run ID".into());}
        Ok(result)
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum RunState{Running,Succeeded,UnknownOrFailed}

pub struct ForgeRun{
    pub id:RunId,
    pub model:ModelSummary,
    pub state:RunState,
    pub output:Option<String>,
    pub output_truncated:bool,
    pub diagnostic_code:Option<String>,
    started:Instant,
    elapsed_ms:Option<u64>,
}

impl ForgeRun{
    pub fn summary_json(&self)->Value{
        json!({"run_id":self.id.to_string(),"model_id":self.model.id.to_string(),
            "model_revision":self.model.revision,"model_name":self.model.name,
            "state":match self.state{RunState::Running=>"running",RunState::Succeeded=>"succeeded",
                RunState::UnknownOrFailed=>"unknown_or_failed"},
            "elapsed_ms":self.elapsed_ms,"output_truncated":self.output_truncated,
            "diagnostic_code":self.diagnostic_code})
    }
    pub fn as_json(&self)->Value{
        let mut result=self.summary_json();
        result["output"]=json!(self.output);
        result
    }
}

/// Owned by the same execution controller that owns the existing Work/Reply lifecycle.
#[derive(Default)]
pub(crate) struct History{runs:VecDeque<ForgeRun>}

impl History{
    pub fn start(&mut self,id:RunId,model:ModelSummary){
        if self.runs.len()==MAX_RUNS{self.runs.pop_front();}
        self.runs.push_back(ForgeRun{id,model,state:RunState::Running,output:None,
            output_truncated:false,diagnostic_code:None,started:Instant::now(),elapsed_ms:None});
    }
    pub fn complete(&mut self,id:RunId,result:&Result<BuildOutput,String>){
        let Some(run)=self.pending(id) else{return;};
        match result{
            Ok(output)=>{
                run.state=RunState::Succeeded;
                // Only project the runtime log, not raw CAD transport replies or native paths.
                capture_log(run,&output.result["build"]["log"]);
            }
            Err(error)=>{
                run.state=RunState::UnknownOrFailed;
                // The native child currently wraps a structured runtime diagnostic in JSON.
                // Arbitrary host error strings may contain paths or endpoint information.
                if let Ok(value)=serde_json::from_str::<Value>(error){
                    capture_log(run,&value["log"]);
                    run.diagnostic_code=value["error"]["code"].as_str().filter(|s|!s.is_empty()&&s.len()<=128
                        &&s.bytes().all(|b|b.is_ascii_uppercase()||b.is_ascii_digit()||b==b'_')).map(str::to_owned);
                }
                if run.diagnostic_code.is_none(){run.diagnostic_code=Some("RUN_OUTCOME_UNKNOWN_OR_FAILED".into());}
            }
        }
        finish(run);
    }
    pub fn lost(&mut self,id:RunId){
        let Some(run)=self.pending(id) else{return;};
        run.state=RunState::UnknownOrFailed;
        run.diagnostic_code=Some("WORKER_LOST".into());
        finish(run);
    }
    pub fn get(&self,id:RunId)->Option<&ForgeRun>{self.runs.iter().find(|r|r.id==id)}
    pub fn list(&self,model:ModelId)->impl Iterator<Item=&ForgeRun>{self.runs.iter().filter(move|r|r.model.id==model)}
    fn pending(&mut self,id:RunId)->Option<&mut ForgeRun>{
        self.runs.iter_mut().find(|r|r.id==id&&r.state==RunState::Running)
    }
}

fn finish(run:&mut ForgeRun){
    run.elapsed_ms=Some(run.started.elapsed().as_millis().min(u64::MAX as u128) as u64);
}

fn capture_log(run:&mut ForgeRun,log:&Value){
    if let Some(text)=log["text"].as_str(){
        let mut chars=text.chars();
        run.output=Some(chars.by_ref().take(MAX_OUTPUT_CHARS).collect());
        run.output_truncated=chars.next().is_some()||log["truncated"]==true;
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn history_is_bounded_and_terminal_results_do_not_change(){
        let mut history=History::default();
        let model=ModelSummary{id:ModelId(1),name:"Plate".into(),revision:3};
        for id in 1..=33{
            history.start(RunId(id),model.clone());
            history.complete(RunId(id),&Ok(json!({"build":{"log":{"text":"ok","truncated":false}},"design_path":"private"}).into()));
        }
        assert!(history.get(RunId(1)).is_none());
        assert_eq!(history.list(model.id).count(),32);
        history.lost(RunId(33));
        let result=history.get(RunId(33)).unwrap();
        assert_eq!(result.state,RunState::Succeeded);
        assert!(!result.as_json().to_string().contains("private"));
    }

    #[test]
    fn failure_has_bounded_output_and_no_raw_transport_error(){
        let mut history=History::default();
        let model=ModelSummary{id:ModelId(1),name:"Plate".into(),revision:3};
        history.start(RunId(1),model.clone());
        history.complete(RunId(1),&Err(json!({"error":{"code":"INVALID_DIMENSION","path":"private"},"log":{"text":"é".repeat(MAX_OUTPUT_CHARS+1)}}).to_string()));
        let result=history.get(RunId(1)).unwrap();
        assert_eq!(result.state,RunState::UnknownOrFailed);
        assert_eq!(result.diagnostic_code.as_deref(),Some("INVALID_DIMENSION"));
        assert!(result.output_truncated);
        assert_eq!(result.output.as_ref().unwrap().chars().count(),MAX_OUTPUT_CHARS);
        assert!(!result.as_json().to_string().contains("private"));
        history.start(RunId(2),model);
        history.complete(RunId(2),&Err("private host path".into()));
        assert!(!history.get(RunId(2)).unwrap().as_json().to_string().contains("private"));
    }
}
