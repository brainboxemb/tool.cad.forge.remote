//! Consumer-owned exact version-bound backend schema records and literal grants.
//! Runtime owns transport, not CAD authority.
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

/// Experimental local editor grant. Keep the original literal fixture grant
/// independently testable; both use the same consumer policy and runtime.
pub fn editor_reviewed()->Result<(Value,BTreeMap<String,Value>),String>{
    let (_,mut schemas)=reviewed()?;
    let contract:Value=serde_json::from_str(include_str!("wasm_editor_contract/manifest.json")).map_err(|e|e.to_string())?;
    for (name,raw) in [
        ("parameters.add",include_str!("wasm_editor_contract/parameters.add.json")),
        ("solid.cylinder",include_str!("wasm_editor_contract/solid.cylinder.json")),
        ("solid.combine",include_str!("wasm_editor_contract/solid.combine.json")),
    ]{
        let mut records:Vec<Value>=serde_json::from_str(raw).map_err(|e|e.to_string())?;
        if records.len()!=1||records[0]["id"]!=name{return Err("Expected exact editor schema".into());}
        schemas.insert(name.to_owned(),records.remove(0));
    }
    if contract["commands"].as_object().is_none_or(|rows|rows.len()!=schemas.len()||!schemas.keys().all(|key|rows.contains_key(key))){
        return Err("Reviewed editor command inventory differs".into());
    }
    Ok((contract,schemas))
}
