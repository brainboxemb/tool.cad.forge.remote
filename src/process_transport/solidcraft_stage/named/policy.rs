//! Consumer-owned reviewed command admission. No Wasmtime, CAD I/O, or geometry
//! formulas: preserve the qualified literal new-body scope during API migration.
use super::{StageFailure,measured_names};
use serde_json::{Map,Value};
use std::collections::BTreeSet;
mod parameters;
use parameters::{Parameters,Declaration};
mod sketches;
use sketches::{Sketches,SketchAdmission};

const MAX_BODIES:usize=8;
const MAX_DIM:f64=1000.0;
const MAX_COORD:f64=10000.0;

pub(super) struct BodyDelta{
    created:BTreeSet<String>,changed:BTreeSet<String>,removed:BTreeSet<String>,
    references:BTreeSet<String>,
}
pub(super) enum Admission{Bodies(BodyDelta),Declare(Declaration),Sketch(SketchAdmission,BTreeSet<String>),Extrude(Extrusion),Measure}
pub(super) struct Extrusion{
    expected_name:Option<String>,
    targets:BTreeSet<String>,
    references:BTreeSet<String>,
}

pub(super) struct StagePolicy{
    commands:Map<String,Value>,
    measure:String,
    owned:BTreeSet<String>,
    measured:bool,
    parameters:Parameters,
    sketches:Sketches,
}

impl StagePolicy{
    /// Only trusted, reviewed build data can construct this policy.
    pub(super) fn new(contract:&Value)->Result<Self,StageFailure>{
        let (commands,measure)=reviewed_commands(contract).ok_or(StageFailure::Policy)?;
        Ok(Self{commands,measure,owned:BTreeSet::new(),measured:false,parameters:Parameters::default(),sketches:Sketches::default()})
    }

    pub(super) fn measure_name(&self)->&str{&self.measure}
    pub(super) fn bodies(&self)->&BTreeSet<String>{&self.owned}
    pub(super) fn finished(&self)->bool{self.measured&&!self.owned.is_empty()&&!self.sketches.active()}

    pub(super) fn has_parameters(&self)->bool{!self.parameters.empty()}
    pub(super) fn parameter_snapshot(&self,table:&Value)->Option<Value>{self.parameters.snapshot(table)}

    /// Return a local admission only for the exact reviewed effect and fields.
    /// No guest-provided document, path, wildcard target or effect is allowed.
    pub(super) fn admit(&self,name:&str,params:&Value)->Result<Admission,StageFailure>{
        if self.measured{return Err(StageFailure::Sequence);}
        let grant=self.commands.get(name).ok_or(StageFailure::Policy)?;
        let params=params.as_object().ok_or(StageFailure::Policy)?;
        if grant["effect"]=="sketch"{
            let (admission,refs)=self.sketches.admit(grant,params,&self.parameters).ok_or(StageFailure::Policy)?;
            return Ok(Admission::Sketch(admission,refs));
        }
        if self.sketches.active(){return Err(StageFailure::Sequence);}
        if grant["effect"]=="sketch_extrusion"{
            return self.admit_extrusion(grant,params).map(Admission::Extrude).ok_or(StageFailure::Policy);
        }
        if grant["effect"]=="measure"{
            if !params.is_empty()||self.owned.is_empty(){return Err(StageFailure::Policy);}
            return Ok(Admission::Measure);
        }
        if grant["effect"]=="create_parameter"{
            if !self.owned.is_empty(){return Err(StageFailure::Sequence);}
            let variants=grant["variants"].as_array().ok_or(StageFailure::Policy)?;
            let declaration=self.parameters.declaration(params,variants).ok_or(StageFailure::Policy)?;
            return Ok(Admission::Declare(declaration));
        }
        let delta=if grant["effect"]=="body_mutation"{
            mutation(grant,params,&self.parameters,&self.owned).ok_or(StageFailure::Policy)?
        }else{
            if self.owned.len()>=MAX_BODIES{return Err(StageFailure::Quota);}
            creation(grant,params,&self.parameters).ok_or(StageFailure::Policy)?
        };
        if self.owned.len()+delta.created.len()>MAX_BODIES{return Err(StageFailure::Quota);}
        if delta.inventory(&self.owned).is_none(){return Err(StageFailure::Policy);}
        Ok(Admission::Bodies(delta))
    }

