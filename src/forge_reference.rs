//! Bounded authoring lookup over the exact upstream generated modeling contract.
use serde_json::{Value,json};
use std::sync::OnceLock;

const MODELING:&str=include_str!("forge_reference/modeling.json");
const PROVENANCE:&str=include_str!("forge_reference/provenance.json");
const RESPONSE_LIMIT:usize=24*1024;
static DATA:OnceLock<(Value,Value)>=OnceLock::new();

pub(crate) fn index(category:&str)->Result<Value,String>{
    request(true,category)
}
pub(crate) fn lookup(name:&str)->Result<Value,String>{
    request(false,name)
}

fn request(is_index:bool,query:&str)->Result<Value,String>{
    let (data,provenance)=DATA.get_or_init(||(
        serde_json::from_str(MODELING).expect("verified bundled modeling contract"),
        serde_json::from_str(PROVENANCE).expect("verified bundled reference provenance")
    ));
    let installed=option_env!("FORGE_REMOTE_BUILD_IDENTITY").and_then(|raw|serde_json::from_str::<Value>(raw).ok())
        .and_then(|value|value.get("forge").cloned());
    respond(data,provenance,installed.as_ref(),is_index,query)
}

fn respond(data:&Value,provenance:&Value,installed:Option<&Value>,is_index:bool,query:&str)->Result<Value,String>{
    if query.is_empty()||query.len()>128||!query.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)){
        return Err("Invalid API reference query".into());
    }
    let forge=&provenance["forge"];
    let status=match installed{
        Some(value) if value==forge=>"matched",
        Some(value) if !value.is_null()=>"mismatch",
        _=>"snapshot_only",
    };
    let mut result=json!({"status":status,"forge":forge,"installed_forge":installed,
        "build_revision":provenance["build_revision"],
        "build_source_revision":provenance["build_source_revision"],
        "source_tree":provenance["source_tree"],
        "scope":"Qualified upstream modeling contract, not an execution grant or proof of current consumer runtime support."});
    if status=="mismatch"{return Ok(result);}
    let operations=data["operations"].as_array().ok_or("Invalid modeling operations")?;
    let geometry=data["geometry_types"].as_array().ok_or("Invalid geometry types")?;
    if is_index{
        if query=="index"{
            let mut categories=std::collections::BTreeMap::<String,usize>::new();
            for op in operations{
                let key=op["categories"][0]["id"].as_str().ok_or("Invalid category")?;
                *categories.entry(key.into()).or_default()+=1;
            }
            result["categories"]=json!(categories.iter().map(|(id,count)|json!({"id":id,"count":count})).collect::<Vec<_>>());
            result["operation_count"]=json!(operations.len());
            result["geometry_types"]=json!(geometry.iter().map(|g|&g["name"]).collect::<Vec<_>>());
        }else{
            let rows=operations.iter().filter(|op|op["categories"][0]["id"]==query)
                .map(|op|{
                    // New CBPF drawing records have description but no separate summary.
                    let summary=op["summary"].as_str().or_else(||op["description"].as_str())
                        .ok_or("Missing API reference summary or description")?;
                    Ok(json!({"id":op["id"],"name":op["name"],"syntax":op["syntax"],"summary":summary}))
                }).collect::<Result<Vec<_>,String>>()?;
            if rows.is_empty(){return Err("Unknown API category; call api_index with category=index".into());}
            result["operations"]=json!(rows);
        }
    }else if let Some(value)=geometry.iter().find(|g|g["name"]==query||g["name"].as_str().is_some_and(|n|query==format!("cbpf.{n}"))){
        result["geometry_type"]=value.clone();
    }else{
        let exact=operations.iter().find(|op|op["id"]==query);
        let candidates=if let Some(op)=exact{vec![op]}else{
            operations.iter().filter(|op|matches_name(op,query)).collect::<Vec<_>>()
        };
        match candidates.as_slice(){
            []=>return Err("Unknown public modeling operation; call api_index and use its exact operation ID".into()),
            [op]=>{
                let mut selected=(*op).clone();
                if let Some(examples)=selected["examples"].as_array_mut(){
                    for example in examples{
                        if let Some(row)=example.as_object_mut(){row.remove("expected");row.remove("expected_file");}
                    }
                }
                // Evidence paths are build-relative and not actionable runtime paths.
                selected.as_object_mut().ok_or("Invalid operation")?.remove("evidence");
                result["operation"]=selected;
            }
            _=>{
                result["status"]=json!("ambiguous");
                result["candidates"]=json!(candidates.iter().map(|op|json!({"id":op["id"],"syntax":op["syntax"]})).collect::<Vec<_>>());
            }
        }
    }
    if result.to_string().len()>RESPONSE_LIMIT{return Err("Reference response exceeds bound; use an exact narrower operation".into());}
    Ok(result)
}

