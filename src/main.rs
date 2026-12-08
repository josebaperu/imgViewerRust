//! ImgViewer — a native macOS image viewer.

use std::path::{Path, PathBuf};

use eframe::egui;
use imgviewer::decode::{self, Decoded};
use imgviewer::gallery;
use imgviewer::view::{self, Point};

mod open_docs;

fn main() -> eframe::Result {
    // Hooks NSApplication before winit installs its delegate, so Finder's
    // open-document event is accepted instead of the Image-format alert.
    open_docs::install();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ImgViewer")
            .with_app_id("com.josebaperu.imgviewer")
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([640.0, 420.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "ImgViewer",
        native_options,
        Box::new(|cc| Ok(Box::new(Viewer::new(cc)))),
    )
}

struct Picture {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    file_width: u32,
    file_height: u32,
    frame_count: usize,
    file_bytes: u64,
}

struct Viewer {
    ctx: egui::Context,
    siblings: Vec<PathBuf>,
    index: usize,
    picture: Option<Picture>,
    texture: Option<egui::TextureHandle>,
    fit: bool,
    scale: f32,
    origin: Point,
    error: Option<String>,
    fullscreen: bool,
    shown_scale: f32,
    window_title: String,
}

impl Viewer {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        open_docs::remember_context(cc.egui_ctx.clone());
        let mut viewer = Self {
            ctx: cc.egui_ctx.clone(),
            siblings: Vec::new(),
            index: 0,
            picture: None,
            texture: None,
            fit: true,
            scale: 1.0,
            origin: Point { x: 0.0, y: 0.0 },
            error: None,
            fullscreen: false,
            shown_scale: 1.0,
            window_title: "ImgViewer".to_owned(),
        };
        if let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) {
            if path.exists() {
                viewer.open_path(path);
            } else {
                viewer.error = Some(format!("No such file: {}", path.display()));
            }
        }
        viewer.take_finder_opens();
        viewer
    }

    fn take_finder_opens(&mut self) {
        for path in open_docs::take() {
            self.open_path(path);
        }
    }

    fn sync_title(&mut self, ctx: &egui::Context) {
        let title = self
            .current_path()
            .and_then(|path| path.file_name())
            .map(|name| format!("{} — ImgViewer", name.to_string_lossy()))
            .unwrap_or_else(|| "ImgViewer".to_owned());
        if title == self.window_title {
            return;
        }
        self.window_title = title.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }

    fn current_path(&self) -> Option<&Path> {
        self.siblings.get(self.index).map(PathBuf::as_path)
    }

    fn open_path(&mut self, path: PathBuf) {
        let path = if path.is_dir() {
            match gallery::first_image(&path) {
                Some(image) => image,
                None => {
                    self.error = Some(format!("No images in {}", path.display()));
                    return;
                }
            }
        } else {
            path
        };
        let (siblings, index) = gallery::gallery_for(&path);
        self.siblings = siblings;
        self.index = index;
        self.start_load(path);
    }

    fn start_load(&mut self, path: PathBuf) {
        // Decode before this frame paints. A background load finishes while the
        // window is idle, and egui will not wake up to show it.
        self.error = None;
        let ctx = self.ctx.clone();
        match load_picture(&path) {
            Ok(picture) => self.show_picture(&ctx, picture),
            Err(err) => {
                self.picture = None;
                self.texture = None;
                self.error = Some(err);
            }
        }
    }

    fn step(&mut self, delta: isize) {
        if self.siblings.is_empty() {
            return;
        }
        let len = self.siblings.len() as isize;
        let next = (self.index as isize + delta).rem_euclid(len) as usize;
        if next == self.index && self.picture.is_some() {
            return;
        }
        self.index = next;
        self.start_load(self.siblings[next].clone());
    }

    fn show_picture(&mut self, ctx: &egui::Context, picture: Picture) {
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [picture.width as usize, picture.height as usize],
            &picture.rgba,
        );
        self.texture = Some(ctx.load_texture("picture", color, egui::TextureOptions::LINEAR));
        self.picture = Some(picture);
        self.fit = true;
        self.error = None;
    }

    fn rotate_cw(&mut self, ctx: &egui::Context) {
        let Some(picture) = self.picture.as_mut() else {
            return;
        };
        let width = picture.width as usize;
        let height = picture.height as usize;
        let src = std::mem::take(&mut picture.rgba);
        let mut dst = vec![0u8; src.len()];
        for y in 0..height {
            for x in 0..width {
                let from = (y * width + x) * 4;
                let nx = height - 1 - y;
                let ny = x;
                let to = (ny * height + nx) * 4;
                dst[to..to + 4].copy_from_slice(&src[from..from + 4]);
            }
        }
        picture.rgba = dst;
        picture.width = height as u32;
        picture.height = width as u32;
        std::mem::swap(&mut picture.file_width, &mut picture.file_height);
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [picture.width as usize, picture.height as usize],
            &picture.rgba,
        );
        self.texture = Some(ctx.load_texture("picture", color, egui::TextureOptions::LINEAR));
        self.fit = true;
    }

    fn pick_file(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open image")
            .add_filter("Images", gallery::EXTENSIONS);
        if let Some(dir) = self.current_path().and_then(Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.open_path(path);
        }
    }

    fn take_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .filter(|path| !path.as_os_str().is_empty())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            self.open_path(path);
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let mut open = false;
        let mut prev = false;
        let mut next = false;
        let mut fit = false;
        let mut actual = false;
        let mut rotate = false;
        let mut fullscreen = false;
        let mut zoom_in = false;
        let mut zoom_out = false;
        ctx.input_mut(|input| {
            open = input.consume_key(egui::Modifiers::COMMAND, egui::Key::O);
            prev = input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft);
            next = input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight);
            fit = input.consume_key(egui::Modifiers::NONE, egui::Key::Num0);
            actual = input.consume_key(egui::Modifiers::NONE, egui::Key::Num1);
            rotate = input.consume_key(egui::Modifiers::NONE, egui::Key::R);
            fullscreen = input.consume_key(egui::Modifiers::NONE, egui::Key::F);
            zoom_in = input.consume_key(egui::Modifiers::NONE, egui::Key::Equals)
                || input.consume_key(egui::Modifiers::NONE, egui::Key::Plus);
            zoom_out = input.consume_key(egui::Modifiers::NONE, egui::Key::Minus);
        });
        if open {
            self.pick_file();
        }
        if prev {
            self.step(-1);
        }
        if next {
            self.step(1);
        }
        if fit {
            self.fit = true;
        }
        if actual {
            self.set_actual_size(ctx);
        }
        if rotate {
            self.rotate_cw(ctx);
        }
        if fullscreen {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if zoom_in {
            self.zoom_keyboard(ctx, 1.25);
        }
        if zoom_out {
            self.zoom_keyboard(ctx, 0.8);
        }
    }

    fn set_actual_size(&mut self, ctx: &egui::Context) {
        let Some(picture) = &self.picture else {
            return;
        };
        let rect = ctx.content_rect();
        self.fit = false;
        self.scale = 1.0;
        self.origin = Point {
            x: rect.min.x + (rect.width() - picture.width as f32) * 0.5,
            y: rect.min.y + (rect.height() - picture.height as f32) * 0.5,
        };
    }

    fn zoom_keyboard(&mut self, ctx: &egui::Context, factor: f32) {
        let Some(picture) = &self.picture else {
            return;
        };
        let rect = ctx.content_rect();
        let base = self.placement(rect, picture.width as f32, picture.height as f32);
        let cursor = Point {
            x: rect.center().x,
            y: rect.center().y,
        };
        let placed = view::zoom_about(base.origin, base.scale, cursor, factor);
        self.fit = false;
        self.origin = placed.origin;
        self.scale = placed.scale;
    }

    fn placement(&self, view_rect: egui::Rect, img_w: f32, img_h: f32) -> view::Placement {
        if self.fit {
            view::fit_placement(
                Point {
                    x: view_rect.min.x,
                    y: view_rect.min.y,
                },
                view_rect.width(),
                view_rect.height(),
                img_w,
                img_h,
            )
        } else {
            view::Placement {
                origin: self.origin,
                scale: self.scale,
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            if ui.button("Open").on_hover_text("Open an image  ⌘O").clicked() {
                self.pick_file();
            }
            let can_step = self.siblings.len() > 1;
            if ui
                .add_enabled(can_step, egui::Button::new("←"))
                .on_hover_text("Previous")
                .clicked()
            {
                self.step(-1);
            }
            if ui
                .add_enabled(can_step, egui::Button::new("→"))
                .on_hover_text("Next")
                .clicked()
            {
                self.step(1);
            }
            if ui
                .add_enabled(self.picture.is_some(), egui::Button::new("Fit"))
                .on_hover_text("Fit to window  0")
                .clicked()
            {
                self.fit = true;
            }
            if ui
                .add_enabled(self.picture.is_some(), egui::Button::new("100%"))
                .on_hover_text("Actual size  1")
                .clicked()
            {
                self.set_actual_size(ui.ctx());
            }
            if ui
                .add_enabled(self.picture.is_some(), egui::Button::new("Rotate"))
                .on_hover_text("Rotate clockwise  R")
                .clicked()
            {
                self.rotate_cw(ui.ctx());
            }
            if ui.button(if self.fullscreen { "Window" } else { "Full" }).clicked() {
                self.fullscreen = !self.fullscreen;
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }

            if let Some(path) = self.current_path() {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                ui.add_space(12.0);
                ui.label(egui::RichText::new(name).strong())
                    .on_hover_text(path.display().to_string());
            }
        });
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(picture) = &self.picture {
                ui.label(format!("{}×{}", picture.file_width, picture.file_height));
                if picture.width != picture.file_width || picture.height != picture.file_height {
                    ui.label(format!("preview {}×{}", picture.width, picture.height));
                }
                ui.label(format!("{:.0}%", self.shown_scale * 100.0));
                if picture.frame_count > 1 {
                    ui.label(format!("{} frames, showing the first", picture.frame_count));
                }
                ui.label(format_bytes(picture.file_bytes));
            }
            if !self.siblings.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{} / {}", self.index + 1, self.siblings.len()));
                });
            }
        });
    }

    fn paint_stage(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(available, egui::Sense::click_and_drag());

        let Some(picture) = &self.picture else {
            self.paint_placeholder(ui, available);
            return;
        };
        let Some(texture_id) = self.texture.as_ref().map(|texture| texture.id()) else {
            return;
        };
        let img_w = picture.width as f32;
        let img_h = picture.height as f32;

        if response.double_clicked() {
            if self.fit {
                self.fit = false;
                self.scale = 1.0;
                self.origin = Point {
                    x: available.min.x + (available.width() - img_w) * 0.5,
                    y: available.min.y + (available.height() - img_h) * 0.5,
                };
            } else {
                self.fit = true;
            }
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            let delta = response.drag_delta();
            if self.fit {
                let placed = self.placement(available, img_w, img_h);
                self.origin = placed.origin;
                self.scale = placed.scale;
                self.fit = false;
            }
            self.origin.x += delta.x;
            self.origin.y += delta.y;
        }
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        if response.hovered() && scroll != 0.0 {
            let base = self.placement(available, img_w, img_h);
            let cursor = response.hover_pos().unwrap_or(available.center());
            let placed = view::zoom_about(
                base.origin,
                base.scale,
                Point {
                    x: cursor.x,
                    y: cursor.y,
                },
                (scroll * 0.002).exp(),
            );
            self.fit = false;
            self.origin = placed.origin;
            self.scale = placed.scale;
        }

        let placed = self.placement(available, img_w, img_h);
        self.shown_scale = placed.scale;
        let rect = egui::Rect::from_min_size(
            egui::pos2(placed.origin.x, placed.origin.y),
            egui::vec2(img_w * placed.scale, img_h * placed.scale),
        );
        let painter = ui.painter().with_clip_rect(available);
        painter.image(
            texture_id,
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }

    fn paint_placeholder(&self, ui: &mut egui::Ui, rect: egui::Rect) {
        let painter = ui.painter();
        let text = if let Some(error) = &self.error {
            error.as_str()
        } else if ui.input(|input| !input.raw.hovered_files.is_empty()) {
            "Drop to open"
        } else {
            "Drop an image here, or press ⌘O to open"
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(18.0),
            if self.error.is_some() {
                egui::Color32::from_rgb(255, 140, 140)
            } else {
                egui::Color32::from_rgb(170, 170, 176)
            },
        );
        if self.error.is_none() {
            painter.text(
                rect.center() + egui::vec2(0.0, 36.0),
                egui::Align2::CENTER_CENTER,
                "← →  browse    scroll  zoom    drag  pan    0  fit    1  100%    R  rotate    F  full screen",
                egui::FontId::proportional(13.0),
                egui::Color32::from_rgb(120, 120, 128),
            );
        }
    }
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_finder_opens();
        self.take_drops(&ctx);
        self.handle_keys(&ctx);

        self.sync_title(&ctx);

        // exact_size keeps these bars from growing to the whole window.
        // A horizontal row otherwise reports the full available height in egui 0.38.
        egui::Panel::top("toolbar").exact_size(44.0).show(ui, |ui| {
            self.toolbar(ui);
        });
        egui::Panel::bottom("status").exact_size(28.0).show(ui, |ui| {
            self.status_bar(ui);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            self.paint_stage(ui);
        });
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let color = egui::Color32::from_rgb(18, 18, 20);
        color.to_normalized_gamma_f32()
    }
}

fn load_picture(path: &Path) -> Result<Picture, String> {
    let decoded: Decoded = decode::decode_file(path)?;
    let file_bytes = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    Ok(Picture {
        rgba: decoded.rgba,
        width: decoded.width,
        height: decoded.height,
        file_width: decoded.file_width,
        file_height: decoded.file_height,
        frame_count: decoded.frame_count,
        file_bytes,
    })
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