    fn admit_extrusion(&self,grant:&Value,params:&Map<String,Value>)->Option<Extrusion>{
        let operation=params.get("operation")?.as_str()?;
        for variant in grant["variants"].as_array()?{
            if variant["operation"]!=operation{continue;}
            let fields=variant["fields"].as_object()?;
            let changing=variant["transition"]=="change";
            if params.len()!=fields.len()+if changing{2}else{1}{continue;}
            let mut references=BTreeSet::new();
            if !fields.iter().all(|(key,kind)|params.get(key).is_some_and(|v|
                self.sketches.field(kind,v,&self.parameters,&mut references))){continue;}
            let targets=if changing{
                let targets=names(params.get("targets")?)?;
                if targets.len()!=1||!targets.is_subset(&self.owned){continue;}
                targets
            }else{
                if self.owned.len()>=MAX_BODIES{continue;}
                BTreeSet::new()
            };
            let expected_name=params.get("body_name").and_then(Value::as_str).map(str::to_owned);
            if expected_name.as_ref().is_some_and(|n|self.owned.contains(n)){continue;}
            return Some(Extrusion{expected_name,targets,references});
        }
        None
    }

    /// Check the normalized actual native reply, never a guest claim.
    /// The caller latches every failure before another native request.
    pub(super) fn accept(&mut self,admission:Admission,reply:&Value)->Result<(),StageFailure>{
        if self.measured{return Err(StageFailure::Sequence);}
        let row=reply.as_object().ok_or(StageFailure::Backend)?;
        match admission{
            Admission::Declare(declaration)=>{self.parameters.confirm(declaration,reply).ok_or(StageFailure::Backend)?;}
            Admission::Sketch(admission,refs)=>{
                self.sketches.accept(admission,reply).ok_or(StageFailure::Backend)?;
                self.parameters.record_references(refs);
            }
            Admission::Extrude(extrusion)=>{
                let created=row.get("created_bodies").and_then(names).ok_or(StageFailure::Backend)?;
                let changed=row.get("changed_bodies").and_then(names).ok_or(StageFailure::Backend)?;
                let removed=row.get("removed_bodies").and_then(names).ok_or(StageFailure::Backend)?;
                let inventory=row.get("bodies").and_then(names).ok_or(StageFailure::Backend)?;
                if !removed.is_empty()||changed!=extrusion.targets
                    ||(extrusion.targets.is_empty()&&created.is_empty())
                    ||(!extrusion.targets.is_empty()&&!created.is_empty())
                    ||extrusion.expected_name.as_ref().is_some_and(|name|created!=BTreeSet::from([name.clone()])){
                    return Err(StageFailure::Backend);
                }
                let delta=BodyDelta{created,changed,removed,references:extrusion.references};
                let expected=delta.inventory(&self.owned).ok_or(StageFailure::Backend)?;
                if expected!=inventory{return Err(StageFailure::Backend);}
                self.sketches.accept_extrusion_feature(reply).ok_or(StageFailure::Backend)?;
                self.owned=expected;
                self.parameters.record_references(delta.references);
            }
            Admission::Bodies(delta)=>{
                let expected=delta.inventory(&self.owned).ok_or(StageFailure::Policy)?;
                if row.len()!=4||row.get("bodies").and_then(names).as_ref()!=Some(&expected)
                    ||row.get("created_bodies").and_then(names).as_ref()!=Some(&delta.created)
                    ||row.get("changed_bodies").and_then(names).as_ref()!=Some(&delta.changed)
                    ||row.get("removed_bodies").and_then(names).as_ref()!=Some(&delta.removed){
                    return Err(StageFailure::Backend);
                }
                self.owned=expected;
                self.parameters.record_references(delta.references);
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
                if name!="parameters.add"||variants.is_empty()||variants.len()>4{return None;}
                for (i,variant) in variants.iter().enumerate(){
                    if variants[..i].contains(variant)||!valid_parameter_variant(variant){return None;}
                }
            }
            "sketch_extrusion"=>{
                if name!="solid.extrude"||variants.is_empty()||variants.len()>8{return None;}
                for (i,variant) in variants.iter().enumerate(){
                    if variants[..i].contains(variant)||!valid_extrusion_variant(variant){return None;}
                }
            }
            "sketch"=>{
                if variants.is_empty()||variants.len()>8{return None;}
                for (i,variant) in variants.iter().enumerate(){
                    if variants[..i].contains(variant)||!sketches::valid_variant(name,variant){return None;}
                }
            }
            "body_mutation"=>{
                if variants.is_empty()||variants.len()>8{return None;}
                for (i,variant) in variants.iter().enumerate(){
                    if variants[..i].contains(variant)||!valid_mutation_variant(variant){return None;}
                }
            }
            "create_body"=>{
                if variants.is_empty()||variants.len()>4{return None;}
                for (i,variant) in variants.iter().enumerate(){
                    let fields=variant.as_object()?;
                    if fields.is_empty()||fields.len()>8||variants[..i].contains(variant){return None;}
                    for (field,kind) in fields{
                        if !valid_name(field)||matches!(field.as_str(),"operation"|"body_name")
                            ||!matches!(kind.as_str(),Some("length"|"point"|"length_ref"|"point_expr"|"length_expr")){return None;}
                    }
                }
            }
            _=>return None,
        }
    }
    Some((commands.clone(),measure?))
}

