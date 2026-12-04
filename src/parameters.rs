//! UI-independent draft of user parameter edits; no CAD or source mutation here.
//! A draft is bound to the exact source tab and generated design revision.
pub mod table;

use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ROWS: usize = 512;
const MAX_NAME: usize = 128;
const MAX_EXPRESSION: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub source_tab: u64,
    pub source_revision: u64,
    pub document_id: String,
    pub document_revision: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub expression: String,
    pub unit: String,
    pub value: Option<f64>,
    pub editable: bool,
}

#[derive(Clone, Debug)]
pub struct Draft {
    binding: Binding,
    rows: Vec<Row>,
    snapshot: Value,
    pending: BTreeMap<String, f64>,
}

impl Draft {
    pub fn from_snapshot(binding: Binding, snapshot: &Value) -> Result<Self, String> {
        if binding.source_tab == 0 || binding.document_id.is_empty() ||
            binding.document_revision.parse::<u64>().is_err() {
            return Err("Missing verified source/design identity".into());
        }
        let items = snapshot.as_array().ok_or("Expected parameter rows")?;
        if items.len() > MAX_ROWS || serde_json::to_vec(snapshot).map_err(|e|e.to_string())?.len() > 256 * 1024 {
            return Err("Parameter snapshot exceeds preview limits".into());
        }
        let mut names = BTreeSet::new();
        let mut rows = Vec::with_capacity(items.len());
        for item in items {
            let name = text(item, "name", MAX_NAME)?;
            if name.trim().is_empty() || !names.insert(name.clone()) {
                return Err("Blank or duplicate parameter name".into());
            }
            let expression = text(item, "expression", MAX_EXPRESSION)?;
            let unit = text(item, "unit", MAX_NAME)?;
            let value = item["display_value"].as_f64().filter(|n| n.is_finite());
            // Only independent, numeric user inputs whose expressions are literal
            // values in the current display unit. Do not replace formulas, text,
            // driven dimensions, invalid values or unknown row contracts.
            let editable = item["source"] == "user" &&
                item.get("read_only").is_none_or(|v| v == false) &&
                item.get("error").is_some_and(Value::is_null) &&
                item["uses"].as_array().is_some_and(Vec::is_empty) &&
                unit != "text" && value.is_some_and(|v| literal_matches(&expression, &unit, v));
            rows.push(Row { name, expression, unit, value, editable });
        }
        Ok(Self { binding, rows, snapshot: snapshot.clone(), pending: BTreeMap::new() })
    }

    pub fn rows(&self) -> &[Row] { &self.rows }
    pub fn binding(&self) -> &Binding { &self.binding }
    pub fn dirty(&self) -> bool { !self.pending.is_empty() }
    pub fn pending(&self) -> &BTreeMap<String, f64> { &self.pending }
    pub fn current_value(&self, name: &str) -> Option<f64> {
        self.pending.get(name).copied().or_else(|| {
            self.rows.iter().find(|r| r.name == name).and_then(|r| r.value)
        })
    }

    pub fn set_value(&mut self, current: &Binding, name: &str, value: f64) -> Result<(), String> {
        self.require_binding(current)?;
        let row = self.rows.iter().find(|r| r.name == name && r.editable)
            .ok_or("Parameter is not an editable numeric user input")?;
        if !value.is_finite() { return Err("Parameter must be finite".into()); }
        if row.value == Some(value) {
            self.pending.remove(name);
        } else {
            self.pending.insert(name.to_owned(), value);
        }
        Ok(())
    }

    pub fn revert(&mut self) { self.pending.clear(); }

    /// Build the exact SolidCraft batch arguments; the caller must still verify
    /// the live CAD revision and validate staged geometry before publication.
    pub fn changes(&self, current: &Binding) -> Result<Value, String> {
        self.require_binding(current)?;
        if self.pending.is_empty() { return Err("No pending parameter edits".into()); }
        Ok(json!({"changes":self.pending}))
    }

    pub fn worker_request(&self, current: &Binding) -> Result<Value, String> {
        let changes = self.changes(current)?;
        Ok(json!({
            "operation":"parameter_edit",
            "binding":{"source_tab":current.source_tab,"source_revision":current.source_revision,
                "document_id":current.document_id,"document_revision":current.document_revision},
            "parameters":self.snapshot,"changes":changes["changes"]
        }))
    }

    /// Compare the actual reopened design with the exact snapshot shown to the user.
    pub fn verify_reopened(&self, snapshot: &Value) -> Result<(), String> {
        let actual = Self::from_snapshot(self.binding.clone(), snapshot)?;
        if actual.rows != self.rows {
            return Err("Reopened design parameters differ from the original snapshot".into());
        }
        Ok(())
    }

    /// The batch may change evaluated dependent values, but not their expressions.
    pub fn verify_edited(&self, snapshot: &Value) -> Result<(), String> {
        let actual = Self::from_snapshot(self.binding.clone(), snapshot)?;
        if actual.rows.len() != self.rows.len() {
            return Err("Edited design parameter count changed".into());
        }
        for previous in &self.rows {
            let row = actual.rows.iter().find(|r| r.name == previous.name)
                .ok_or("Edited design lost a parameter")?;
            if row.unit != previous.unit {
                return Err(format!("Parameter unit changed: {}", previous.name));
            }
            if let Some(value) = self.pending.get(&previous.name) {
                if !row.editable || !row.value.is_some_and(|v|
                    (v - value).abs() <= 1e-8 * v.abs().max(value.abs()).max(1.0)) {
                    return Err(format!("Edited parameter value not confirmed: {}", previous.name));
                }
            } else if row.expression != previous.expression {
                return Err(format!("Unedited expression changed: {}", previous.name));
            }
        }
        Ok(())
    }

