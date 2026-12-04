//! Exact version-bound backend schema records. The shared Runtime owns policy;
//! this module only loads the reviewed schema bytes used by the real adapter.
use serde_json::Value;
use std::collections::BTreeMap;

pub fn reviewed()->Result<(Value,BTreeMap<String,Value>),String>{
    let contract:Value=serde_json::from_str(include_str!("wasm_contract/manifest.json")).map_err(|e|e.to_string())?;
    let mut schemas=BTreeMap::new();
    for (name,raw) in [
        ("solid.box",include_str!("wasm_contract/solid.box.json")),
        ("solid.sphere",include_str!("wasm_contract/solid.sphere.json")),
        ("inspect.measure",include_str!("wasm_contract/inspect.measure.json")),
    ]{
        let mut records:Vec<Value>=serde_json::from_str(raw).map_err(|e|e.to_string())?;
        if records.len()!=1||records[0]["id"]!=name{return Err("Expected one exact reviewed schema record".into());}
        schemas.insert(name.to_owned(),records.remove(0));
    }
    if contract["commands"].as_object().is_none_or(|rows|rows.len()!=schemas.len()||!schemas.keys().all(|key|rows.contains_key(key))){
        return Err("Reviewed command inventory differs".into());
    }
    Ok((contract,schemas))
}
