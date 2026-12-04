//! Read-only native parameter presentation. Independent of the numeric edit draft.
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub expression: String,
    pub value: String,
    pub unit: String,
    pub comment: String,
    pub used_by: Vec<String>,
    pub favorite: Option<bool>,
    pub named: bool,
}

#[derive(Clone, Debug)]
pub struct Table {
    rows: Vec<Row>,
}

#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub dimensions: bool,
    pub favorites_only: bool,
    pub search: String,
}

impl Table {
    pub fn from_snapshot(snapshot: &Value) -> Result<Self, String> {
        let items = snapshot.as_array().ok_or("Expected parameter table")?;
        if items.len() > 512 || serde_json::to_vec(snapshot).map_err(|e| e.to_string())?.len() > 256 * 1024 {
            return Err("Parameter table exceeds display bounds".into());
        }
        let mut names = BTreeSet::new();
        let mut rows = Vec::with_capacity(items.len());
        for item in items {
            let name = field(item, "name", 128)?;
            if name.trim().is_empty() || !names.insert(name.clone()) { return Err("Blank or duplicate parameter name".into()); }
            let named = match item["source"].as_str() {
                Some("user") => true,
                Some("feature" | "sketch" | "driven") => false,
                _ => return Err("Unknown parameter source".into()),
            };
            let favorite = match item.get("favorite") {
                None | Some(Value::Null) => None,
                Some(Value::Bool(v)) => Some(*v),
                _ => return Err("Invalid favorite metadata".into()),
            };
            let comment = match item.get("comment") {
                None | Some(Value::Null) => String::new(),
                _ => field(item, "comment", 4096)?,
            };
            let used_by = match item.get("used_by") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(v)) if v.len() <= 512 => v.iter().map(|n| n.as_str()
                    .filter(|s| s.len() <= 128 && !s.chars().any(char::is_control))
                    .map(str::to_owned).ok_or("Invalid dependency metadata")).collect::<Result<Vec<_>, _>>()?,
                _ => return Err("Invalid dependency metadata".into()),
            };
            let value = if item.get("error").is_some_and(|v| !v.is_null()) {
                "Error".to_owned()
            } else if let Some(t) = item["text"].as_str() {
                t.chars().filter(|c| !c.is_control()).take(1024).collect()
            } else {
                item["display_value"].as_f64().filter(|v| v.is_finite())
                    .map(|v| v.to_string()).unwrap_or_else(|| "—".into())
            };
            rows.push(Row { name, expression: field(item, "expression", 1024)?,
                unit: field(item, "unit", 128)?, value, comment, used_by, favorite, named });
        }
        Ok(Self { rows })
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        let named = self.rows.iter().filter(|r| r.named).count();
        (named, self.rows.len() - named, self.rows.iter().filter(|r| r.favorite == Some(true)).count())
    }

    pub fn visible<'a>(&'a self, filter: &'a Filter) -> impl Iterator<Item = &'a Row> + 'a {
        let search = filter.search.trim().to_lowercase();
        self.rows.iter().filter(move |r| {
            (r.named != filter.dimensions) &&
            (!filter.favorites_only || r.favorite == Some(true)) &&
            (search.is_empty() || [&r.name, &r.expression, &r.unit, &r.comment].into_iter()
                .chain(r.used_by.iter()).any(|s| s.to_lowercase().contains(&search)))
        })
    }
}

fn field(row: &Value, key: &str, max: usize) -> Result<String, String> {
    row[key].as_str().filter(|s| s.len() <= max && !s.chars().any(char::is_control))
        .map(str::to_owned).ok_or_else(|| format!("Invalid parameter {key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_filter_and_metadata_are_host_values() {
        let t = Table::from_snapshot(&json!([
            {"name":"width","expression":"60","unit":"mm","source":"user","display_value":60,
             "comment":"Main width","favorite":true,"used_by":["d1"],"error":null},
            {"name":"d1","expression":"width/2","unit":"mm","source":"feature","display_value":30,"favorite":false},
            {"name":"d2","expression":"20","unit":"mm","source":"sketch","display_value":20},
            {"name":"d3","expression":"10","unit":"mm","source":"driven","display_value":10,"read_only":true}
        ])).unwrap();
        assert_eq!(t.counts(), (1,3,1));
        assert_eq!(t.visible(&Filter::default()).next().unwrap().used_by, vec!["d1"]);
        assert_eq!(t.visible(&Filter { search:"MAIN".into(), favorites_only:true, ..Filter::default() }).count(),1);
        assert_eq!(t.visible(&Filter { dimensions:true, ..Filter::default() }).next().unwrap().value,"30");
        assert_eq!(t.visible(&Filter { dimensions:true, ..Filter::default() }).map(|r|r.name.as_str()).collect::<Vec<_>>(),vec!["d1","d2","d3"]);
        assert_eq!(t.visible(&Filter { dimensions:true, favorites_only:true, ..Filter::default() }).count(),0);
    }

    #[test]
    fn rejects_unknown_source_and_malformed_metadata() {
        let mut v = json!([{"name":"x","expression":"1","unit":"mm","source":"user"}]);
        assert_eq!(Table::from_snapshot(&v).unwrap().visible(&Filter::default()).next().unwrap().favorite,None);
        v[0]["favorite"] = json!("true");
        assert!(Table::from_snapshot(&v).is_err());
        v[0]["favorite"] = json!(false);
        v[0]["source"] = json!("unknown");
        assert!(Table::from_snapshot(&v).is_err());
    }
}
