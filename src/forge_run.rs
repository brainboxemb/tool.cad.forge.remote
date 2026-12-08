//! Bounded in-memory history of source runs, independent of the CAD document or view.
use crate::{execution::BuildOutput,forge_model::{ModelId,ModelSummary}};
use serde_json::{Value,json};
use std::{collections::VecDeque,time::Instant};

const MAX_RUNS:usize=32;
const MAX_OUTPUT_CHARS:usize=16_384;
const MAX_PARAMETER_JSON:usize=16*1024;
const MAX_MEASUREMENT_BODIES:usize=128;
const MAX_MEASUREMENT_JSON:usize=32*1024;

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
    assistant_origin:bool,
    project_workspace_revision:Option<u64>,
    pub state:RunState,
    pub output:Option<String>,
    pub output_truncated:bool,
    pub diagnostic_code:Option<String>,
    parameters:Option<Value>,
    measurement:Option<Value>,
    runtime:Option<Value>,
    started:Instant,
    elapsed_ms:Option<u64>,
}

impl ForgeRun{
    pub fn project_workspace_revision(&self)->Option<u64>{self.project_workspace_revision}
    pub fn assistant_origin(&self)->bool{self.assistant_origin}
    pub fn summary_json(&self)->Value{
        json!({"run_id":self.id.to_string(),"model_id":self.model.id.to_string(),
            "model_revision":self.model.revision,"model_name":self.model.name,
            "assistant_origin":self.assistant_origin,
            "state":match self.state{RunState::Running=>"running",RunState::Succeeded=>"succeeded",
                RunState::UnknownOrFailed=>"unknown_or_failed"},
            "elapsed_ms":self.elapsed_ms,"output_truncated":self.output_truncated,
            "diagnostic_code":self.diagnostic_code})
    }
    /// Read the immutable parameter observation for this run, never the active CAD document.
    pub fn parameters_json(&self)->Value{
        let state=if self.state==RunState::Running{"pending"}else if self.parameters.is_some(){"available"}else{"unavailable"};
        json!({"run_id":self.id.to_string(),"model_id":self.model.id.to_string(),
            "model_revision":self.model.revision,"state":state,"parameters":self.parameters})
    }
    /// Historical measurement; not a query against the currently active document.
    pub fn measurement_json(&self)->Value{
        let state=if self.state==RunState::Running{"pending"}else if self.measurement.is_some(){"available"}else{"unavailable"};
        json!({"run_id":self.id.to_string(),"model_id":self.model.id.to_string(),
            "model_revision":self.model.revision,"state":state,"measurement":self.measurement})
    }
    pub fn as_json(&self)->Value{
        let mut result=self.summary_json();
        result["output"]=json!(self.output);
        result["runtime"]=json!(self.runtime);
        result
    }
}

/// Owned by the same execution controller that owns the existing Work/Reply lifecycle.
#[derive(Default)]
pub(crate) struct History{runs:VecDeque<ForgeRun>}

