//! Revision-bound, nonblocking owner-side validation scheduler.
//! The worker adapter is injected; this module never executes Python or CAD.
use crate::{forge_model::ModelId, project::ProjectInputs, workspace::Workspace};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    thread,
    time::{Duration, Instant},
};

const DEBOUNCE: Duration = Duration::from_millis(300);
const MAX_DIAGNOSTICS: usize = 32;
const MAX_MESSAGE_CHARS: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Syntax,
    Model,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    SyntaxValid,
    SyntaxInvalid(Vec<Diagnostic>),
    ModelValid,
    ModelInvalid(Vec<Diagnostic>),
    /// Syntax passed, but isolated IR evaluation could not complete.
    ModelUnavailable(String),
    /// No reliable syntax result was obtained.
    Unavailable(String),
}

impl Outcome {
    fn bounded(mut self, mode: Mode) -> Self {
        match (&mut self, mode) {
            (Self::ModelValid | Self::ModelInvalid(_) | Self::ModelUnavailable(_), Mode::Syntax)
            | (Self::SyntaxValid, Mode::Model) => {
                return Self::Unavailable("Unexpected validation worker result".into());
            }
            (Self::SyntaxInvalid(rows) | Self::ModelInvalid(rows), _) => {
                rows.truncate(MAX_DIAGNOSTICS);
                for row in rows.iter_mut() {
                    row.code = row.code.chars().take(128).collect();
                    row.message = row.message.chars().take(MAX_MESSAGE_CHARS).collect();
                    row.line = row.line.filter(|n| *n > 0);
                    row.column = row.column.filter(|n| *n > 0);
                }
                if rows.is_empty() {
                    return Self::Unavailable("Missing validation diagnostics".into());
                }
            }
            (Self::Unavailable(message) | Self::ModelUnavailable(message), _) => {
                *message = message.chars().take(MAX_MESSAGE_CHARS).collect();
            }
            _ => {}
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    model: ModelId,
    revision: u64,
    mode: Mode,
    project: Option<u64>,
}

/// Owned input for the existing validation worker. Project paths and editor
/// buffers remain local; the adapter prepares the shared manifest off the UI.
pub enum ValidationInput {
    Source(String),
    Project(ProjectInputs),
}

struct Job {
    key: Key,
    input: ValidationInput,
}

struct LocalProject {
    key: Key,
    workspace_revision: u64,
    pending: Option<ProjectInputs>,
    outcome: Option<Outcome>,
}
struct Completion {
    key: Key,
    outcome: Outcome,
}

#[derive(Clone, Copy)]
struct Pending {
    mode: Mode,
    due: Instant,
}
struct Entry {
    revision: u64,
    empty: bool,
    pending: Option<Pending>,
    outcome: Option<Outcome>,
    completed_mode: Option<Mode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State<'a> {
    Empty,
    Pending(Mode),
    Checking(Mode),
    Finished(&'a Outcome),
    Unavailable,
}

/// Own on the workspace/UI thread. The actual validator lives on one worker.
/// A disconnected worker is never silently replaced by native execution.
pub struct ValidationService {
    entries: HashMap<ModelId, Entry>,
    in_flight: Option<Key>,
    requests: SyncSender<Job>,
    replies: Receiver<Completion>,
    available: bool,
    project_supported: bool,
    project_ticket: u64,
    local_project: Option<LocalProject>,
}

impl ValidationService {
    /// Initialize expensive runtime resources lazily inside the supplied worker
    /// callback, not before calling this constructor from the owner.
    pub fn spawn(
        mut validate: impl FnMut(Mode, &str) -> Outcome + Send + 'static,
    ) -> Result<Self, String> {
        Self::spawn_inner(false, move |mode, input| match input {
            ValidationInput::Source(source) => validate(mode, source),
            ValidationInput::Project(_) => Outcome::Unavailable("Project validation is not installed".into()),
        })
    }

    /// Same queue and one worker, optionally capable of local project input.
    pub fn spawn_with_project(
        validate: impl FnMut(Mode, &ValidationInput) -> Outcome + Send + 'static,
    ) -> Result<Self, String> {
        Self::spawn_inner(true, validate)
    }

    fn spawn_inner(
        project_supported: bool,
        mut validate: impl FnMut(Mode, &ValidationInput) -> Outcome + Send + 'static,
    ) -> Result<Self, String> {
        let (requests, jobs) = mpsc::sync_channel::<Job>(1);
        let (results, replies) = mpsc::sync_channel::<Completion>(1);
        thread::Builder::new()
            .name("forge-validation".into())
            // Match the shared Runtime's qualified native stack on the
            // existing worker thread; no additional worker or process.
            .stack_size(32 * 1024 * 1024)
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let outcome = validate(job.key.mode, &job.input).bounded(job.key.mode);
                    if results.send(Completion { key: job.key, outcome }).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            entries: HashMap::new(),
            in_flight: None,
            requests,
            replies,
            available: true,
            project_supported,
            project_ticket: 0,
            local_project: None,
        })
    }

    /// Observe human edits and Assistant edits through the same workspace.
    /// No source is sent to the worker before the debounce expires.
    pub fn synchronize(&mut self, workspace: &Workspace, now: Instant) {
        if self.local_project.as_ref().is_some_and(|p| !project_current(p, workspace)) {
            self.invalidate_project();
        }
        let models = workspace.models();
        self.entries.retain(|id, _| models.iter().any(|m| m.id == *id));
        for model in models {
            if self.entries.get(&model.id).is_some_and(|e| e.revision == model.revision) {
                continue;
            }
            let empty = workspace.model(model.id).is_none_or(|m| m.source.is_empty());
            self.entries.insert(model.id, Entry {
                revision: model.revision,
                empty,
                pending: (!empty && self.available).then_some(Pending {
                    mode: Mode::Syntax,
                    due: now + DEBOUNCE,
                }),
                outcome: None,
                completed_mode: None,
            });
        }
    }

    /// Request isolated model/IR validation for a specific current revision.
    /// This does not save, change, run in CAD, or grant access to the model.
    /// The caller must enforce any Assistant session scope before requesting.
    pub fn request_model(
        &mut self, workspace: &Workspace, model: ModelId, revision: u64, now: Instant,
    ) -> Result<(), String> {
        self.synchronize(workspace, now);
        let entry = self.entries.get_mut(&model).ok_or("Unknown model")?;
        if entry.revision != revision { return Err("Stale model revision".into()); }
        if entry.empty { return Err("Empty model source".into()); }
        if !self.available { return Err("Validation worker unavailable".into()); }
        if self.in_flight == Some(Key { model, revision, mode: Mode::Model, project: None }) {
            return Ok(());
        }
        // Repeated calls are polling the same revision, not launching another job.
        if entry.completed_mode == Some(Mode::Model) ||
            entry.pending.is_some_and(|p| p.mode == Mode::Model) { return Ok(()); }
        entry.pending = Some(Pending { mode: Mode::Model, due: now });
        Ok(())
    }

    /// Local-only explicit project request. It never replaces an Assistant or
    /// ordinary source observation, even if the entry model ID is identical.
    pub fn request_project(
        &mut self, workspace: &Workspace, input: ProjectInputs, now: Instant,
    ) -> Result<(), String> {
        self.synchronize(workspace, now);
        if !self.available || !self.project_supported {
            return Err("Project validation is not installed".into());
        }
        let active = workspace.active_model();
        if input.workspace_revision != workspace.revision()
            || workspace.path() != Some(input.entry.as_path())
            || active.source != input.entry_source
        {
            return Err("Stale local project input".into());
        }
        self.project_ticket = self.project_ticket.checked_add(1).ok_or("Project validation identity exhausted")?;
        self.local_project = Some(LocalProject {
            key: Key { model: active.summary.id, revision: active.summary.revision,
                mode: Mode::Model, project: Some(self.project_ticket) },
            workspace_revision: input.workspace_revision,
            pending: Some(input),
            outcome: None,
        });
        Ok(())
    }

    pub fn supports_project(&self) -> bool { self.available && self.project_supported }

    /// The local UI calls this after descriptor/root changes. In-flight work
    /// may finish, but its old identity cannot update a new project request.
    pub fn invalidate_project(&mut self) { self.local_project = None; }

    /// Local project snapshot only; never used by model_validate or observation.
    pub fn project_state(&self, workspace: &Workspace) -> Option<State<'_>> {
        let project = self.local_project.as_ref().filter(|p| project_current(p, workspace))?;
        Some(if self.in_flight == Some(project.key) {
            State::Checking(Mode::Model)
        } else if project.pending.is_some() {
            State::Pending(Mode::Model)
        } else if let Some(outcome) = &project.outcome {
            State::Finished(outcome)
        } else {
            State::Unavailable
        })
    }

