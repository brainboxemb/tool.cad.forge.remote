//! Document-owned read-only Runs panel. Selection is the only mutable UI state.
use eframe::egui;
use forge_cad_remote::{execution::Execution, forge_run::{ForgeRun, RunId, RunState},
    run_history::View, workspace::Workspace};
use serde_json::{Value, json};

pub fn snapshot(workspace: &Workspace, execution: &Execution, preferred: Option<RunId>) -> Value {
    let model = workspace.active_summary();
    let id = model.id;
    View::new(model, execution.model_runs(id), preferred).with_workspace_revision(workspace.revision()).as_json()
}

pub fn show(ui: &mut egui::Ui, workspace: &Workspace, execution: &Execution,
            preferred: &mut Option<RunId>, controls: &mut Vec<Value>) {
    let model = workspace.active_summary();
    let id = model.id;
    let view = View::new(model, execution.model_runs(id), *preferred).with_workspace_revision(workspace.revision());
    let Some(initial) = view.selected() else {
        *preferred = None;
        ui.label("No retained source runs for this document.");
        return;
    };
    let mut selected = initial.id;
    ui.horizontal_wrapped(|ui| {
        ui.strong("Source runs");
        let response = egui::ComboBox::from_id_salt(("run-history", id.to_string()))
            .selected_text(run_label(initial, view.is_current(initial)))
            .show_ui(ui, |ui| {
                for run in view.runs() {
                    let response = ui.selectable_value(&mut selected, run.id,
                        run_label(run, view.is_current(run)));
                    record(controls, &format!("ui.run_history_select.{}", run.id), &response);
                }
            }).response;
        record(controls, "ui.run_history_picker", &response);
    });
    *preferred = Some(selected);
    let run = view.runs().iter().copied().find(|run| run.id == selected).unwrap_or(initial);
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("{} · source revision {}", run.model.name, run.model.revision));
        if run.assistant_origin(){ui.colored_label(ui.visuals().warn_fg_color,"Assistant-authored · local isolated Run");}
        if !view.is_current(run) {
            ui.colored_label(ui.visuals().warn_fg_color, "Older source or project workspace revision");
        } else {
            ui.label(if run.project_workspace_revision().is_some() {"Current editor workspace revision"} else {"Current source revision"});
        }
        if let Some(ms) = run.summary_json()["elapsed_ms"].as_u64() {
            ui.label(format!("{:.2} s", ms as f64 / 1000.0));
        }
    });
    ui.label("Retained result only — not the live SolidCraft document.");
    if let Some(code) = &run.diagnostic_code {
        ui.colored_label(ui.visuals().warn_fg_color, code);
    }
    show_measurement(ui, &run.measurement_json());
    show_comparison(ui, &view.comparison_to_previous(run.id));
    show_parameters(ui, &run.parameters_json());
    show_runtime(ui, &run.as_json()["runtime"]);
    ui.separator();
    ui.horizontal(|ui| {
        ui.strong("Run log");
        if let Some(output) = &run.output {
            if ui.button("Copy log").clicked() { ui.ctx().copy_text(output.clone()); }
        }
        if run.output_truncated { ui.label("Truncated"); }
    });
    if let Some(output) = &run.output {
        ui.add(egui::Label::new(output).selectable(true));
    } else {
        ui.label(if run.state == RunState::Running { "Pending" } else { "Unavailable" });
    }
}

fn run_label(run: &ForgeRun, current: bool) -> String {
    let state = match run.state {
        RunState::Running => "Running",
        RunState::Succeeded => "Succeeded",
        RunState::UnknownOrFailed => "Unknown / failed",
    };
    format!("{} · r{} · {} · {}", run.id, run.model.revision, state,
        if current { "current" } else { "older" })
}

