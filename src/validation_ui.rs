//! Editor surface for the same revision-bound validation used by Assistant MCP.
use eframe::egui;
use forge_cad_remote::{validation::{self,ValidationService},workspace::Workspace};
use serde_json::{Value,json};

pub fn installed()->Option<ValidationService>{
    #[cfg(all(feature="incoming-mcp",any(target_os="linux",windows)))]
    { forge_cad_remote::validation_worker::spawn_packaged().ok() }
    #[cfg(not(all(feature="incoming-mcp",any(target_os="linux",windows))))]
    { None }
}

pub fn snapshot(service:Option<&ValidationService>,workspace:&Workspace)->Value{
    let model=workspace.active_model();
    let id=model.summary.id;
    let revision=model.summary.revision;
    if model.source.is_empty(){
        return validation::observation(id,revision,Some(validation::State::Empty));
    }
    service.map_or_else(||validation::observation(id,revision,None),|s|s.observation(id,revision))
}

pub fn label(status:&Value)->&'static str{
    match (status["status"].as_str(),status["stage"].as_str()){
        (Some("empty"),_)=>"No source",
        (Some("pending"|"checking"),Some("model"))=>"Validating model…",
        (Some("pending"|"checking"),_)=>"Checking syntax…",
        (Some("valid"),Some("syntax"))=>"Syntax valid",
        (Some("valid"),Some("model"))=>"Model valid",
        (Some("invalid"),Some("syntax"))=>"Syntax problems",
        (Some("invalid"),Some("model"))=>"Model problems",
        _=>"Validation unavailable",
    }
}

pub fn show(ui:&mut egui::Ui,workspace:&Workspace,service:Option<&mut ValidationService>,
    blocked:bool,controls:&mut Vec<Value>)->Option<forge_cad_remote::diagnostic_navigation::Target>{
    let model=workspace.active_model();
    let mut service=service;
    let status=snapshot(service.as_deref(),workspace);
    let mut jump=None;
    ui.horizontal_wrapped(|ui|{
        ui.strong(label(&status));
        ui.label(format!("{} · revision {}",model.summary.name,model.summary.revision));
        let running=matches!(status["status"].as_str(),Some("pending"|"checking"))&&status["stage"]=="model";
        let done=matches!(status["status"].as_str(),Some("valid"|"invalid"|"unavailable"))&&status["stage"]=="model";
        let r=ui.add_enabled(service.is_some()&&!blocked&&!model.source.is_empty()&&!running&&!done,
            egui::Button::new("Validate model")).on_hover_text("Evaluate Forge IR in the isolated runtime, without running CAD or publishing a design.");
        controls.push(json!({"command":"ui.validate_model","enabled":r.enabled(),
            "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
        if r.clicked(){
            if let Some(s)=service.as_deref_mut(){
                if let Err(message)=s.request_model(workspace,model.summary.id,model.summary.revision,std::time::Instant::now()){
                    ui.colored_label(ui.visuals().warn_fg_color,message);
                }
            }
        }
    });
    ui.small("Syntax checks automatically after edits. Model validation checks Forge semantics; CAD execution is separate.");
    if service.is_none(){
        ui.label("The isolated validation worker is not included in this build, or its version is incompatible.");
    }
    if let Some(message)=status["message"].as_str(){
        ui.add(egui::Label::new(message).selectable(true).wrap());
    }
    if let Some(rows)=status["diagnostics"].as_array(){
        for (index,row) in rows.iter().enumerate(){
            ui.separator();
            ui.horizontal_wrapped(|ui|{
                ui.colored_label(ui.visuals().error_fg_color,row["code"].as_str().unwrap_or("Validation error"));
                if let Some(line)=row["line"].as_u64(){
                    ui.label(match row["column"].as_u64(){Some(column)=>format!("Line {line}, column {column}"),None=>format!("Line {line}")});
                    if let Some(target)=forge_cad_remote::diagnostic_navigation::Target::from_row(workspace,&status,index){
                        let r=ui.add_enabled(!blocked,egui::Button::new("Go to line"));
                        if ui.is_rect_visible(r.rect){
                            controls.push(json!({"command":format!("ui.diagnostic_jump.{index}"),"enabled":r.enabled(),
                                "rect":{"x":r.rect.min.x,"y":r.rect.min.y,"width":r.rect.width(),"height":r.rect.height()}}));
                        }
                        if r.clicked(){jump=Some(target);}
                    }
                }
            });
            ui.add(egui::Label::new(row["message"].as_str().unwrap_or("")).selectable(true).wrap());
        }
    }
    jump
}

#[cfg(test)]
mod tests{
    use super::*;
    use forge_cad_remote::validation::{Mode,Outcome};
    #[test]
    fn unavailable_and_syntax_only_are_not_model_success(){
        let mut workspace=Workspace::default();
        assert_eq!(label(&snapshot(None,&workspace)),"No source");
        workspace.set_source("from forge import Box",workspace.revision(),true).unwrap();
        assert_eq!(label(&snapshot(None,&workspace)),"Validation unavailable");
        let mut service=ValidationService::spawn(|_,_|Outcome::SyntaxValid).unwrap();
        let now=std::time::Instant::now();
        service.synchronize(&workspace,now);
        assert_eq!(label(&snapshot(Some(&service),&workspace)),"Checking syntax…");
        let active=workspace.active_model();
        assert_eq!(label(&validation::observation(active.summary.id,active.summary.revision,
            Some(validation::State::Finished(&Outcome::SyntaxValid)))),"Syntax valid");
        assert_eq!(label(&validation::observation(active.summary.id,active.summary.revision,
            Some(validation::State::Checking(Mode::Model)))),"Validating model…");
        workspace.set_source("changed",workspace.revision(),true).unwrap();
        assert_eq!(label(&snapshot(Some(&service),&workspace)),"Validation unavailable");
    }
}
