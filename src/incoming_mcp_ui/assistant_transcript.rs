//! Conversation presentation only: no process, tool dispatch or model authority.
use eframe::egui;
use forge_cad_remote::assistant::{Event,Phase,ToolStatus,connection::Snapshot};
use serde_json::{Value,json};
use std::time::Duration;

pub(super) fn show(ui:&mut egui::Ui,snapshot:&Snapshot,controls:&mut Vec<Value>){
    let height=ui.available_height().max(0.0);
    let response=egui::ScrollArea::vertical().id_salt("assistant_transcript")
        .max_height(height).min_scrolled_height(0.0).auto_shrink([false,false])
        .stick_to_bottom(true).show(ui,|ui|{
            ui.spacing_mut().item_spacing.y=9.0;
            if snapshot.turns.is_empty(){
                ui.label(egui::RichText::new("Ask the Assistant about your ForgeScript models.").size(15.0).weak());
            }
            for (index,turn) in snapshot.turns.iter().enumerate(){
                ui.push_id(index,|ui|{
                    let user=if turn.user.trim().is_empty(){"(attached references)"}else{&turn.user};
                    let width=(ui.available_width()*0.78).max(100.0);
                    let fill=ui.visuals().selection.bg_fill;
                    let ink=ui.visuals().selection.stroke.color;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min),|ui|{
                        egui::Frame::NONE.fill(fill).corner_radius(egui::CornerRadius::same(9))
                            .inner_margin(egui::Margin::same(10)).show(ui,|ui|{
                                ui.with_layout(egui::Layout::top_down(egui::Align::Min),|ui|{
                                    ui.set_max_width(width);
                                    ui.add(egui::Label::new(egui::RichText::new(user).size(15.0).color(ink)).wrap().selectable(true));
                                    ui.horizontal_wrapped(|ui|{
                                        ui.label(egui::RichText::new(ago(turn.started.elapsed())).size(12.0).color(ink));
                                        if ui.small_button("Copy").clicked(){ui.ctx().copy_text(user.to_owned());}
                                    });
                                });
                            });
                    });
                    let mut answer=String::new();
                    for event in &turn.events{
                        if let Event::Text(text)=event{answer.push_str(text);}
                    }
                    if !answer.is_empty(){
                        prose(ui,&answer);
                        ui.horizontal(|ui|{
                            if ui.small_button("Copy").clicked(){ui.ctx().copy_text(answer.clone());}
                            if let Some(finished)=turn.finished{ui.label(egui::RichText::new(ago(finished.elapsed())).size(12.0).weak());}
                        });
                    }
                    let tools:Vec<_>=turn.events.iter().filter_map(|event|match event{
                        Event::Tool{title,status,..}=>Some((title,status)),_=>None,
                    }).collect();
                    if !tools.is_empty(){
                        let completed=tools.iter().filter(|(_,s)|**s==ToolStatus::Completed).count();
                        let failed=tools.iter().filter(|(_,s)|**s==ToolStatus::Failed).count();
                        egui::CollapsingHeader::new(format!("Activity · {completed}/{} complete · {failed} failed",tools.len()))
                            .id_salt("activities").default_open(false).show(ui,|ui|{
                                for (title,status) in tools{
                                    let label=format!("{status:?} · {}",if title.is_empty(){"Tool activity"}else{title});
                                    let text=egui::RichText::new(label).size(13.0);
                                    ui.label(if *status==ToolStatus::Failed{text.color(ui.visuals().error_fg_color)}else{text});
                                }
                            });
                    }
                    if turn.events.contains(&Event::PermissionDenied){
                        ui.label(egui::RichText::new("An agent permission request was cancelled.").size(13.0).color(ui.visuals().warn_fg_color));
                    }
                    if let Some(finished)=turn.finished{
                        ui.label(egui::RichText::new(format!("Finished in {}",duration(finished.saturating_duration_since(turn.started)))).size(12.0).weak());
                    }else if index+1==snapshot.turns.len()&&matches!(snapshot.phase,Phase::Prompting|Phase::Cancelling){
                        ui.horizontal(|ui|{
                            ui.spinner();
                            ui.label(egui::RichText::new(format!("{} for {}",if snapshot.phase==Phase::Cancelling{"Stopping"}else{"Working"},duration(turn.started.elapsed()))).size(13.0).weak());
                        });
                    }
                    ui.add_space(8.0);
                });
            }
        });
    let r=response.inner_rect;
    // Only layout geometry, never conversation text or provider details.
    controls.push(json!({"command":"ui.assistant_conversation","enabled":true,
        "rect":{"x":r.min.x,"y":r.min.y,"width":r.width(),"height":r.height()}}));
}

fn duration(d:Duration)->String{
    let seconds=d.as_secs();
    if seconds<60{format!("{seconds} s")}else{format!("{} min {} s",seconds/60,seconds%60)}
}
fn ago(d:Duration)->String{
    if d.as_secs()<60{format!("{} s ago",d.as_secs())}else{format!("{} min ago",d.as_secs()/60)}
}

/// First slice supports fenced code, leaving other Markdown readable as text.
/// Never interpret markup as HTML, commands or clickable external resources.
fn prose(ui:&mut egui::Ui,text:&str){
    let mut code=false;
    let mut chunk=String::new();
    let flush=|ui:&mut egui::Ui,chunk:&mut String,code:bool|{
        if chunk.is_empty(){return;}
        let text=std::mem::take(chunk);
        if code{
            egui::Frame::NONE.fill(ui.visuals().faint_bg_color).inner_margin(egui::Margin::same(7)).show(ui,|ui|{
                ui.add(egui::Label::new(egui::RichText::new(text).monospace().size(14.0)).wrap().selectable(true));
            });
        }else{
            ui.add(egui::Label::new(egui::RichText::new(text).size(15.0)).wrap().selectable(true));
        }
    };
    for line in text.split_inclusive('\n'){
        if line.trim_start().starts_with("```"){
            flush(ui,&mut chunk,code);code=!code;
        }else{chunk.push_str(line);}
    }
    flush(ui,&mut chunk,code);
}
