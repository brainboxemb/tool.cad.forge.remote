//! Consumer-owned reviewed command admission. No Wasmtime, CAD I/O, or geometry
//! formulas: preserve the qualified literal new-body scope during API migration.
use super::{StageFailure,measured_names};
use serde_json::{Map,Value};
use std::collections::BTreeSet;
mod parameters;
use parameters::Parameters;

const MAX_BODIES:usize=8;
const MAX_DIM:f64=1000.0;
const MAX_COORD:f64=10000.0;

pub(super) struct Creation{body:String,references:BTreeSet<String>}
pub(super) enum Admission{Create(Creation),Declare(String,f64),Measure}

pub(super) struct StagePolicy{
    commands:Map<String,Value>,
    measure:String,
    owned:BTreeSet<String>,
    measured:bool,
    parameters:Parameters,
}

impl StagePolicy{
    /// Only trusted, reviewed build data can construct this policy.
    pub(super) fn new(contract:&Value)->Result<Self,StageFailure>{
        let (commands,measure)=reviewed_commands(contract).ok_or(StageFailure::Policy)?;
        Ok(Self{commands,measure,owned:BTreeSet::new(),measured:false,parameters:Parameters::default()})
    }

    pub(super) fn measure_name(&self)->&str{&self.measure}
    pub(super) fn bodies(&self)->&BTreeSet<String>{&self.owned}
    pub(super) fn finished(&self)->bool{self.measured&&!self.owned.is_empty()}

    pub(super) fn has_parameters(&self)->bool{!self.parameters.empty()}
    pub(super) fn parameter_snapshot(&self,table:&Value)->Option<Value>{self.parameters.snapshot(table)}

    /// Return a local admission only for the exact reviewed effect and fields.
    /// No guest-provided document, path, wildcard target or effect is allowed.
    pub(super) fn admit(&self,name:&str,params:&Value)->Result<Admission,StageFailure>{
        if self.measured{return Err(StageFailure::Sequence);}
        let grant=self.commands.get(name).ok_or(StageFailure::Policy)?;
        let params=params.as_object().ok_or(StageFailure::Policy)?;
        if grant["effect"]=="measure"{
            if !params.is_empty()||self.owned.is_empty(){return Err(StageFailure::Policy);}
            return Ok(Admission::Measure);
        }
        if grant["effect"]=="create_parameter"{
            if !self.owned.is_empty(){return Err(StageFailure::Sequence);}
            let (name,value)=self.parameters.declaration(params).ok_or(StageFailure::Policy)?;
            return Ok(Admission::Declare(name,value));
        }
        if self.owned.len()>=MAX_BODIES{return Err(StageFailure::Quota);}
        let creation=creation(grant,params,&self.parameters).ok_or(StageFailure::Policy)?;
        if self.owned.contains(&creation.body){return Err(StageFailure::Policy);}
        Ok(Admission::Create(creation))
    }

    /// Check the normalized actual native reply, never a guest claim.
    /// The caller latches every failure before another native request.
    pub(super) fn accept(&mut self,admission:Admission,reply:&Value)->Result<(),StageFailure>{
        if self.measured{return Err(StageFailure::Sequence);}
        let row=reply.as_object().ok_or(StageFailure::Backend)?;
        match admission{
            Admission::Declare(name,value)=>{self.parameters.confirm(name,value,reply).ok_or(StageFailure::Backend)?;}
            Admission::Create(Creation{body,references})=>{
                let mut expected=self.owned.clone();
                if !expected.insert(body.clone())||expected.len()>MAX_BODIES
                    ||row.len()!=4||row.get("bodies").and_then(names).as_ref()!=Some(&expected)
                    ||row.get("created_bodies").and_then(names)!=Some(BTreeSet::from([body]))
                    ||!row.get("changed_bodies").and_then(names).is_some_and(|s|s.is_empty())
                    ||!row.get("removed_bodies").and_then(names).is_some_and(|s|s.is_empty()){
                    return Err(StageFailure::Backend);
                }
                self.owned=expected;
                self.parameters.record_references(references);
            }
            Admission::Measure=>{
                if self.owned.is_empty()||row.len()!=2||row.get("body_count").and_then(Value::as_u64)!=Some(self.owned.len() as u64)
                    ||measured_names(reply).as_ref()!=Some(&self.owned){
                    return Err(StageFailure::Backend);
                }
                // NamedStage already validated closed finite measurements and
                // duplicate-free rows; its independent reopen remains required.
                self.measured=true;
            }
        }
        Ok(())
    }
}