fn show_measurement(ui: &mut egui::Ui, snapshot: &Value) {
    ui.strong("Verified geometry");
    if let Some(rows) = snapshot["measurement"]["bodies"].as_array() {
        ui.label(format!("{} bodies", rows.len()));
        for row in rows {
            let id = row["body_id"].as_str().unwrap_or("Body");
            let volume = row["volume_mm3"].as_f64().map(|v| format!("{v:.3} mm³"))
                .unwrap_or_else(|| "Unavailable".into());
            let closed = if row["closed"] == true { "closed" } else { "open" };
            ui.label(format!("{id} · {volume} · {closed}"));
            ui.label(format!("Bounds (mm): {} → {}", row["bbox"]["min"], row["bbox"]["max"]));
        }
    } else {
        ui.label(observation_state(snapshot));
    }
}

fn show_comparison(ui: &mut egui::Ui, comparison: &Value) {
    ui.strong("Compared with previous retained run");
    if comparison.is_null() {
        ui.label("No preceding retained source run.");
        return;
    }
    ui.label(format!("{} (r{}) → {} (r{})",
        comparison["previous_run_id"].as_str().unwrap_or("?"), comparison["previous_revision"],
        comparison["selected_run_id"].as_str().unwrap_or("?"), comparison["selected_revision"]));
    if comparison["state"] != "available" {
        ui.label(observation_state(comparison));
        return;
    }
    let count = &comparison["body_count"];
    if let Some(delta) = count["delta"].as_i64() {
        ui.label(format!("Bodies: {} → {} ({delta:+})", count["previous"], count["selected"]));
    }
    let volume = &comparison["volume_mm3"];
    if let (Some(old), Some(new), Some(delta)) = (
        volume["previous"].as_f64(), volume["selected"].as_f64(), volume["delta"].as_f64(),
    ) {
        ui.label(format!("Sum of closed-body volumes: {old:.3} → {new:.3} mm³ ({delta:+.3} mm³)"));
    } else {
        ui.label("Closed-body volume comparison unavailable.");
    }
    ui.label("Summary differences only; not a geometry-equivalence test.");
}

fn show_parameters(ui: &mut egui::Ui, snapshot: &Value) {
    ui.collapsing("Parameters at Run (read-only)", |ui| {
        if let Some(rows) = snapshot["parameters"].as_array() {
            if rows.is_empty() { ui.label("No parameters recorded."); }
            for row in rows {
                ui.horizontal_wrapped(|ui| {
                    ui.label(row["name"].as_str().unwrap_or("Parameter"));
                    let value = if row["state"] == "available" {
                        row["value"].as_str().map(str::to_owned).unwrap_or_else(|| row["value"].to_string())
                    } else { row["state"].as_str().unwrap_or("unavailable").to_owned() };
                    ui.label(value);
                    if let Some(unit) = row["unit"].as_str() { ui.label(unit); }
                });
            }
        } else { ui.label(observation_state(snapshot)); }
    });
}

fn show_runtime(ui:&mut egui::Ui,metrics:&Value){
    if !metrics.is_object(){return;}
    ui.collapsing("Runtime metrics",|ui|{
        ui.label(format!("{} · {} ms (execution)",metrics["status"].as_str().unwrap_or("?"),metrics["duration_ms"]));
        ui.label(format!("Callbacks: {} attempted, {} dispatched, {} delivered, {} failed",
            metrics["attempted"],metrics["dispatched"],metrics["delivered"],metrics["failed"]));
        ui.label(format!("Transport: {} B in / {} B out · handler {} ms",
            metrics["request_bytes"],metrics["response_bytes"],metrics["handler_ms"]));
        ui.label(format!("Fuel: {} · final linear memory: {} B (not peak RSS)",
            metrics["fuel_used"],metrics["final_memory_bytes"]));
        ui.label(format!("Runtime events dropped: {} · sink failed: {}",metrics["events_dropped"],metrics["sink_failed"]));
    });
}

fn observation_state(snapshot: &Value) -> &'static str {
    if snapshot["state"] == "pending" { "Pending" } else { "Unavailable" }
}

fn record(controls: &mut Vec<Value>, id: &str, response: &egui::Response) {
    controls.push(json!({"command":id,"enabled":response.enabled(),"hovered":response.hovered(),
        "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
            "width":response.rect.width(),"height":response.rect.height()}}));
}
