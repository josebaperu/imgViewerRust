//! Adwaita-dark colors for a Viewnior / Eye of GNOME style window.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Vec2};

pub const TOOLBAR: Color32 = Color32::from_rgb(48, 48, 48);
pub const STATUS: Color32 = Color32::from_rgb(43, 43, 43);
pub const CANVAS: Color32 = Color32::from_rgb(22, 22, 22);
pub const FG: Color32 = Color32::from_rgb(238, 238, 236);
pub const MUTED: Color32 = Color32::from_rgb(168, 168, 164);
pub const DISABLED: Color32 = Color32::from_rgb(120, 120, 118);
pub const ACCENT: Color32 = Color32::from_rgb(53, 132, 228);
pub const SEPARATOR: Color32 = Color32::from_rgb(72, 72, 72);
pub const ERROR: Color32 = Color32::from_rgb(246, 97, 81);
pub const HOVER: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 18);
pub const PRESSED: Color32 = Color32::from_rgb(53, 132, 228);

pub fn apply(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = TOOLBAR;
    visuals.panel_fill = TOOLBAR;
    visuals.extreme_bg_color = CANVAS;
    visuals.faint_bg_color = Color32::from_rgb(56, 56, 56);
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.window_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.bg_fill = TOOLBAR;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, FG);
    visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, FG);
    visuals.widgets.hovered.bg_fill = HOVER;
    visuals.widgets.hovered.weak_bg_fill = HOVER;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.weak_bg_fill = ACCENT;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.open.bg_fill = Color32::from_rgb(58, 58, 58);
    visuals.widgets.open.weak_bg_fill = Color32::from_rgb(58, 58, 58);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, FG);
    let radius = CornerRadius::same(8);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = radius;
    }
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_corner_radius = CornerRadius::same(10);

    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.visuals = visuals;
        style.spacing.button_padding = Vec2::new(10.0, 6.0);
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.menu_margin = egui::Margin::symmetric(6, 6);
        style.interaction.tooltip_delay = 0.35;
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(13.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        );
    });
}

pub fn toolbar_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(TOOLBAR)
        .inner_margin(egui::Margin::symmetric(8, 6))
}

pub fn status_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(STATUS)
        .inner_margin(egui::Margin::symmetric(12, 5))
}

pub fn canvas_frame() -> egui::Frame {
    egui::Frame::NONE.fill(CANVAS)
}

/// Dock / taskbar icon: a blue rounded tile with a small picture glyph.
pub fn app_icon() -> egui::IconData {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            if !in_round_rect(x, y, 2, 2, 61, 61, 14) {
                continue;
            }
            let mut color = [36, 36, 38, 255];
            // Sky band.
            if y < 40 {
                color = [53, 132, 228, 255];
            }
            // Sun.
            let dx = x as i32 - 18;
            let dy = y as i32 - 18;
            if dx * dx + dy * dy <= 6 * 6 {
                color = [255, 214, 92, 255];
            }
            // Mountain.
            let peak = 34i32;
            let base = 52i32;
            let rise = (x as i32 - 32).abs();
            let mountain_y = peak + rise * 18 / 22;
            if (y as i32) >= mountain_y && (y as i32) <= base && (4..60).contains(&x) {
                color = [238, 238, 236, 255];
            }
            let i = ((y * size + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&color);
        }
    }
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

fn in_round_rect(x: u32, y: u32, left: u32, top: u32, right: u32, bottom: u32, radius: u32) -> bool {
    if x < left || y < top || x > right || y > bottom {
        return false;
    }
    let r = radius as i32;
    let px = x as i32;
    let py = y as i32;
    let left = left as i32;
    let right = right as i32;
    let top = top as i32;
    let bottom = bottom as i32;
    if px >= left + r && px <= right - r || py >= top + r && py <= bottom - r {
        return true;
    }
    let cx = if px < left + r { left + r } else { right - r };
    let cy = if py < top + r { top + r } else { bottom - r };
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy <= r * r
}
