//! Borrowed document run-history projection; never queries or modifies CAD.
use crate::{forge_model::ModelSummary, forge_run::{ForgeRun, RunId}};
use serde_json::{Value, json};

pub struct View<'a> {
    model: ModelSummary,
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
        Self { model, runs, selected }
    }

    pub fn model(&self) -> &ModelSummary { &self.model }
    pub fn runs(&self) -> &[&'a ForgeRun] { &self.runs }
    pub fn selected(&self) -> Option<&'a ForgeRun> { self.selected }

    pub fn is_current(&self, run: &ForgeRun) -> bool {
        run.model.id == self.model.id && run.model.revision == self.model.revision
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
        json!({"model":self.model.as_json(),"runs":rows,"selected":selected})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{forge_model::ModelId, forge_run::History};

    fn model(id: u64, revision: u64) -> ModelSummary {
        ModelSummary { id: ModelId(id), name: format!("model {id}"), revision }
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
