//! GUI adapter for the independently testable local control transport.
use eframe::egui;
pub use forge_cad_remote::control_transport::Request;

pub fn start(ctx: egui::Context) -> Result<Option<std::sync::mpsc::Receiver<Request>>, String> {
    forge_cad_remote::control_transport::start(move || ctx.request_repaint())
}
