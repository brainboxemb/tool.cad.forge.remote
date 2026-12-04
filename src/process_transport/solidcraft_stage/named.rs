//! Test-only named private stage. The shared runtime approves commands;
//! this transport observes the actual backend and projects only its replies.
use super::{Budget, CALL, RUN, Session, StageFailure, read_saved};
use serde_json::{Value,json};
use crate::execution::StageRequest;
use std::{collections::{BTreeMap,BTreeSet},path::{Path,PathBuf},time::{Duration,Instant}};

pub struct NamedStage {
    session: Option<Session>,
    workspace: tempfile::TempDir,
    cli: PathBuf,
    effects: BTreeMap<String,String>,
    version: String,
    reference_registry: String,
    first: Option<Value>,
    request: Option<StageRequest>,
}

impl NamedStage {
    /// Contract and schemas are trusted host inputs from the qualified reference,
    /// not supplied by an authored script. Every selected live schema must match.
    pub fn start(cli: &Path, contract: &Value, schemas: &BTreeMap<String,Value>) -> Result<Self,StageFailure> {
        if !cli.is_absolute() || !cli.is_file() { return Err(StageFailure::Backend); }
        let effects = reviewed_effects(contract,schemas).ok_or(StageFailure::Policy)?;
        let workspace = tempfile::tempdir().map_err(|_|StageFailure::Backend)?;
        let root = workspace.path().canonicalize().map_err(|_|StageFailure::Backend)?;
        let deadline = Instant::now()+RUN;
        let mut session = Session::start_bounded(cli,&root,None,deadline,24,48,48*1024)?;
        let actual = session.tool("version",json!({}),Budget::HostOnly,deadline)?;
        let version = actual["version"].as_str().ok_or(StageFailure::Backend)?;
        if actual["mode"] != "headless" || contract["backend_version"] != version {
            return Err(StageFailure::Policy);
        }
        for (name,expected) in schemas {
            let actual = session.tool("execute",json!({"command":"engine.describe",
                "params":{"command":name}}),Budget::HostOnly,deadline)?;
            if !matches_schema(name,&actual,expected) { return Err(StageFailure::Policy); }
        }
        Ok(Self{session:Some(session),workspace,cli:cli.to_owned(),effects,version:version.to_owned(),
            reference_registry:contract["registry_sha256"].as_str().ok_or(StageFailure::Policy)?.to_owned(),
            first:None,request:None})
    }

    /// Bind the actual private stage to a move-only Run owner request before
    /// any guest callbacks. The trusted host reads the request source first.
    pub fn start_bound(request:StageRequest,contract:&Value,schemas:&BTreeMap<String,Value>)->Result<Self,StageFailure>{
        if Instant::now()>=request.deadline(){return Err(StageFailure::Timeout);}
        let mut stage=Self::start(request.cli(),contract,schemas)?;
        stage.request=Some(request);
        Ok(stage)
    }

    pub fn version(&self) -> &str { &self.version }
    /// Digest of the pinned reviewed reference; NOT a live registry hash.
    pub fn reference_registry(&self) -> &str { &self.reference_registry }

    /// Called only with a shared-host approved NamedCommand in the qualification
    /// harness. The local allowlist is derived from the same verified manifest.
    pub fn call(&mut self, name: &str, params: &Value, remaining: Duration) -> Result<Value,StageFailure> {
        if remaining.is_zero() { return Err(StageFailure::Timeout); }
        if self.first.is_some() { return Err(StageFailure::Sequence); }
        if !params.is_object() { return Err(StageFailure::Policy); }
        let effect = self.effects.get(name).ok_or(StageFailure::Policy)?;
        let deadline = Instant::now()+remaining.min(CALL);
        let value = self.session.as_mut().ok_or(StageFailure::Sequence)?.tool("execute",
            json!({"command":name,"params":params}),Budget::Callback,deadline)?;
        match effect.as_str() {
            "create_body" => normalize_creation(&value).ok_or(StageFailure::Backend),
            "measure" => {
                let normalized = normalize_measurement(&value).ok_or(StageFailure::Backend)?;
                self.first = Some(normalized.clone());
                Ok(normalized)
            }
            _ => Err(StageFailure::Policy),
        }
    }

