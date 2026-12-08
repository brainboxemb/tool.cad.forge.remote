//! Private named CAD transaction. Remote owns admission and actual body identity;
//! the shared generic Runtime owns execution and transport, not CAD authority.
use super::{Budget, CALL, RUN, SchemaBudget, Session, StageFailure, read_saved};
use serde_json::{Value,json};
use crate::execution::StageRequest;
use std::{collections::{BTreeMap,BTreeSet},path::{Path,PathBuf},time::{Duration,Instant}};

mod policy;
use policy::{Admission,StagePolicy};

pub struct NamedStage {
    session: Option<Session>,
    workspace: Option<tempfile::TempDir>,
    cli: PathBuf,
    policy: StagePolicy,
    failure: Option<StageFailure>,
    version: String,
    reference_registry: String,
    first: Option<Value>,
    request: Option<StageRequest>,
}

impl NamedStage {
    /// Contract and schemas are trusted host inputs from the qualified reference,
    /// not supplied by an authored script. Every selected live schema must match.
    pub fn start(cli: &Path, contract: &Value, schemas: &BTreeMap<String,Value>) -> Result<Self,StageFailure> {
        Self::start_until(cli,contract,schemas,Instant::now()+RUN)
    }

    fn start_until(cli:&Path,contract:&Value,schemas:&BTreeMap<String,Value>,deadline:Instant)->Result<Self,StageFailure>{
        if Instant::now()>=deadline{return Err(StageFailure::Timeout);}
        if !cli.is_absolute() || !cli.is_file() { return Err(StageFailure::Backend); }
        let policy=reviewed_policy(contract,schemas)?;
        let workspace = tempfile::tempdir().map_err(|_|StageFailure::Backend)?;
        let root = crate::cad_publication::canonical_workspace(workspace.path()).map_err(|_|StageFailure::Backend)?;
        let deadline=deadline.min(Instant::now()+RUN);
        let sizes=schemas.keys().map(|name|contract["commands"][name]["bytes"].as_u64()
            .and_then(|n|usize::try_from(n).ok()).ok_or(StageFailure::Policy))
            .collect::<Result<Vec<_>,_>>()?;
        let schema_budget=SchemaBudget::for_records(sizes.iter().copied()).ok_or(StageFailure::Quota)?;
        crate::communication::record("Private CAD phase: stage session");
        let mut session = Session::start_with_schema(cli,&root,None,deadline,24,48,48*1024,schema_budget)?;
        let actual = session.tool("version",json!({}),Budget::HostOnly,deadline)?;
        let version = actual["version"].as_str().ok_or(StageFailure::Backend)?;
        if actual["mode"] != "headless" || contract["backend_version"] != version {
            return Err(StageFailure::Policy);
        }
        for ((name,expected),bytes) in schemas.iter().zip(sizes) {
            let frame=SchemaBudget::record(bytes).ok_or(StageFailure::Quota)?;
            let actual = session.tool("execute",json!({"command":"engine.describe",
                "params":{"command":name}}),Budget::Schema(frame),deadline)?;
            if !matches_schema(name,&actual,expected) { return Err(StageFailure::Policy); }
        }
        Ok(Self{session:Some(session),workspace:Some(workspace),cli:cli.to_owned(),policy,failure:None,version:version.to_owned(),
            reference_registry:contract["registry_sha256"].as_str().ok_or(StageFailure::Policy)?.to_owned(),
            first:None,request:None})
    }

    /// Bind the actual private stage to a move-only Run owner request before
    /// any guest callbacks. The trusted host reads the request source first.
    pub fn start_bound(request:StageRequest,contract:&Value,schemas:&BTreeMap<String,Value>)->Result<Self,StageFailure>{
        if Instant::now()>=request.deadline(){return Err(StageFailure::Timeout);}
        let mut stage=Self::start_until(request.cli(),contract,schemas,request.deadline())?;
        stage.request=Some(request);
        Ok(stage)
    }