fn reviewed_commands(contract:&Value)->Option<(Map<String,Value>,String)>{
    let root=contract.as_object()?;
    if root.len()!=5||root.get("schema")?.as_u64()!=Some(1)
        ||root.get("backend_version")?.as_str()?.is_empty()
        ||!hex(root.get("registry_sha256")?.as_str()?,64)
        ||!hex(root.get("reference_revision")?.as_str()?,40){return None;}
    let commands=root.get("commands")?.as_object()?;
    if commands.is_empty()||commands.len()>32{return None;}
    let mut measure=None;
    for (name,grant) in commands{
        if name.is_empty()||name.len()>64||!name.bytes().all(|b|
            b.is_ascii_lowercase()||b.is_ascii_digit()||matches!(b,b'.'|b'_'|b'-')){return None;}
        let grant=grant.as_object()?;
        if grant.len()!=4||!hex(grant.get("blob")?.as_str()?,40)
            ||!(1..=128*1024).contains(&grant.get("bytes")?.as_u64()?){return None;}
        let variants=grant.get("variants")?.as_array()?;
        match grant.get("effect")?.as_str()?{
            "measure"=>{
                if measure.is_some()||variants.len()!=1||!variants[0].as_object()?.is_empty(){return None;}
                measure=Some(name.clone());
            }
            "create_parameter"=>{
                if name!="parameters.add"||variants.len()!=1||variants[0]!=serde_json::json!({"name":"identifier","expression":"length","unit":"mm"}){return None;}
            }
            "create_body"=>{
                if variants.is_empty()||variants.len()>4{return None;}
                for (i,variant) in variants.iter().enumerate(){
                    let fields=variant.as_object()?;
                    if fields.is_empty()||fields.len()>8||variants[..i].contains(variant){return None;}
                    for (field,kind) in fields{
                        if !valid_name(field)||matches!(field.as_str(),"operation"|"body_name")
                            ||!matches!(kind.as_str(),Some("length"|"point"|"length_ref"|"point_expr")){return None;}
                    }
                }
            }
            _=>return None,
        }
    }
    Some((commands.clone(),measure?))
}

fn creation(grant:&Value,params:&Map<String,Value>,parameters:&Parameters)->Option<Creation>{
    if params.get("operation")?.as_str()? != "new"{return None;}
    let body=params.get("body_name")?.as_str()?;
    if !valid_name(body){return None;}
    for variant in grant["variants"].as_array()?{
        let fields=variant.as_object()?;
        if params.len()!=fields.len()+2{continue;}
        let mut references=BTreeSet::new();
        if fields.iter().all(|(key,kind)|{
            params.get(key).is_some_and(|v|match kind.as_str(){
                Some("length")=>v.as_f64().is_some_and(|n|n.is_finite()&&n>0.0&&n<=MAX_DIM),
                Some("point")=>v.as_array().is_some_and(|p|p.len()==3&&p.iter().all(|v|
                    v.as_f64().is_some_and(|n|n.is_finite()&&n.abs()<=MAX_COORD))),
                Some("length_ref")=>parameters.length_ref(v,&mut references).is_some(),
                Some("point_expr")=>parameters.point_expr(v,&mut references).is_some(),
                _=>false,
            })
        }){
            return Some(Creation{body:body.to_owned(),references});
        }
    }
    None
}