fn valid_extrusion_variant(v:&Value)->bool{
    let Some(row)=v.as_object()else{return false;};
    let Some(fields)=v["fields"].as_object()else{return false;};
    if row.len()!=3||!matches!((v["transition"].as_str(),v["operation"].as_str()),
        (Some("create"),Some("new"))|(Some("change"),Some("cut"|"join"|"intersect"))){return false;}
    if fields.get("sketch").and_then(Value::as_str)!=Some("sketch_ref")
        ||fields.get("direction").and_then(Value::as_str)!=Some("direction"){return false;}
    let through=fields.contains_key("through_all");
    if through==fields.contains_key("distance")
        ||(through&&v["operation"]!="cut")
        ||(fields.contains_key("body_name")&&v["transition"]!="create"){return false;}
    fields.iter().all(|(key,kind)|matches!((key.as_str(),kind.as_str()),
        ("sketch",Some("sketch_ref"))|("direction",Some("direction"))|
        ("distance",Some("length"|"length_expr"))|("through_all",Some("true"))|
        ("body_name",Some("identifier"))|("taper",Some("angle"))))
}

fn valid_parameter_variant(v:&Value)->bool{
    v.as_object().is_some_and(|row|row.len()==3)&&v["name"]=="identifier"&&matches!(
        (v["expression"].as_str(),v["unit"].as_str()),
        (Some("length"|"length_expr"|"signed_length"),Some("mm"))|(Some("ratio"),Some("")))
}

impl BodyDelta{
    fn inventory(&self,owned:&BTreeSet<String>)->Option<BTreeSet<String>>{
        if !self.created.is_disjoint(owned)||!self.changed.is_subset(owned)
            ||!self.removed.is_subset(owned)||!self.changed.is_disjoint(&self.removed)
            ||!self.created.is_disjoint(&self.changed)||!self.created.is_disjoint(&self.removed){
            return None;
        }
        let mut next=owned.clone();
        next.extend(self.created.iter().cloned());
        for body in &self.removed{next.remove(body);}
        (!next.is_empty()&&next.len()<=MAX_BODIES).then_some(next)
    }
}