    /// The product Run uses the connected desktop; private regression fixtures
    /// retain their independently reopened headless evidence.
    #[cfg(feature="wasm-run-preview")]
    pub(crate) fn start_desktop_bound(request:StageRequest,contract:&Value,schemas:&BTreeMap<String,Value>)->Result<Self,StageFailure>{
        if Instant::now()>=request.deadline(){return Err(StageFailure::Timeout);}
        let policy=reviewed_policy(contract,schemas)?;
        let sizes=schemas.keys().map(|name|contract["commands"][name]["bytes"].as_u64()
            .and_then(|n|usize::try_from(n).ok()).ok_or(StageFailure::Policy))
            .collect::<Result<Vec<_>,_>>()?;
        let schema_budget=SchemaBudget::for_records(sizes.iter().copied()).ok_or(StageFailure::Quota)?;
        let deadline=request.deadline();
        crate::communication::record("Direct desktop MCP: connect");
        let mut session=Session::desktop(request.cli(),request.port(),deadline,schema_budget)?;
        let actual=session.tool("version",json!({}),Budget::HostOnly,deadline)?;
        let build=crate::mcp::HostBuild::from_value(&actual).ok_or(StageFailure::Backend)?;
        if contract["backend_version"]!=build.version ||
            request.desktop().host_build.as_ref().is_none_or(|expected|
                expected.version!=build.version||expected.commit!=build.commit){return Err(StageFailure::Policy);}
        let original=session.execute("document.revision",&json!({}),Budget::HostOnly,deadline)?;
        let original=crate::mcp::Token::from_native_revision(&original).map_err(|_|StageFailure::Backend)?;
        if original.document_id!=request.desktop().document_id||original.revision!=request.desktop().revision{
            return Err(StageFailure::Policy);
        }
        for ((name,expected),bytes) in schemas.iter().zip(sizes) {
            let frame=SchemaBudget::record(bytes).ok_or(StageFailure::Quota)?;
            let actual=session.execute("engine.describe",&json!({"command":name}),Budget::Schema(frame),deadline)?;
            if !matches_schema(name,&actual,expected){return Err(StageFailure::Policy);}
        }
        Ok(Self{session:Some(session),workspace:None,cli:request.cli().to_owned(),policy,failure:None,
            version:build.version,reference_registry:contract["registry_sha256"].as_str().ok_or(StageFailure::Policy)?.to_owned(),
            first:None,request:Some(request)})
    }

    pub fn version(&self) -> &str { &self.version }
    /// Digest of the pinned reviewed reference; NOT a live registry hash.
    pub fn reference_registry(&self) -> &str { &self.reference_registry }

    /// Admit the exact reviewed request before native I/O. This is the
    /// consumer authority; a generic Runtime callback is not permission.
    pub fn call(&mut self, name: &str, params: &Value, remaining: Duration) -> Result<Value,StageFailure> {
        self.call_with_reply(name,params,remaining,|session,deadline|{
            session.execute(name,params,Budget::Callback,deadline).map_err(StageFailure::from)
        })
    }

    fn call_with_reply(&mut self,name:&str,params:&Value,remaining:Duration,
        exchange:impl FnOnce(&mut Session,Instant)->Result<Value,StageFailure>)->Result<Value,StageFailure>{
        if let Some(reason)=self.failure{return Err(reason);}
        let result=self.call_inner(name,params,remaining,exchange);
        if let Err(reason)=&result{self.failure=Some(*reason);}
        result
    }

    fn call_inner(&mut self,name:&str,params:&Value,remaining:Duration,
        exchange:impl FnOnce(&mut Session,Instant)->Result<Value,StageFailure>)->Result<Value,StageFailure>{
        if remaining.is_zero(){return Err(StageFailure::Timeout);}
        let mut deadline=Instant::now()+remaining.min(CALL);
        if let Some(request)=&self.request{
            if !request.execution_active(){return Err(StageFailure::Policy);}
            deadline=deadline.min(request.deadline());
        }
        if Instant::now()>=deadline{return Err(StageFailure::Timeout);}
        let admission=self.policy.admit(name,params)?;
        let terminal=matches!(&admission,Admission::Measure);
        let declaration=matches!(&admission,Admission::Declare(..));
        // A refused first command must not create even an empty desktop tab.
        if self.workspace.is_none(){self.ensure_desktop_document(deadline)?;}
        let value=exchange(self.session.as_mut().ok_or(StageFailure::Sequence)?,deadline)?;
        let normalized=if terminal{normalize_measurement(&value)}else if declaration{Some(value)}else{normalize_creation(&value)}
            .ok_or(StageFailure::Backend)?;
        if Instant::now()>=deadline{return Err(StageFailure::Timeout);}
        self.policy.accept(admission,&normalized)?;
        if terminal{self.first=Some(normalized.clone());}
        Ok(normalized)
    }

