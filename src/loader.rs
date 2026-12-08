//! Decode still images and animated GIFs into RGBA frames.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;

use image::codecs::gif::GifDecoder;
use image::{
    AnimationDecoder, DynamicImage, GenericImageView, ImageDecoder, ImageReader, Rgba, RgbaImage,
};

/// Longest side uploaded to the GPU. Larger files are previewed at this size.
const MAX_TEXTURE_SIDE: u32 = 8192;
const MAX_ANIM_FRAMES: usize = 240;
const MAX_ANIM_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone)]
pub struct FramePx {
    pub rgba: RgbaImage,
    pub delay_ms: u32,
}

pub struct DecodedImage {
    pub frames: Vec<FramePx>,
    /// Buffer size of a frame after orientation and any preview downscale.
    pub width: u32,
    pub height: u32,
    /// Pixel size to report and to use for 100% zoom, after orientation.
    pub original_width: u32,
    pub original_height: u32,
    pub format: String,
    pub file_size: u64,
    pub reduced: bool,
}

impl DecodedImage {
    pub fn animated(&self) -> bool {
        self.frames.len() > 1
    }
}

pub fn load_path(path: &Path) -> Result<DecodedImage, String> {
    let file_size = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let reader = ImageReader::open(path)
        .map_err(|err| format!("Cannot open {}: {err}", path.display()))?
        .with_guessed_format()
        .map_err(|err| format!("Cannot read {}: {err}", path.display()))?;
    let format = reader.format();
    let format_name = format_label(format);

    if format == Some(image::ImageFormat::Gif) {
        return load_gif(path, format_name, file_size);
    }

    let mut limits = image::Limits::default();
    limits.max_image_width = Some(32_768);
    limits.max_image_height = Some(32_768);
    limits.max_alloc = Some(768 * 1024 * 1024);

    let mut decoder = reader
        .into_decoder()
        .map_err(|err| format!("Cannot decode {}: {err}", path.display()))?;
    decoder
        .set_limits(limits)
        .map_err(|err| format!("Cannot decode {}: {err}", path.display()))?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|err| format!("Cannot decode {}: {err}", path.display()))?;
    image.apply_orientation(orientation);

    let (original_width, original_height) = image.dimensions();
    let (rgba, reduced) = downscale(image);
    let (width, height) = rgba.dimensions();
    Ok(DecodedImage {
        frames: vec![FramePx {
            rgba,
            delay_ms: 0,
        }],
        width,
        height,
        original_width,
        original_height,
        format: format_name,
        file_size,
        reduced,
    })
}

fn load_gif(path: &Path, format_name: String, file_size: u64) -> Result<DecodedImage, String> {
    let file = File::open(path).map_err(|err| format!("Cannot open {}: {err}", path.display()))?;
    let decoder = GifDecoder::new(BufReader::new(file))
        .map_err(|err| format!("Cannot decode {}: {err}", path.display()))?;
    let (canvas_w, canvas_h) = decoder.dimensions();
    if canvas_w == 0 || canvas_h == 0 {
        return Err(format!("GIF {} has no pixels", path.display()));
    }
    if canvas_w > 16_384 || canvas_h > 16_384 {
        return Err(format!(
            "GIF is too large ({canvas_w}×{canvas_h})"
        ));
    }

    let mut frames = Vec::new();
    let mut bytes = 0usize;
    for frame in decoder.into_frames() {
        let frame = frame.map_err(|err| format!("Cannot decode {}: {err}", path.display()))?;
        let delay_ms = frame_delay_ms(frame.delay().numer_denom_ms());
        let buffer = frame.into_buffer();
        bytes = bytes.saturating_add(buffer.as_raw().len());
        frames.push(FramePx {
            rgba: buffer,
            delay_ms,
        });
        if frames.len() >= MAX_ANIM_FRAMES || bytes >= MAX_ANIM_BYTES {
            break;
        }
    }
    if frames.is_empty() {
        return Err(format!("GIF {} has no frames", path.display()));
    }

    // `image`'s GIF decoder already composites frames onto the canvas.
    // Normalize every frame to the canvas size, then downscale once.
    let mut normalized = Vec::with_capacity(frames.len());
    for frame in frames {
        let rgba = if frame.rgba.width() == canvas_w && frame.rgba.height() == canvas_h {
            frame.rgba
        } else {
            place_on_canvas(canvas_w, canvas_h, &frame.rgba)
        };
        normalized.push(FramePx {
            rgba,
            delay_ms: frame.delay_ms,
        });
    }

    let reduced = canvas_w.max(canvas_h) > MAX_TEXTURE_SIDE;
    if reduced {
        for frame in &mut normalized {
            let image = DynamicImage::ImageRgba8(std::mem::replace(
                &mut frame.rgba,
                RgbaImage::new(1, 1),
            ));
            frame.rgba = downscale(image).0;
        }
    }
    let (width, height) = normalized[0].rgba.dimensions();
    Ok(DecodedImage {
        frames: normalized,
        width,
        height,
        original_width: canvas_w,
        original_height: canvas_h,
        format: format_name,
        file_size,
        reduced,
    })
}