fn creation(grant:&Value,params:&Map<String,Value>,parameters:&Parameters)->Option<BodyDelta>{
    if params.get("operation")?.as_str()? != "new"{return None;}
    let body=params.get("body_name")?.as_str()?;
    if !valid_name(body){return None;}
    for variant in grant["variants"].as_array()?{
        let fields=variant.as_object()?;
        if params.len()!=fields.len()+2{continue;}
        let mut references=BTreeSet::new();
        if fields.iter().all(|(key,kind)|params.get(key).is_some_and(|v|field(kind,v,parameters,&mut references))){
            return Some(BodyDelta{created:BTreeSet::from([body.to_owned()]),changed:BTreeSet::new(),
                removed:BTreeSet::new(),references});
        }
    }
    None
}

// Manifest variants describe native effects, never shape algorithms. The
// operation-specific control fields are separate from typed argument fields.
fn valid_mutation_variant(variant:&Value)->bool{
    let Some(row)=variant.as_object()else{return false;};
    if row.len()!=3{return false;}
    if !matches!((variant["transition"].as_str(),variant["operation"].as_str()),
        (Some("create"),Some("new"))|(Some("change"),Some("join"|"intersect"|"cut"))|(Some("consume"),Some("cut"|"join"|"intersect"))){
        return false;
    }
    let Some(fields)=variant["fields"].as_object()else{return false;};
    fields.len()<=8&&fields.iter().all(|(key,kind)|valid_name(key)&&
        !matches!(key.as_str(),"operation"|"body_name"|"targets"|"target"|"tools"|"keep_tools")&&
        matches!(kind.as_str(),Some("length"|"point"|"length_ref"|"point_expr"|"length_expr"|"axis")))
}

fn mutation(grant:&Value,params:&Map<String,Value>,parameters:&Parameters,owned:&BTreeSet<String>)->Option<BodyDelta>{
    let operation=params.get("operation")?.as_str()?;
    for variant in grant["variants"].as_array()?{
        if variant["operation"]!=operation{continue;}
        let fields=variant["fields"].as_object()?;
        let controls=match variant["transition"].as_str()?{"create"|"change"=>2,"consume"=>4,_=>return None};
        if params.len()!=fields.len()+controls{continue;}
        let mut references=BTreeSet::new();
        if !fields.iter().all(|(key,kind)|params.get(key).is_some_and(|v|field(kind,v,parameters,&mut references))){
            continue;
        }
        let mut delta=BodyDelta{created:BTreeSet::new(),changed:BTreeSet::new(),removed:BTreeSet::new(),references};
        match variant["transition"].as_str()?{
            "create"=>{
                let body=params.get("body_name")?.as_str()?;
                if !valid_name(body)||owned.contains(body){continue;}
                delta.created.insert(body.to_owned());
            }
            "change"=>{
                let targets=names(params.get("targets")?)?;
                // This slice admits one explicit target; no wildcard/all/implicit active selection.
                if targets.len()!=1||!targets.is_subset(owned){continue;}
                delta.changed=targets;
            }
            "consume"=>{
                let target=params.get("target")?.as_str()?;
                let tools=names(params.get("tools")?)?;
                if params.get("keep_tools")?.as_bool()!=Some(false)||!owned.contains(target)
                    ||tools.is_empty()||!tools.is_subset(owned)||tools.contains(target){continue;}
                delta.changed.insert(target.to_owned());
                delta.removed=tools;
            }
            _=>return None,
        }
        return Some(delta);
    }
    None
}