    fn ensure_desktop_document(&mut self,deadline:Instant)->Result<(),StageFailure>{
        let session=self.session.as_mut().ok_or(StageFailure::Sequence)?;
        if session.document.is_some(){return Ok(());}
        let request=self.request.as_ref().ok_or(StageFailure::Sequence)?;
        let before=session.execute("document.list",&json!({}),Budget::HostOnly,deadline)?;
        let rows=before["documents"].as_array().ok_or(StageFailure::Backend)?;
        let known=rows.iter().map(|row|row["document_id"].as_str().ok_or(StageFailure::Backend))
            .collect::<Result<BTreeSet<_>,_>>()?;
        if !request.execution_active(){return Err(StageFailure::Policy);}
        // Never repeat this request after an unknown outcome.
        let created=session.execute("file.new",&json!({"name":"Forge Run","new_tab":true}),Budget::HostOnly,deadline)?;
        let target=created["document_id"].as_str().filter(|id|!id.is_empty()&&!known.contains(*id))
            .ok_or(StageFailure::Backend)?.to_owned();
        session.document=Some(target);
        crate::communication::record("Direct desktop MCP: new document; partial geometry retained on failure");
        let blank=session.execute("inspect.measure",&json!({}),Budget::HostOnly,deadline)?;
        if blank["body_count"]!=0{return Err(StageFailure::Backend);}
        Ok(())
    }

    pub fn owned_bodies(&self)->&BTreeSet<String>{self.policy.bodies()}
    pub fn ready_to_finish(&self)->bool{self.failure.is_none()&&self.policy.finished()&&self.first.is_some()}

    /// Independent reopen evidence only. No desktop publication permit.
    pub fn finish(self, deadline: Instant, owned: &BTreeSet<String>) -> Result<Value,StageFailure> {
        Ok(self.verify(deadline,owned)?.evidence)
    }

    pub fn finish_bound(self,owned:&BTreeSet<String>)->Result<VerifiedNamedStage,StageFailure>{
        let deadline=self.request.as_ref().ok_or(StageFailure::Sequence)?.deadline();
        if self.workspace.is_none(){return self.verify_desktop(deadline,owned);}
        let saved=self.verify(deadline,owned)?;
        if saved.request.is_none(){return Err(StageFailure::Sequence);}
        Ok(VerifiedNamedStage(VerifiedStage::File(saved)))
    }

    fn verify_desktop(mut self,deadline:Instant,owned:&BTreeSet<String>)->Result<VerifiedNamedStage,StageFailure>{
        if let Some(reason)=self.failure{return Err(reason);}
        if !self.policy.finished()||self.policy.bodies()!=owned{return Err(StageFailure::Policy);}
        let first=self.first.take().ok_or(StageFailure::Sequence)?;
        let mut session=self.session.take().ok_or(StageFailure::Sequence)?;
        let document=session.document.clone().ok_or(StageFailure::Sequence)?;
        let before=session.execute("document.revision",&json!({}),Budget::HostOnly,deadline)?;
        let token=crate::mcp::Token::from_native_revision(&before).map_err(|_|StageFailure::Backend)?;
        if token.document_id!=document{return Err(StageFailure::Backend);}
        let raw=session.execute(self.policy.measure_name(),&json!({}),Budget::HostOnly,deadline)?;
        let geometry=normalize_measurement(&raw).ok_or(StageFailure::Backend)?;
        if measured_names(&geometry).as_ref()!=Some(owned)||!same_measurements(&first,&geometry){
            return Err(StageFailure::Backend);
        }
        let table=session.execute("parameters.list",&json!({"filter":"all"}),Budget::HostOnly,deadline)?;
        let parameters=session.execute("parameters.list",&json!({"filter":"user"}),Budget::HostOnly,deadline)?;
        crate::parameters::table::Table::from_snapshot(&table["parameters"]).map_err(|_|StageFailure::Backend)?;
        if !parameters["parameters"].is_array(){return Err(StageFailure::Backend);}
        if self.policy.has_parameters()&&self.policy.parameter_snapshot(&table).is_none(){return Err(StageFailure::Backend);}
        let after=session.execute("document.revision",&json!({}),Budget::HostOnly,deadline)?;
        if before["document_id"]!=after["document_id"]||before["revision"]!=after["revision"]{
            return Err(StageFailure::Backend);
        }
        let evidence=json!({"geometry":geometry,"direct_desktop":true,"saved":false,
            "backend":{"version":self.version,"reviewed_reference_registry_sha256":self.reference_registry,
                "live_selected_schemas_matched":true}});
        Ok(VerifiedNamedStage(VerifiedStage::Desktop(DirectStage{session,request:self.request.take().ok_or(StageFailure::Sequence)?,
            token,evidence,table:table["parameters"].clone(),parameters:parameters["parameters"].clone()})))
    }

