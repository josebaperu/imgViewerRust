//! Paths macOS asks the app to open (Finder, Open With, `open file.jpg -a ImgViewer`).

use std::ffi::{c_char, CStr};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use eframe::egui;

static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

unsafe extern "C" {
    fn imgviewer_set_open_callback(callback: unsafe extern "C" fn(*const c_char));
    fn imgviewer_install_open_handler();
}

unsafe extern "C" fn on_open(path: *const c_char) {
    if path.is_null() {
        return;
    }
    let text = unsafe { CStr::from_ptr(path) }.to_string_lossy().into_owned();
    if text.is_empty() {
        return;
    }
    if let Ok(mut opened) = OPENED.lock() {
        let path = PathBuf::from(text);
        // Finder can deliver the same file through the delegate and the Apple Event.
        if opened.last() != Some(&path) {
            opened.push(path);
        }
    }
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

pub fn install() {
    unsafe {
        imgviewer_set_open_callback(on_open);
        imgviewer_install_open_handler();
    }
}

pub fn remember_context(ctx: egui::Context) {
    let _ = CONTEXT.set(ctx);
}

pub fn take() -> Vec<PathBuf> {
    OPENED.lock().map(|mut opened| std::mem::take(&mut *opened)).unwrap_or_default()
}
