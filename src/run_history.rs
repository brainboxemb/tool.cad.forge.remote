//! Borrowed document run-history projection; never queries or modifies CAD.
use crate::{forge_model::ModelSummary, forge_run::{ForgeRun, RunId}};
use serde_json::{Value, json};

pub struct View<'a> {
    model: ModelSummary,
    workspace_revision: Option<u64>,
    runs: Vec<&'a ForgeRun>,
    selected: Option<&'a ForgeRun>,
}

impl<'a> View<'a> {
    pub fn new(model: ModelSummary, runs: impl IntoIterator<Item = &'a ForgeRun>,
               preferred: Option<RunId>) -> Self {
        let mut runs: Vec<_> = runs.into_iter().filter(|run| run.model.id == model.id).collect();
        // History is bounded and RunId is monotonically allocated by Execution.
        runs.sort_by_key(|run| std::cmp::Reverse(run.id.0));
        let selected = preferred.and_then(|id| runs.iter().copied().find(|run| run.id == id))
            .or_else(|| runs.first().copied());
        Self { model, workspace_revision: None, runs, selected }
    }

    pub fn with_workspace_revision(mut self, revision: u64) -> Self {
        self.workspace_revision = Some(revision);
        self
    }

    pub fn model(&self) -> &ModelSummary { &self.model }
    pub fn runs(&self) -> &[&'a ForgeRun] { &self.runs }
    pub fn selected(&self) -> Option<&'a ForgeRun> { self.selected }

    pub fn is_current(&self, run: &ForgeRun) -> bool {
        run.model.id == self.model.id && run.model.revision == self.model.revision
            && run.project_workspace_revision().is_none_or(|revision| self.workspace_revision == Some(revision))
    }

    /// Compare only two consecutive retained source runs of this model.
    /// No active CAD query or body correspondence is implied.
    pub fn comparison_to_previous(&self, id: RunId) -> Value {
        let Some(index) = self.runs.iter().position(|run| run.id == id) else {
            return Value::Null;
        };
        let Some(previous) = self.runs.get(index + 1) else {
            return Value::Null;
        };
        let current = self.runs[index];
        let a = previous.measurement_json();
        let b = current.measurement_json();
        let mut result = json!({
            "previous_run_id": previous.id.to_string(),
            "previous_revision": previous.model.revision,
            "selected_run_id": current.id.to_string(),
            "selected_revision": current.model.revision,
            "state": "unavailable",
            "body_count": null,
            "volume_mm3": null,
        });
        if a["state"] == "pending" || b["state"] == "pending" {
            result["state"] = json!("pending");
            return result;
        }
        if a["state"] != "available" || b["state"] != "available" {
            return result;
        }
        let (Some(old_count), Some(new_count)) = (
            a["measurement"]["body_count"].as_i64(),
            b["measurement"]["body_count"].as_i64(),
        ) else { return result; };
        result["state"] = json!("available");
        result["body_count"] = json!({"previous":old_count,"selected":new_count,"delta":new_count-old_count});
        if let (Some(old_volume), Some(new_volume)) = (
            closed_volume(&a["measurement"]), closed_volume(&b["measurement"]),
        ) {
            result["volume_mm3"] = json!({"previous":old_volume,"selected":new_volume,"delta":new_volume-old_volume});
        }
        result
    }

    /// The optional local UI-state probe observes the same bounded records.
    pub fn as_json(&self) -> Value {
        let rows: Vec<_> = self.runs.iter().map(|run| {
            let mut row = run.summary_json();
            row["current_revision"] = json!(self.is_current(run));
            row
        }).collect();
        let selected = self.selected.map(|run| {
            let mut detail = run.as_json();
            detail["current_revision"] = json!(self.is_current(run));
            detail["measurement"] = run.measurement_json();
            detail["parameters"] = run.parameters_json();
            detail
        });
        let comparison = self.selected.map(|run| self.comparison_to_previous(run.id));
        json!({"model":self.model.as_json(),"runs":rows,"selected":selected,"comparison":comparison})
    }
}

fn closed_volume(measurement: &Value) -> Option<f64> {
    let bodies = measurement["bodies"].as_array()?;
    let mut total = 0.0;
    for body in bodies {
        if body["closed"] != true { return None; }
        total += body["volume_mm3"].as_f64()?;
        if !total.is_finite() { return None; }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{forge_model::ModelId, forge_run::History};

    fn model(id: u64, revision: u64) -> ModelSummary {
        ModelSummary { id: ModelId(id), name: format!("model {id}"), revision }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn project_runs_require_the_whole_editor_revision() {
        let mut history = History::default();
        history.start(RunId(1), model(1, 2));
        history.bind_project(RunId(1), 8);
        let run = history.get(RunId(1)).unwrap();
        assert!(View::new(model(1, 2), [run], None).with_workspace_revision(8).is_current(run));
        assert!(!View::new(model(1, 2), [run], None).with_workspace_revision(9).is_current(run));
        assert!(!View::new(model(1, 2), [run], None).is_current(run));
    }

    #[test]
    fn only_active_model_and_exact_revision_are_projected() {
        let mut history = History::default();
        history.start(RunId(1), model(1, 2));
        history.complete(RunId(1), &Ok(json!({
            "mode":"native","operation":"build","connection":{},
            "geometry_measurement":{"body_count":1,"bodies":[{"closed":true,"volume_mm3":24.0,
                "bbox":{"min":[0,0,0],"max":[2,3,4]},"native_id":"private"}]},
            "build":{"log":{"text":"first"}}
        }).into()));
        history.start(RunId(2), model(2, 1));
        history.start(RunId(3), model(1, 3));
        let view = View::new(model(1, 3), [1,2,3].map(|id| history.get(RunId(id)).unwrap()), None);
        let value = view.as_json();
        assert_eq!(value["runs"][0]["run_id"], "run-3");
        assert_eq!(value["runs"][1]["run_id"], "run-1");
        assert_eq!(value["runs"].as_array().unwrap().len(), 2);
        assert_eq!(value["selected"]["current_revision"], true);
        assert_eq!(value["selected"]["measurement"]["state"], "pending");
        let old = View::new(model(1, 3), history.list(ModelId(1)), Some(RunId(1))).as_json();
        assert_eq!(old["selected"]["current_revision"], false);
        assert_eq!(old["selected"]["output"], "first");
        assert_eq!(old["selected"]["measurement"]["measurement"]["bodies"][0]["volume_mm3"], 24.0);
        assert!(!old.to_string().contains("private"));
        let switched = View::new(model(2, 1), history.list(ModelId(2)), Some(RunId(1))).as_json();
        assert_eq!(switched["selected"]["run_id"], "run-2");
    }

    #[test]
    fn compares_consecutive_same_model_observations_without_body_matching() {
        let mut history = History::default();
        let completed = |bodies: Vec<Value>| json!({
            "mode":"native","operation":"build","connection":{},
            "geometry_measurement":{"body_count":bodies.len(),"bodies":bodies}
        });
        let body = |volume: f64, closed: bool| json!({
            "closed":closed,"volume_mm3":volume,"bbox":{"min":[0,0,0],"max":[2,3,4]}
        });
        history.start(RunId(1), model(1, 1));
        history.complete(RunId(1), &Ok(completed(vec![body(10.0, true)]).into()));
        history.start(RunId(2), model(2, 1));
        history.complete(RunId(2), &Ok(completed(vec![body(999.0, true)]).into()));
        history.start(RunId(3), model(1, 2));
        history.complete(RunId(3), &Ok(completed(vec![body(15.0, true),body(5.0,true)]).into()));
        history.start(RunId(4), model(1, 3));
        history.complete(RunId(4), &Ok(completed(vec![body(7.0,false)]).into()));
        history.start(RunId(5), model(1, 4));
        history.lost(RunId(5));
        history.start(RunId(6), model(1, 5));
        let view = View::new(model(1,5), [1,2,3,4,5,6].map(|id| history.get(RunId(id)).unwrap()), Some(RunId(3)));
        let comparison = view.as_json()["comparison"].clone();
        assert_eq!(comparison["previous_run_id"], "run-1");
        assert_eq!(comparison["previous_revision"], 1);
        assert_eq!(comparison["selected_revision"], 2);
        assert_eq!(comparison["body_count"], json!({"previous":1,"selected":2,"delta":1}));
        assert_eq!(comparison["volume_mm3"], json!({"previous":10.0,"selected":20.0,"delta":10.0}));
        assert!(view.comparison_to_previous(RunId(1)).is_null());
        assert!(view.comparison_to_previous(RunId(2)).is_null());
        let open = view.comparison_to_previous(RunId(4));
        assert_eq!(open["state"],"available");
        assert_eq!(open["body_count"]["delta"],-1);
        assert!(open["volume_mm3"].is_null());
        let failed = view.comparison_to_previous(RunId(5));
        assert_eq!(failed["state"],"unavailable");
        assert!(failed["body_count"].is_null());
        assert_eq!(view.comparison_to_previous(RunId(6))["state"],"pending");
        assert!(closed_volume(&json!({"bodies":[body(f64::MAX,true),body(f64::MAX,true)]})).is_none());
    }

    #[test]
    fn missing_selection_falls_back_and_failure_is_not_geometry() {
        let mut history = History::default();
        for id in 1..=33 {
            history.start(RunId(id), model(1, id));
            history.lost(RunId(id));
        }
        let view = View::new(model(1, 34), history.list(ModelId(1)), Some(RunId(1))).as_json();
        assert_eq!(view["runs"].as_array().unwrap().len(), 32);
        assert_eq!(view["selected"]["run_id"], "run-33");
        assert_eq!(view["selected"]["current_revision"], false);
        assert_eq!(view["selected"]["state"], "unknown_or_failed");
        assert_eq!(view["selected"]["measurement"]["state"], "unavailable");
        assert!(view["selected"]["measurement"]["measurement"].is_null());
        assert_eq!(view["selected"]["diagnostic_code"], "WORKER_LOST");
        let empty = View::new(model(2, 1), history.list(ModelId(2)), Some(RunId(33))).as_json();
        assert!(empty["selected"].is_null());
        assert_eq!(empty["runs"], json!([]));
    }
}
