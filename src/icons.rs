//! Symbolic toolbar icons, drawn as strokes so they match a GTK image viewer.

use eframe::egui::{self, Color32, CornerRadius, Painter, Pos2, Rect, Sense, Shape, Stroke, Vec2};

use crate::theme;

const BOX: f32 = 24.0;

pub fn tool_button(
    ui: &mut egui::Ui,
    tip: &str,
    enabled: bool,
    active: bool,
    draw: impl FnOnce(&Painter, Rect, Color32),
) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    let pressed = enabled && response.is_pointer_button_down_on();
    let hovered = enabled && response.hovered();
    let painter = ui.painter();

    if pressed {
        painter.rect_filled(rect, CornerRadius::same(8), theme::PRESSED);
    } else if active {
        painter.rect_filled(
            rect,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(53, 132, 228, 48),
        );
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::same(8), theme::HOVER);
    }

    let color = if !enabled {
        theme::DISABLED
    } else if pressed {
        Color32::WHITE
    } else if active {
        Color32::from_rgb(143, 190, 255)
    } else {
        theme::FG
    };
    let icon = Rect::from_center_size(rect.center(), Vec2::splat(16.0));
    draw(painter, icon, color);

    let response = response.on_hover_text(tip);
    enabled && response.clicked()
}

struct Glyph<'a> {
    painter: &'a Painter,
    rect: Rect,
    stroke: Stroke,
}

impl<'a> Glyph<'a> {
    fn new(painter: &'a Painter, rect: Rect, color: Color32) -> Self {
        Self {
            painter,
            rect,
            stroke: Stroke::new(1.6, color),
        }
    }

    fn p(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(
            self.rect.left() + x / BOX * self.rect.width(),
            self.rect.top() + y / BOX * self.rect.height(),
        )
    }

    fn line(&self, points: &[[f32; 2]]) {
        let mapped: Vec<Pos2> = points.iter().copied().map(|[x, y]| self.p(x, y)).collect();
        self.painter.add(Shape::line(mapped, self.stroke));
    }

    fn fill_poly(&self, points: &[[f32; 2]], color: Color32) {
        let mapped: Vec<Pos2> = points.iter().copied().map(|[x, y]| self.p(x, y)).collect();
        self.painter
            .add(Shape::convex_polygon(mapped, color, Stroke::NONE));
    }
}

pub fn folder(painter: &Painter, rect: Rect, color: Color32) {
    let g = Glyph::new(painter, rect, color);
    g.line(&[[3.0, 9.0], [9.0, 9.0], [11.0, 7.0], [20.0, 7.0]]);
    g.line(&[
        [3.0, 9.0],
        [3.0, 18.5],
        [21.0, 18.5],
        [21.0, 9.0],
        [11.0, 9.0],
    ]);
}

pub fn chevron_left(painter: &Painter, rect: Rect, color: Color32) {
    Glyph::new(painter, rect, color).line(&[[14.5, 5.0], [8.0, 12.0], [14.5, 19.0]]);
}

pub fn chevron_right(painter: &Painter, rect: Rect, color: Color32) {
    Glyph::new(painter, rect, color).line(&[[9.5, 5.0], [16.0, 12.0], [9.5, 19.0]]);
}

pub fn zoom_out(painter: &Painter, rect: Rect, color: Color32) {
    magnifier(painter, rect, color, false);
}

pub fn zoom_in(painter: &Painter, rect: Rect, color: Color32) {
    magnifier(painter, rect, color, true);
}

fn magnifier(painter: &Painter, rect: Rect, color: Color32, plus: bool) {
    let g = Glyph::new(painter, rect, color);
    painter.circle_stroke(g.p(10.0, 10.0), rect.width() * 0.22, g.stroke);
    g.line(&[[14.2, 14.2], [19.5, 19.5]]);
    g.line(&[[7.2, 10.0], [12.8, 10.0]]);
    if plus {
        g.line(&[[10.0, 7.2], [10.0, 12.8]]);
    }
}

pub fn fit(painter: &Painter, rect: Rect, color: Color32) {
    let g = Glyph::new(painter, rect, color);
    painter.rect_stroke(
        Rect::from_min_max(g.p(3.5, 3.5), g.p(20.5, 20.5)),
        CornerRadius::same(2),
        g.stroke,
        egui::StrokeKind::Inside,
    );
    g.line(&[[7.0, 12.0], [7.0, 17.0], [12.0, 17.0]]);
    g.line(&[[17.0, 12.0], [17.0, 7.0], [12.0, 7.0]]);
    g.line(&[[7.0, 17.0], [10.5, 13.5]]);
    g.line(&[[17.0, 7.0], [13.5, 10.5]]);
}

pub fn rotate_cw(painter: &Painter, rect: Rect, color: Color32) {
    let g = Glyph::new(painter, rect, color);
    let mut points = Vec::new();
    for step in 0..=22 {
        let turns = 40.0_f32.to_radians() + 280.0_f32.to_radians() * step as f32 / 22.0;
        let radius = 7.2;
        points.push([12.0 + turns.cos() * radius, 12.0 + turns.sin() * radius]);
    }
    g.line(&points.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>());
    let end = *points.last().unwrap_or(&[19.0, 12.0]);
    g.fill_poly(
        &[
            [end[0] + 0.2, end[1] - 3.2],
            [end[0] + 3.4, end[1] + 0.4],
            [end[0] - 2.4, end[1] + 0.6],
        ],
        color,
    );
}

pub fn fullscreen(painter: &Painter, rect: Rect, color: Color32, expanded: bool) {
    let g = Glyph::new(painter, rect, color);
    if expanded {
        // Restore: corners pointing inward.
        g.line(&[[9.0, 4.0], [4.0, 4.0], [4.0, 9.0]]);
        g.line(&[[15.0, 4.0], [20.0, 4.0], [20.0, 9.0]]);
        g.line(&[[4.0, 15.0], [4.0, 20.0], [9.0, 20.0]]);
        g.line(&[[20.0, 15.0], [20.0, 20.0], [15.0, 20.0]]);
    } else {
        g.line(&[[4.0, 9.0], [4.0, 4.0], [9.0, 4.0]]);
        g.line(&[[15.0, 4.0], [20.0, 4.0], [20.0, 9.0]]);
        g.line(&[[4.0, 15.0], [4.0, 20.0], [9.0, 20.0]]);
        g.line(&[[20.0, 15.0], [20.0, 20.0], [15.0, 20.0]]);
    }
}

pub fn text_button(ui: &mut egui::Ui, text: &str, tip: &str, enabled: bool, active: bool) -> bool {
    let width = if text.chars().count() > 3 { 46.0 } else { 40.0 };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let pressed = enabled && response.is_pointer_button_down_on();
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    if pressed {
        painter.rect_filled(rect, CornerRadius::same(8), theme::PRESSED);
    } else if active {
        painter.rect_filled(
            rect,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(53, 132, 228, 48),
        );
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::same(8), theme::HOVER);
    }
    let color = if !enabled {
        theme::DISABLED
    } else if pressed || active {
        Color32::WHITE
    } else {
        theme::FG
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(12.5),
        color,
    );
    enabled && response.on_hover_text(tip).clicked()
}
