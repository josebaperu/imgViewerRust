//! Window, toolbar, canvas, and keyboard handling.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, Id, Key, Layout, Modifiers, PointerButton,
    Pos2, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};

use crate::gallery::{self, Gallery};
use crate::loader::{self, DecodedImage, Transform};
use crate::theme;
use crate::view_math::{self, MAX_ZOOM, MIN_ZOOM};

const ZOOM_STEP: f32 = 1.25;
const NAV_SCROLL_STEP: f32 = 64.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ZoomMode {
    Fit,
    Manual,
}

struct Job {
    id: u64,
    path: PathBuf,
}

struct LoadMsg {
    id: u64,
    result: Result<DecodedImage, String>,
}

pub struct ViewerApp {
    gallery: Option<Gallery>,
    decoded: Option<DecodedImage>,
    texture: Option<TextureHandle>,
    checker: Option<TextureHandle>,
    uploaded_frame: Option<usize>,
    frame_index: usize,
    frame_clock: f32,
    error: Option<String>,
    loading: bool,
    loading_name: String,
    load_id: u64,
    jobs: Sender<Job>,
    results: Receiver<LoadMsg>,
    zoom: f32,
    zoom_mode: ZoomMode,
    pan: (f32, f32),
    nav_scroll: f32,
    fullscreen: bool,
    fullscreen_holdoff: u8,
    arm_chrome: bool,
    show_help: bool,
    last_canvas: Rect,
    last_pointer: Option<Pos2>,
    chrome_until: f64,
    last_title: String,
    ppp: f32,
}

