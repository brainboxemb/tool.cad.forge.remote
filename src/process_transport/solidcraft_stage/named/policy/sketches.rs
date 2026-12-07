//! Ownership of sketches and returned curve IDs in one private CAD session.
//! The reviewed manifest describes request shapes; this ledger owns only
//! identity and lifecycle. No sketch geometry is calculated here.
use super::{Parameters,field,valid_name,MAX_COORD};
use serde_json::{Map,Value};
use std::collections::{BTreeMap,BTreeSet};

const MAX_SKETCHES:usize=32;
const MAX_CURVES:usize=512;
const MAX_POINTS:usize=64;

struct Sketch{
    name:String,
    curves:BTreeSet<String>,
    profiles:Option<u64>,
}

#[derive(Default)]
pub(super) struct Sketches{
    active:Option<u64>,
    sketches:BTreeMap<u64,Sketch>,
    extrusion_features:BTreeSet<u64>,
}

pub(in crate::process_transport::solidcraft_stage::named) enum SketchAdmission{
    Create(String),
    Draw(u64),
    Finish(u64),
    Inspect(u64),
}

impl Sketches{
    pub(super) fn active(&self)->bool{self.active.is_some()}
    pub(super) fn owns(&self,id:u64)->bool{self.sketches.contains_key(&id)}
    pub(super) fn finished(&self,id:u64)->bool{
        self.sketches.get(&id).and_then(|s|s.profiles).is_some_and(|n|n>0)
    }

    pub(super) fn admit(&self,grant:&Value,params:&Map<String,Value>,parameters:&Parameters)
        ->Option<(SketchAdmission,BTreeSet<String>)>{
        for variant in grant["variants"].as_array()?{
            let fields=variant["fields"].as_object()?;
            if fields.len()!=params.len(){continue;}
            let mut refs=BTreeSet::new();
            if !fields.iter().all(|(key,kind)|params.get(key).is_some_and(|v|
                self.field(kind,v,parameters,&mut refs))){continue;}
            let admission=match variant["transition"].as_str()?{
                "create"=>{
                    let name=params.get("name")?.as_str()?;
                    if self.active.is_some()||self.sketches.len()>=MAX_SKETCHES
                        ||self.sketches.values().any(|s|s.name==name){return None;}
                    SketchAdmission::Create(name.to_owned())
                }
                "draw"=>SketchAdmission::Draw(self.active?),
                "finish"=>SketchAdmission::Finish(self.active?),
                "inspect"=>{
                    let id=params.get("sketch")?.as_u64()?;
                    if self.active.is_some()||self.sketches.get(&id)?.profiles.is_none(){return None;}
                    SketchAdmission::Inspect(id)
                }
                _=>return None,
            };
            return Some((admission,refs));
        }
        None
    }

    pub(super) fn accept(&mut self,admission:SketchAdmission,reply:&Value)->Option<()>{
        if !reply.is_object()||reply.get("finished_sketch").is_some_and(|v|!v.is_null())
            ||reply.get("param_warnings").is_some_and(|v|v.as_array().is_none_or(|a|!a.is_empty())){
            return None;
        }
        match admission{
            SketchAdmission::Create(name)=>{
                let id=reply["sketch"].as_u64()?;
                if id==0||self.active.is_some()||self.sketches.len()>=MAX_SKETCHES
                    ||self.owns(id)||self.extrusion_features.contains(&id)||reply["name"]!=name
                    ||!reply["projected"].is_null()||!reply["activated"].is_null(){return None;}
                self.sketches.insert(id,Sketch{name,curves:BTreeSet::new(),profiles:None});
                self.active=Some(id);
            }
            SketchAdmission::Draw(id)=>{
                if self.active!=Some(id){return None;}
                let sketch=self.sketches.get_mut(&id)?;
                let primary=ids(&reply["curves"])?;
                if primary.is_empty(){return None;}
                let mut created=primary;
                if let Some(extra)=reply.get("created").filter(|v|!v.is_null()){
                    let extra=ids(&extra["curves"])?;
                    created.extend(extra);
                }
                if !created.is_disjoint(&sketch.curves)||sketch.curves.len()+created.len()>MAX_CURVES{
                    return None;
                }
                sketch.curves.extend(created);
            }
            SketchAdmission::Finish(id)=>{
                if self.active!=Some(id)||reply["sketch"].as_u64()!=Some(id)
                    ||reply.get("failing").is_some_and(|v|v.as_array().is_none_or(|a|!a.is_empty())){
                    return None;
                }
                let count=reply["profiles"].as_u64()?;
                if count>MAX_CURVES as u64{return None;}
                self.sketches.get_mut(&id)?.profiles=Some(count);
                self.active=None;
            }
            SketchAdmission::Inspect(id)=>{
                let sketch=self.sketches.get(&id)?;
                if self.active.is_some()||reply["id"].as_u64()!=Some(id)
                    ||reply.get("name").is_some_and(|v|v!=&Value::String(sketch.name.clone()))
                    ||reply.get("links").is_some_and(|v|v.as_array().is_none_or(|a|!a.is_empty())){
                    return None;
                }
                let curves=reply["curves"].as_array()?;
                if curves.len()>MAX_CURVES{return None;}
                let mut observed=BTreeSet::new();
                for curve in curves{
                    let id=curve["id"].as_str()?;
                    if !sketch.curves.contains(id)||!observed.insert(id.to_owned()){return None;}
                }
                if observed!=sketch.curves{return None;}
                if let Some(profiles)=reply.get("profiles"){
                    let profiles=profiles.as_array()?;
                    if Some(profiles.len() as u64)!=sketch.profiles{return None;}
                    let mut indices=BTreeSet::new();
                    for profile in profiles{
                        if !indices.insert(profile["index"].as_u64()?)
                            ||!ids(&profile["curves"])?.is_subset(&observed){return None;}
                        for hole in profile["holes"].as_array()?{
                            if !ids(hole)?.is_subset(&observed){return None;}
                        }
                    }
                }
            }
        }
        Some(())
    }