fn valid_name(name:&str)->bool{
    !name.is_empty()&&name.len()<=64&&name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')
}
fn hex(value:&str,len:usize)->bool{
    value.len()==len&&value.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))
}
fn names(value:&Value)->Option<BTreeSet<String>>{
    let rows=value.as_array()?;
    if rows.len()>MAX_BODIES{return None;}
    let mut set=BTreeSet::new();
    for row in rows{
        let name=row.as_str()?;
        if !valid_name(name)||!set.insert(name.to_owned()){return None;}
    }
    Some(set)
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    fn manifest()->Value{serde_json::from_str(include_str!("../../../wasm_contract/manifest.json")).unwrap()}
    fn policy()->StagePolicy{StagePolicy::new(&manifest()).unwrap()}
    fn sphere(name:&str)->Value{json!({"radius":5,"center":[0,0,0],"body_name":name,"operation":"new"})}
    fn creation_reply(name:&str,bodies:&[&str])->Value{
        json!({"created_bodies":[name],"changed_bodies":[],"removed_bodies":[],"bodies":bodies})
    }
    #[test]
    fn reviewed_variants_are_data_not_shape_dispatch(){
        let mut data=manifest();
        data["commands"]["solid.future"]=data["commands"]["solid.sphere"].clone();
        let p=StagePolicy::new(&data).unwrap();
        assert!(matches!(p.admit("solid.future",&sphere("Round")),Ok(Admission::Create(_))));
        data["commands"]["solid.future"]["variants"][0]["radius"]=json!("expression");
        assert!(matches!(StagePolicy::new(&data),Err(StageFailure::Policy)));
    }
    #[test]
    fn unknown_and_unreviewed_arguments_never_receive_admission(){
        let p=policy();
        assert!(matches!(p.admit("document.open",&json!({})),Err(StageFailure::Policy)));
        assert!(matches!(p.admit("inspect.measure",&json!({})),Err(StageFailure::Policy)));
        for (field,value) in [("radius",json!("5 mm")),("radius",json!(-1)),("operation",json!("cut")),
            ("body_name",json!("../x")),("center",json!([0,0,10001])),("targets",json!(["*"]))]{
            let mut input=sphere("Round");input[field]=value;
            assert!(matches!(p.admit("solid.sphere",&input),Err(StageFailure::Policy)));
        }
        assert!(p.bodies().is_empty());
    }
    #[test]
    fn native_inventories_cannot_introduce_foreign_or_duplicate_bodies(){
        let mut p=policy();
        for reply in [creation_reply("Round",&["Round","Foreign"]),creation_reply("Round",&["Round","Round"]),
            creation_reply("Foreign",&["Round"]),json!({})]{
            let admission=p.admit("solid.sphere",&sphere("Round")).unwrap();
            assert_eq!(p.accept(admission,&reply),Err(StageFailure::Backend));
            assert!(p.bodies().is_empty());
        }
        let admission=p.admit("solid.sphere",&sphere("Round")).unwrap();
        p.accept(admission,&creation_reply("Round",&["Round"])).unwrap();
        assert!(matches!(p.admit("solid.sphere",&sphere("Round")),Err(StageFailure::Policy)));
        let admission=p.admit("inspect.measure",&json!({})).unwrap();
        assert_eq!(p.accept(admission,&json!({"body_count":1,"bodies":[{"name":"Foreign"}]})),Err(StageFailure::Backend));
        assert!(!p.finished());
        // Measurement normalization is separately tested in NamedStage.
        let admission=p.admit("inspect.measure",&json!({})).unwrap();
        p.accept(admission,&json!({"body_count":1,"bodies":[{"name":"Round"}]})).unwrap();
        assert!(p.finished());
        assert!(matches!(p.admit("solid.sphere",&sphere("Other")),Err(StageFailure::Sequence)));
    }
    #[test]
    fn unchanged_literal_manifest_still_denies_parameter_authority(){
        let p=policy();
        assert!(matches!(p.admit("parameters.add",&json!({"name":"height_mm","unit":"mm","expression":10})),Err(StageFailure::Policy)));
        let symbolic=json!({"length":40,"width":30,"height":"height_mm","center":[0,0,"(-(-(height_mm * 0.5)))"],"body_name":"Box","operation":"new"});
        assert!(matches!(p.admit("solid.box",&symbolic),Err(StageFailure::Policy)));
    }
    #[test]
    fn body_quota_is_local_to_the_transaction(){
        let mut p=policy();
        for i in 0..MAX_BODIES{
            let name=format!("Body{i}");
            let admission=p.admit("solid.sphere",&sphere(&name)).unwrap();
            let mut expected=p.bodies().iter().cloned().collect::<Vec<_>>();
            expected.push(name.clone());
            let names=expected.iter().map(String::as_str).collect::<Vec<_>>();
            p.accept(admission,&creation_reply(&name,&names)).unwrap();
        }
        assert!(matches!(p.admit("solid.sphere",&sphere("Over")),Err(StageFailure::Quota)));
        assert!(matches!(p.admit("inspect.measure",&json!({})),Ok(Admission::Measure)));
    }
}
