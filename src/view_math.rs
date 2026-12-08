//! Zoom and pan math for the image canvas.
//!
//! Zoom `1.0` means one image pixel per physical screen pixel.

pub const MIN_ZOOM: f32 = 0.02;
pub const MAX_ZOOM: f32 = 40.0;

/// Largest zoom that fits `img_w` × `img_h` pixels inside the view.
/// `ppp` is the window's pixels-per-point scale.
pub fn fit_zoom(view_w: f32, view_h: f32, img_w: f32, img_h: f32, ppp: f32) -> f32 {
    if view_w < 1.0 || view_h < 1.0 || img_w < 1.0 || img_h < 1.0 || ppp <= 0.0 {
        return 1.0;
    }
    let fit_w = view_w * ppp / img_w;
    let fit_h = view_h * ppp / img_h;
    fit_w.min(fit_h).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// On-screen size, in points, of an image at `zoom`.
pub fn display_size(img_w: f32, img_h: f32, zoom: f32, ppp: f32) -> (f32, f32) {
    let ppp = if ppp <= 0.0 { 1.0 } else { ppp };
    (img_w * zoom / ppp, img_h * zoom / ppp)
}

/// Pan, in points, that keeps the image point under the cursor fixed.
///
/// `pan` is the offset of the image center from the view center.
/// `cursor` and `center` are in the same point space as `pan`.
pub fn pan_after_zoom(
    pan_x: f32,
    pan_y: f32,
    cursor_x: f32,
    cursor_y: f32,
    center_x: f32,
    center_y: f32,
    old_zoom: f32,
    new_zoom: f32,
) -> (f32, f32) {
    if old_zoom <= f32::EPSILON {
        return (pan_x, pan_y);
    }
    let scale = new_zoom / old_zoom;
    let dx = cursor_x - center_x;
    let dy = cursor_y - center_y;
    (
        dx - (dx - pan_x) * scale,
        dy - (dy - pan_y) * scale,
    )
}

/// Keep at least one edge of a larger-than-the-view image against the view.
/// A smaller image stays centered.
pub fn clamp_pan(
    pan_x: f32,
    pan_y: f32,
    disp_w: f32,
    disp_h: f32,
    view_w: f32,
    view_h: f32,
) -> (f32, f32) {
    let max_x = ((disp_w - view_w) * 0.5).max(0.0);
    let max_y = ((disp_h - view_h) * 0.5).max(0.0);
    (pan_x.clamp(-max_x, max_x), pan_y.clamp(-max_y, max_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_accounts_for_aspect_and_scale() {
        assert!((fit_zoom(200.0, 100.0, 400.0, 100.0, 1.0) - 0.5).abs() < 1e-4);
        assert!((fit_zoom(200.0, 100.0, 100.0, 100.0, 2.0) - 2.0).abs() < 1e-4);
        assert!((fit_zoom(50.0, 50.0, 10.0, 10.0, 1.0) - 5.0).abs() < 1e-4);
    }

    #[test]
    fn fit_rejects_empty_input() {
        assert_eq!(fit_zoom(0.0, 100.0, 10.0, 10.0, 1.0), 1.0);
        assert_eq!(fit_zoom(100.0, 100.0, 0.0, 10.0, 1.0), 1.0);
    }

    #[test]
    fn display_size_matches_physical_pixels_at_unit_zoom() {
        let (w, h) = display_size(200.0, 100.0, 1.0, 2.0);
        assert!((w - 100.0).abs() < 1e-4);
        assert!((h - 50.0).abs() < 1e-4);
    }

    #[test]
    fn zooming_at_the_center_scales_pan() {
        let (x, y) = pan_after_zoom(10.0, -4.0, 100.0, 50.0, 100.0, 50.0, 1.0, 2.0);
        assert!((x - 20.0).abs() < 1e-3);
        assert!((y - -8.0).abs() < 1e-3);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        // Cursor sits on the image center, 30 points right of the view center.
        let (x, y) = pan_after_zoom(30.0, 0.0, 130.0, 80.0, 100.0, 80.0, 1.0, 3.0);
        assert!((x - 30.0).abs() < 1e-3);
        assert!(y.abs() < 1e-3);
    }

    #[test]
    fn pan_is_locked_when_the_image_fits() {
        let (x, y) = clamp_pan(40.0, -20.0, 100.0, 80.0, 200.0, 200.0);
        assert_eq!((x, y), (0.0, 0.0));
    }

    #[test]
    fn pan_stops_at_the_image_edge() {
        let (x, y) = clamp_pan(10_000.0, -10_000.0, 400.0, 100.0, 200.0, 200.0);
        assert!((x - 100.0).abs() < 1e-3);
        assert!(y.abs() < 1e-3);
    }
}