fn place_on_canvas(width: u32, height: u32, frame: &RgbaImage) -> RgbaImage {
    let mut canvas = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));
    let copy_w = frame.width().min(width);
    let copy_h = frame.height().min(height);
    for y in 0..copy_h {
        for x in 0..copy_w {
            canvas.put_pixel(x, y, *frame.get_pixel(x, y));
        }
    }
    canvas
}

fn frame_delay_ms(numer_denom_ms: (u32, u32)) -> u32 {
    let (numer, denom) = numer_denom_ms;
    if numer == 0 || denom == 0 {
        return 100;
    }
    let ms = numer as u64 / denom as u64;
    if ms == 0 {
        100
    } else {
        ms.min(10_000) as u32
    }
}

fn downscale(image: DynamicImage) -> (RgbaImage, bool) {
    let (width, height) = image.dimensions();
    let max_side = width.max(height);
    if max_side <= MAX_TEXTURE_SIDE {
        return (image.into_rgba8(), false);
    }
    let scale = MAX_TEXTURE_SIDE as f32 / max_side as f32;
    let target_w = ((width as f32) * scale).round().max(1.0) as u32;
    let target_h = ((height as f32) * scale).round().max(1.0) as u32;
    let resized = image.resize(target_w, target_h, image::imageops::FilterType::Triangle);
    (resized.into_rgba8(), true)
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value >= 10.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn format_label(format: Option<image::ImageFormat>) -> String {
    let Some(format) = format else {
        return "Image".to_string();
    };
    match format {
        image::ImageFormat::Png => "PNG",
        image::ImageFormat::Jpeg => "JPEG",
        image::ImageFormat::Gif => "GIF",
        image::ImageFormat::WebP => "WebP",
        image::ImageFormat::Tiff => "TIFF",
        image::ImageFormat::Tga => "TGA",
        image::ImageFormat::Bmp => "BMP",
        image::ImageFormat::Ico => "ICO",
        image::ImageFormat::Hdr => "HDR",
        image::ImageFormat::OpenExr => "OpenEXR",
        image::ImageFormat::Pnm => "PNM",
        image::ImageFormat::Qoi => "QOI",
        image::ImageFormat::Farbfeld => "Farbfeld",
        image::ImageFormat::Avif => "AVIF",
        image::ImageFormat::Dds => "DDS",
        other => return format!("{other:?}").to_uppercase(),
    }
    .to_string()
}

/// Rotate or flip every frame. `swap_axes` is set for quarter turns.
pub fn transform_frames(image: &mut DecodedImage, kind: Transform) {
    let swap_axes = matches!(kind, Transform::RotateCw | Transform::RotateCcw);
    for frame in &mut image.frames {
        let source = DynamicImage::ImageRgba8(std::mem::replace(
            &mut frame.rgba,
            RgbaImage::new(1, 1),
        ));
        let turned = match kind {
            Transform::RotateCw => source.rotate90(),
            Transform::RotateCcw => source.rotate270(),
            Transform::FlipHorizontal => source.fliph(),
            Transform::FlipVertical => source.flipv(),
        };
        frame.rgba = turned.into_rgba8();
    }
    if let Some(first) = image.frames.first() {
        image.width = first.rgba.width();
        image.height = first.rgba.height();
    }
    if swap_axes {
        std::mem::swap(&mut image.original_width, &mut image.original_height);
    }
}

#[derive(Clone, Copy)]
pub enum Transform {
    RotateCw,
    RotateCcw,
    FlipHorizontal,
    FlipVertical,
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageFormat;
    use std::io::Write;

    fn temp_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("imgviewer-load-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn roundtrip_png_keeps_pixels_and_alpha() {
        let path = temp_path("pixel.png");
        let mut image = RgbaImage::new(2, 1);
        image.put_pixel(0, 0, Rgba([10, 20, 30, 255]));
        image.put_pixel(1, 0, Rgba([1, 2, 3, 128]));
        DynamicImage::ImageRgba8(image).save(&path).unwrap();

        let decoded = load_path(&path).unwrap();
        assert_eq!((decoded.original_width, decoded.original_height), (2, 1));
        assert_eq!(decoded.format, "PNG");
        assert!(!decoded.animated());
        assert_eq!(decoded.frames[0].rgba.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(decoded.frames[0].rgba.get_pixel(1, 0).0, [1, 2, 3, 128]);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn roundtrip_jpeg_bmp_and_qoi() {
        let rgb = image::RgbImage::from_pixel(3, 2, image::Rgb([40, 80, 120]));
        let jpeg = temp_path("photo.jpg");
        DynamicImage::ImageRgb8(rgb.clone())
            .save_with_format(&jpeg, ImageFormat::Jpeg)
            .unwrap();
        let decoded = load_path(&jpeg).unwrap();
        assert_eq!(decoded.format, "JPEG");
        assert_eq!((decoded.width, decoded.height), (3, 2));
        let pixel = decoded.frames[0].rgba.get_pixel(1, 1).0;
        assert!((pixel[0] as i16 - 40).abs() < 8, "{pixel:?}");
        assert!((pixel[1] as i16 - 80).abs() < 8, "{pixel:?}");
        assert!((pixel[2] as i16 - 120).abs() < 8, "{pixel:?}");

        let bmp = temp_path("plain.bmp");
        DynamicImage::ImageRgb8(rgb.clone())
            .save_with_format(&bmp, ImageFormat::Bmp)
            .unwrap();
        assert_eq!(load_path(&bmp).unwrap().format, "BMP");

        let qoi = temp_path("plain.qoi");
        DynamicImage::ImageRgb8(rgb)
            .save_with_format(&qoi, ImageFormat::Qoi)
            .unwrap();
        let decoded = load_path(&qoi).unwrap();
        assert_eq!(decoded.format, "QOI");
        assert_eq!(decoded.frames[0].rgba.get_pixel(0, 0).0, [40, 80, 120, 255]);

        let _ = fs::remove_file(&jpeg);
        let _ = fs::remove_file(&bmp);
        let _ = fs::remove_file(&qoi);
    }

    #[test]
    fn loads_handwritten_ppm() {
        let path = temp_path("tiny.ppm");
        let mut file = fs::File::create(&path).unwrap();
        write!(
            file,
            "P3\n2 1\n255\n255 0 0  0 0 255\n"
        )
        .unwrap();
        let decoded = load_path(&path).unwrap();
        assert_eq!(decoded.format, "PNM");
        assert_eq!(decoded.frames[0].rgba.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(decoded.frames[0].rgba.get_pixel(1, 0).0, [0, 0, 255, 255]);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn loads_animated_gif_frames() {
        let path = temp_path("anim.gif");
        let mut bytes = Vec::new();
        {
            let mut encoder = gif::Encoder::new(&mut bytes, 2, 1, &[]).unwrap();
            encoder.set_repeat(gif::Repeat::Infinite).unwrap();
            let mut red = [255, 0, 0, 255, 255, 0, 0, 255];
            let mut frame = gif::Frame::from_rgba(2, 1, &mut red);
            frame.delay = 10;
            encoder.write_frame(&frame).unwrap();
            let mut blue = [0, 0, 255, 255, 0, 0, 255, 255];
            let mut frame = gif::Frame::from_rgba(2, 1, &mut blue);
            frame.delay = 10;
            encoder.write_frame(&frame).unwrap();
        }
        fs::write(&path, bytes).unwrap();

        let decoded = load_path(&path).unwrap();
        assert_eq!(decoded.format, "GIF");
        assert!(decoded.animated(), "frames: {}", decoded.frames.len());
        assert_eq!((decoded.original_width, decoded.original_height), (2, 1));
        assert!(decoded.frames[0].delay_ms >= 50);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn rotate_swaps_axes_and_moves_the_corner() {
        let mut image = RgbaImage::new(2, 1);
        image.put_pixel(0, 0, Rgba([9, 0, 0, 255]));
        image.put_pixel(1, 0, Rgba([8, 0, 0, 255]));
        let mut decoded = DecodedImage {
            frames: vec![FramePx {
                rgba: image,
                delay_ms: 0,
            }],
            width: 2,
            height: 1,
            original_width: 2,
            original_height: 1,
            format: "PNG".to_string(),
            file_size: 0,
            reduced: false,
        };
        transform_frames(&mut decoded, Transform::RotateCw);
        assert_eq!((decoded.original_width, decoded.original_height), (1, 2));
        assert_eq!(decoded.frames[0].rgba.get_pixel(0, 0).0[0], 9);
        assert_eq!(decoded.frames[0].rgba.get_pixel(0, 1).0[0], 8);
    }

    #[test]
    fn jpeg_extensions_round_trip_through_the_decoder() {
        for name in ["ext.jpg", "ext.jpeg", "ext.jpe", "ext.JFIF"] {
            let path = temp_path(name);
            let rgb = image::RgbImage::from_pixel(4, 3, image::Rgb([12, 80, 200]));
            DynamicImage::ImageRgb8(rgb)
                .save_with_format(&path, ImageFormat::Jpeg)
                .unwrap();
            assert!(
                crate::gallery::is_image_path(&path),
                "{name} should be offered as an image"
            );
            let decoded = load_path(&path).unwrap_or_else(|err| panic!("{name}: {err}"));
            assert_eq!(decoded.format, "JPEG", "{name}");
            assert_eq!((decoded.original_width, decoded.original_height), (4, 3));
            assert_eq!(decoded.frames.len(), 1);
            let pixel = decoded.frames[0].rgba.get_pixel(1, 1).0;
            assert_eq!(pixel[3], 255, "{name} {pixel:?}");
            assert!((pixel[0] as i16 - 12).abs() < 12, "{name} {pixel:?}");
            assert!((pixel[1] as i16 - 80).abs() < 12, "{name} {pixel:?}");
            assert!((pixel[2] as i16 - 200).abs() < 12, "{name} {pixel:?}");
            let _ = fs::remove_file(&path);
        }
    }

    /// Decode real JPEGs from ~/Pictures (or IMGVIEWER_JPEG_DIR).
    /// Skips when that folder is missing or has no JPEGs, unless the
    /// directory was requested explicitly.
    #[test]
    fn decodes_jpegs_from_home_pictures() {
        let explicit = std::env::var_os("IMGVIEWER_JPEG_DIR").map(std::path::PathBuf::from);
        let root = explicit.clone().or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join("Pictures"))
        });
        let Some(root) = root else {
            return;
        };
        if !root.is_dir() {
            assert!(
                explicit.is_none(),
                "JPEG dir does not exist: {}",
                root.display()
            );
            return;
        }

        let mut paths = Vec::new();
        collect_jpegs(&root, &mut paths, 0);
        paths.sort();
        if paths.is_empty() {
            assert!(explicit.is_none(), "no JPEG files under {}", root.display());
            return;
        }

        for path in &paths {
            assert!(
                crate::gallery::is_image_path(path),
                "gallery skipped {}",
                path.display()
            );
            let gallery = crate::gallery::from_path(path)
                .unwrap_or_else(|err| panic!("gallery {}: {err}", path.display()));
            assert!(
                gallery.paths.iter().any(|candidate| candidate == path),
                "opened gallery does not include {}",
                path.display()
            );
            let decoded = load_path(path)
                .unwrap_or_else(|err| panic!("failed to decode {}: {err}", path.display()));
            assert_eq!(decoded.format, "JPEG", "{}", path.display());
            assert_eq!(decoded.frames.len(), 1, "{}", path.display());
            assert!(decoded.original_width > 0 && decoded.original_height > 0);
            let frame = &decoded.frames[0].rgba;
            assert_eq!(frame.dimensions(), (decoded.width, decoded.height));
            let sample = frame.get_pixel(frame.width() / 2, frame.height() / 2).0;
            assert_eq!(sample[3], 255, "jpeg alpha {}", path.display());
            let corner = frame.get_pixel(0, 0).0;
            assert!(
                frame.pixels().any(|px| px.0 != corner),
                "decoded a flat image: {}",
                path.display()
            );

            if let Some((width, height)) = system_oriented_size(path) {
                assert_eq!(
                    (decoded.original_width, decoded.original_height),
                    (width, height),
                    "size mismatch for {}",
                    path.display()
                );
            }
        }
    }

    fn collect_jpegs(dir: &Path, out: &mut Vec<std::path::PathBuf>, depth: u32) {
        if depth > 6 || out.len() >= 40 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if out.len() >= 40 {
                return;
            }
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let path = entry.path();
            if meta.is_dir() {
                collect_jpegs(&path, out, depth + 1);
            } else if meta.is_file() && is_jpeg_ext(&path) {
                out.push(path);
            }
        }
    }

    fn is_jpeg_ext(path: &Path) -> bool {
        path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "jpe" | "jfif"
            )
        })
    }

    /// Pixel size after EXIF orientation, from macOS `sips`. `None` when sips
    /// is unavailable.
    fn system_oriented_size(path: &Path) -> Option<(u32, u32)> {
        let output = std::process::Command::new("sips")
            .args(["-g", "pixelWidth", "-g", "pixelHeight", "-g", "orientation", "--"])
            .arg(path)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut width = None;
        let mut height = None;
        let mut orientation = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("pixelWidth:") {
                width = rest.trim().parse().ok();
            } else if let Some(rest) = line.strip_prefix("pixelHeight:") {
                height = rest.trim().parse().ok();
            } else if let Some(rest) = line.strip_prefix("orientation:") {
                orientation = rest.trim().parse().ok();
            }
        }
        let (mut width, mut height) = (width?, height?);
        // Orientations 5–8 transpose the stored axes.
        if matches!(orientation, Some(5 | 6 | 7 | 8)) {
            std::mem::swap(&mut width, &mut height);
        }
        Some((width, height))
    }

    #[test]
    fn format_bytes_uses_binary_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(12 * 1024), "12 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
    }
}