    pub(super) fn accept_extrusion_feature(&mut self,reply:&Value)->Option<()>{
        let id=reply["feature"].as_u64()?;
        if id==0||self.owns(id)||self.extrusion_features.contains(&id)
            ||!reply["component"].is_null()||!reply["finished_sketch"].is_null(){return None;}
        self.extrusion_features.insert(id);
        Some(())
    }

    pub(super) fn field(&self,kind:&Value,v:&Value,parameters:&Parameters,refs:&mut BTreeSet<String>)->bool{
        match kind.as_str(){
            Some("identifier")=>v.as_str().is_some_and(valid_name),
            Some("principal_plane")=>matches!(v.as_str(),Some("XY"|"XZ"|"YZ")),
            Some("point2")=>point2(v),
            Some("point2_expr")=>parameters.coordinate_expr(v,2,refs).is_some(),
            Some("points2_expr")=>v.as_array().is_some_and(|a|(2..=MAX_POINTS).contains(&a.len())&&a.iter().all(|p|parameters.coordinate_expr(p,2,refs).is_some())),
            Some("points2")=>v.as_array().is_some_and(|a|(2..=MAX_POINTS).contains(&a.len())&&a.iter().all(point2)),
            Some("bool")=>v.is_boolean(),
            Some("curve_ref")=>self.active.and_then(|id|self.sketches.get(&id))
                .is_some_and(|s|v.as_str().is_some_and(|id|s.curves.contains(id))),
            Some("sketch_ref")=>v.as_u64().is_some_and(|id|self.finished(id)),
            Some("direction")=>matches!(v.as_str(),Some("positive"|"negative"|"symmetric")),
            Some("true")=>v==&Value::Bool(true),
            Some("angle")=>v.as_f64().is_some_and(|n|n.is_finite()&&n.abs()<90.),
            _=>field(kind,v,parameters,refs),
        }
    }
}

pub(super) fn valid_variant(name:&str,variant:&Value)->bool{
    let Some(row)=variant.as_object()else{return false;};
    let Some(fields)=variant["fields"].as_object()else{return false;};
    if row.len()!=2||fields.len()>8{return false;}
    match variant["transition"].as_str(){
        Some("create")=>name=="sketch.create"&&variant["fields"]==serde_json::json!({"name":"identifier","plane":"principal_plane"}),
        Some("finish")=>name=="sketch.finish"&&fields.is_empty(),
        Some("inspect")=>name=="sketch.inspect"&&variant["fields"]==serde_json::json!({"sketch":"sketch_ref"}),
        Some("draw")=>name.starts_with("sketch.")&&!matches!(name,"sketch.create"|"sketch.finish"|"sketch.inspect")
            &&!fields.is_empty()&&fields.iter().all(|(key,kind)|valid_name(key)
                &&!matches!(key.as_str(),"sketch"|"view"|"ids"|"id"|"document"|"path")
                &&matches!(kind.as_str(),Some("point2"|"points2"|"point2_expr"|"points2_expr"|"bool"|"curve_ref"|"length"|"length_expr"))),
        _=>false,
    }
}

fn point2(v:&Value)->bool{
    v.as_array().is_some_and(|a|a.len()==2&&a.iter().all(|n|
        n.as_f64().is_some_and(|n|n.is_finite()&&n.abs()<=MAX_COORD)))
}

fn ids(value:&Value)->Option<BTreeSet<String>>{
    let a=value.as_array()?;
    if a.len()>MAX_CURVES{return None;}
    let mut ids=BTreeSet::new();
    for row in a{
        let id=row.as_str()?;
        if !valid_name(id)||!ids.insert(id.to_owned()){return None;}
    }
    Some(ids)
}
