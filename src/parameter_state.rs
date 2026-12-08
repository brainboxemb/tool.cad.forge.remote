//! Application-owned parameter observations. No egui, native transport or CAD IO.
use crate::{execution::{Execution, Reply}, parameters::Draft};
use serde_json::Value;

/// Confirmed parameter rows, full table and the revision-bound editable draft.
/// Presentation owns filters and widgets; Execution owns the CAD binding.
#[derive(Default)]
pub struct ParameterState {
    rows: Option<Value>,
    table: Option<Value>,
    draft: Option<Draft>,
}

impl ParameterState {
    pub fn rows(&self) -> Option<&Value> { self.rows.as_ref() }
    pub fn table(&self) -> Option<&Value> { self.table.as_ref() }
    pub fn draft(&self) -> Option<&Draft> { self.draft.as_ref() }
    pub fn dirty(&self) -> bool { self.draft.as_ref().is_some_and(Draft::dirty) }

    /// The UI can edit only the guarded Draft, never the confirmed snapshots.
    pub fn view_mut(&mut self) -> (Option<&Value>, Option<&Value>, Option<&mut Draft>) {
        (self.rows.as_ref(), self.table.as_ref(), self.draft.as_mut())
    }

    pub fn revert(&mut self) {
        if let Some(draft) = self.draft.as_mut() { draft.revert(); }
    }

    pub fn clear(&mut self) { *self = Self::default(); }

