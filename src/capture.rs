//! Capture actual egui-rendered pixels; no synthetic image or filesystem access.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use eframe::egui;
use serde_json::{Value, json};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Capture {
    id: u64,
    pending: Option<(Receiver<Result<Value, String>>, Instant)>,
    result: Option<Result<Value, String>>,
}

impl Capture {
    pub fn busy(&self) -> bool { self.pending.is_some() }

    pub fn start(&mut self, ctx: &egui::Context) -> Result<Value, String> {
        self.poll();
        if self.busy() { return Err("Screenshot already pending".into()); }
        self.id += 1;
        self.result = None;
        let (tx, rx) = mpsc::sync_channel(1);
        self.pending = Some((rx, Instant::now() + Duration::from_secs(15)));
        let repaint = ctx.clone();
        ctx.request_screenshot(move |image| {
            let result = encode(&image);
            let _ = tx.send(result);
            repaint.request_repaint();
        });
        Ok(json!({"capture_id":self.id,"state":"running"}))
    }

    pub fn status(&mut self, id: u64) -> Result<Value, String> {
        if self.id != id || id == 0 { return Err("Unknown screenshot capture".into()); }
        self.poll();
        match &self.result {
            Some(Ok(image)) => Ok(json!({"capture_id":id,"state":"success","image":image})),
            Some(Err(error)) => Ok(json!({"capture_id":id,"state":"failed","error":error})),
            None => Ok(json!({"capture_id":id,"state":"running"})),
        }
    }

    pub fn poll(&mut self) {
        if let Some((rx, deadline)) = &self.pending {
            match rx.try_recv() {
                Ok(result) => { self.pending = None; self.result = Some(result); }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.result = Some(Err("Renderer did not return pixels".into()));
                }
                Err(mpsc::TryRecvError::Empty) if Instant::now() >= *deadline => {
                    self.pending = None;
                    self.result = Some(Err("Screenshot timed out without a presented frame".into()));
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
    }
}

fn encode(image: &egui::ColorImage) -> Result<Value, String> {
    let [width, height] = image.size;
    if width == 0 || height == 0 || width > 4096 || height > 4096 || width * height > 8_000_000 {
        return Err("Screenshot dimensions exceed capture limit".into());
    }
    let mut bytes = Vec::with_capacity(width * height * 4);
    for pixel in &image.pixels {
        bytes.extend(pixel.to_srgba_unmultiplied());
    }
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&bytes).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    if png.len() > 6 * 1024 * 1024 { return Err("Screenshot exceeds 6 MiB PNG limit".into()); }
    Ok(json!({"mime":"image/png","width":width,"height":height,"base64":STANDARD.encode(png)}))
}
