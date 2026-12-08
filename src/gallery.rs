//! Folder listing for the image being viewed.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

/// Extensions the viewer offers in the file dialog and treats as a gallery.
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "apng", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "bmp", "dib", "ico", "tiff",
    "tif", "tga", "qoi", "pnm", "pbm", "pgm", "ppm", "pam", "hdr", "exr", "ff", "dds", "avif",
];

#[derive(Clone, Debug)]
pub struct Gallery {
    pub paths: Vec<PathBuf>,
    pub index: usize,
}

impl Gallery {
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    pub fn current(&self) -> Option<&Path> {
        self.paths.get(self.index).map(PathBuf::as_path)
    }

    /// Move by `delta`, wrapping at the ends. Returns whether the index changed.
    pub fn go(&mut self, delta: isize) -> bool {
        let n = self.paths.len() as isize;
        if n <= 1 || delta == 0 {
            return false;
        }
        let next = (self.index as isize + delta).rem_euclid(n) as usize;
        if next == self.index {
            return false;
        }
        self.index = next;
        true
    }
}

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// Build a gallery from an image file or a directory.
///
/// Opening a file selects it and lists every image in its folder.
pub fn from_path(path: &Path) -> Result<Gallery, String> {
    if !path.exists() {
        return Err(format!("No such file: {}", path.display()));
    }
    if path.is_dir() {
        let paths = scan_dir(path)?;
        if paths.is_empty() {
            return Err(format!("No images in {}", path.display()));
        }
        return Ok(Gallery { paths, index: 0 });
    }

    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let mut paths = scan_dir(parent).unwrap_or_default();
    if let Some(index) = paths.iter().position(|candidate| same_file(candidate, path)) {
        return Ok(Gallery { paths, index });
    }

    // Opened explicitly, even if the extension is unusual. Decoding may still fail.
    paths.push(path.to_path_buf());
    paths.sort_by(|a, b| natural_cmp(&file_label(a), &file_label(b)));
    let index = paths
        .iter()
        .position(|candidate| same_file(candidate, path))
        .unwrap_or(0);
    Ok(Gallery { paths, index })
}

fn scan_dir(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(dir).map_err(|err| format!("Cannot read {}: {err}", dir.display()))?;
    let mut paths = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        if is_image_path(&path) {
            paths.push(path);
        }
    }
    paths.sort_by(|a, b| natural_cmp(&file_label(a), &file_label(b)));
    Ok(paths)
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Case-insensitive order that compares digit runs by numeric value.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ordering = natural_cmp_chunks(a, b);
    if ordering != Ordering::Equal {
        return ordering;
    }
    a.to_ascii_lowercase()
        .cmp(&b.to_ascii_lowercase())
        .then_with(|| a.cmp(b))
}

fn natural_cmp_chunks(a: &str, b: &str) -> Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();
    loop {
        let a_digit = a_chars.peek().is_some_and(|c| c.is_ascii_digit());
        let b_digit = b_chars.peek().is_some_and(|c| c.is_ascii_digit());
        if a_digit && b_digit {
            let a_num = take_number(&mut a_chars);
            let b_num = take_number(&mut b_chars);
            let ordering = cmp_number(&a_num, &b_num);
            if ordering != Ordering::Equal {
                return ordering;
            }
            continue;
        }
        match (a_chars.next(), b_chars.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a_ch), Some(b_ch)) => {
                let ordering = a_ch
                    .to_ascii_lowercase()
                    .cmp(&b_ch.to_ascii_lowercase());
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
        }
    }
}

fn take_number(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut digits = String::new();
    while let Some(c) = chars.peek().copied() {
        if !c.is_ascii_digit() {
            break;
        }
        chars.next();
        if c == '0' && digits.is_empty() {
            continue;
        }
        digits.push(c);
    }
    if digits.is_empty() {
        "0".to_string()
    } else {
        digits
    }
}

fn cmp_number(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order_sorts_numbers_and_ignores_case() {
        let mut names = vec!["img10.jpg", "img2.jpg", "IMG1.jpg", "img1.jpg", "notes.txt"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec!["IMG1.jpg", "img1.jpg", "img2.jpg", "img10.jpg", "notes.txt"]
        );
    }

    #[test]
    fn natural_order_handles_large_numbers_and_prefixes() {
        assert_eq!(natural_cmp("a", "a1"), Ordering::Less);
        assert_eq!(natural_cmp("99", "100"), Ordering::Less);
        assert_eq!(natural_cmp("file01.png", "file1.png"), Ordering::Less);
    }

    #[test]
    fn gallery_lists_images_in_natural_order_and_selects_the_opened_file() {
        let dir = std::env::temp_dir().join(format!("imgviewer-gallery-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for name in ["shot10.jpg", "shot2.PNG", "shot1.jpeg", "notes.txt", ".hidden.png"] {
            fs::write(dir.join(name), b"x").unwrap();
        }

        let gallery = from_path(&dir.join("shot10.jpg")).unwrap();
        let names: Vec<_> = gallery
            .paths
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["shot1.jpeg", "shot2.PNG", "shot10.jpg"]);
        assert_eq!(gallery.index, 2);

        let from_dir = from_path(&dir).unwrap();
        assert_eq!(from_dir.index, 0);
        assert_eq!(from_dir.len(), 3);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_directory_is_an_error() {
        let dir = std::env::temp_dir().join(format!("imgviewer-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let err = from_path(&dir).unwrap_err();
        assert!(err.contains("No images"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
}
