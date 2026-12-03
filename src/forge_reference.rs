//! Embedded, version-bound read-only examples; never opens a user file or calls CAD.
use serde_json::{Value,json};
const REFERENCE:&str=include_str!("forge_reference/examples.json");

pub(crate) fn lookup(topic:&str)->Result<Value,String>{
    let reference:Value=serde_json::from_str(REFERENCE).map_err(|_|"Invalid embedded reference")?;
    let installed=option_env!("FORGE_REMOTE_BUILD_IDENTITY").and_then(|raw|serde_json::from_str::<Value>(raw).ok())
        .and_then(|value|value.get("forge").cloned());
    lookup_with_identity(&reference,installed.as_ref(),topic)
}

fn lookup_with_identity(reference:&Value,installed:Option<&Value>,topic:&str)->Result<Value,String>{
    let forge=&reference["forge"];
    let rows=reference["examples"].as_array().ok_or("Invalid embedded examples")?;
    let selected=if topic=="index"{None}else{
        Some(rows.iter().find(|row|row["name"]==topic).ok_or("Unknown Forge reference topic")?)
    };
    let status=match installed{
        Some(value) if value==forge=>"matched",
        Some(value) if !value.is_null()=>"mismatch",
        _=>"snapshot_only",
    };
    let topics=if status=="mismatch"{json!([])}else{json!(rows.iter().map(|row|&row["name"]).collect::<Vec<_>>())};
    let example=if status=="mismatch"{None}else{selected};
    Ok(json!({"status":status,"forge":forge,"installed_forge":installed,"topics":topics,"example":example,
        "scope":"Examples are exact source fixtures for this reference snapshot, not an execution grant or an exhaustive API specification."}))
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn exact_snapshot_index_lookup_and_mismatch(){
        let reference:Value=serde_json::from_str(REFERENCE).unwrap();
        let matched=lookup_with_identity(&reference,Some(&reference["forge"]),"index").unwrap();
        assert_eq!(matched["status"],"matched");
        assert_eq!(matched["topics"].as_array().unwrap().len(),14);
        assert!(matched["example"].is_null());
        let example=lookup_with_identity(&reference,Some(&reference["forge"]),"consumer_plate").unwrap();
        assert!(example["example"]["source"].as_str().unwrap().contains("rectangular_pattern"));
        assert!(lookup_with_identity(&reference,None,"../private").is_err());
        let mismatch=lookup_with_identity(&reference,Some(&json!({"step":"different"})),"consumer_plate").unwrap();
        assert_eq!(mismatch["status"],"mismatch");
        assert!(mismatch["example"].is_null());
        assert_eq!(mismatch["topics"],json!([]));
        assert_eq!(lookup_with_identity(&reference,None,"absolute_box").unwrap()["status"],"snapshot_only");
    }
}
