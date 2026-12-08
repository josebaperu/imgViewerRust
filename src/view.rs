/// Point in window space, in egui points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// How the image sits inside the view rectangle.
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    pub origin: Point,
    pub scale: f32,
}

/// Largest scale that fits `img` inside `view`, at least a tiny epsilon.
pub fn fit_scale(view_w: f32, view_h: f32, img_w: f32, img_h: f32) -> f32 {
    if img_w <= 0.0 || img_h <= 0.0 || view_w <= 0.0 || view_h <= 0.0 {
        return 1.0;
    }
    (view_w / img_w).min(view_h / img_h).max(1.0e-4)
}

pub fn fit_placement(view_origin: Point, view_w: f32, view_h: f32, img_w: f32, img_h: f32) -> Placement {
    let scale = fit_scale(view_w, view_h, img_w, img_h);
    let disp_w = img_w * scale;
    let disp_h = img_h * scale;
    Placement {
        origin: Point {
            x: view_origin.x + (view_w - disp_w) * 0.5,
            y: view_origin.y + (view_h - disp_h) * 0.5,
        },
        scale,
    }
}

/// Multiply `scale` by `factor`, keeping the image pixel under `cursor` fixed.
pub fn zoom_about(origin: Point, scale: f32, cursor: Point, factor: f32) -> Placement {
    let factor = if factor.is_finite() && factor > 0.0 {
        factor
    } else {
        1.0
    };
    let old_scale = scale.max(1.0e-6);
    let new_scale = (old_scale * factor).clamp(0.01, 64.0);
    let img_x = (cursor.x - origin.x) / old_scale;
    let img_y = (cursor.y - origin.y) / old_scale;
    Placement {
        origin: Point {
            x: cursor.x - img_x * new_scale,
            y: cursor.y - img_y * new_scale,
        },
        scale: new_scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_cursor_on_the_same_image_pixel() {
        let origin = Point { x: 10.0, y: -20.0 };
        let scale = 0.5;
        let cursor = Point { x: 80.0, y: 40.0 };
        let before_x = (cursor.x - origin.x) / scale;
        let before_y = (cursor.y - origin.y) / scale;
        let placed = zoom_about(origin, scale, cursor, 1.35);
        let after_x = (cursor.x - placed.origin.x) / placed.scale;
        let after_y = (cursor.y - placed.origin.y) / placed.scale;
        assert!((before_x - after_x).abs() < 1.0e-3);
        assert!((before_y - after_y).abs() < 1.0e-3);
    }

    #[test]
    fn fit_centers_a_wide_image() {
        let placed = fit_placement(Point { x: 0.0, y: 0.0 }, 200.0, 100.0, 400.0, 100.0);
        assert!((placed.scale - 0.5).abs() < 1.0e-4);
        assert!(placed.origin.x.abs() < 1.0e-3);
        assert!((placed.origin.y - 25.0).abs() < 1.0e-3);
    }
}
