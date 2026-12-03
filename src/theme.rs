//! Original Forge Remote semantic palettes: graphite and daylight workbench.
//! Earlier revisions referenced SolidCraft v0.53.0 palettes; see NOTICE.md.
use eframe::egui::{self, Color32, Stroke, Visuals};

struct Palette {
    panel: Color32,
    header: Color32,
    field: Color32,
    border: Color32,
    text: Color32,
    dim: Color32,
    accent: Color32,
    selection: Color32,
    selected_ink: Color32,
    hover: Color32,
    run: Color32,
    on_run: Color32,
    success: Color32,
    warning: Color32,
    error: Color32,
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    ctx.set_visuals_of(egui::Theme::Dark, visuals(true));
    ctx.set_visuals_of(egui::Theme::Light, visuals(false));
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    // Preserve the qualified layout and hit targets.
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 5.0);
        style.spacing.button_padding = egui::vec2(9.0, 4.0);
    });
    ctx.request_repaint();
}

pub fn run_colors(dark: bool) -> (Color32, Color32) {
    let p = palette(dark);
    (p.run, p.on_run)
}

pub fn connected_color(dark: bool) -> Color32 {
    palette(dark).success
}

fn visuals(dark: bool) -> Visuals {
    let p = palette(dark);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.panel;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.extreme_bg_color = p.field;
    v.text_edit_bg_color = Some(p.field);
    v.code_bg_color = p.field;
    v.faint_bg_color = p.header;
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.dim);
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.selected_ink);
    v.hyperlink_color = p.selected_ink;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.weak_bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    for (state, fill) in [
        (&mut v.widgets.inactive, p.header),
        (&mut v.widgets.hovered, p.hover),
        (&mut v.widgets.active, p.selection),
        (&mut v.widgets.open, p.header),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, p.border);
        state.fg_stroke = Stroke::new(1.0, p.text);
    }
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v
}

fn palette(dark: bool) -> Palette {
    let rgb = Color32::from_rgb;
    if dark {
        // Graphite workbench: calm cool surfaces, luminous teal action.
        Palette {
            panel: rgb(32, 39, 47),
            header: rgb(43, 52, 62),
            field: rgb(23, 29, 36),
            border: rgb(81, 94, 108),
            text: rgb(229, 236, 242),
            dim: rgb(180, 195, 207),
            accent: rgb(76, 199, 204),
            selection: rgb(34, 83, 91),
            selected_ink: rgb(179, 245, 242),
            hover: rgb(53, 65, 77),
            run: rgb(76, 199, 204),
            on_run: rgb(15, 36, 41),
            success: rgb(128, 216, 169),
            warning: rgb(246, 195, 103),
            error: rgb(255, 143, 147),
        }
    } else {
        // Daylight workbench: soft mineral surfaces, deep teal action.
        Palette {
            panel: rgb(245, 248, 250),
            header: rgb(232, 238, 243),
            field: rgb(255, 255, 255),
            border: rgb(156, 172, 184),
            text: rgb(26, 40, 52),
            dim: rgb(72, 92, 107),
            accent: rgb(0, 106, 115),
            selection: rgb(206, 234, 235),
            selected_ink: rgb(0, 76, 83),
            hover: rgb(222, 231, 237),
            run: rgb(0, 106, 115),
            on_run: rgb(255, 255, 255),
            success: rgb(26, 112, 68),
            warning: rgb(140, 83, 9),
            error: rgb(177, 45, 57),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f64 {
        let linear = |value: u8| {
            let v = f64::from(value) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_and_selection_remain_readable() {
        for dark in [false, true] {
            let p = palette(dark);
            for bg in [p.panel, p.header, p.field, p.hover, p.selection] {
                assert!(contrast(p.text, bg) >= 4.5, "normal text: dark={dark}, bg={bg:?}");
            }
            for bg in [p.panel, p.header, p.field, p.hover, p.selection] {
                assert!(contrast(p.dim, bg) >= 4.5, "secondary text: dark={dark}, bg={bg:?}");
            }
            for bg in [p.panel, p.header, p.field] {
                for fg in [p.success, p.warning, p.error, p.accent, p.selected_ink] {
                    assert!(contrast(fg, bg) >= 4.5, "semantic color: dark={dark}, fg={fg:?}, bg={bg:?}");
                }
            }
            assert!(contrast(p.selected_ink, p.selection) >= 4.5);
            assert!(contrast(p.on_run, p.run) >= 4.5);
            assert!(contrast(p.success, p.panel) >= 4.5);
            assert!(contrast(p.warning, p.panel) >= 4.5);
            assert!(contrast(p.error, p.panel) >= 4.5);
        }
    }

    #[test]
    fn both_visuals_use_the_declared_panel_and_editor_colors() {
        for dark in [false, true] {
            let p = palette(dark);
            let v = visuals(dark);
            assert_eq!(v.panel_fill, p.panel);
            assert_eq!(v.text_edit_bg_color(), p.field);
            assert_eq!(v.selection.bg_fill, p.selection);
            assert_eq!(v.widgets.hovered.bg_fill, p.hover);
            assert_eq!(v.dark_mode, dark);
        }
    }
}