    /// Independent reopen evidence only. No desktop publication permit.
    pub fn finish(self, deadline: Instant, owned: &BTreeSet<String>) -> Result<Value,StageFailure> {
        Ok(self.verify(deadline,owned)?.evidence)
    }

    pub fn finish_bound(self,owned:&BTreeSet<String>)->Result<VerifiedNamedStage,StageFailure>{
        let deadline=self.request.as_ref().ok_or(StageFailure::Sequence)?.deadline();
        let saved=self.verify(deadline,owned)?;
        if saved.request.is_none(){return Err(StageFailure::Sequence);}
        Ok(VerifiedNamedStage(saved))
    }

    fn verify(mut self, deadline:Instant,owned:&BTreeSet<String>)->Result<SavedStage,StageFailure>{
        let first = self.first.take().ok_or(StageFailure::Sequence)?;
        if measured_names(&first).as_ref() != Some(owned) { return Err(StageFailure::Backend); }
        if Instant::now() >= deadline { return Err(StageFailure::Timeout); }
        let root = self.workspace.path().canonicalize().map_err(|_|StageFailure::Backend)?;
        let path = root.join("named-model.sc");
        let mut session = self.session.take().ok_or(StageFailure::Sequence)?;
        session.save(&path,deadline)?;
        let stage = session.finish()?;
        let before = read_saved(&path).map_err(|_|StageFailure::Backend)?;
        let mut reopen = Session::start(&self.cli,&root,Some(&path),deadline)?;
        let measure_name = self.effects.iter().find(|(_,effect)| effect.as_str()=="measure")
            .map(|(name,_)|name).ok_or(StageFailure::Policy)?;
        let raw = reopen.tool("execute",json!({"command":measure_name,"params":{}}),Budget::Callback,deadline)?;
        let second = normalize_measurement(&raw).ok_or(StageFailure::Backend)?;
        let reopened = reopen.finish()?;
        if Instant::now()>=deadline { return Err(StageFailure::Timeout); }
        if !same_measurements(&first,&second) || read_saved(&path).map_err(|_|StageFailure::Backend)?!=before {
            return Err(StageFailure::Backend);
        }
        let evidence=json!({"stage":stage,"reopen":reopened,"staged_geometry":first,"geometry":second,
            "saved_bytes":before.len(),"saved_file_unchanged":true,"published":false,
            "backend":{"version":self.version,"reviewed_reference_registry_sha256":self.reference_registry,
                "live_selected_schemas_matched":true}});
        Ok(SavedStage{workspace:self.workspace,path,bytes:before,evidence,
            version:self.version,request:self.request})
    }

    pub fn discard(mut self) -> Result<Value,StageFailure> {
        let stage = self.session.take().ok_or(StageFailure::Sequence)?.finish()?;
        if self.workspace.path().join("named-model.sc").exists() { return Err(StageFailure::Backend); }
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

/// Opaque, private, independently reopened bytes; no Clone, raw path or
/// publication method is exposed to the trusted qualification consumer.
pub struct VerifiedNamedStage(SavedStage);
impl VerifiedNamedStage {
    pub fn evidence(&self)->&Value{&self.0.evidence}
    pub(crate) fn request(&self)->&StageRequest{self.0.request.as_ref().expect("bound stage")}
    pub(crate) fn publish(self)->Result<crate::execution::BuildOutput,String>{
        let SavedStage{workspace,path,bytes,evidence,version,request}=self.0;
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
}

fn reviewed_effects(contract:&Value,schemas:&BTreeMap<String,Value>)->Option<BTreeMap<String,String>> {
    let commands = contract["commands"].as_object()?;
    if contract["schema"]!=1 || commands.is_empty() || commands.len()>32 || commands.len()!=schemas.len() { return None; }
    let mut effects = BTreeMap::new();
    for (name,row) in commands {
        let effect = row["effect"].as_str()?;
        if !matches!(effect,"create_body"|"measure") || !matches_schema(name,schemas.get(name)?,schemas.get(name)?) {
            return None;
        }
        effects.insert(name.clone(),effect.to_owned());
    }
    (effects.values().filter(|e|e.as_str()=="measure").count()==1).then_some(effects)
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
        // Preserve actual inventories, including duplicates, for shared policy.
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
