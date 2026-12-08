//! Read-only browser; no file, source edit, CAD or Assistant permission actions.
use eframe::egui;
use forge_cad_remote::reference_catalog::Catalog;
use serde_json::{Value,json};

#[derive(Default)]
pub struct Browser {
    open:bool,
    catalog:Option<Result<Catalog,String>>,
    query:String,
    category:Option<String>,
    selected:Option<String>,
    detail:Option<Result<Value,String>>,
}

impl Browser {
    pub fn open(&mut self) {
        self.open=true;
        if self.catalog.is_none() { self.catalog=Some(Catalog::load()); }
    }
    pub fn snapshot(&self)->Value {
        let identity=self.catalog.as_ref().and_then(|r|r.as_ref().ok()).map(Catalog::identity);
        let detail=self.detail.as_ref().and_then(|r|r.as_ref().ok());
        json!({"open":self.open,"identity":identity,"query":self.query,"selected":self.selected,
            "syntax":detail.and_then(|d|d["operation"]["syntax"].as_str())})
    }
    pub fn show(&mut self,ctx:&egui::Context,controls:&mut Vec<Value>) {
        if !self.open { return; }
        let mut open=self.open;
        let mut close=false;
        egui::Window::new("Forge API reference").open(&mut open)
            .default_width(680.0).default_height(530.0).resizable(true)
            .show(ctx,|ui|{
                self.content(ui,controls);
                ui.separator();
                let response=ui.button("Close reference");
                record(ui,controls,"ui.reference_close",&response);
                close=response.clicked();
            });
        self.open=open&&!close;
    }

    fn content(&mut self,ui:&mut egui::Ui,controls:&mut Vec<Value>) {
        let Some(catalog)=self.catalog.as_ref() else { return; };
        let catalog=match catalog {
            Ok(c)=>c,
            Err(error)=>{ui.colored_label(ui.visuals().error_fg_color,error);return;}
        };
        let identity=catalog.identity();
        let forge=&identity["forge"];
        ui.horizontal_wrapped(|ui|{
            ui.strong(forge["step"].as_str().unwrap_or("Unknown Forge snapshot"));
            ui.label(match identity["status"].as_str() {
                Some("matched")=>"Installed Forge matches",
                Some("snapshot_only")=>"Untracked build — snapshot reference only",
                _=>"Installed Forge does not match; reference unavailable",
            });
        });
        if let Some(revision)=forge["revision"].as_str() { ui.small(revision); }
        ui.small("Modeling API only. Reference availability does not grant CAD execution.");
        if identity["status"]=="mismatch" { return; }
        ui.horizontal(|ui|{
            ui.label("Search");
            let r=ui.add(egui::TextEdit::singleline(&mut self.query).char_limit(128).desired_width(230.0)
                .hint_text("Name, signature or operation ID"));
            record(ui,controls,"ui.reference_search",&r);
            egui::ComboBox::from_id_salt("reference-category").selected_text(self.category.as_deref().unwrap_or("All categories"))
                .show_ui(ui,|ui|{
                    ui.selectable_value(&mut self.category,None,"All categories");
                    for category in catalog.categories() {
                        ui.selectable_value(&mut self.category,Some(category.to_owned()),category);
                    }
                });
        });
        let rows=catalog.search(&self.query,self.category.as_deref());
        ui.small(format!("{} matching entries",rows.len()));
        let mut chosen=None;
        egui::ScrollArea::vertical().id_salt("reference-list").max_height(130.0).show(ui,|ui|{
            for row in rows {
                let r=ui.selectable_label(self.selected.as_deref()==Some(row.id.as_str()),format!("{} · {}",row.name,row.id));
                record(ui,controls,&format!("ui.reference_item.{}",row.id),&r);
                if r.clicked(){chosen=Some(row.id.clone());}
            }
        });
        if let Some(id)=chosen {
            self.detail=Some(catalog.detail(&id));
            self.selected=Some(id);
        }
        ui.separator();
        let height=(ui.ctx().content_rect().height()-340.0).clamp(110.0,300.0);
        egui::ScrollArea::vertical().id_salt("reference-detail").max_height(height).show(ui,|ui|{
            match self.detail.as_ref() {
                None=>{ui.label("Select an operation or geometry type.");}
                Some(Err(error))=>{ui.colored_label(ui.visuals().error_fg_color,error);}
                Some(Ok(detail))=>show_detail(ui,controls,detail),
            }
        });
    }
}
fn show_detail(ui:&mut egui::Ui,controls:&mut Vec<Value>,detail:&Value) {
    if let Some(op)=detail.get("operation") {
        ui.heading(op["name"].as_str().unwrap_or("Operation"));
        if let Some(syntax)=op["syntax"].as_str() {
            ui.horizontal_wrapped(|ui|{
                code(ui,syntax);
                let r=ui.button("Copy signature");
                record(ui,controls,"ui.reference_copy_syntax",&r);
                if r.clicked(){ui.ctx().copy_text(syntax.to_owned());}
            });
        }
        prose(ui,&op["description"]);
        if let Some(rows)=op["parameters"].as_array() {
            ui.strong("Parameters");
            for row in rows {
                ui.label(format!("{}: {}",row["name"].as_str().unwrap_or("?"),row["type"].as_str().unwrap_or("")));
                prose(ui,&row["description"]);
                if let Some(unit)=row["unit"].as_str(){ui.small(format!("Unit: {unit}"));}
                if let Some(constraint)=row["constraint"].as_str(){ui.small(constraint);}
            }
        }
        if let Some(returns)=op["returns"].as_str(){ui.strong(format!("Returns: {returns}"));}
        prose(ui,&op["return_description"]);
        examples(ui,&op["usage"]);
        examples(ui,&op["examples"]);
    } else if let Some(g)=detail.get("geometry_type") {
        ui.heading(g["name"].as_str().unwrap_or("Geometry type"));
        prose(ui,&g["description"]);
        for key in ["fields","members","values"] {
            if let Some(rows)=g[key].as_array() {
                ui.strong(key);
                for row in rows {
                    ui.label(row["signature"].as_str().or_else(||row["name"].as_str()).unwrap_or(""));
                    prose(ui,&row["description"]);
                }
            }
        }
        examples(ui,&g["usage"]);
    } else { ui.label("Reference details unavailable."); }
}
fn examples(ui:&mut egui::Ui,value:&Value) {
    if let Some(rows)=value.as_array() {
        for row in rows {
            ui.separator();
            prose(ui,&row["description"]);
            prose(ui,&row["name"]);
            if let Some(text)=row["code"].as_str(){code(ui,text);}
        }
    }
}
fn prose(ui:&mut egui::Ui,value:&Value) {
    if let Some(s)=value.as_str(){ui.add(egui::Label::new(s).selectable(true).wrap());}
}
fn code(ui:&mut egui::Ui,text:&str) {
    ui.add(egui::Label::new(egui::RichText::new(text).monospace()).selectable(true).wrap());
}
fn record(ui:&egui::Ui,controls:&mut Vec<Value>,id:&str,r:&egui::Response) {
    if ui.is_rect_visible(r.rect) {
        controls.push(json!({"command":id,"enabled":r.enabled(),"hovered":r.hovered(),"rect":{"x":r.rect.min.x,"y":r.rect.min.y,
            "width":r.rect.width(),"height":r.rect.height()}}));
    }
}