fn matches_name(op:&Value,query:&str)->bool{
    if op["name"]==query{return true;}
    op["implementation"].as_array().is_some_and(|rows|rows.iter().any(|row|{
        let Some(symbol)=row["symbol"].as_str() else{return false;};
        let public=symbol.strip_suffix(".__init__").unwrap_or(symbol);
        if public==query{return true;}
        if op["form"]=="constructor"||op["form"]=="function"||op["form"]=="decorator"{
            return public.strip_prefix("cbpf.").is_some_and(|name|name==query);
        }
        let mut parts=public.rsplitn(3,'.');
        let Some(member)=parts.next() else{return false;};
        let Some(owner)=parts.next() else{return false;};
        query==format!("{owner}.{member}")
    }))
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn complete_step0117_contract_is_discoverable_within_response_limit(){
        let d:Value=serde_json::from_str(MODELING).unwrap();
        let p:Value=serde_json::from_str(PROVENANCE).unwrap();
        let get=|idx,q|respond(&d,&p,Some(&p["forge"]),idx,q).unwrap();
        let index=get(true,"index");
        for category in index["categories"].as_array().unwrap(){
            let id=category["id"].as_str().unwrap();
            let rows=get(true,id);
            assert_eq!(rows["operations"].as_array().unwrap().len(),category["count"].as_u64().unwrap() as usize);
        }
        for op in d["operations"].as_array().unwrap(){
            let id=op["id"].as_str().unwrap();
            let found=get(false,id);
            assert_eq!(found["status"],"matched","{id}");
            assert_eq!(found["operation"]["id"],id);
        }
        for geometry in d["geometry_types"].as_array().unwrap(){
            let name=geometry["name"].as_str().unwrap();
            assert_eq!(get(false,name)["geometry_type"]["name"],name);
        }
        assert_eq!(get(false,"cbpf.Tube")["operation"]["id"],"primitives3d.tube");
        assert_eq!(get(false,"Contour2D.copy")["operation"]["id"],"shape2d.copy");
        assert_eq!(get(false,"Shape.shell")["operation"]["id"],"features.shell");
    }

    #[test]
    fn exact_contract_lookup_and_identity(){
        let d:Value=serde_json::from_str(MODELING).unwrap();
        let p:Value=serde_json::from_str(PROVENANCE).unwrap();
        let get=|idx,q|respond(&d,&p,Some(&p["forge"]),idx,q).unwrap();
        let i=get(true,"index");
        assert_eq!(i["status"],"matched");
        assert_eq!(i["operation_count"],160);
        assert_eq!(i["forge"]["step"],"step0117");
        assert_eq!(get(false,"components.set")["operation"]["syntax"],"component.set(**changes)");
        assert_eq!(get(false,"body.set")["operation"]["syntax"],"shape.set(**changes)");
        assert_eq!(get(false,"body.feature-suppress-when")["operation"]["syntax"],"shape.feature_suppress_when(source, parameter, *, below)");
        assert_eq!(i["categories"].as_array().unwrap().len(),11);
        assert!(get(true,"primitives3d")["operations"].as_array().unwrap().iter().any(|o|o["id"]=="primitives3d.box"));
        assert_eq!(get(false,"cbpf.Box")["operation"]["syntax"],"Box(length, width, height, *, anchor=Anchor.CENTER, name=None)");
        assert_eq!(get(false,"booleans.cut")["operation"]["operators"],json!(["-"]));
        assert_eq!(get(false,"Hole.on")["operation"]["id"],"primitives3d.hole-on");
        assert_eq!(get(false,"move")["candidates"].as_array().unwrap().len(),5);
        assert_eq!(get(false,"PlacedHole.move")["operation"]["id"],"primitives3d.hole-move");
        assert_eq!(get(false,"cbpf.Loft")["operation"]["id"],"features.loft");
        assert_eq!(get(false,"primitives3d.tapered-box")["operation"]["id"],"primitives3d.tapered-box");
        assert_eq!(get(false,"components.assembly-decorator")["operation"]["id"],"components.assembly-decorator");
        assert_eq!(get(false,"components.configure")["operation"]["id"],"components.configure");
        assert_eq!(get(false,"features.boss")["operation"]["id"],"features.boss");
        assert_eq!(get(false,"Sketch.revolve")["operation"]["id"],"features.revolve");
        assert_eq!(get(false,"cbpf.AxisLine")["geometry_type"]["name"],"AxisLine");
        let operation=&get(false,"Shape.rectangular_pattern")["operation"];
        assert!(operation["examples"].as_array().unwrap().iter().any(|e|e["file"].as_str().unwrap().contains("consumer_plate")&&e.get("expected").is_none()));
        assert_eq!(get(false,"cbpf.Anchor")["geometry_type"]["name"],"Anchor");
        for bad in ["cbpf.box","Shape.cut","../private"]{
            assert!(respond(&d,&p,Some(&p["forge"]),false,bad).is_err());
        }
        let mut old_forge=p["forge"].clone();
        old_forge["step"]=json!("step0063");
        old_forge["revision"]=json!("cd047683336d2860706256b99c048f342fed2e74");
        let mismatch=respond(&d,&p,Some(&old_forge),false,"Box").unwrap();
        assert_eq!(mismatch["status"],"mismatch");
        assert!(mismatch.get("operation").is_none());
        assert_eq!(respond(&d,&p,None,false,"Box").unwrap()["status"],"snapshot_only");
    }
}