impl ViewerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        #[cfg(target_os = "macos")]
        crate::mac_app::install(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let (job_tx, job_rx) = mpsc::channel();
        let (msg_tx, msg_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("image-decode".into())
            .spawn(move || decode_loop(job_rx, msg_tx, ctx))
            .expect("failed to start the image decoder");

        let mut app = Self {
            gallery: None,
            decoded: None,
            texture: None,
            checker: None,
            uploaded_frame: None,
            frame_index: 0,
            frame_clock: 0.0,
            error: None,
            loading: false,
            loading_name: String::new(),
            load_id: 0,
            jobs: job_tx,
            results: msg_rx,
            zoom: 1.0,
            zoom_mode: ZoomMode::Fit,
            pan: (0.0, 0.0),
            nav_scroll: 0.0,
            fullscreen: false,
            fullscreen_holdoff: 0,
            arm_chrome: false,
            show_help: false,
            last_canvas: Rect::ZERO,
            last_pointer: None,
            chrome_until: 0.0,
            last_title: String::new(),
            ppp: cc.egui_ctx.pixels_per_point(),
        };
        if let Some(path) = initial {
            app.open_path(path, &cc.egui_ctx);
        }
        app
    }

    fn poll(&mut self) {
        while let Ok(message) = self.results.try_recv() {
            if message.id != self.load_id {
                continue;
            }
            self.loading = false;
            match message.result {
                Ok(image) => {
                    self.frame_index = 0;
                    self.frame_clock = 0.0;
                    self.uploaded_frame = None;
                    self.texture = None;
                    self.error = None;
                    self.zoom_mode = ZoomMode::Fit;
                    self.pan = (0.0, 0.0);
                    self.nav_scroll = 0.0;
                    self.decoded = Some(image);
                }
                Err(err) => {
                    self.decoded = None;
                    self.texture = None;
                    self.uploaded_frame = None;
                    self.error = Some(err);
                }
            }
        }
    }

    fn tick_animation(&mut self, ctx: &egui::Context) {
        let count = self
            .decoded
            .as_ref()
            .map(|image| image.frames.len())
            .unwrap_or(0);
        if count < 2 {
            return;
        }
        self.frame_clock += ctx.input(|input| input.stable_dt);
        let mut advanced = false;
        for _ in 0..8 {
            let delay_ms = self
                .decoded
                .as_ref()
                .and_then(|image| image.frames.get(self.frame_index))
                .map(|frame| frame.delay_ms.max(16))
                .unwrap_or(100);
            let delay = delay_ms as f32 / 1000.0;
            if self.frame_clock < delay {
                ctx.request_repaint_after(Duration::from_millis(delay_ms as u64));
                break;
            }
            self.frame_clock -= delay;
            self.frame_index = (self.frame_index + 1) % count;
            advanced = true;
        }
        if self.frame_clock > 2.0 {
            self.frame_clock = 0.0;
        }
        if advanced {
            ctx.request_repaint();
        }
    }

    fn open_path(&mut self, path: PathBuf, ctx: &egui::Context) {
        match gallery::from_path(&path) {
            Ok(gallery) => {
                let current = gallery.current().map(Path::to_path_buf);
                self.gallery = Some(gallery);
                self.error = None;
                if let Some(current) = current {
                    self.start_load(current);
                }
            }
            Err(err) => {
                self.gallery = None;
                self.decoded = None;
                self.texture = None;
                self.loading = false;
                self.error = Some(err);
            }
        }
        self.push_title(ctx);
    }

    fn start_load(&mut self, path: PathBuf) {
        self.load_id = self.load_id.wrapping_add(1);
        self.loading = true;
        self.loading_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image".to_string());
        self.error = None;
        let _ = self.jobs.send(Job {
            id: self.load_id,
            path,
        });
    }

    fn shift(&mut self, delta: isize) {
        let changed = self.gallery.as_mut().is_some_and(|gallery| gallery.go(delta));
        if !changed {
            return;
        }
        if let Some(path) = self
            .gallery
            .as_ref()
            .and_then(|gallery| gallery.current().map(Path::to_path_buf))
        {
            self.start_load(path);
        }
    }

    fn jump(&mut self, index: usize) {
        let changed = self.gallery.as_mut().is_some_and(|gallery| {
            if index < gallery.len() && index != gallery.index {
                gallery.index = index;
                true
            } else {
                false
            }
        });
        if !changed {
            return;
        }
        if let Some(path) = self
            .gallery
            .as_ref()
            .and_then(|gallery| gallery.current().map(Path::to_path_buf))
        {
            self.start_load(path);
        }
    }

    fn current_name(&self) -> Option<String> {
        self.gallery.as_ref().and_then(|gallery| {
            gallery
                .current()
                .and_then(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
        })
    }

    fn current_parent(&self) -> Option<PathBuf> {
        self.gallery.as_ref().and_then(|gallery| {
            gallery
                .current()
                .and_then(|path| path.parent().map(Path::to_path_buf))
        })
    }

    fn window_title(&self) -> String {
        match self.current_name() {
            Some(name) => format!("{name} — Image Viewer"),
            None => "Image Viewer".to_string(),
        }
    }

    fn push_title(&mut self, ctx: &egui::Context) {
        let title = self.window_title();
        if self.last_title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    #[cfg(target_os = "macos")]
    fn apply_mac(&mut self, ctx: &egui::Context) {
        for path in crate::mac_app::take_paths() {
            self.open_path(path, ctx);
        }
        for command in crate::mac_app::take_commands() {
            match command {
                crate::mac_app::Command::OpenFile => self.open_file_dialog(ctx),
                crate::mac_app::Command::OpenFolder => self.open_folder_dialog(ctx),
                crate::mac_app::Command::Close => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                crate::mac_app::Command::ZoomIn => self.zoom_by(ZOOM_STEP, None),
                crate::mac_app::Command::ZoomOut => self.zoom_by(1.0 / ZOOM_STEP, None),
                crate::mac_app::Command::ActualSize => self.set_actual_size(),
                crate::mac_app::Command::Fit => self.set_fit(),
                crate::mac_app::Command::Fullscreen => self.toggle_fullscreen(ctx),
                crate::mac_app::Command::RotateCw => self.transform(Transform::RotateCw),
                crate::mac_app::Command::Next => self.shift(1),
                crate::mac_app::Command::Previous => self.shift(-1),
                crate::mac_app::Command::Help => self.show_help = !self.show_help,
            }
        }
    }

    fn open_file_dialog(&mut self, ctx: &egui::Context) {
        if let Some(path) = file_dialog("Open Image", self.current_parent()).pick_file() {
            self.open_path(path, ctx);
        }
    }

    fn open_folder_dialog(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new().set_title("Open Folder");
        if let Some(dir) = self.current_parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_folder() {
            self.open_path(path, ctx);
        }
    }

    fn zoom_by(&mut self, factor: f32, anchor: Option<Pos2>) {
        if self.decoded.is_none() || factor <= 0.0 {
            return;
        }
        let old = self.zoom;
        let new = (old * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.set_zoom_absolute(old, new, anchor);
    }

    fn set_zoom_absolute(&mut self, old: f32, new: f32, anchor: Option<Pos2>) {
        let canvas = self.last_canvas;
        if canvas.width() >= 1.0 && old > f32::EPSILON {
            let anchor = anchor.unwrap_or_else(|| canvas.center());
            let center = canvas.center();
            self.pan = view_math::pan_after_zoom(
                self.pan.0, self.pan.1, anchor.x, anchor.y, center.x, center.y, old, new,
            );
        }
        self.zoom = new;
        self.zoom_mode = ZoomMode::Manual;
        self.reclamp();
    }

    fn set_actual_size(&mut self) {
        let old = self.zoom;
        self.set_zoom_absolute(old, 1.0, None);
    }

    fn set_fit(&mut self) {
        self.zoom_mode = ZoomMode::Fit;
        self.pan = (0.0, 0.0);
    }

    fn apply_fit(&mut self, rect: Rect) {
        let Some(image) = &self.decoded else {
            return;
        };
        self.zoom = view_math::fit_zoom(
            rect.width(),
            rect.height(),
            image.original_width as f32,
            image.original_height as f32,
            self.ppp,
        );
        self.pan = (0.0, 0.0);
    }

    fn reclamp(&mut self) {
        let Some((width, height)) = self.display_pixels() else {
            return;
        };
        let (disp_w, disp_h) = view_math::display_size(width, height, self.zoom, self.ppp);
        let view = self.last_canvas.size();
        self.pan = view_math::clamp_pan(self.pan.0, self.pan.1, disp_w, disp_h, view.x, view.y);
    }

    fn display_pixels(&self) -> Option<(f32, f32)> {
        self.decoded
            .as_ref()
            .map(|image| (image.original_width as f32, image.original_height as f32))
    }

    fn image_rect(&self, canvas: Rect) -> Option<Rect> {
        let (width, height) = self.display_pixels()?;
        let (disp_w, disp_h) = view_math::display_size(width, height, self.zoom, self.ppp);
        let center = canvas.center() + Vec2::new(self.pan.0, self.pan.1);
        Some(Rect::from_center_size(center, Vec2::new(disp_w, disp_h)))
    }

    fn transform(&mut self, kind: Transform) {
        let Some(image) = &mut self.decoded else {
            return;
        };
        loader::transform_frames(image, kind);
        self.uploaded_frame = None;
        self.pan = (0.0, 0.0);
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        self.fullscreen_holdoff = 30;
        if self.fullscreen {
            self.arm_chrome = true;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
    }

    fn sync_fullscreen(&mut self, ctx: &egui::Context) {
        if self.fullscreen_holdoff > 0 {
            self.fullscreen_holdoff -= 1;
            return;
        }
        if let Some(os_state) = ctx.input(|input| input.viewport().fullscreen) {
            self.fullscreen = os_state;
        }
    }

    fn take_drop(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| {
                    let path = file.path();
                    if path.as_os_str().is_empty() {
                        None
                    } else {
                        Some(path.to_path_buf())
                    }
                })
                .collect()
        });
        if files.is_empty() {
            return;
        }
        let path = files
            .iter()
            .find(|path| gallery::is_image_path(path) || path.is_dir())
            .cloned()
            .unwrap_or_else(|| files[0].clone());
        self.open_path(path, ctx);
    }

    fn ensure_texture(&mut self, ctx: &egui::Context) {
        if self.checker.is_none() {
            self.checker = Some(checker_texture(ctx));
        }
        if self.uploaded_frame == Some(self.frame_index) && self.texture.is_some() {
            return;
        }
        let color = {
            let Some(image) = &self.decoded else {
                self.texture = None;
                self.uploaded_frame = None;
                return;
            };
            let Some(frame) = image.frames.get(self.frame_index) else {
                return;
            };
            egui::ColorImage::from_rgba_unmultiplied(
                [frame.rgba.width() as usize, frame.rgba.height() as usize],
                frame.rgba.as_raw(),
            )
        };
        self.texture = Some(ctx.load_texture("frame", color, TextureOptions::LINEAR));
        self.uploaded_frame = Some(self.frame_index);
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let cmd = Modifiers::COMMAND;
        if consume(ctx, cmd | Modifiers::SHIFT, Key::O) {
            self.open_folder_dialog(ctx);
        } else if consume(ctx, cmd, Key::O) {
            self.open_file_dialog(ctx);
        } else if consume(ctx, cmd, Key::W) || consume(ctx, cmd, Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if consume(ctx, Modifiers::NONE, Key::F1) {
            self.show_help = !self.show_help;
        } else if consume(ctx, Modifiers::NONE, Key::Escape) {
            if self.show_help {
                self.show_help = false;
            } else if self.fullscreen {
                self.toggle_fullscreen(ctx);
            }
        } else if consume(ctx, Modifiers::NONE, Key::F) || consume(ctx, Modifiers::NONE, Key::F11)
        {
            self.toggle_fullscreen(ctx);
        }

        if self.show_help || self.decoded.is_none() && self.gallery.is_none() {
            return;
        }

        if consume_any(ctx, &[Key::Equals, Key::Plus]) {
            self.zoom_by(ZOOM_STEP, None);
        } else if consume_any(ctx, &[Key::Minus]) {
            self.zoom_by(1.0 / ZOOM_STEP, None);
        } else if consume(ctx, Modifiers::NONE, Key::Num0) || consume(ctx, cmd, Key::Num0) {
            self.set_fit();
        } else if consume(ctx, Modifiers::NONE, Key::Num1) {
            self.set_actual_size();
        } else if consume(ctx, Modifiers::SHIFT, Key::R) {
            self.transform(Transform::RotateCcw);
        } else if consume(ctx, Modifiers::NONE, Key::R) {
            self.transform(Transform::RotateCw);
        } else if consume(ctx, Modifiers::NONE, Key::H) {
            self.transform(Transform::FlipHorizontal);
        } else if consume(ctx, Modifiers::NONE, Key::V) {
            self.transform(Transform::FlipVertical);
        } else if consume(ctx, Modifiers::NONE, Key::Home) {
            self.jump(0);
        } else if consume(ctx, Modifiers::NONE, Key::End) {
            let last = self.gallery.as_ref().map(|gallery| gallery.len()).unwrap_or(0);
            if last > 0 {
                self.jump(last - 1);
            }
        } else if consume(ctx, Modifiers::SHIFT, Key::ArrowLeft) {
            self.nudge_pan(-48.0, 0.0);
        } else if consume(ctx, Modifiers::SHIFT, Key::ArrowRight) {
            self.nudge_pan(48.0, 0.0);
        } else if consume(ctx, Modifiers::SHIFT, Key::ArrowUp) {
            self.nudge_pan(0.0, -48.0);
        } else if consume(ctx, Modifiers::SHIFT, Key::ArrowDown) {
            self.nudge_pan(0.0, 48.0);
        } else if is_prev_key(ctx) {
            self.shift(-1);
        } else if is_next_key(ctx) {
            self.shift(1);
        }

        let (back, forward) = ctx.input(|input| {
            (
                input.pointer.button_pressed(PointerButton::Extra1),
                input.pointer.button_pressed(PointerButton::Extra2),
            )
        });
        if back {
            self.shift(-1);
        } else if forward {
            self.shift(1);
        }
    }

    fn nudge_pan(&mut self, x: f32, y: f32) {
        if self.decoded.is_none() {
            return;
        }
        self.zoom_mode = ZoomMode::Manual;
        self.pan.0 += x;
        self.pan.1 += y;
        self.reclamp();
    }

    fn chrome_visible(&mut self, ctx: &egui::Context, window: Rect) -> bool {
        let pointer = ctx.input(|input| input.pointer.hover_pos());
        let moved = self
            .last_pointer
            .zip(pointer)
            .is_some_and(|(prev, now)| (now - prev).length() > 0.5);
        self.last_pointer = pointer;
        if !self.fullscreen {
            return true;
        }
        let now = ctx.input(|input| input.time);
        if self.arm_chrome {
            self.chrome_until = now + 2.0;
            self.arm_chrome = false;
        }
        let near_edge = pointer.is_some_and(|pos| {
            pos.y <= window.top() + 72.0 || pos.y >= window.bottom() - 40.0
        });
        if moved || near_edge || ctx.input(|input| input.pointer.any_down()) || self.show_help {
            self.chrome_until = self.chrome_until.max(now + 1.5);
        }
        if now < self.chrome_until {
            let wait = (self.chrome_until - now).clamp(0.05, 2.0);
            ctx.request_repaint_after(Duration::from_secs_f64(wait));
            true
        } else {
            false
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let has_image = self.decoded.is_some();
        let can_nav = self.gallery.as_ref().is_some_and(|gallery| gallery.len() > 1);
        let fit_active = self.zoom_mode == ZoomMode::Fit && has_image;
        let actual_active =
            has_image && self.zoom_mode == ZoomMode::Manual && (self.zoom - 1.0).abs() < 0.02;
        let cmd = command_glyph();

        egui::Panel::top("toolbar")
            .resizable(false)
            .show_separator_line(false)
            .frame(theme::toolbar_frame())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if crate::icons::tool_button(
                        ui,
                        &format!("Open image    {cmd}O\nOpen folder    {cmd}⇧O"),
                        true,
                        false,
                        crate::icons::folder,
                    ) {
                        let ctx = ui.ctx().clone();
                        if ui.input(|input| input.modifiers.shift) {
                            self.open_folder_dialog(&ctx);
                        } else {
                            self.open_file_dialog(&ctx);
                        }
                    }
                    toolbar_sep(ui);
                    if crate::icons::tool_button(
                        ui,
                        "Previous image    Left",
                        can_nav,
                        false,
                        crate::icons::chevron_left,
                    ) {
                        self.shift(-1);
                    }
                    if crate::icons::tool_button(
                        ui,
                        "Next image    Right",
                        can_nav,
                        false,
                        crate::icons::chevron_right,
                    ) {
                        self.shift(1);
                    }
                    toolbar_sep(ui);
                    if crate::icons::tool_button(
                        ui,
                        "Zoom out    −",
                        has_image,
                        false,
                        crate::icons::zoom_out,
                    ) {
                        self.zoom_by(1.0 / ZOOM_STEP, None);
                    }
                    self.zoom_menu(ui, has_image);
                    if crate::icons::tool_button(
                        ui,
                        "Zoom in    +",
                        has_image,
                        false,
                        crate::icons::zoom_in,
                    ) {
                        self.zoom_by(ZOOM_STEP, None);
                    }
                    toolbar_sep(ui);
                    if crate::icons::tool_button(ui, "Fit window    0", has_image, fit_active, crate::icons::fit)
                    {
                        self.set_fit();
                    }
                    if crate::icons::text_button(ui, "1:1", "Actual size    1", has_image, actual_active)
                    {
                        self.set_actual_size();
                    }
                    toolbar_sep(ui);
                    if crate::icons::tool_button(
                        ui,
                        "Rotate clockwise    R",
                        has_image,
                        false,
                        crate::icons::rotate_cw,
                    ) {
                        self.transform(Transform::RotateCw);
                    }
                    let expanded = self.fullscreen;
                    if crate::icons::tool_button(
                        ui,
                        "Fullscreen    F",
                        true,
                        expanded,
                        |painter, rect, color| crate::icons::fullscreen(painter, rect, color, expanded),
                    ) {
                        let ctx = ui.ctx().clone();
                        self.toggle_fullscreen(&ctx);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if crate::icons::text_button(ui, "?", "Shortcuts    F1", true, self.show_help)
                        {
                            self.show_help = !self.show_help;
                        }
                    });
                });
            });
    }

    fn zoom_menu(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let label = if self.decoded.is_some() {
            format!("{:3.0}%", self.zoom * 100.0)
        } else {
            "  —".to_string()
        };
        ui.add_enabled_ui(enabled, |ui| {
            ui.menu_button(RichText::new(label).monospace().size(13.0), |ui| {
                ui.set_min_width(160.0);
                if ui.button("Fit to window").clicked() {
                    self.set_fit();
                }
                ui.separator();
                for (name, zoom) in [
                    ("25%", 0.25),
                    ("50%", 0.5),
                    ("100%", 1.0),
                    ("200%", 2.0),
                    ("400%", 4.0),
                    ("800%", 8.0),
                ] {
                    if ui.button(name).clicked() {
                        let old = self.zoom;
                        self.set_zoom_absolute(old, zoom, None);
                    }
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status")
            .resizable(false)
            .show_separator_line(false)
            .frame(theme::status_frame())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let name = if self.loading {
                        format!("Loading {}…", self.loading_name)
                    } else {
                        self.current_name().unwrap_or_else(|| "No image".to_string())
                    };
                    let right_width = 460.0;
                    let left_width = (ui.available_width() - right_width).max(80.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_width, ui.available_height()),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(name).color(theme::FG)).truncate(),
                            );
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        status_text(ui, &self.zoom_label());
                        status_text(ui, &self.index_label());
                        if let Some(image) = &self.decoded {
                            status_text(ui, &loader::format_bytes(image.file_size));
                            let format = if image.animated() {
                                format!("{} · {} frames", image.format, image.frames.len())
                            } else {
                                image.format.clone()
                            };
                            status_text(ui, &format);
                            let mut dims =
                                format!("{} × {}", image.original_width, image.original_height);
                            if image.reduced {
                                dims.push_str("  ·  scaled");
                            }
                            status_text(ui, &dims);
                        }
                    });
                });
            });
    }

    fn zoom_label(&self) -> String {
        if self.decoded.is_none() {
            return "—".to_string();
        }
        format!("{:.0}%", self.zoom * 100.0)
    }

    fn index_label(&self) -> String {
        match &self.gallery {
            Some(gallery) if !gallery.is_empty() => {
                format!("{} / {}", gallery.index + 1, gallery.len())
            }
            _ => "—".to_string(),
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(theme::canvas_frame())
            .show(ui, |ui| {
                let rect = ui.max_rect();
                self.last_canvas = rect;
                self.ppp = ui.ctx().pixels_per_point();
                if self.zoom_mode == ZoomMode::Fit {
                    self.apply_fit(rect);
                }
                let response =
                    ui.interact(rect, ui.scope_id().with("canvas"), Sense::click_and_drag());
                self.paint_canvas(ui, rect);
                self.handle_canvas_input(ui, rect, &response);
            });
    }

    fn paint_canvas(&mut self, ui: &mut egui::Ui, rect: Rect) {
        self.ensure_texture(ui.ctx());
        let painter = ui.painter().with_clip_rect(rect);
        if let Some(image_rect) = self.image_rect(rect) {
            if let Some(checker) = &self.checker {
                let scale = 16.0;
                let uv = Rect::from_min_max(
                    Pos2::ZERO,
                    Pos2::new(image_rect.width() / scale, image_rect.height() / scale),
                );
                painter.image(checker.id(), image_rect, uv, Color32::WHITE);
            }
            if let Some(texture) = &self.texture {
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                painter.image(texture.id(), image_rect, uv, Color32::WHITE);
            }
        } else if self.loading {
            centered_message(
                ui,
                rect,
                &format!("Loading {}…", self.loading_name),
                "Decoding the image",
                theme::FG,
            );
        } else if let Some(err) = &self.error {
            centered_message(ui, rect, "Could not open this image", err, theme::ERROR);
        } else {
            self.paint_empty(ui, rect);
        }

        let dropping = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        if dropping {
            painter.rect_filled(
                rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(53, 132, 228, 36),
            );
            painter.rect_stroke(
                rect.shrink(10.0),
                CornerRadius::same(12),
                Stroke::new(2.0, theme::ACCENT),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop to open",
                egui::FontId::proportional(22.0),
                theme::FG,
            );
        }
    }

    fn paint_empty(&self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter();
        let mark = Rect::from_center_size(rect.center() - Vec2::new(0.0, 108.0), Vec2::new(78.0, 60.0));
        painter.rect_stroke(
            mark,
            CornerRadius::same(8),
            Stroke::new(1.6, theme::MUTED),
            egui::StrokeKind::Inside,
        );
        painter.circle_filled(mark.left_top() + Vec2::new(18.0, 16.0), 5.0, theme::MUTED);
        let base_y = mark.bottom() - 12.0;
        painter.add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(mark.left() + 12.0, base_y),
                Pos2::new(mark.center().x - 2.0, mark.center().y + 2.0),
                Pos2::new(mark.right() - 14.0, base_y),
            ],
            theme::MUTED,
            Stroke::NONE,
        ));

        overlay_ui(ui, rect, "empty", |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((rect.height() * 0.5 - 20.0).max(0.0));
                ui.label(RichText::new("Drop an image here").size(22.0).color(theme::FG));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "or press {}O to open a file",
                        command_glyph()
                    ))
                    .color(theme::MUTED),
                );
                ui.add_space(18.0);
                ui.label(
                    RichText::new("PNG, JPEG, GIF, WebP, AVIF, TIFF, BMP, QOI, OpenEXR, HDR, and more")
                        .size(12.0)
                        .color(theme::DISABLED),
                );
                ui.add_space(10.0);
                ui.label(RichText::new("Press F1 for keyboard shortcuts").color(theme::MUTED));
            });
        });
    }

    fn handle_canvas_input(&mut self, ui: &mut egui::Ui, rect: Rect, response: &egui::Response) {
        if response.double_clicked() && self.decoded.is_some() {
            if self.zoom_mode == ZoomMode::Fit {
                self.set_actual_size();
            } else {
                self.set_fit();
            }
        }

        if response.dragged() && self.decoded.is_some() {
            let delta = response.drag_delta();
            if delta != Vec2::ZERO {
                self.zoom_mode = ZoomMode::Manual;
                self.pan.0 += delta.x;
                self.pan.1 += delta.y;
                self.reclamp();
            }
        }

        let can_pan = self.image_rect(rect).is_some_and(|image_rect| {
            image_rect.width() > rect.width() + 1.0 || image_rect.height() > rect.height() + 1.0
        });
        if response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if can_pan {
            response.clone().on_hover_cursor(CursorIcon::Grab);
        }

        if !response.hovered() || self.decoded.is_none() {
            return;
        }

        let pinch = ui.input(|input| input.zoom_delta());
        let scroll = ui.input(|input| input.smooth_scroll_delta);
        let zoom_mod = ui.input(|input| input.modifiers.command || input.modifiers.ctrl);
        let pointer = ui.input(|input| input.pointer.hover_pos());
        if (pinch - 1.0).abs() > 0.001 {
            self.zoom_by(pinch, pointer);
        } else if scroll != Vec2::ZERO && zoom_mod {
            let factor = (scroll.y * 0.0022).exp();
            self.zoom_by(factor, pointer);
        } else if scroll != Vec2::ZERO {
            self.scroll_pan_or_nav(scroll, rect);
        }
    }

    fn scroll_pan_or_nav(&mut self, delta: Vec2, view: Rect) {
        let Some((width, height)) = self.display_pixels() else {
            return;
        };
        let (disp_w, disp_h) = view_math::display_size(width, height, self.zoom, self.ppp);
        let (max_x, max_y) = (
            ((disp_w - view.width()) * 0.5).max(0.0),
            ((disp_h - view.height()) * 0.5).max(0.0),
        );
        if max_x == 0.0 && max_y == 0.0 {
            self.nav_scroll += delta.y;
            self.apply_nav_scroll();
            return;
        }

        let before = self.pan;
        self.zoom_mode = ZoomMode::Manual;
        self.pan.0 += delta.x;
        self.pan.1 += delta.y;
        self.pan = view_math::clamp_pan(self.pan.0, self.pan.1, disp_w, disp_h, view.width(), view.height());
        let leftover_y = delta.y - (self.pan.1 - before.1);
        if leftover_y.abs() > 0.5 {
            self.nav_scroll += leftover_y;
            self.apply_nav_scroll();
        }
    }

    fn apply_nav_scroll(&mut self) {
        let mut delta = 0isize;
        let mut steps = 0;
        while self.nav_scroll >= NAV_SCROLL_STEP && steps < 3 {
            self.nav_scroll -= NAV_SCROLL_STEP;
            delta -= 1;
            steps += 1;
        }
        while self.nav_scroll <= -NAV_SCROLL_STEP && steps < 3 {
            self.nav_scroll += NAV_SCROLL_STEP;
            delta += 1;
            steps += 1;
        }
        if delta != 0 {
            self.shift(delta);
        }
    }

    fn help_overlay(&mut self, ctx: &egui::Context) {
        if !self.show_help {
            return;
        }
        let screen = ctx.viewport_rect();
        egui::Area::new(Id::unique("help-dim"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::ZERO)
            .show(ctx, |ui| {
                ui.painter().rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 150),
                );
            });

        let mut close = false;
        egui::Area::new(Id::unique("help-card"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(36, 36, 38))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(78, 78, 78)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(20, 16))
                    .show(ui, |ui| {
                        ui.set_min_width(420.0);
                        ui.label(RichText::new("Shortcuts").strong().size(18.0).color(theme::FG));
                        ui.add_space(10.0);
                        egui::Grid::new("help-grid")
                            .spacing(Vec2::new(24.0, 7.0))
                            .show(ui, |ui| {
                                for (keys, action) in shortcut_rows() {
                                    ui.label(RichText::new(keys).monospace().color(theme::FG));
                                    ui.label(RichText::new(action).color(theme::MUTED));
                                    ui.end_row();
                                }
                            });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                            ui.label(RichText::new("Esc").color(theme::MUTED).monospace());
                        });
                    });
            });
        if close {
            self.show_help = false;
        }
    }
}

