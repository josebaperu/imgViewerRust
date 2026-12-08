//! Native Mac image viewer.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod gallery;
mod icons;
mod loader;
#[cfg(target_os = "macos")]
mod mac_app;
mod theme;
mod view_math;

use std::path::PathBuf;
use std::sync::Arc;

fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    mac_app::prepare();

    let initial = launch_path();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Image Viewer")
            .with_app_id("dev.imgviewer.ImageViewer")
            .with_inner_size([1100.0, 740.0])
            .with_min_inner_size([680.0, 460.0])
            .with_icon(Arc::new(theme::app_icon())),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "Image Viewer",
        options,
        Box::new(move |cc| Ok(Box::new(app::ViewerApp::new(cc, initial)))),
    )
}

/// First real path on the command line. Finder sometimes passes `-psn_…`.
fn launch_path() -> Option<PathBuf> {
    std::env::args_os().skip(1).find_map(|arg| {
        let text = arg.to_string_lossy();
        if text.starts_with('-') {
            None
        } else {
            Some(PathBuf::from(arg))
        }
    })
}
