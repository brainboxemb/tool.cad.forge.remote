//! Human-facing catalog over the exact same version-bound contract as Assistant.
use crate::forge_reference;
use serde_json::Value;

#[derive(Clone,Debug)]
pub struct Entry {
    pub id:String,
    pub name:String,
    pub category:String,
    pub syntax:String,
    pub summary:String,
}

pub struct Catalog {
    identity:Value,
    entries:Vec<Entry>,
}

impl Catalog {
    pub fn load()->Result<Self,String> {
        Self::from_index(forge_reference::index("index")?,forge_reference::index)
    }

    pub fn identity(&self)->&Value { &self.identity }
    pub fn categories(&self)->Vec<&str> {
        self.entries.iter().map(|e|e.category.as_str()).collect::<std::collections::BTreeSet<_>>()
            .into_iter().collect()
    }
    pub fn search(&self,query:&str,category:Option<&str>)->Vec<&Entry> {
        if query.chars().count()>128 { return vec![]; }
        let query=query.trim().to_lowercase();
        let mut rows:Vec<_>=self.entries.iter().filter(|row|category.is_none_or(|c|c==row.category))
            .filter_map(|row|rank(row,&query).map(|r|(r,row))).collect();
        rows.sort_by(|(a,l),(b,r)|a.cmp(b).then_with(||l.id.cmp(&r.id)));
        rows.into_iter().map(|(_,row)|row).collect()
    }
    pub fn detail(&self,id:&str)->Result<Value,String> {
        if !self.entries.iter().any(|e|e.id==id) { return Err("Unknown reference entry".into()); }
        forge_reference::lookup(id)
    }

    fn from_index(index:Value,mut category:impl FnMut(&str)->Result<Value,String>)->Result<Self,String> {
        let identity=serde_json::json!({"status":index["status"],"forge":index["forge"],
            "installed_forge":index["installed_forge"],"scope":index["scope"]});
        if index["status"]=="mismatch" { return Ok(Self{identity,entries:vec![]}); }
        if !matches!(index["status"].as_str(),Some("matched"|"snapshot_only")) {
            return Err("Unknown API reference identity".into());
        }
        let mut entries=Vec::new();
        let rows=index["categories"].as_array().ok_or("Missing API categories")?;
        for c in rows {
            let id=c["id"].as_str().ok_or("Missing category identity")?;
            let result=category(id)?;
            if result["forge"]!=index["forge"]||result["status"]!=index["status"] {
                return Err("API reference identity changed".into());
            }
            for row in result["operations"].as_array().ok_or("Missing category operations")? {
                entries.push(Entry{id:required(row,"id")?,name:required(row,"name")?,
                    category:id.into(),syntax:required(row,"syntax")?,summary:required(row,"summary")?});
            }
        }
        if Some(entries.len() as u64)!=index["operation_count"].as_u64() {
            return Err("Incomplete API catalog".into());
        }
        for g in index["geometry_types"].as_array().ok_or("Missing geometry types")? {
            let name=g.as_str().ok_or("Missing geometry type name")?.to_owned();
            entries.push(Entry{id:format!("cbpf.{name}"),name:name.clone(),category:"geometry".into(),
                syntax:format!("cbpf.{name}"),summary:"Geometric value type".into()});
        }
        let ids:std::collections::BTreeSet<_>=entries.iter().map(|e|&e.id).collect();
        if ids.len()!=entries.len() { return Err("Duplicate API reference entry".into()); }
        Ok(Self{identity,entries})
    }
}
fn required(row:&Value,key:&str)->Result<String,String> {
    row[key].as_str().map(str::to_owned).ok_or_else(||format!("Missing API reference {key}"))
}
fn rank(row:&Entry,query:&str)->Option<u8> {
    if query.is_empty() { return Some(0); }
    let id=row.id.to_lowercase();let name=row.name.to_lowercase();
    if id==query||name==query { Some(0) }
    else if name.starts_with(query)||id.starts_with(query) { Some(1) }
    else if id.contains(query)||name.contains(query)||row.syntax.to_lowercase().contains(query)
        ||row.category.to_lowercase().contains(query)||row.summary.to_lowercase().contains(query) { Some(2) }
    else { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn catalog_search_uses_exact_shared_operations_and_geometry() {
        let catalog=Catalog::load().unwrap();
        let box_rows=catalog.search("BoX",None);
        assert_eq!(box_rows[0].id,"primitives3d.box");
        let detail=catalog.detail(&box_rows[0].id).unwrap();
        assert_eq!(detail["operation"]["syntax"],box_rows[0].syntax);
        let moves=catalog.search("move",None);
        assert!(moves.iter().filter(|e|e.name=="move").count()>=2);
        let anchors=catalog.search("Anchor",Some("geometry"));
        assert_eq!(anchors[0].id,"cbpf.Anchor");
        assert_eq!(catalog.detail(&anchors[0].id).unwrap()["geometry_type"]["name"],"Anchor");
        let drawing=catalog.search("DrawingDimension",None);
        let dimension=drawing.iter().find(|e|e.id=="components.drawing-dimension").unwrap();
        let detail=catalog.detail(&dimension.id).unwrap();
        assert_eq!(dimension.summary,detail["operation"]["description"].as_str().unwrap());
        assert!(detail["operation"].get("summary").is_none());
        assert!(catalog.detail("../private").is_err());
        assert!(catalog.search(&"x".repeat(129),None).is_empty());
        assert!(catalog.search("Box",Some("geometry")).iter().all(|e|e.category=="geometry"));
    }
    #[test]
    fn mismatch_never_loads_or_displays_operations() {
        let catalog=Catalog::from_index(json!({"status":"mismatch","forge":{"step":"old"},"installed_forge":{"step":"new"}}),
            |_|panic!("mismatched contract must not load categories")).unwrap();
        assert_eq!(catalog.identity()["status"],"mismatch");
        assert!(catalog.search("",None).is_empty());
        assert!(catalog.detail("primitives3d.box").is_err());
    }
}