    /// Project observations only after the existing Execution state machine
    /// accepts the reply. A failed/mismatched completion cannot expose rows or
    /// preserve an editable draft for a lost CAD binding.
    pub fn complete(&mut self, execution: &mut Execution, reply: Reply,
                    source_tab: u64, source_revision: u64) -> Result<String, String> {
        let next = match &reply {
            Reply::Refreshed(Ok(observed)) => {
                let rows = observed.table.as_array().map(|rows|
                    Value::Array(rows.iter().filter(|r| r["source"] == "user").cloned().collect()));
                Some((rows, Some(observed.table.clone())))
            }
            Reply::Built(Ok(output)) => {
                let rows = output.result["parameters"].as_array().map(|_| output.result["parameters"].clone());
                let table = output.result["parameter_table"].as_array().map(|_| output.result["parameter_table"].clone());
                Some((rows, table))
            }
            _ => None,
        };
        match execution.complete(reply) {
            Ok(message) => {
                self.clear();
                if let Some((rows, table)) = next {
                    self.rows = rows;
                    self.table = table;
                    self.draft = execution.parameter_binding(source_tab, source_revision)
                        .and_then(|binding| self.rows.as_ref()
                            .and_then(|rows| Draft::from_snapshot(binding, rows).ok()));
                }
                Ok(message)
            }
            Err(error) => {
                self.clear();
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{execution::{BuildOutput, ParameterRefresh}, mcp::Token};
    use serde_json::json;
    use std::sync::Arc;

    fn token(document: &str, revision: &str) -> Token {
        Token { document_id: document.into(), revision: revision.into(), host_build: None }
    }

    fn rows() -> Value {
        json!([{"name":"width_mm","expression":"60","unit":"mm","display_value":60,
                "source":"user","uses":[],"error":null}])
    }

    fn table() -> Value {
        let mut table = rows();
        table.as_array_mut().unwrap().push(json!({
            "name":"d1","expression":"width_mm/2","unit":"mm","source":"feature","display_value":30
        }));
        table
    }

    fn built(parameters: Value) -> Reply {
        Reply::Built(Ok(BuildOutput {
            result: json!({"connection":{"document_id":"generated","revision":8},
                           "parameters":parameters,"parameter_table":table()}),
            snapshot: Some(Arc::from(&b"immutable"[..])),
        }))
    }

    fn connected() -> (Execution, ParameterState) {
        let mut execution = Execution::default();
        let mut state = ParameterState::default();
        execution.begin_connect().unwrap();
        state.complete(&mut execution, Reply::Connected(Ok(token("original","1"))), 1, 3).unwrap();
        (execution, state)
    }

    fn assert_empty(state: &ParameterState) {
        assert!(state.rows().is_none() && state.table().is_none() && state.draft().is_none());
        assert!(!state.dirty());
    }

    #[test]
    fn accepted_build_exposes_confirmed_rows_and_revision_bound_draft() {
        let (mut execution, mut state) = connected();
        assert_empty(&state);
        execution.begin_build("Box(1,2,3)").unwrap();
        state.complete(&mut execution, built(rows()), 1, 3).unwrap();
        assert_eq!(state.rows(), Some(&rows()));
        assert_eq!(state.table(), Some(&table()));
        let binding = execution.parameter_binding(1,3).unwrap();
        let (_, _, draft) = state.view_mut();
        let draft = draft.unwrap();
        assert_eq!(draft.binding(), &binding);
        draft.set_value(&binding, "width_mm", 80.0).unwrap();
        assert!(state.dirty());
        assert_eq!(state.rows(), Some(&rows())); // pending never changes confirmed rows
        state.revert();
        assert!(!state.dirty());
        state.clear();
        assert_empty(&state);
    }

    #[test]
    #[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
    fn wasm_refresh_is_read_only(){
        let mut execution=Execution::default();
        let mut state=ParameterState::default();
        execution.set_mode(crate::execution::Mode::WasmPreview).unwrap();
        execution.begin_connect().unwrap();
        state.complete(&mut execution,Reply::Connected(Ok(token("generated","8"))),1,3).unwrap();
        execution.begin_parameter_refresh().unwrap();
        state.complete(&mut execution,Reply::Refreshed(Ok(ParameterRefresh{
            token:token("generated","8"),table:table(),
        })),1,3).unwrap();
        assert_eq!(state.rows(),Some(&rows()));
        assert!(state.draft().is_none());
        assert!(execution.parameter_binding(1,3).is_none());
        assert!(execution.connected());
    }

    #[test]
    fn refresh_filters_named_rows_and_preserves_editability_only_for_exact_revision() {
        let (mut execution, mut state) = connected();
        execution.begin_build("Box(1,2,3)").unwrap();
        state.complete(&mut execution, built(rows()), 1, 3).unwrap();
        for revision in ["8","9"] {
            execution.begin_parameter_refresh().unwrap();
            state.complete(&mut execution, Reply::Refreshed(Ok(ParameterRefresh {
                token: token("generated",revision), table:table(),
            })), 1, 3).unwrap();
            assert_eq!(state.rows(), Some(&rows()));
            assert_eq!(state.table(), Some(&table()));
            assert_eq!(state.draft().is_some(), revision == "8");
        }
        execution.begin_parameter_refresh().unwrap();
        assert!(state.complete(&mut execution, Reply::Refreshed(Ok(ParameterRefresh {
            token:token("wrong","9"), table:table(),
        })), 1, 3).is_err());
        assert_empty(&state);
        assert!(!execution.connected());
    }

    #[test]
    fn failed_and_unexpected_replies_never_publish_parameter_observations() {
        let (mut execution, mut state) = connected();
        execution.begin_build("Box(1,2,3)").unwrap();
        state.complete(&mut execution, built(rows()), 1, 3).unwrap();
        execution.begin_parameter_refresh().unwrap();
        assert!(state.complete(&mut execution, Reply::Refreshed(Err("native read failed".into())), 1, 3).is_err());
        assert_empty(&state);
        execution.begin_connect().unwrap();
        assert!(state.complete(&mut execution, built(rows()), 1, 3).is_err());
        assert_empty(&state);
        assert!(!execution.connected());
        execution.begin_connect().unwrap();
        state.complete(&mut execution, Reply::Connected(Ok(token("original","1"))), 1, 3).unwrap();
        execution.begin_build("Box(1,2,3)").unwrap();
        assert!(state.complete(&mut execution, Reply::Built(Err("build failed".into())), 1, 3).is_err());
        assert_empty(&state);
    }

    #[test]
    fn malformed_parameter_rows_cannot_create_editable_draft() {
        let (mut execution, mut state) = connected();
        execution.begin_build("Box(1,2,3)").unwrap();
        let malformed = json!([{"name":"width_mm"},{"name":"width_mm"}]);
        state.complete(&mut execution, built(malformed.clone()), 1, 3).unwrap();
        assert_eq!(state.rows(), Some(&malformed));
        assert!(state.draft().is_none());
        assert!(!state.dirty());
    }
}