    fn verify(mut self, deadline:Instant,owned:&BTreeSet<String>)->Result<SavedStage,StageFailure>{
        if let Some(reason)=self.failure{return Err(reason);}
        if !self.policy.finished()||self.policy.bodies()!=owned{return Err(StageFailure::Policy);}
        let first = self.first.take().ok_or(StageFailure::Sequence)?;
        if measured_names(&first).as_ref() != Some(owned) { return Err(StageFailure::Backend); }
        if Instant::now() >= deadline { return Err(StageFailure::Timeout); }
        let workspace=self.workspace.take().ok_or(StageFailure::Sequence)?;
        let root = crate::cad_publication::canonical_workspace(workspace.path()).map_err(|_|StageFailure::Backend)?;
        let path = root.join("named-model.sc");
        let mut session = self.session.take().ok_or(StageFailure::Sequence)?;
        let parameters=if self.policy.has_parameters(){
            let table=session.tool("execute",json!({"command":"parameters.list","params":{"filter":"all"}}),Budget::HostOnly,deadline)?;
            Some(self.policy.parameter_snapshot(&table).ok_or(StageFailure::Backend)?)
        }else{None};
        crate::communication::record("Private CAD phase: save");
        session.save(&path,deadline)?;
        crate::communication::record("Private CAD phase: stage cleanup");
        let stage = session.finish()?;
        let before = read_saved(&path).map_err(|_|StageFailure::Backend)?;
        crate::communication::record("Private CAD phase: reopen");
        let mut reopen = Session::start(&self.cli,&root,Some(&path),deadline)?;
        let measure_name=self.policy.measure_name();
        let raw = reopen.tool("execute",json!({"command":measure_name,"params":{}}),Budget::Callback,deadline)?;
        let second = normalize_measurement(&raw).ok_or(StageFailure::Backend)?;
        if let Some(expected)=&parameters{
            let table=reopen.tool("execute",json!({"command":"parameters.list","params":{"filter":"all"}}),Budget::HostOnly,deadline)?;
            if self.policy.parameter_snapshot(&table).as_ref()!=Some(expected){return Err(StageFailure::Backend);}
        }
        let reopened = reopen.finish()?;
        if Instant::now()>=deadline { return Err(StageFailure::Timeout); }
        if !same_measurements(&first,&second) || read_saved(&path).map_err(|_|StageFailure::Backend)?!=before {
            return Err(StageFailure::Backend);
        }
        let mut evidence=json!({"stage":stage,"reopen":reopened,"staged_geometry":first,"geometry":second,
            "saved_bytes":before.len(),"saved_file_unchanged":true,"published":false,
            "backend":{"version":self.version,"reviewed_reference_registry_sha256":self.reference_registry,
                "live_selected_schemas_matched":true}});
        if let Some(parameters)=parameters{evidence["verified_user_parameters"]=parameters;}
        Ok(SavedStage{workspace,path,bytes:before,evidence,version:self.version,request:self.request})
    }

    pub fn discard(mut self) -> Result<Value,StageFailure> {
        let stage = self.session.take().ok_or(StageFailure::Sequence)?.finish()?;
        if self.workspace.as_ref().is_some_and(|workspace|workspace.path().join("named-model.sc").exists()) {
            return Err(StageFailure::Backend);
        }
        Ok(json!({"stage":stage,"saved":false,"published":false,
            "backend":{"version":self.version,"reviewed_reference_registry_sha256":self.reference_registry,
                "live_selected_schemas_matched":true}}))
    }
}

