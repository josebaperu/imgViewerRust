use std::path::{Path, PathBuf};

/// Formats ImageIO on macOS can open, matched case-insensitively.
pub const EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "bmp", "dib", "tif", "tiff", "heic",
    "heif", "avif", "ico", "jp2", "psd", "dng", "cr2", "nef", "arw", "raf", "orf", "rw2", "icns",
];

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            let lower = ext.to_ascii_lowercase();
            EXTENSIONS.iter().any(|candidate| *candidate == lower)
        })
}

/// Images in `dir`, skipping hidden names, sorted case-insensitively.
pub fn list_images(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut images = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || !path.is_file() || !is_image_path(&path) {
            continue;
        }
        images.push(path);
    }
    images.sort_by(|a, b| {
        let left = a.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let right = b.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        left.cmp(&right)
    });
    images
}

pub fn first_image(dir: &Path) -> Option<PathBuf> {
    list_images(dir).into_iter().next()
}

/// Sibling images of `path`, always including `path` itself when it is a file.
pub fn gallery_for(path: &Path) -> (Vec<PathBuf>, usize) {
    let Some(dir) = path.parent() else {
        return (vec![path.to_path_buf()], 0);
    };
    let mut images = list_images(dir);
    let key = path.to_string_lossy().to_lowercase();
    if let Some(index) = images
        .iter()
        .position(|candidate| candidate.to_string_lossy().to_lowercase() == key)
    {
        return (images, index);
    }
    images.push(path.to_path_buf());
    images.sort_by(|a, b| {
        let left = a.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let right = b.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        left.cmp(&right)
    });
    let index = images
        .iter()
        .position(|candidate| candidate.to_string_lossy().to_lowercase() == key)
        .unwrap_or(0);
    (images, index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_images_in_sorted_order_and_skips_hidden_files() {
        let dir = std::env::temp_dir().join(format!("imgviewer-gallery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.JPG"), b"x").unwrap();
        std::fs::write(dir.join("a.png"), b"x").unwrap();
        std::fs::write(dir.join(".hidden.png"), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();

        let images = list_images(&dir);
        let names: Vec<_> = images
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["a.png", "b.JPG"]);

        let (gallery, index) = gallery_for(&dir.join("b.JPG"));
        assert_eq!(gallery.len(), 2);
        assert_eq!(index, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
