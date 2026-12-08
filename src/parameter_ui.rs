//! Parameter dock interactions are local, staged and explicitly applied.
use eframe::egui;
use forge_cad_remote::parameters::{Binding, Draft, table::{Table, Filter}};
use serde_json::{Value, json};

#[derive(PartialEq, Eq)]
pub enum Action { None, Apply }

pub fn show(ui: &mut egui::Ui, draft: &mut Draft, current: Option<&Binding>,
            enabled: bool, controls: &mut Vec<Value>, snapshot: Option<&Value>, filter: &mut Filter) -> Action {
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
        let count=draft.pending().len();
        let ink=if count>0{ui.visuals().warn_fg_color}else{ui.visuals().weak_text_color()};
        ui.colored_label(ink,format!("{count} pending — not applied to CAD."));
    });
    // Do not insert/remove a widget ahead of the numeric editor when its draft changes.
    // egui's auto IDs and keyboard focus must survive the first committed value.
    let (ink,message)=if !valid{
        (ui.visuals().warn_fg_color,"The CAD binding is stale. Revert pending, reconnect and Run again before editing.")
    }else{
        (ui.visuals().text_color(),"Apply creates a new CAD tab. Revert discards only pending values and unlocks source editing.")
    };
    ui.colored_label(ink,message);
    if let Some(table) = snapshot.and_then(|v| Table::from_snapshot(v).ok()) {
        show_table(ui, Some(draft), current, enabled && valid, controls, &table, filter);
        return action;
    }
    ui.label("Extended parameter metadata unavailable.");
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
                    egui::DragValue::new(&mut value).speed(0.1).update_while_editing(false).clip_text(true))).inner;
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

pub fn refresh_button(ui:&mut egui::Ui,enabled:bool,controls:&mut Vec<Value>)->bool{
    let r=ui.add_enabled(enabled,egui::Button::new("Refresh from SolidCraft"));
    record(ui,controls,"ui.parameter_refresh",&r);r.clicked()
}

pub fn show_read_only(ui:&mut egui::Ui,controls:&mut Vec<Value>,snapshot:&Value,filter:&mut Filter)->bool{
    let Ok(table)=Table::from_snapshot(snapshot) else{return false;};
    ui.label("Read-only observation. Run again before editing parameters.");
    show_table(ui,None,None,false,controls,&table,filter);true
}

fn show_table(ui: &mut egui::Ui, mut draft: Option<&mut Draft>, current: Option<&Binding>,
              enabled: bool, controls: &mut Vec<Value>, table: &Table, filter: &mut Filter) {
    let (named, dimensions, favorites) = table.counts();
    ui.horizontal(|ui| {
        let r = ui.selectable_value(&mut filter.dimensions, false, format!("Named ({named})"));
        record(ui, controls, "ui.parameters_named", &r);
        let r = ui.selectable_value(&mut filter.dimensions, true, format!("Dimensions ({dimensions})"));
        record(ui, controls, "ui.parameters_dimensions", &r);
        let r = ui.checkbox(&mut filter.favorites_only, format!("Key ({favorites})"));
        record(ui, controls, "ui.parameters_key", &r);
        let r = ui.add(egui::TextEdit::singleline(&mut filter.search).hint_text("Filter").desired_width(110.0).char_limit(128));
        record(ui, controls, "ui.parameters_filter", &r);
    });
    egui::Grid::new("parameter_metadata_grid").striped(true).show(ui, |ui| {
        for heading in ["★", "Name", "Expression", "Value", "Unit", "Comment", "Used by"] { ui.strong(heading); }
        ui.end_row();
        for row in table.visible(filter) {
            ui.label(match row.favorite { Some(true) => "★", Some(false) => "☆", None => "—" });
            ui.label(&row.name);
            if let Some(draft)=draft.as_deref_mut().filter(|d|row.named&&d.rows().iter().any(|r|r.name==row.name&&r.editable)) {
                let mut value = draft.current_value(&row.name).expect("editable numeric value");
                ui.horizontal(|ui| {
                    let response = ui.push_id(&row.name, |ui| ui.add_enabled(enabled,
                        egui::DragValue::new(&mut value).speed(0.1).update_while_editing(false).clip_text(true))).inner
                        .on_hover_text(format!("Confirmed expression: {}. Numeric draft; Apply creates a new CAD tab.", row.expression));
                    record(ui, controls, &format!("ui.parameter.{}", row.name), &response);
                    if response.changed() {
                        if let Some(binding) = current {
                            if let Err(error) = draft.set_value(binding, &row.name, value) {
                                ui.colored_label(ui.visuals().error_fg_color, error);
                            }
                        }
                    }
                    ui.label(if draft.pending().contains_key(&row.name){"Pending"}else{""});
                });
            } else { ui.label(&row.expression); }
            ui.label(&row.value);
            ui.label(&row.unit);
            ui.label(&row.comment);
            ui.label(row.used_by.join(", "));
            ui.end_row();
        }
    });
}

fn record(ui: &egui::Ui, controls: &mut Vec<Value>, id: &str, response: &egui::Response) {
    if ui.is_rect_visible(response.rect) {
        controls.push(json!({"command":id,"enabled":response.enabled(),"hovered":response.hovered(),
            "rect":{"x":response.rect.min.x,"y":response.rect.min.y,
                "width":response.rect.width(),"height":response.rect.height()}}));
    }
}