    fn require_binding(&self, current: &Binding) -> Result<(), String> {
        if &self.binding != current {
            return Err("Source or CAD design changed; refresh parameters".into());
        }
        Ok(())
    }
}

fn text(row: &Value, key: &str, max: usize) -> Result<String, String> {
    row[key].as_str().filter(|v| v.len() <= max && !v.chars().any(char::is_control))
        .map(str::to_owned).ok_or_else(|| format!("Invalid parameter {key}"))
}

fn literal_matches(expression: &str, unit: &str, display: f64) -> bool {
    let value = expression.trim();
    let numeric = if unit.is_empty() { value } else {
        value.strip_suffix(unit).map(str::trim).unwrap_or(value)
    };
    numeric.parse::<f64>().ok().filter(|n| n.is_finite()).is_some_and(|n| {
        (n - display).abs() <= 1e-9 * n.abs().max(display.abs()).max(1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn binding() -> Binding {
        Binding { source_tab: 1, source_revision: 3, document_id: "generated".into(),
            document_revision: "8".into() }
    }

    fn snapshot() -> Value {
        json!([
            {"name":"width_mm","expression":"60 mm","unit":"mm","display_value":60,
             "source":"user","uses":[],"error":null},
            {"name":"thickness_mm","expression":"10","unit":"mm","display_value":10,
             "source":"user","uses":[],"error":null},
            {"name":"half_width","expression":"width_mm / 2","unit":"mm","display_value":30,
             "source":"user","uses":["width_mm"],"error":null},
            {"name":"locked","expression":"5","unit":"mm","display_value":5,
             "source":"user","uses":[],"error":null,"read_only":true},
            {"name":"text","expression":"label","unit":"text","display_value":null,
             "source":"user","uses":[],"error":null},
            {"name":"converted","expression":"2 in","unit":"mm","display_value":50.8,
             "source":"user","uses":[],"error":null},
            {"name":"feature_input","expression":"10","unit":"mm","display_value":10,
             "source":"feature","uses":[],"error":null}
        ])
    }

    #[test]
    fn only_independent_numeric_user_inputs_can_change() {
        let b = binding();
        let mut d = Draft::from_snapshot(b.clone(), &snapshot()).unwrap();
        assert_eq!(d.rows().iter().filter(|r|r.editable).count(),2);
        for name in ["half_width","locked","text","converted","feature_input","unknown"] {
            assert!(d.set_value(&b,name,4.0).is_err());
        }
        assert!(d.set_value(&b,"width_mm", f64::NAN).is_err());
        d.set_value(&b,"width_mm",80.0).unwrap();
        d.set_value(&b,"thickness_mm",12.0).unwrap();
        assert_eq!(d.changes(&b).unwrap(), json!({"changes":{"width_mm":80.0,"thickness_mm":12.0}}));
        assert_eq!(d.current_value("width_mm"),Some(80.0));
        d.set_value(&b,"width_mm",60.0).unwrap();
        assert_eq!(d.changes(&b).unwrap(),json!({"changes":{"thickness_mm":12.0}}));
        d.revert();
        assert!(!d.dirty());
        assert!(d.changes(&b).is_err());
    }

    #[test]
    fn stale_source_or_design_never_yields_a_batch() {
        let b = binding();
        let mut d = Draft::from_snapshot(b.clone(), &snapshot()).unwrap();
        d.set_value(&b,"width_mm",80.0).unwrap();
        for changed in [
            Binding { source_tab:2,..b.clone() },
            Binding { source_revision:4,..b.clone() },
            Binding { document_id:"other".into(),..b.clone() },
            Binding { document_revision:"9".into(),..b.clone() },
        ] {
            assert!(d.set_value(&changed,"width_mm",90.0).is_err());
            assert!(d.changes(&changed).is_err());
        }
        assert_eq!(d.current_value("width_mm"),Some(80.0));
    }

    #[test]
    fn reopened_and_edited_rows_must_match_expected_intent() {
        let b = binding();
        let mut d = Draft::from_snapshot(b.clone(), &snapshot()).unwrap();
        d.set_value(&b,"width_mm",80.0).unwrap();
        d.verify_reopened(&snapshot()).unwrap();
        let mut edited = snapshot();
        edited[0]["expression"] = json!("80 mm");
        edited[0]["display_value"] = json!(80);
        edited[2]["display_value"] = json!(40);
        assert!(d.verify_reopened(&edited).is_err());
        d.verify_edited(&edited).unwrap();
        edited[2]["expression"] = json!("40");
        assert!(d.verify_edited(&edited).is_err());
        edited[2]["expression"] = json!("width_mm / 2");
        edited[0]["display_value"] = json!(81);
        assert!(d.verify_edited(&edited).is_err());
    }

    #[test]
    fn malformed_or_ambiguous_snapshot_fails_closed() {
        let b = binding();
        let mut rows = snapshot().as_array().unwrap().clone();
        rows.push(rows[0].clone());
        assert!(Draft::from_snapshot(b.clone(),&json!(rows)).is_err());
        assert!(Draft::from_snapshot(b.clone(),&json!({"parameters":[]})).is_err());
        let mut rows = snapshot();
        rows[0]["uses"] = Value::Null;
        assert!(!Draft::from_snapshot(b.clone(),&rows).unwrap().rows()[0].editable);
        assert!(Draft::from_snapshot(Binding {document_revision:"unknown".into(),..b},&snapshot()).is_err());
    }
}