fn field(kind:&Value,v:&Value,parameters:&Parameters,references:&mut BTreeSet<String>)->bool{
    match kind.as_str(){
        Some("length")=>v.as_f64().is_some_and(|n|n.is_finite()&&n>0.0&&n<=MAX_DIM),
        Some("point")=>v.as_array().is_some_and(|p|p.len()==3&&p.iter().all(|v|
            v.as_f64().is_some_and(|n|n.is_finite()&&n.abs()<=MAX_COORD))),
        Some("length_ref")=>parameters.length_ref(v,references).is_some(),
        Some("point_expr")=>parameters.point_expr(v,references).is_some(),
        Some("length_expr")=>parameters.length_expr(v,references).is_some(),
        Some("axis")=>matches!(v.as_str(),Some("X"|"Y"|"Z")),
        _=>false,
    }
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
        assert!(matches!(p.admit("solid.future",&sphere("Round")),Ok(Admission::Bodies(_))));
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
    fn native_all_bodies_touched_remains_outside_reviewed_authority(){
        // SolidCraft 0.57 adds an optional implicit all-body target selector.
        // Neither the literal grant nor explicit CSG target grant may admit it.
        let literal=policy();
        for flag in [true,false]{
            let mut input=sphere("Round");
            input["all_bodies_touched"]=json!(flag);
            assert!(matches!(literal.admit("solid.sphere",&input),Err(StageFailure::Policy)));
        }
        let manifest:Value=serde_json::from_str(include_str!("../../../../tests/fixtures/catalog/csg-cube/manifest.json")).unwrap();
        let mut csg=StagePolicy::new(&manifest).unwrap();
        let a=csg.admit("solid.sphere",&sphere("Round")).unwrap();
        csg.accept(a,&creation_reply("Round",&["Round"])).unwrap();
        let explicit=json!({"operation":"intersect","targets":["Round"],"length":4,
            "width":4,"height":4,"center":[0,0,0]});
        assert!(matches!(csg.admit("solid.box",&explicit),Ok(Admission::Bodies(_))));
        for flag in [true,false]{
            let mut input=explicit.clone();
            input["all_bodies_touched"]=json!(flag);
            assert!(matches!(csg.admit("solid.box",&input),Err(StageFailure::Policy)));
            input.as_object_mut().unwrap().remove("targets");
            assert!(matches!(csg.admit("solid.box",&input),Err(StageFailure::Policy)));
        }
        assert_eq!(csg.bodies(),&BTreeSet::from(["Round".into()]));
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
    fn native_parametric_box_uses_typed_owned_ratios_and_lengths(){
        let mut m:Value=serde_json::from_str(include_str!("../../../wasm_editor_contract/manifest.json")).unwrap();
        let ratio=json!({"name":"scale_ratio","unit":"","expression":2});
        let mut literal=StagePolicy::new(&m).unwrap();
        assert!(matches!(literal.admit("parameters.add",&ratio),Err(StageFailure::Policy)));
        let width=json!({"name":"width_mm","unit":"mm","expression":60});
        let a=literal.admit("parameters.add",&width).unwrap();
        literal.accept(a,&json!({"name":"width_mm","unit":"mm","value":60,"display_value":60})).unwrap();
        let derived=json!({"name":"inner_mm","unit":"mm","expression":"(width_mm - 6 mm)"});
        assert!(matches!(literal.admit("parameters.add",&derived),Err(StageFailure::Policy)));
        m["commands"]["parameters.add"]["variants"].as_array_mut().unwrap().extend([
            json!({"name":"identifier","expression":"ratio","unit":""}),
            json!({"name":"identifier","expression":"length_expr","unit":"mm"}),
        ]);
        m["commands"]["solid.box"]["variants"].as_array_mut().unwrap().push(
            json!({"length":"length_expr","width":"length_expr","height":"length_expr","center":"point_expr"}));
        let mut p=StagePolicy::new(&m).unwrap();
        for (name,unit,n) in [("width_mm","mm",60.),("wall_mm","mm",3.),("height_mm","mm",10.),("scale_ratio","",2.)]{
            let args=json!({"name":name,"unit":unit,"expression":n});
            let a=p.admit("parameters.add",&args).unwrap();
            assert_eq!(p.accept(a,&json!({"name":name,"unit":"deg","value":n,"display_value":n})),Err(StageFailure::Backend));
            let a=p.admit("parameters.add",&args).unwrap();
            p.accept(a,&json!({"name":name,"unit":unit,"value":n,"display_value":n})).unwrap();
        }
        let derived=json!({"name":"inner_mm","unit":"mm","expression":"(width_mm - (2 * wall_mm))"});
        for bad in ["width_mm + scale_ratio","width_mm * height_mm","unknown_mm","inner_mm","scale_ratio","width_mm / 0"]{
            let mut args=derived.clone();args["expression"]=json!(bad);
            assert!(matches!(p.admit("parameters.add",&args),Err(StageFailure::Policy)),"{bad}");
        }
        let a=p.admit("parameters.add",&derived).unwrap();
        p.accept(a,&json!({"name":"inner_mm","unit":"mm","value":54,"display_value":54})).unwrap();
        // Both existing native request shape (inlined derived value) and
        // upstream connector fixture (named derived value) must be admitted.
        let mut box_args=json!({"length":"(width_mm - (2 * wall_mm))",
            "width":"((width_mm + (width_mm - (2 * wall_mm))) / 2)",
            "height":"((height_mm / 2) * scale_ratio)",
            "center":[0,0,0],"body_name":"Box","operation":"new"});
        assert!(p.admit("solid.box",&box_args).is_ok());
        box_args["length"]=json!("inner_mm");
        box_args["width"]=json!("((width_mm + inner_mm) / 2)");
        for bad in ["scale_ratio","width_mm * height_mm","unknown_mm","width_mm / 0","width_mm * 1000"]{
            let mut args=box_args.clone();args["height"]=json!(bad);
            assert!(matches!(p.admit("solid.box",&args),Err(StageFailure::Policy)),"{bad}");
        }
        let a=p.admit("solid.box",&box_args).unwrap();
        p.accept(a,&creation_reply("Box",&["Box"])).unwrap();
        let table=json!({"parameters":[
            {"source":"user","name":"width_mm","unit":"mm","value":60,"display_value":60,"error":null,"expression":"60","uses":[],"used_by":["inner_mm","d2"]},
            {"source":"user","name":"wall_mm","unit":"mm","value":3,"display_value":3,"error":null,"expression":"3","uses":[],"used_by":["inner_mm"]},
            {"source":"user","name":"height_mm","unit":"mm","value":10,"display_value":10,"error":null,"expression":"10","uses":[],"used_by":["d3"]},
            {"source":"user","name":"scale_ratio","unit":"","value":2,"display_value":2,"error":null,"expression":"2","uses":[],"used_by":["d3"]},
            {"source":"user","name":"inner_mm","unit":"mm","value":54,"display_value":54,"error":null,"expression":"(width_mm-(2*wall_mm))","uses":["width_mm","wall_mm"],"used_by":["d1","d2"]}
        ]});
        let observed=p.parameter_snapshot(&table).unwrap();
        assert_eq!(observed["inner_mm"]["uses"],json!(["wall_mm","width_mm"]));
        assert_eq!(observed["scale_ratio"]["unit"],"");
        for (index,key,value) in [(4,"expression",json!("54")),(4,"uses",json!(["width_mm"])),
            (1,"used_by",json!([])),(3,"unit",json!("mm")),(0,"value",json!(61))]{
            let mut bad=table.clone();bad["parameters"][index][key]=value;
            assert!(p.parameter_snapshot(&bad).is_none(),"{key}");
        }
        assert!(matches!(p.admit("parameters.add",&derived),Err(StageFailure::Sequence)));
    }

    fn parity_policy()->StagePolicy{
        let m:Value=serde_json::from_str(include_str!("../../../../tests/fixtures/native-parity/manifest.json")).unwrap();
        StagePolicy::new(&m).unwrap()
    }
    fn exchange(p:&mut StagePolicy,name:&str,args:Value,reply:Value){
        let admission=p.admit(name,&args).unwrap_or_else(|e|panic!("{name}: {args}: {e:?}"));
        p.accept(admission,&reply).unwrap_or_else(|e|panic!("{name}: {reply}: {e:?}"));
    }
    #[test]
    fn native_path_replay_owns_curves_sketch_and_extruded_body(){
        // Request shapes and returned identities from the S117 path_mixed
        // connector fixture; this is a policy test, not real CAD geometry.
        let mut p=parity_policy();
        let create=json!({"name":"Profile1","plane":"XY"});
        let line=json!({"points":[[0,0],[60,0]],"closed":false});
        assert!(p.admit("sketch.line",&line).is_err());
        let a=p.admit("sketch.create",&create).unwrap();
        assert_eq!(p.accept(a,&json!({"sketch":71,"name":"Profile1","projected":"foreign"})),Err(StageFailure::Backend));
        exchange(&mut p,"sketch.create",create.clone(),json!({"sketch":71,"name":"Profile1"}));
        assert!(p.admit("sketch.create",&create).is_err());
        assert!(p.admit("solid.box",&json!({"length":1,"width":2,"height":3,"center":[0,0,0],"body_name":"Box","operation":"new"})).is_err());
        exchange(&mut p,"sketch.line",line.clone(),json!({"curves":["q9"]}));
        let a=p.admit("sketch.line",&line).unwrap();
        assert_eq!(p.accept(a,&json!({"curves":["q9"]})),Err(StageFailure::Backend));
        exchange(&mut p,"sketch.arc.three_point",json!({"start":[60,0],"end":[60,20],"through":[65,10],"connect":true}),json!({"curves":["arc73"]}));
        exchange(&mut p,"sketch.line",json!({"points":[[60,20],[20,20],[20,40],[0,40],[0,0]],"closed":false}),json!({"curves":["z4","z19","z31","z5"]}));
        assert!(p.admit("sketch.fillet",&json!({"a":"z4","b":"foreign","radius":2})).is_err());
        exchange(&mut p,"sketch.fillet",json!({"a":"z4","b":"z19","radius":2}),json!({"curves":["f12"]}));
        exchange(&mut p,"sketch.fillet",json!({"a":"z19","b":"z31","radius":5}),json!({"curves":["f21"]}));
        let extrude=json!({"sketch":71,"distance":10,"direction":"positive","operation":"new"});
        assert!(p.admit("solid.extrude",&extrude).is_err());
        let a=p.admit("sketch.finish",&json!({})).unwrap();
        assert_eq!(p.accept(a,&json!({"sketch":72,"profiles":1})),Err(StageFailure::Backend));
        exchange(&mut p,"sketch.finish",json!({}),json!({"sketch":71,"profiles":1}));
        let curves=["q9","arc73","z4","z19","z31","z5","f12","f21"].map(|id|json!({"id":id}));
        let mut observed=json!({"id":71,"curves":curves});
        observed["curves"].as_array_mut().unwrap().push(json!({"id":"foreign"}));
        let a=p.admit("sketch.inspect",&json!({"sketch":71})).unwrap();
        assert_eq!(p.accept(a,&observed),Err(StageFailure::Backend));
        observed["curves"].as_array_mut().unwrap().pop();
        exchange(&mut p,"sketch.inspect",json!({"sketch":71}),observed);
        let mut foreign=extrude.clone();foreign["sketch"]=json!(72);
        assert!(p.admit("solid.extrude",&foreign).is_err());
        let a=p.admit("solid.extrude",&extrude).unwrap();
        assert_eq!(p.accept(a,&json!({"feature":71,"created_bodies":["ObservedBody"],"changed_bodies":[],"removed_bodies":[],"bodies":["ObservedBody"]})),Err(StageFailure::Backend));
        exchange(&mut p,"solid.extrude",extrude.clone(),json!({"feature":93,"created_bodies":["ObservedBody"],"changed_bodies":[],"removed_bodies":[],"bodies":["ObservedBody"]}));
        assert_eq!(p.bodies(),&BTreeSet::from(["ObservedBody".into()]));
        assert!(parity_policy().admit("solid.extrude",&extrude).is_err());
        assert!(p.admit("solid.extrude",&json!({"sketch":71,"direction":"negative","operation":"cut","through_all":true,"targets":["Foreign"]})).is_err());
        exchange(&mut p,"solid.extrude",json!({"sketch":71,"direction":"negative","operation":"cut","through_all":true,"targets":["ObservedBody"]}),json!({"feature":94,"created_bodies":[],"changed_bodies":["ObservedBody"],"removed_bodies":[],"bodies":["ObservedBody"]}));
        exchange(&mut p,"inspect.measure",json!({}),json!({"body_count":1,"bodies":[{"name":"ObservedBody"}]}));
        assert!(p.finished());
    }
    #[test]
    fn native_round_boss_and_cut_reuse_existing_owned_body_policy(){
        let mut p=parity_policy();
        exchange(&mut p,"solid.box",json!({"length":60,"width":40,"height":10,"corner":[-30,-20,-5],"operation":"new","body_name":"Box"}),creation_reply("Box",&["Box"]));
        for operation in ["join","cut"]{
            let args=json!({"diameter":10,"height":20,"base":[0,0,-10],"axis":"Z","operation":operation,"targets":["Box"]});
            for bad in [json!(["Foreign"]),json!(["*"]),json!(["Box","Box"])]{
                let mut changed=args.clone();changed["targets"]=bad;
                assert!(p.admit("solid.cylinder",&changed).is_err());
            }
            let mut implicit=args.clone();implicit["all_bodies_touched"]=json!(true);
            assert!(p.admit("solid.cylinder",&implicit).is_err());
            exchange(&mut p,"solid.cylinder",args,json!({"created_bodies":[],"changed_bodies":["Box"],"removed_bodies":[],"bodies":["Box"]}));
        }
        assert_eq!(p.bodies(),&BTreeSet::from(["Box".into()]));
    }

    #[test]
    fn generic_body_effects_require_exact_owned_inventory_deltas(){
        let mut m=manifest();
        // An arbitrary reviewed native command exercises the policy; no shape dispatch.
        m["commands"]["solid.future"]=json!({"effect":"body_mutation","blob":"a".repeat(40),"bytes":10,
            "variants":[{"transition":"create","operation":"new","fields":{"height":"length","axis":"axis"}},
                {"transition":"change","operation":"intersect","fields":{"height":"length"}},
                {"transition":"consume","operation":"cut","fields":{}}]});
        let mut p=StagePolicy::new(&m).unwrap();
        for body in ["A","B"]{
            let command=json!({"operation":"new","body_name":body,"height":10,"axis":"X"});
            let a=p.admit("solid.future",&command).unwrap();
            let inventory=if body=="A"{vec!["A"]}else{vec!["A","B"]};
            p.accept(a,&creation_reply(body,&inventory)).unwrap();
        }
        let changed=json!({"operation":"intersect","targets":["A"],"height":10});
        let a=p.admit("solid.future",&changed).unwrap();
        assert_eq!(p.accept(a,&json!({"created_bodies":[],"changed_bodies":["B"],"removed_bodies":[],"bodies":["A","B"]})),Err(StageFailure::Backend));
        let a=p.admit("solid.future",&changed).unwrap();
        p.accept(a,&json!({"created_bodies":[],"changed_bodies":["A"],"removed_bodies":[],"bodies":["A","B"]})).unwrap();
        for bad in [
            json!({"operation":"intersect","targets":["*"],"height":10}),
            json!({"operation":"intersect","targets":["Foreign"],"height":10}),
            json!({"operation":"intersect","targets":["A","A"],"height":10}),
            json!({"operation":"cut","target":"A","tools":["A"],"keep_tools":false}),
            json!({"operation":"cut","target":"A","tools":["B","B"],"keep_tools":false}),
            json!({"operation":"cut","target":"A","tools":["B"],"keep_tools":true}),
            json!({"operation":"cut","target":"A","tools":["B"],"keep_tools":false,"document":"foreign"}),
        ]{
            assert!(matches!(p.admit("solid.future",&bad),Err(StageFailure::Policy)),"{bad}");
        }
        let cut=json!({"operation":"cut","target":"A","tools":["B"],"keep_tools":false});
        let a=p.admit("solid.future",&cut).unwrap();
        assert_eq!(p.accept(a,&json!({"created_bodies":[],"changed_bodies":["A"],"removed_bodies":[],"bodies":["A","B"]})),Err(StageFailure::Backend));
        let a=p.admit("solid.future",&cut).unwrap();
        p.accept(a,&json!({"created_bodies":[],"changed_bodies":["A"],"removed_bodies":["B"],"bodies":["A"]})).unwrap();
        assert_eq!(p.bodies(),&BTreeSet::from(["A".into()]));
        assert!(matches!(p.admit("solid.future",&cut),Err(StageFailure::Policy)));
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