    fn dispatch_project(&mut self) -> bool {
        let Some(project) = &mut self.local_project else { return false; };
        let Some(input) = project.pending.take() else { return false; };
        let key = project.key;
        match self.requests.try_send(Job { key, input: ValidationInput::Project(input) }) {
            Ok(()) => self.in_flight = Some(key),
            Err(TrySendError::Full(Job { input: ValidationInput::Project(input), .. })) => {
                project.pending = Some(input);
            }
            Err(TrySendError::Full(_)) => unreachable!("sent project input"),
            Err(TrySendError::Disconnected(_)) => self.disconnect(),
        }
        true
    }

    /// Poll completion and dispatch at most one due request. Never block on
    /// the worker. Always reconcile revisions before accepting its response.
    pub fn poll(&mut self, workspace: &Workspace, now: Instant) {
        self.poll_with_dispatch(workspace, now, true);
    }

    /// The owner may reserve a shared runtime for CAD. Continue observing edits
    /// and draining results, but do not enqueue validation until it is released.
    pub fn poll_with_dispatch(&mut self, workspace: &Workspace, now: Instant, allow_dispatch: bool) {
        self.synchronize(workspace, now);
        match self.replies.try_recv() {
            Ok(reply) => self.complete(reply),
            Err(TryRecvError::Disconnected) => self.disconnect(),
            Err(TryRecvError::Empty) => {}
        }
        if !allow_dispatch || !self.available || self.in_flight.is_some() { return; }
        if self.dispatch_project() { return; }
        let active = workspace.active_model().summary.id;
        let next = self.entries.iter()
            .filter_map(|(id, entry)| entry.pending
                .filter(|p| p.due <= now)
                .map(|p| (*id, entry.revision, p)))
            .min_by_key(|(id, _, p)| (
                p.mode != Mode::Model, *id != active, p.due, id.0,
            ));
        let Some((model, revision, pending)) = next else { return; };
        let Some(snapshot) = workspace.model(model) else { return; };
        if snapshot.summary.revision != revision { return; }
        let key = Key { model, revision, mode: pending.mode, project: None };
        match self.requests.try_send(Job { key, input: ValidationInput::Source(snapshot.source) }) {
            Ok(()) => {
                self.in_flight = Some(key);
                self.entries.get_mut(&model).expect("known model").pending = None;
            }
            Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => self.disconnect(),
        }
    }

