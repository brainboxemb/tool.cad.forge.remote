//! Parameter dock interactions are local, staged and explicitly applied.
use eframe::egui;
use forge_cad_remote::parameters::{Binding, Draft};
use serde_json::{Value, json};

#[derive(PartialEq, Eq)]
pub enum Action { None, Apply }

pub fn show(ui: &mut egui::Ui, draft: &mut Draft, current: Option<&Binding>,
            enabled: bool, controls: &mut Vec<Value>) -> Action {
    let valid = current == Some(draft.binding());
    let mut action = Action::None;
    ui.label("Changes open a new CAD tab. Python source and the original CAD design are unchanged.");
    ui.horizontal(|ui| {
        let apply = ui.add_enabled(enabled && valid && draft.dirty(), egui::Button::new("Apply to new CAD tab"));
        record(ui, controls, "ui.parameter_apply", &apply);
        if apply.clicked() { action = Action::Apply; }
        let revert = ui.add_enabled(enabled && draft.dirty(), egui::Button::new("Revert pending"));
        record(ui, controls, "ui.parameter_revert", &revert);
        if revert.clicked() { draft.revert(); }
        if draft.dirty() { ui.label("Apply or Revert before changing source or connection."); }
    });
    if !valid { ui.label("Stale generated design; Run again to refresh."); }
    let rows = draft.rows().to_vec();
    egui::Grid::new("parameter_edit_grid").striped(true).show(ui, |ui| {
        for heading in ["Name", "Expression", "Value", "Unit", "New value"] { ui.strong(heading); }
        ui.end_row();
        for row in rows {
            ui.label(&row.name);
            ui.label(&row.expression);
            ui.label(row.value.map(|v|v.to_string()).unwrap_or_else(||"—".into()));
            ui.label(&row.unit);
            if row.editable {
                let mut value = draft.current_value(&row.name).expect("editable numeric value");
                let response = ui.push_id(&row.name, |ui| ui.add_enabled(enabled && valid,
                    egui::DragValue::new(&mut value).speed(0.1))).inner;
                record(ui, controls, &format!("ui.parameter.{}", row.name), &response);
                if response.changed() {
                    if let Some(binding) = current {
                        if let Err(error) = draft.set_value(binding, &row.name, value) {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                    }
                }
            } else { ui.label("Read-only"); }
            ui.end_row();
        }
    });
    action
}

fn record(ui: &egui::Ui, controls: &mut Vec<Value>, id: &str, response: &egui::Response) {
    if ui.is_rect_visible(response.rect) {
        controls.push(json!({"command":id,"enabled":response.enabled(),
            "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                "width":response.rect.width(),"height":response.rect.height()}}));
    }
}