impl History{
    pub fn start(&mut self,id:RunId,model:ModelSummary){
        if self.runs.len()==MAX_RUNS{self.runs.pop_front();}
        self.runs.push_back(ForgeRun{id,model,assistant_origin:false,project_workspace_revision:None,state:RunState::Running,output:None,
            output_truncated:false,diagnostic_code:None,parameters:None,measurement:None,runtime:None,started:Instant::now(),elapsed_ms:None});
    }
    #[cfg(any(all(target_os="linux",any(test,feature="wasm-staging")),all(windows,feature="wasm-staging")))]
    pub(crate) fn bind_project(&mut self,id:RunId,revision:u64){
        if let Some(run)=self.pending(id){run.project_workspace_revision=Some(revision);}
    }
    pub(crate) fn bind_assistant_origin(&mut self,id:RunId,origin:bool){
        if let Some(run)=self.pending(id){run.assistant_origin=origin;}
    }
    pub fn complete(&mut self,id:RunId,result:&Result<BuildOutput,String>){
        let Some(run)=self.pending(id) else{return;};
        match result{
            Ok(output)=>{
                run.state=RunState::Succeeded;
                // Only project the runtime log, not raw CAD transport replies or native paths.
                capture_log(run,&output.result["build"]["log"]);
                if output.result["mode"]=="wasm"{run.runtime=capture_runtime(&output.result["build"]["runtime_metrics"]);}
                run.parameters=capture_parameters(&output.result);
                if matches!(output.result["mode"].as_str(),Some("native"|"wasm"))&&output.result["operation"]=="build"&&output.result["connection"].is_object(){
                    run.measurement=normalize_measurement(&output.result["geometry_measurement"]);
                }
            }
            Err(error)=>{
                run.state=RunState::UnknownOrFailed;
                // The native child currently wraps a structured runtime diagnostic in JSON.
                // Arbitrary host error strings may contain paths or endpoint information.
                if let Ok(value)=serde_json::from_str::<Value>(error){
                    capture_log(run,&value["log"]);
                    run.runtime=capture_runtime(&value["runtime_metrics"]);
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

// Only a bounded, typed projection of host metrics is retained; no command
// payloads, native paths, arbitrary errors or source from a Runtime report.
fn capture_runtime(value:&Value)->Option<Value>{
    if value["schema"]!=1{return None;}
    let status=value["status"].as_str()?;
    if !matches!(status,"completed"|"invalid_request"|"invalid_transport"|"limit_exceeded"|
        "denied"|"handler_failed"|"timeout"|"guest_failed"|"guest_trap"|"internal_error"){return None;}
    let attempted=value["attempted"].as_u64()?;
    let dispatched=value["dispatched"].as_u64()?;
    let delivered=value["delivered"].as_u64()?;
    let failed=value["failed"].as_u64()?;
    if delivered>dispatched||dispatched>attempted||failed!=attempted-delivered{return None;}
    let mut result=json!({"schema":1,"status":status,"attempted":attempted,"dispatched":dispatched,
        "delivered":delivered,"failed":failed});
    for field in ["duration_ms","request_bytes","response_bytes","handler_ms","last_event_sequence","events_dropped"]{
        result[field]=json!(value[field].as_u64()?);
    }
    for field in ["fuel_used","final_memory_bytes"]{
        result[field]=if value[field].is_null(){Value::Null}else{json!(value[field].as_u64()?)};
    }
    result["sink_failed"]=json!(value["sink_failed"].as_bool()?);
    Some(result)
}

// The native publisher attaches a table only after checking the published document and
// revision before and after the read. No fallback to a subsequent active-document query.
fn capture_parameters(result:&Value)->Option<Value>{
    if !matches!(result["mode"].as_str(),Some("native"|"wasm"))||result["operation"]!="build"||!result["connection"].is_object(){return None;}
    let table=&result["parameter_table"];
    crate::parameters::table::Table::from_snapshot(table).ok()?;
    let rows=table.as_array()?;
    let mut projected=Vec::with_capacity(rows.len());
    for row in rows{
        let error=row.get("error").is_some_and(|v|!v.is_null());
        let value=if error{Value::Null}else if let Some(text)=row["text"].as_str(){
            if text.len()>1024||text.chars().any(char::is_control){return None;}
            json!(text)
        }else if row["display_value"].as_f64().is_some_and(f64::is_finite){
            row["display_value"].clone()
        }else{Value::Null};
        let state=if error{"error"}else if value.is_null(){"unavailable"}else{"available"};
        projected.push(json!({"name":row["name"],"expression":row["expression"],"unit":row["unit"],
            "value":value,"source":row["source"],"state":state}));
    }
    let snapshot=json!(projected);
    // Do not truncate silently or retain raw backend metadata. An oversized snapshot
    // is unavailable rather than an apparently complete partial table.
    (snapshot.to_string().len()<=MAX_PARAMETER_JSON).then_some(snapshot)
}

/// Whitelist the measured geometry fields. Body IDs are only meaningful inside
/// this snapshot, not reusable native selectors. No inferred geometry or partial table.
pub(crate) fn normalize_measurement(raw:&Value)->Option<Value>{
    let bodies=raw["bodies"].as_array()?;
    if bodies.len()>MAX_MEASUREMENT_BODIES||raw["body_count"].as_u64()!=Some(bodies.len() as u64){return None;}
    let mut normalized=Vec::with_capacity(bodies.len());
    for (index,body) in bodies.iter().enumerate(){
        let closed=body["closed"].as_bool()?;
        let volume=body["volume_mm3"].as_f64().filter(|v|v.is_finite()&&*v>=0.0)?;
        let min=coordinate(&body["bbox"]["min"])?;
        let max=coordinate(&body["bbox"]["max"])?;
        if (0..3).any(|i|min[i]>max[i]){return None;}
        normalized.push(json!({"body_id":format!("body-{}",index+1),"closed":closed,
            "volume_mm3":volume,"bbox":{"min":min,"max":max}}));
    }
    let result=json!({"body_count":bodies.len(),"length_unit":"mm","volume_unit":"mm3","bodies":normalized});
    (result.to_string().len()<=MAX_MEASUREMENT_JSON).then_some(result)
}

fn coordinate(raw:&Value)->Option<[f64;3]>{
    let values=raw.as_array()?;
    if values.len()!=3{return None;}
    let mut coordinate=[0.0;3];
    for (i,value) in values.iter().enumerate(){
        coordinate[i]=value.as_f64().filter(|v|v.is_finite())?;
    }
    Some(coordinate)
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
    fn runtime_metrics_are_retained_without_payloads_for_success_and_denial(){
        let mut history=History::default();
        let model=ModelSummary{id:ModelId(1),name:"Plate".into(),revision:3};
        let metrics=|status,delivered,failed|json!({"schema":1,"status":status,
            "attempted":2,"dispatched":2,"delivered":delivered,"failed":failed,
            "duration_ms":42,"request_bytes":123,"response_bytes":64,"handler_ms":8,
            "fuel_used":99,"final_memory_bytes":4096,"last_event_sequence":10,"events_dropped":0,
            "sink_failed":false,"payload":"private"});
        history.start(RunId(1),model.clone());
        history.complete(RunId(1),&Ok(json!({"mode":"wasm","build":{"runtime_metrics":metrics("completed",2,0),
            "log":{"text":"actual buffered output"}}}).into()));
        let good=history.get(RunId(1)).unwrap().as_json();
        assert_eq!(good["runtime"]["delivered"],2);
        assert_eq!(good["output"],"actual buffered output");
        assert!(!good.to_string().contains("private"));
        history.start(RunId(2),model);
        history.complete(RunId(2),&Err(json!({"error":{"code":"WASM_RUNTIME_FAILED"},
            "runtime_metrics":metrics("denied",1,1)}).to_string()));
        let bad=history.get(RunId(2)).unwrap().as_json();
        assert_eq!(bad["runtime"]["status"],"denied");
        assert_eq!(bad["runtime"]["failed"],1);
        assert!(capture_runtime(&metrics("completed",3,0)).is_none());
        assert_eq!(history.get(RunId(1)).unwrap().as_json()["runtime"],good["runtime"]);
    }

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
    fn parameters_are_immutable_verified_and_backend_neutral(){
        let mut history=History::default();
        let model=ModelSummary{id:ModelId(1),name:"Plate".into(),revision:3};
        let result=|width|json!({"mode":"native","operation":"build","connection":{"document_id":"private"},
            "parameter_table":[{"name":"width","expression":"width_input","unit":"mm","source":"user",
                "display_value":width,"native_id":"private","error":null},
                {"name":"broken","expression":"x","unit":"mm","source":"feature","error":"private error"}]});
        history.start(RunId(1),model.clone());
        assert_eq!(history.get(RunId(1)).unwrap().parameters_json()["state"],"pending");
        history.complete(RunId(1),&Ok(result(20).into()));
        let mut newer=model.clone();newer.revision=4;
        history.start(RunId(2),newer);
        history.complete(RunId(2),&Ok(result(40).into()));
        let old=history.get(RunId(1)).unwrap().parameters_json();
        assert_eq!(old["model_revision"],3);
        assert_eq!(old["state"],"available");
        assert_eq!(old["parameters"][0]["value"],20);
        assert_eq!(old["parameters"][1]["state"],"error");
        assert!(old["parameters"][1]["value"].is_null());
        assert!(!old.to_string().contains("private"));
        assert_eq!(history.get(RunId(2)).unwrap().parameters_json()["parameters"][0]["value"],40);
        let mut unverified=result(60);unverified["connection"]=Value::Null;
        history.start(RunId(3),model.clone());
        history.complete(RunId(3),&Ok(unverified.into()));
        assert_eq!(history.get(RunId(3)).unwrap().parameters_json()["state"],"unavailable");
        let mut large=result(80);
        large["parameter_table"]=json!((0..32).map(|i|json!({"name":format!("p{i}"),"expression":"x".repeat(1024),"unit":"mm","source":"user","display_value":1})).collect::<Vec<_>>());
        history.start(RunId(4),model.clone());
        history.complete(RunId(4),&Ok(large.into()));
        assert_eq!(history.get(RunId(4)).unwrap().parameters_json()["state"],"unavailable");
        let mut wasm=result(50);wasm["mode"]=json!("wasm");
        history.start(RunId(5),model.clone());
        history.complete(RunId(5),&Ok(wasm.clone().into()));
        assert_eq!(history.get(RunId(5)).unwrap().parameters_json()["parameters"][0]["value"],50);
        wasm["connection"]=Value::Null;
        history.start(RunId(6),model);
        history.complete(RunId(6),&Ok(wasm.into()));
        assert_eq!(history.get(RunId(6)).unwrap().parameters_json()["state"],"unavailable");
    }

    #[test]
    fn measurement_retains_exact_run_and_rejects_unverified_geometry(){
        let mut history=History::default();
        let model=ModelSummary{id:ModelId(1),name:"Plate".into(),revision:3};
        let result=|length:f64|json!({"mode":"native","operation":"build","connection":{"document_id":"private"},
            "geometry_measurement":{"body_count":1,"bodies":[{"name":"private","closed":true,"volume_mm3":length*50.0,
                "bbox":{"min":[0,0,0],"max":[length,10,5]},"native_id":"private"}]}});
        history.start(RunId(1),model.clone());
        assert_eq!(history.get(RunId(1)).unwrap().measurement_json()["state"],"pending");
        history.complete(RunId(1),&Ok(result(20.0).into()));
        let mut newer=model.clone();newer.revision=4;
        history.start(RunId(2),newer);
        history.complete(RunId(2),&Ok(result(40.0).into()));
        let old=history.get(RunId(1)).unwrap().measurement_json();
        assert_eq!(old["model_revision"],3);
        assert_eq!(old["state"],"available");
        assert_eq!(old["measurement"]["bodies"][0]["volume_mm3"],1000.0);
        assert_eq!(old["measurement"]["bodies"][0]["body_id"],"body-1");
        assert!(!old.to_string().contains("private"));
        assert_eq!(history.get(RunId(2)).unwrap().measurement_json()["measurement"]["bodies"][0]["volume_mm3"],2000.0);
        let mut unverified=result(60.0);unverified["connection"]=Value::Null;
        history.start(RunId(3),model.clone());
        history.complete(RunId(3),&Ok(unverified.into()));
        assert_eq!(history.get(RunId(3)).unwrap().measurement_json()["state"],"unavailable");
        let mut invalid=result(80.0);invalid["geometry_measurement"]["bodies"][0]["bbox"]["max"]=json!([-1,10,5]);
        history.start(RunId(4),model.clone());
        history.complete(RunId(4),&Ok(invalid.into()));
        assert_eq!(history.get(RunId(4)).unwrap().measurement_json()["state"],"unavailable");
        history.start(RunId(5),model);
        history.lost(RunId(5));
        assert_eq!(history.get(RunId(5)).unwrap().measurement_json()["state"],"unavailable");
        assert!(normalize_measurement(&json!({"body_count":1,"bodies":[]})).is_none());
        assert!(normalize_measurement(&json!({"body_count":129,"bodies":vec![json!({});129]})).is_none());
        assert_eq!(normalize_measurement(&json!({"body_count":0,"bodies":[]})).unwrap()["body_count"],0);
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