struct SavedStage {
    workspace:tempfile::TempDir,
    path:PathBuf,
    bytes:Vec<u8>,
    evidence:Value,
    version:String,
    request:Option<StageRequest>,
}

struct DirectStage {
    session:Session,
    request:StageRequest,
    token:crate::mcp::Token,
    evidence:Value,
    table:Value,
    parameters:Value,
}

/// Verified geometry in the newly created desktop document. The owner still
/// checks the exact source before accepting the Run result. No file handoff.
pub struct VerifiedNamedStage(VerifiedStage);
enum VerifiedStage { File(SavedStage), Desktop(DirectStage) }
impl VerifiedNamedStage {
    pub fn evidence(&self)->&Value{
        match &self.0{VerifiedStage::File(saved)=>&saved.evidence,VerifiedStage::Desktop(direct)=>&direct.evidence}
    }
    #[cfg(feature="wasm-execution")]
    pub(crate) fn attach_runtime_report(&mut self,metrics:Value,log:Value){
        let evidence=match &mut self.0{VerifiedStage::File(saved)=>&mut saved.evidence,VerifiedStage::Desktop(direct)=>&mut direct.evidence};
        evidence["runtime_metrics"]=metrics;
        evidence["log"]=log;
    }
    pub(crate) fn request(&self)->&StageRequest{
        match &self.0{VerifiedStage::File(saved)=>saved.request.as_ref().expect("bound stage"),VerifiedStage::Desktop(direct)=>&direct.request}
    }
    pub(crate) fn publish(self)->Result<crate::execution::BuildOutput,String>{
        match self.0{
            VerifiedStage::File(saved)=>publish_saved(saved),
            VerifiedStage::Desktop(direct)=>publish_desktop(direct),
        }
    }
}

fn publish_saved(saved:SavedStage)->Result<crate::execution::BuildOutput,String>{
    let SavedStage{workspace,path,bytes,evidence,version,request}=saved;
    let request=request.expect("bound stage");
    if !request.begin_publication(){return Err("Staged publication authorization was revoked".into());}
    let result=(||{
        let root=crate::cad_publication::canonical_workspace(workspace.path())?;
        let cli=request.cli().to_str().ok_or("Non-UTF-8 SolidCraft CLI")?;
        crate::cad_publication::publish_verified_stage(cli,request.port(),request.desktop(),
            workspace,&root,&path,evidence,&bytes,&version,request.deadline(),&||request.publication_active())
    })();
    request.finish_publication();
    result
}

fn publish_desktop(direct:DirectStage)->Result<crate::execution::BuildOutput,String>{
        let DirectStage{mut session,request,token,mut evidence,table,parameters}=direct;
        if !request.begin_publication(){return Err("Direct Run authorization was revoked; generated tab retained".into());}
        let result=(||{
            let deadline=request.deadline();
            let current=session.execute("document.revision",&json!({}),Budget::HostOnly,deadline)
                .map_err(|error|format!("Cannot verify generated tab: {error:?}"))?;
            let current=crate::mcp::Token::from_native_revision(&current)?;
            if current.document_id!=token.document_id||current.revision!=token.revision||!request.publication_active(){
                return Err("Generated tab changed or Run expired; generated tab retained".into());
            }
            // Read active identity separately; never switch or overwrite an unrelated document.
            let active=session.tool("execute",json!({"command":"document.revision","params":{}}),Budget::HostOnly,deadline)
                .map_err(|error|format!("Cannot observe active tab: {error:?}"))?;
            let active=crate::mcp::Token::from_native_revision(&active)?;
            evidence["transport"]=session.finish().map_err(|error|format!("Desktop MCP cleanup: {error:?}"))?;
            if !request.publication_active(){return Err("Run expired; generated tab retained".into());}
            let mut reply=json!({"mode":"wasm","operation":"build","build":evidence,
                "geometry_measurement":evidence["geometry"],"direct_desktop":true,
                "parameter_table":table,"parameters":parameters});
            if active.document_id==token.document_id&&active.revision==token.revision{
                reply["connection"]=json!({"document_id":token.document_id,
                    "revision":token.revision.parse::<u64>().map_err(|_|"Invalid revision")?,
                    "host_build":request.desktop().host_build.as_ref().map(|build|build.as_json())});
            }else{
                reply["connection_warning"]=json!("Generated tab retained; active tab changed. Reconnect before Run.");
            }
            Ok(crate::execution::BuildOutput{result:reply,snapshot:None})
        })();
        request.finish_publication();
        result
}