impl eframe::App for ViewerApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        #[cfg(target_os = "macos")]
        self.apply_mac(ctx);
        self.tick_animation(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        theme::apply(ui.ctx());
        let ctx = ui.ctx().clone();
        self.ppp = ctx.pixels_per_point();
        self.sync_fullscreen(&ctx);
        self.take_drop(&ctx);
        self.handle_keys(&ctx);
        if self.zoom_mode == ZoomMode::Fit {
            self.apply_fit(self.last_canvas);
        }
        self.push_title(&ctx);
        if self.loading {
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        let window = ui.max_rect();
        let show_chrome = self.chrome_visible(&ctx, window);
        if show_chrome {
            self.toolbar(ui);
            self.status_bar(ui);
        }
        self.canvas(ui);
        self.help_overlay(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::CANVAS.to_normalized_gamma_f32()
    }
}

fn decode_loop(jobs: Receiver<Job>, results: Sender<LoadMsg>, ctx: egui::Context) {
    while let Ok(job) = jobs.recv() {
        let mut latest = job;
        while let Ok(newer) = jobs.try_recv() {
            latest = newer;
        }
        let result = loader::load_path(&latest.path);
        if results
            .send(LoadMsg {
                id: latest.id,
                result,
            })
            .is_err()
        {
            break;
        }
        ctx.request_repaint();
    }
}

fn file_dialog(title: &str, directory: Option<PathBuf>) -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Images", gallery::IMAGE_EXTENSIONS)
        .add_filter("All files", &["*"]);
    if let Some(directory) = directory {
        dialog = dialog.set_directory(directory);
    }
    dialog
}

