//! Render the existing outgoing MCP operation ring as metadata, not raw wire capture.
use eframe::egui;
use forge_cad_remote::communication::Snapshot;

pub fn show(ui:&mut egui::Ui,snapshot:&Snapshot){
    ui.label("Last operation · MCP metadata only · TX attempt / RX result / uncertain outcome");
    if snapshot.dropped>0{
        ui.colored_label(ui.visuals().warn_fg_color,format!("{} older entries omitted",snapshot.dropped));
    }
    if snapshot.rows.is_empty(){ui.label("No communication yet.");return;}
    egui::Grid::new("communication_timeline").striped(true).show(ui,|ui|{
        for heading in ["Time (ms)","Link","ID","Direction","Method / operation","Status","Duration (ms)"]{
            ui.strong(heading);
        }
        ui.end_row();
        for row in &snapshot.rows{
            ui.monospace(row.elapsed_ms.to_string());
            ui.label(row.link.map(|l|format!("{} #{}",l.scope,l.session)).unwrap_or_default());
            ui.monospace(row.id.map(|v|v.to_string()).unwrap_or_default());
            ui.label(row.direction);
            ui.add(egui::Label::new(&row.operation).selectable(true));
            if row.status.starts_with("error"){ui.colored_label(ui.visuals().error_fg_color,row.status);}
            else{ui.label(row.status);}
            ui.monospace(row.duration_ms.map(|v|v.to_string()).unwrap_or_default());
            ui.end_row();
        }
    });
}