fn reviewed_policy(contract:&Value,schemas:&BTreeMap<String,Value>)->Result<StagePolicy,StageFailure>{
    let policy=StagePolicy::new(contract)?;
    let commands=contract["commands"].as_object().ok_or(StageFailure::Policy)?;
    if commands.len()!=schemas.len(){return Err(StageFailure::Policy);}
    for name in commands.keys(){
        let schema=schemas.get(name).ok_or(StageFailure::Policy)?;
        if !matches_schema(name,schema,schema){return Err(StageFailure::Policy);}
    }
    Ok(policy)
}

fn matches_schema(name:&str,actual:&Value,expected:&Value)->bool {
    actual["id"]==name && expected["id"]==name && expected["input"].is_object()
        && expected["output"].is_object() && actual["input"]==expected["input"] && actual["output"]==expected["output"]
}

fn normalize_creation(raw:&Value)->Option<Value> {
    let mut result = serde_json::Map::new();
    for key in ["created_bodies","changed_bodies","removed_bodies","bodies"] {
        let rows = raw[key].as_array()?;
        if rows.len()>8 || rows.iter().any(|row|!row.is_string()) { return None; }
        // Preserve actual inventories, including duplicates, for consumer admission.
        result.insert(key.to_owned(),raw[key].clone());
    }
    Some(Value::Object(result))
}

fn normalize_measurement(raw:&Value)->Option<Value> {
    let rows = raw["bodies"].as_array()?;
    if rows.is_empty() || rows.len()>8 || raw["body_count"].as_u64()!=Some(rows.len() as u64) { return None; }
    let mut bodies = BTreeMap::new();
    for body in rows {
        let name=body["name"].as_str()?;
        let volume=body["volume_mm3"].as_f64().filter(|v|v.is_finite()&&*v>0.0)?;
        let min=point(&body["bbox"]["min"])?;
        let max=point(&body["bbox"]["max"])?;
        if body["closed"]!=true || (0..3).any(|i|min[i]>max[i]) || name.is_empty() || name.len()>64 {
            return None;
        }
        let row=json!({"name":name,"closed":true,"volume_mm3":volume,"bbox":{"min":min,"max":max}});
        if bodies.insert(name,row).is_some() { return None; }
    }
    Some(json!({"body_count":bodies.len(),"bodies":bodies.into_values().collect::<Vec<_>>()}))
}

fn point(value:&Value)->Option<[f64;3]> {
    let a=value.as_array()?;
    if a.len()!=3 { return None; }
    let n=|i:usize| a[i].as_f64().filter(|v|v.is_finite());
    Some([n(0)?,n(1)?,n(2)?])
}

fn measured_names(value:&Value)->Option<BTreeSet<String>> {
    value["bodies"].as_array()?.iter().map(|row|row["name"].as_str().map(str::to_owned)).collect()
}