fn checker_texture(ctx: &egui::Context) -> TextureHandle {
    let size = 32;
    let mut pixels = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let light = ((x / 16) + (y / 16)) % 2 == 1;
            let value = if light { 48 } else { 30 };
            let index = (y * size + x) * 4;
            pixels[index] = value;
            pixels[index + 1] = value;
            pixels[index + 2] = value;
            pixels[index + 3] = 255;
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([size, size], &pixels);
    ctx.load_texture("checkerboard", image, TextureOptions::NEAREST_REPEAT)
}

fn toolbar_sep(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
    let line = Rect::from_center_size(rect.center(), Vec2::new(1.0, 18.0));
    ui.painter()
        .rect_filled(line, CornerRadius::ZERO, theme::SEPARATOR);
    ui.add_space(6.0);
}

fn status_text(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::MUTED).size(12.5));
}

fn overlay_ui(ui: &mut egui::Ui, rect: Rect, salt: &str, add: impl FnOnce(&mut egui::Ui)) {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(salt));
    add(&mut child);
}

fn centered_message(ui: &mut egui::Ui, rect: Rect, title: &str, body: &str, title_color: Color32) {
    overlay_ui(ui, rect, "message", |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space((rect.height() * 0.40).max(0.0));
            ui.label(RichText::new(title).size(22.0).color(title_color));
            ui.add_space(8.0);
            ui.label(RichText::new(body).color(theme::MUTED));
        });
    });
}