    /// Explicit validation result for the current model revision. This JSON
    /// is shared by the Editor and the authorized Assistant model interface.
    pub fn observation(&self, model: ModelId, revision: u64) -> serde_json::Value {
        observation(model, revision, self.state(model, revision))
    }

    /// Query only a particular revision; never return stale diagnostics.
    pub fn state(&self, model: ModelId, revision: u64) -> Option<State<'_>> {
        let entry = self.entries.get(&model).filter(|e| e.revision == revision)?;
        Some(if entry.empty {
            State::Empty
        } else if let Some(key) = self.in_flight.filter(|k| k.project.is_none() && k.model == model && k.revision == revision) {
            State::Checking(key.mode)
        } else if let Some(pending) = entry.pending {
            State::Pending(pending.mode)
        } else if let Some(outcome) = &entry.outcome {
            State::Finished(outcome)
        } else {
            State::Unavailable
        })
    }

    /// Only dispatched work owns the runtime; pending/debounced work does not.
    /// This is deliberately independent of the validation outcome.
    pub fn is_in_flight(&self) -> bool { self.in_flight.is_some() }

    /// Keep the owner awake only while work is pending or in flight.
    pub fn busy(&self) -> bool {
        self.in_flight.is_some() || self.entries.values().any(|e| e.pending.is_some())
            || self.local_project.as_ref().is_some_and(|p| p.pending.is_some())
    }

    fn complete(&mut self, reply: Completion) {
        if self.in_flight != Some(reply.key) { return; }
        self.in_flight = None;
        if reply.key.project.is_some() {
            if let Some(project) = self.local_project.as_mut().filter(|p| p.key == reply.key) {
                project.outcome = Some(reply.outcome);
            }
            return;
        }
        if let Some(entry) = self.entries.get_mut(&reply.key.model)
            .filter(|e| e.revision == reply.key.revision) {
            entry.completed_mode = Some(reply.key.mode);
            entry.outcome = Some(reply.outcome);
        }
    }

    fn disconnect(&mut self) {
        self.available = false;
        self.in_flight = None;
        if let Some(project) = &mut self.local_project { project.pending = None; }
        for entry in self.entries.values_mut() {
            entry.pending = None;
        }
    }
}

