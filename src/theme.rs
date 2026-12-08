//! Original Forge Remote semantic palettes: teal dark workbench and soft daylight.
//! Earlier revisions referenced SolidCraft v0.53.0 palettes; see NOTICE.md.
use eframe::egui::{self, Color32, Stroke, Visuals};

struct Palette {
    panel: Color32,
    header: Color32,
    faint: Color32,
    field: Color32,
    border: Color32,
    line: Color32,
    button: Color32,
    text: Color32,
    dim: Color32,
    accent: Color32,
    accent_ink: Color32,
    button_border: Color32,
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

pub fn bar_color(dark: bool) -> Color32 {
    palette(dark).header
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
    v.faint_bg_color = p.faint;
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.dim);
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.selected_ink);
    v.hyperlink_color = p.accent_ink;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.weak_bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    for (state, fill, border) in [
        (&mut v.widgets.inactive, p.button, p.button_border),
        (&mut v.widgets.hovered, p.hover, p.accent),
        (&mut v.widgets.active, p.selection, p.accent),
        (&mut v.widgets.open, p.hover, p.border),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, border);
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.corner_radius = egui::CornerRadius::same(6);
    }
    v
}

const fn hex(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn palette(dark: bool) -> Palette {
    if dark {
        // Maintainer-supplied dark palette. Keep secondary text readable
        // on hovered and selected controls, not only the panel background.
        Palette {
            panel: hex(0x252A33),
            header: hex(0x1F232B),
            faint: hex(0x2C323D),
            field: hex(0x1E222A),
            border: hex(0x465063),
            line: hex(0x3A4251),
            button: hex(0x384050),
            text: hex(0xE4E8EF),
            dim: hex(0xB8C3D2),
            accent: hex(0x3DBFAD),
            accent_ink: hex(0x3DBFAD),
            button_border: hex(0x4A5568),
            selection: hex(0x24514F),
            selected_ink: hex(0x5FD6C5),
            hover: hex(0x455063),
            run: hex(0x3DBFAD),
            on_run: hex(0x0F2421),
            success: hex(0x7FD396),
            warning: hex(0xE5B567),
            error: hex(0xF08A93),
        }
    } else {
        // Matching light palette. Keep the primary fill exact; use a
        // darker link ink and semantic text on the darker chrome.
        Palette {
            panel: hex(0xDDE1E8),
            header: hex(0xD0D5DE),
            faint: hex(0xD5DAE2),
            field: hex(0xEDEFF3),
            border: hex(0xAAB3C3),
            line: hex(0xC0C7D3),
            button: hex(0xF1F3F7),
            button_border: hex(0xAAB3C3),
            text: hex(0x222833),
            dim: hex(0x505B6B),
            accent: hex(0x13776C),
            accent_ink: hex(0x10675E),
            selection: hex(0xBCE3DD),
            selected_ink: hex(0x0B5A51),
            hover: hex(0xF8F9FB),
            run: hex(0x13776C),
            on_run: hex(0xF4FFFD),
            success: hex(0x196833),
            warning: hex(0x7C5000),
            error: hex(0xA82335),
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
            for bg in [p.panel, p.header, p.field, p.faint, p.button, p.hover, p.selection] {
                assert!(contrast(p.text, bg) >= 4.5, "normal text: dark={dark}, bg={bg:?}");
            }
            for bg in [p.panel, p.header, p.field, p.faint, p.button, p.hover, p.selection] {
                assert!(contrast(p.dim, bg) >= 4.5, "secondary text: dark={dark}, bg={bg:?}");
            }
            for bg in [p.panel, p.header, p.field, p.faint] {
                for fg in [p.success, p.warning, p.error, p.accent_ink, p.selected_ink] {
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
    fn supplied_dark_and_light_palettes_match_theme_intent() {
        let p = palette(true);
        assert_eq!([p.panel,p.header,p.field,p.button,p.hover,p.border,p.line],
            [0x252A33,0x1F232B,0x1E222A,0x384050,0x455063,0x465063,0x3A4251].map(hex));
        assert_eq!([p.text,p.accent,p.selection,p.run,p.on_run,p.success,p.warning,p.error],
            [0xE4E8EF,0x3DBFAD,0x24514F,0x3DBFAD,0x0F2421,0x7FD396,0xE5B567,0xF08A93].map(hex));
        assert_eq!(p.dim, hex(0xB8C3D2));
        let v = visuals(true);
        assert_eq!(v.widgets.inactive.weak_bg_fill, p.button);
        assert_eq!(v.widgets.hovered.bg_stroke.color, p.accent);
        assert_eq!(v.widgets.inactive.corner_radius, egui::CornerRadius::same(6));
        assert_eq!(v.selection.stroke.color, p.selected_ink);
        assert_eq!(v.hyperlink_color, p.accent_ink);
        assert_eq!(p.faint, hex(0x2C323D));
        let p = palette(false);
        assert_eq!([p.panel,p.header,p.field,p.faint,p.button,p.hover,p.border,p.line],
            [0xDDE1E8,0xD0D5DE,0xEDEFF3,0xD5DAE2,0xF1F3F7,0xF8F9FB,0xAAB3C3,0xC0C7D3].map(hex));
        assert_eq!([p.text,p.accent,p.selection,p.run,p.on_run,p.selected_ink,p.error],
            [0x222833,0x13776C,0xBCE3DD,0x13776C,0xF4FFFD,0x0B5A51,0xA82335].map(hex));
        assert_eq!([p.accent_ink,p.success,p.warning,p.dim],
            [0x10675E,0x196833,0x7C5000,0x505B6B].map(hex));
    }

    #[test]
    fn both_visuals_use_the_declared_panel_and_editor_colors() {
        for dark in [false, true] {
            let p = palette(dark);
            let v = visuals(dark);
            assert_eq!(v.panel_fill, p.panel);
            assert_eq!(v.faint_bg_color, p.faint);
            assert_eq!(bar_color(dark), p.header);
            assert_eq!(v.widgets.inactive.weak_bg_fill, p.button);
            assert_eq!(v.widgets.inactive.bg_stroke.color, p.button_border);
            assert_eq!(v.widgets.hovered.bg_stroke.color, p.accent);
            assert_eq!(v.widgets.open.bg_fill, p.hover);
            assert_eq!(v.text_edit_bg_color(), p.field);
            assert_eq!(v.selection.bg_fill, p.selection);
            assert_eq!(v.widgets.hovered.bg_fill, p.hover);
            assert_eq!(v.dark_mode, dark);
        }
    }
}