fn consume(ctx: &egui::Context, modifiers: Modifiers, key: Key) -> bool {
    ctx.input_mut(|input| input.consume_key(modifiers, key))
}

fn consume_any(ctx: &egui::Context, keys: &[Key]) -> bool {
    let patterns = [
        Modifiers::NONE,
        Modifiers::SHIFT,
        Modifiers::COMMAND,
        Modifiers::COMMAND | Modifiers::SHIFT,
        Modifiers::CTRL,
    ];
    keys.iter().any(|key| {
        patterns
            .into_iter()
            .any(|modifiers| consume(ctx, modifiers, *key))
    })
}

fn is_prev_key(ctx: &egui::Context) -> bool {
    consume(ctx, Modifiers::NONE, Key::ArrowLeft)
        || consume(ctx, Modifiers::NONE, Key::ArrowUp)
        || consume(ctx, Modifiers::NONE, Key::Backspace)
        || consume(ctx, Modifiers::NONE, Key::PageUp)
}

fn is_next_key(ctx: &egui::Context) -> bool {
    consume(ctx, Modifiers::NONE, Key::ArrowRight)
        || consume(ctx, Modifiers::NONE, Key::ArrowDown)
        || consume(ctx, Modifiers::NONE, Key::Space)
        || consume(ctx, Modifiers::NONE, Key::PageDown)
}