fn project_current(project: &LocalProject, workspace: &Workspace) -> bool {
    let model = workspace.active_summary();
    project.workspace_revision == workspace.revision()
        && project.key.model == model.id && project.key.revision == model.revision
}

/// Never return source, raw IR, CAD output or a path through validation.
pub fn observation(model: ModelId, revision: u64, state: Option<State<'_>>) -> serde_json::Value {
    use serde_json::json;
    let (status, stage, rows, message) = match state {
        Some(State::Empty) => ("empty", None, None, None),
        Some(State::Pending(mode)) => ("pending", Some(mode), None, None),
        Some(State::Checking(mode)) => ("checking", Some(mode), None, None),
        Some(State::Finished(Outcome::SyntaxValid)) => ("valid", Some(Mode::Syntax), None, None),
        Some(State::Finished(Outcome::ModelValid)) => ("valid", Some(Mode::Model), None, None),
        Some(State::Finished(Outcome::SyntaxInvalid(rows))) => ("invalid", Some(Mode::Syntax), Some(rows), None),
        Some(State::Finished(Outcome::ModelInvalid(rows))) => ("invalid", Some(Mode::Model), Some(rows), None),
        Some(State::Finished(Outcome::ModelUnavailable(message))) => ("unavailable", Some(Mode::Model), None, Some(message.as_str())),
        Some(State::Finished(Outcome::Unavailable(message))) => ("unavailable", None, None, Some(message.as_str())),
        Some(State::Unavailable) | None => ("unavailable", None, None, None),
    };
    json!({"model_id":model.to_string(),"revision":revision,"status":status,
        "stage":stage.map(|m|if m==Mode::Syntax{"syntax"}else{"model"}),
        "diagnostics":rows.into_iter().flatten().map(|d|json!({
            "code":d.code,"message":d.message,"line":d.line,"column":d.column
        })).collect::<Vec<_>>(),
        "message":message,"cad_executed":false})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge_model::Origin;

    // Deterministic owner-side tests: manually drive the worker channels.
    fn harness() -> (ValidationService, Receiver<Job>, SyncSender<Completion>) {
        let (requests, jobs) = mpsc::sync_channel(1);
        let (results, replies) = mpsc::sync_channel(1);
        (ValidationService {
            entries: HashMap::new(), in_flight: None, requests, replies, available: true,
            project_supported: true, project_ticket: 0, local_project: None,
        }, jobs, results)
    }

    #[test]
    fn local_project_results_are_isolated_and_stale_helper_edits_are_rejected() {
        let (mut service, jobs, results) = harness();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let entry = root.join("model.py");
        let helper = root.join("Helper.py");
        std::fs::write(&entry, "import Helper\n").unwrap();
        std::fs::write(&helper, "value = 1\n").unwrap();
        std::fs::write(root.join("proj.yml"), "schema: 1\nentry: model.py\nimport_paths: [.]\n").unwrap();
        let mut workspace = Workspace::default();
        workspace.open(entry).unwrap();
        let model = workspace.active_summary();
        let now = Instant::now();
        let capture = |workspace: &Workspace| ProjectInputs::capture(workspace, Some(&root)).unwrap().unwrap();

        service.request_project(&workspace, capture(&workspace), now).unwrap();
        service.poll(&workspace, now);
        let first = jobs.try_recv().unwrap();
        assert!(first.key.project.is_some());
        assert!(matches!(&first.input, ValidationInput::Project(_)));
        assert_eq!(service.project_state(&workspace), Some(State::Checking(Mode::Model)));
        assert_eq!(service.state(model.id, model.revision), Some(State::Pending(Mode::Syntax)));

        // Explicit root/descriptor invalidation, even with no editor revision change.
        service.invalidate_project();
        service.request_project(&workspace, capture(&workspace), now).unwrap();
        results.send(Completion { key: first.key, outcome: Outcome::ModelInvalid(vec![
            Diagnostic { code: "OLD".into(), message: "private old helper".into(), line: None, column: None }
        ]) }).unwrap();
        service.poll(&workspace, now);
        let second = jobs.try_recv().unwrap();
        assert_ne!(first.key.project, second.key.project);
        assert_eq!(service.project_state(&workspace), Some(State::Checking(Mode::Model)));
        results.send(Completion { key: second.key, outcome: Outcome::ModelValid }).unwrap();
        service.poll(&workspace, now);
        assert_eq!(service.project_state(&workspace), Some(State::Finished(&Outcome::ModelValid)));
        assert_eq!(service.observation(model.id, model.revision)["stage"], "syntax");
        assert_eq!(service.observation(model.id, model.revision)["status"], "pending");

        // Same entry revision, changed helper: old project results are stale.
        service.request_project(&workspace, capture(&workspace), now).unwrap();
        service.poll(&workspace, now);
        let third = jobs.try_recv().unwrap();
        workspace.open(helper).unwrap();
        workspace.set_source("value = 2\n", workspace.revision(), true).unwrap();
        workspace.select(model.id.0).unwrap();
        assert_eq!(workspace.active_summary(), model);
        assert_eq!(service.project_state(&workspace), None);
        results.send(Completion { key: third.key, outcome: Outcome::ModelValid }).unwrap();
        service.poll(&workspace, now);
        assert_eq!(service.project_state(&workspace), None);

        service.request_project(&workspace, capture(&workspace), now).unwrap();
        service.poll(&workspace, now);
        let fourth = jobs.try_recv().unwrap();
        let ValidationInput::Project(input) = fourth.input else { panic!("expected project"); };
        assert_eq!(input.buffers[&root.join("Helper.py")], "value = 2\n");
        results.send(Completion { key: fourth.key, outcome: Outcome::ModelValid }).unwrap();
        service.poll(&workspace, now);
        assert_eq!(service.project_state(&workspace), Some(State::Finished(&Outcome::ModelValid)));
        assert!(!service.observation(model.id, model.revision).to_string().contains("private old helper"));
    }

    #[test]
    fn paused_dispatch_reconciles_edits_and_reaps_completion_without_starting_work() {
        let (mut service, jobs, results) = harness();
        let mut workspace = Workspace::default();
        let now = Instant::now();
        let model = workspace.active_model().summary.id;
        workspace.set_source("first", workspace.revision(), true).unwrap();
        let first = workspace.active_model().summary.revision;
        service.poll_with_dispatch(&workspace, now, false);
        service.poll_with_dispatch(&workspace, now + DEBOUNCE, false);
        assert!(service.busy());
        assert!(!service.is_in_flight());
        assert!(jobs.try_recv().is_err());
        service.poll(&workspace, now + DEBOUNCE);
        let job = jobs.try_recv().unwrap();
        assert_eq!(job.key.revision, first);
        assert!(service.is_in_flight());

        workspace.set_source("second", workspace.revision(), true).unwrap();
        let second = workspace.active_model().summary.revision;
        results.send(Completion { key: job.key, outcome: Outcome::SyntaxValid }).unwrap();
        service.poll_with_dispatch(&workspace, now + DEBOUNCE, false);
        assert_eq!(service.state(model, first), None);
        assert_eq!(service.state(model, second), Some(State::Pending(Mode::Syntax)));
        assert!(!service.is_in_flight());
        service.request_model(&workspace, model, second, now + DEBOUNCE).unwrap();
        service.poll_with_dispatch(&workspace, now + DEBOUNCE, false);
        assert!(jobs.try_recv().is_err());
        service.poll(&workspace, now + DEBOUNCE);
        let job = jobs.try_recv().unwrap();
        assert_eq!(job.key.mode, Mode::Model);
        results.send(Completion { key: job.key, outcome: Outcome::ModelUnavailable("bounded".into()) }).unwrap();
        service.poll_with_dispatch(&workspace, now + DEBOUNCE, false);
        assert!(!service.is_in_flight());
        assert!(!service.busy());
        assert_eq!(service.observation(model, second)["status"], "unavailable");
    }

    #[test]
    fn paused_dispatch_preserves_project_priority_and_invalidation() {
        let (mut service, jobs, results) = harness();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let entry = root.join("model.py");
        std::fs::write(&entry, "value = 1\n").unwrap();
        std::fs::write(root.join("proj.yml"), "schema: 1\nentry: model.py\nimport_paths: [.]\n").unwrap();
        let mut workspace = Workspace::default();
        workspace.open(entry).unwrap();
        let model = workspace.active_summary();
        let now = Instant::now();
        let capture = |workspace: &Workspace| ProjectInputs::capture(workspace, Some(&root)).unwrap().unwrap();
        service.request_project(&workspace, capture(&workspace), now).unwrap();
        service.poll_with_dispatch(&workspace, now + DEBOUNCE, false);
        assert_eq!(service.project_state(&workspace), Some(State::Pending(Mode::Model)));
        assert!(!service.is_in_flight());
        assert!(jobs.try_recv().is_err());
        service.poll(&workspace, now + DEBOUNCE);
        let first = jobs.try_recv().unwrap();
        assert!(first.key.project.is_some());
        assert!(service.is_in_flight());
        service.invalidate_project();
        service.request_project(&workspace, capture(&workspace), now + DEBOUNCE).unwrap();
        results.send(Completion { key: first.key, outcome: Outcome::ModelValid }).unwrap();
        service.poll_with_dispatch(&workspace, now + DEBOUNCE, false);
        assert!(!service.is_in_flight());
        assert_eq!(service.project_state(&workspace), Some(State::Pending(Mode::Model)));
        assert!(jobs.try_recv().is_err());
        service.poll(&workspace, now + DEBOUNCE);
        let second = jobs.try_recv().unwrap();
        assert_ne!(first.key.project, second.key.project);
        results.send(Completion { key: second.key, outcome: Outcome::ModelValid }).unwrap();
        service.poll_with_dispatch(&workspace, now + DEBOUNCE, false);
        assert_eq!(service.project_state(&workspace), Some(State::Finished(&Outcome::ModelValid)));
        assert_eq!(service.state(model.id, model.revision), Some(State::Pending(Mode::Syntax)));
        assert!(!service.is_in_flight());
        service.poll(&workspace, now + DEBOUNCE);
        assert!(jobs.try_recv().unwrap().key.project.is_none());
    }

    #[test]
    fn source_only_adapter_does_not_claim_project_support() {
        let service = ValidationService::spawn(|_, _| Outcome::SyntaxValid).unwrap();
        assert!(!service.supports_project());
    }

    #[test]
    fn edits_coalesce_and_stale_results_never_replace_current_revision() {
        let (mut service, jobs, results) = harness();
        let mut workspace = Workspace::default();
        let now = Instant::now();
        let model = workspace.active_model().summary.id;
        workspace.set_source("first", workspace.revision(), true).unwrap();
        let first = workspace.active_model().summary.revision;
        service.poll(&workspace, now);
        assert_eq!(service.state(model, first), Some(State::Pending(Mode::Syntax)));
        assert!(jobs.try_recv().is_err());
        workspace.set_source("second", workspace.revision(), true).unwrap();
        let second = workspace.active_model().summary.revision;
        service.poll(&workspace, now + Duration::from_millis(100));
        assert_eq!(service.state(model, first), None);
        service.poll(&workspace, now + DEBOUNCE);
        assert!(jobs.try_recv().is_err());
        service.poll(&workspace, now + DEBOUNCE + Duration::from_millis(100));
        let job = jobs.try_recv().unwrap();
        assert!(matches!(&job.input, ValidationInput::Source(source) if source == "second"));
        assert_eq!(job.key.revision, second);
        assert_eq!(service.state(model, second), Some(State::Checking(Mode::Syntax)));

        workspace.set_source("third", workspace.revision(), true).unwrap();
        let third = workspace.active_model().summary.revision;
        results.send(Completion { key: job.key, outcome: Outcome::SyntaxValid }).unwrap();
        service.poll(&workspace, now + Duration::from_millis(500));
        assert_eq!(service.state(model, second), None);
        assert_eq!(service.state(model, third), Some(State::Pending(Mode::Syntax)));
        service.poll(&workspace, now + Duration::from_millis(800));
        let job = jobs.try_recv().unwrap();
        assert!(matches!(&job.input, ValidationInput::Source(source) if source == "third"));
        results.send(Completion { key: job.key, outcome: Outcome::SyntaxValid }).unwrap();
        service.poll(&workspace, now + Duration::from_millis(801));
        assert_eq!(service.state(model, third), Some(State::Finished(&Outcome::SyntaxValid)));
    }

    #[test]
    fn assistant_model_is_validated_without_selection_and_full_requests_coalesce() {
        let (mut service, jobs, results) = harness();
        let mut workspace = Workspace::default();
        let active = workspace.active_model().summary.id;
        let model = workspace.create_model("Plate", "source", Origin::Assistant).unwrap();
        let revision = workspace.model(model).unwrap().summary.revision;
        let now = Instant::now();
        assert!(service.request_model(&workspace, model, revision + 1, now).is_err());
        service.request_model(&workspace, model, revision, now).unwrap();
        service.request_model(&workspace, model, revision, now).unwrap();
        service.poll(&workspace, now);
        let job = jobs.try_recv().unwrap();
        assert_eq!(job.key, Key { model, revision, mode: Mode::Model, project: None });
        service.request_model(&workspace, model, revision, now).unwrap();
        results.send(Completion { key: job.key, outcome: Outcome::ModelValid }).unwrap();
        service.poll(&workspace, now);
        assert_eq!(service.state(model, revision), Some(State::Finished(&Outcome::ModelValid)));
        assert_eq!(service.observation(model, revision)["stage"], "model");
        assert_eq!(service.observation(model, revision)["cad_executed"], false);
        service.request_model(&workspace, model, revision, now).unwrap();
        service.poll(&workspace, now);
        assert!(jobs.try_recv().is_err());
        assert!(!service.busy());
        assert_eq!(workspace.active_model().summary.id, active);
        assert!(!workspace.model(model).unwrap().can_run());
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn close_removes_pending_and_disconnected_worker_never_claims_validation() {
        let (mut service, jobs, results) = harness();
        let mut workspace = Workspace::default();
        let original = workspace.active_model().summary.id;
        workspace.new_tab().unwrap();
        workspace.set_source("test", workspace.revision(), true).unwrap();
        let model = workspace.active_model();
        let now = Instant::now();
        service.poll(&workspace, now);
        workspace.close(original.0).unwrap();
        drop(jobs);
        drop(results);
        service.poll(&workspace, now + DEBOUNCE);
        assert_eq!(service.state(original, 0), None);
        assert_eq!(service.state(model.summary.id, model.summary.revision), Some(State::Unavailable));
        assert!(service.request_model(&workspace, model.summary.id, model.summary.revision, now).is_err());
    }

    #[test]
    fn outcome_bounds_and_stage_distinction() {
        assert!(matches!(Outcome::ModelValid.bounded(Mode::Syntax), Outcome::Unavailable(_)));
        assert!(matches!(Outcome::SyntaxValid.bounded(Mode::Model), Outcome::Unavailable(_)));
        let row = Diagnostic { code: "X".repeat(200), message: "é".repeat(3000), line: Some(0), column: Some(1) };
        let Outcome::SyntaxInvalid(rows) = Outcome::SyntaxInvalid(vec![row; 40]).bounded(Mode::Model) else {
            panic!("expected syntax diagnostics");
        };
        assert_eq!(rows.len(), 32);
        assert_eq!(rows[0].code.len(), 128);
        assert_eq!(rows[0].message.chars().count(), 2048);
        assert_eq!(rows[0].line, None);
        assert_eq!(rows[0].column, Some(1));
    }
}