fn same_measurements(a:&Value,b:&Value)->bool {
    let close=|x:f64,y:f64| (x-y).abs()<=1e-6_f64.max(x.abs().max(y.abs())*1e-8);
    let (Some(a),Some(b))=(a["bodies"].as_array(),b["bodies"].as_array()) else{return false;};
    a.len()==b.len() && a.iter().zip(b).all(|(a,b)| {
        a["name"]==b["name"] && a["closed"]==true && b["closed"]==true &&
        a["volume_mm3"].as_f64().zip(b["volume_mm3"].as_f64()).is_some_and(|(x,y)|close(x,y)) &&
        ["min","max"].iter().all(|k|point(&a["bbox"][*k]).zip(point(&b["bbox"][*k]))
            .is_some_and(|(x,y)| x.into_iter().zip(y).all(|(x,y)|close(x,y))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_projection_rejects_bad_geometry_and_compares_by_name() {
        let body=|name:&str,volume:f64|json!({"name":name,"closed":true,"volume_mm3":volume,
            "bbox":{"min":[0,0,0],"max":[1,2,3]},"native_id":"private"});
        let first=normalize_measurement(&json!({"body_count":2,"bodies":[body("B",5.),body("A",6.)]})).unwrap();
        let second=normalize_measurement(&json!({"body_count":2,"bodies":[body("A",6.),body("B",5.)]})).unwrap();
        assert!(same_measurements(&first,&second));
        assert_eq!(measured_names(&first),Some(BTreeSet::from(["A".into(),"B".into()])));
        assert!(!first.to_string().contains("private"));
        let changed=normalize_measurement(&json!({"body_count":2,"bodies":[body("A",7.),body("B",5.)]})).unwrap();
        assert!(!same_measurements(&first,&changed));
        assert!(normalize_measurement(&json!({"body_count":2,"bodies":[body("A",6.),body("A",5.)]})).is_none());
        let mut open=body("A",6.);open["closed"]=json!(false);
        assert!(normalize_measurement(&json!({"body_count":1,"bodies":[open]})).is_none());
        let schema=json!({"id":"x","input":{},"output":{}});
        assert!(matches_schema("x",&schema,&schema));
        assert!(!matches_schema("x",&json!({"id":"x","input":{"changed":true},"output":{}}),&schema));
    }
}

#[cfg(test)]
pub(super) fn qualify_native_reply_faults(cli:&Path){
    let contract:Value=serde_json::from_str(include_str!("../../wasm_contract/manifest.json")).unwrap();
    let schemas=[
        ("solid.box",include_str!("../../wasm_contract/solid.box.json")),
        ("solid.sphere",include_str!("../../wasm_contract/solid.sphere.json")),
        ("inspect.measure",include_str!("../../wasm_contract/inspect.measure.json")),
    ].into_iter().map(|(name,raw)|{
        let mut records:Vec<Value>=serde_json::from_str(raw).unwrap();
        assert_eq!(records.len(),1);assert_eq!(records[0]["id"],name);
        (name.to_owned(),records.remove(0))
    }).collect();
    let mut cases=Vec::new();
    for case in ["foreign-creation","malformed-reply","foreign-measure"]{
        let mut stage=NamedStage::start(cli,&contract,&schemas).unwrap();
        let sphere=json!({"radius":5,"center":[12,-3,7],"body_name":"RoundBody","operation":"new"});
        let boxed=json!({"length":60,"width":40,"height":10,"corner":[-30,-20,-5],
            "body_name":"FixtureBody","operation":"new"});
        if case=="foreign-measure"{stage.call("solid.sphere",&sphere,CALL).unwrap();}
        let (name,params)=match case{
            "foreign-creation"=>("solid.box",boxed),
            "malformed-reply"=>("solid.sphere",sphere),
            _=>("inspect.measure",json!({})),
        };
        let mut observed=None;
        let result=stage.call_with_reply(name,&params,CALL,|session,deadline|{
            let mut raw=session.tool("execute",json!({"command":name,"params":params}),Budget::Callback,deadline)?;
            observed=Some(raw.clone());
            match case{
                "foreign-creation"=>{
                    assert_eq!(raw["bodies"],json!(["FixtureBody"]));
                    raw["bodies"].as_array_mut().unwrap().push(json!("Foreign"));
                },
                "malformed-reply"=>{
                    assert_eq!(raw["bodies"],json!(["RoundBody"]));
                    assert!(super::decode_frame(b"{",1,super::CALLBACK_FRAME).is_err());
                    return Err(StageFailure::Backend);
                },
                _=>{
                    assert_eq!(raw["bodies"][0]["name"],"RoundBody");
                    raw["bodies"][0]["name"]=json!("Foreign");
                },
            }
            Ok(raw)
        });
        assert_eq!(result,Err(StageFailure::Backend),"{case}");
        assert_eq!(stage.call("inspect.measure",&json!({}),CALL),Err(StageFailure::Backend));
        assert!(!stage.ready_to_finish());
        let evidence=stage.discard().unwrap();
        assert_eq!(evidence["saved"],false);assert_eq!(evidence["published"],false);
        assert_eq!(evidence["stage"]["cleanup_verified"],true);
        cases.push(json!({"case":case,"actual_reply":observed.unwrap(),"native":evidence,"latched":true}));
    }
    let evidence=json!({"result":"passed","scope":"actual native reply observed then fault injected at consumer acceptance boundary","cases":cases});
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/staging-named-reply-faults.json",evidence.to_string()).unwrap();
    println!("{evidence}");
}