fn command_glyph() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl+"
    }
}

fn shortcut_rows() -> Vec<(String, &'static str)> {
    let cmd = command_glyph();
    vec![
        (format!("{cmd}O"), "Open a file"),
        (format!("{cmd}⇧O"), "Open a folder"),
        ("←  →   or scroll".to_string(), "Previous and next image"),
        ("Scroll, when zoomed in".to_string(), "Pan, then move to the next image"),
        (format!("{cmd}scroll  ·  pinch"), "Zoom toward the cursor"),
        (format!("+  −    ·    {cmd}+  {cmd}−"), "Zoom in and out"),
        (format!("0    ·    {cmd}9"), "Fit the window"),
        (format!("1    ·    {cmd}0"), "Actual size"),
        ("Double-click".to_string(), "Toggle fit and actual size"),
        ("Drag".to_string(), "Pan"),
        ("Shift+arrows".to_string(), "Pan"),
        ("R  ·  Shift+R".to_string(), "Rotate clockwise and back"),
        ("H  ·  V".to_string(), "Flip horizontal and vertical"),
        ("Home  ·  End".to_string(), "First and last image"),
        ("F  ·  F11".to_string(), "Fullscreen"),
        ("Esc".to_string(), "Leave fullscreen, or close this list"),
        ("F1".to_string(), "Show or hide shortcuts"),
    ]
}
