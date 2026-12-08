//! Decode still images through macOS ImageIO.
//!
//! ImageIO applies EXIF orientation when asked for a transformed thumbnail,
//! and it covers the formats Preview opens, including HEIC, JPEG, PNG, GIF,
//! TIFF, WebP, and camera RAW files the system understands.

use std::ffi::c_void;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// Longest side uploaded to the GPU. Larger photos are scaled down for display.
const MAX_EDGE: i32 = 8192;

#[derive(Clone, Debug)]
pub struct Decoded {
    pub rgba: Vec<u8>,
    /// Buffer width after orientation and any display downscale.
    pub width: u32,
    /// Buffer height after orientation and any display downscale.
    pub height: u32,
    /// Pixel width stored in the file, before display downscale.
    pub file_width: u32,
    /// Pixel height stored in the file, before display downscale.
    pub file_height: u32,
    pub frame_count: usize,
}

struct Released(*mut c_void);

impl Drop for Released {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

pub fn decode_file(path: &Path) -> Result<Decoded, String> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.is_empty() {
        return Err("Empty path".to_owned());
    }
    let url = Released(unsafe {
        CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            0,
        )
    });
    if url.0.is_null() {
        return Err(format!("Could not open {}", path.display()));
    }

    let source = Released(unsafe { CGImageSourceCreateWithURL(url.0, std::ptr::null()) });
    if source.0.is_null() {
        return Err(format!("{} is not an image ImageIO can open", path.display()));
    }

    let frame_count = unsafe { CGImageSourceGetCount(source.0) }.max(1);
    let (file_width, file_height) = file_dimensions(source.0).unwrap_or((0, 0));

    let max_edge = MAX_EDGE;
    let max_number = Released(unsafe {
        CFNumberCreate(
            std::ptr::null(),
            K_CF_NUMBER_SINT32,
            &max_edge as *const i32 as *const c_void,
        )
    });
    if max_number.0.is_null() {
        return Err("Could not build ImageIO options".to_owned());
    }

    let keys = unsafe {
        [
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
            kCGImageSourceThumbnailMaxPixelSize,
        ]
    };
    let values: [*const c_void; 3] = [
        unsafe { kCFBooleanTrue },
        unsafe { kCFBooleanTrue },
        max_number.0.cast(),
    ];
    let options = Released(unsafe {
        CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            3,
            &kCFTypeDictionaryKeyCallBacks as *const u8 as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const u8 as *const c_void,
        )
    });
    if options.0.is_null() {
        return Err("Could not build ImageIO options".to_owned());
    }

    let image = Released(unsafe { CGImageSourceCreateThumbnailAtIndex(source.0, 0, options.0) });
    if image.0.is_null() {
        return Err(format!("Could not decode {}", path.display()));
    }

    let width = unsafe { CGImageGetWidth(image.0) };
    let height = unsafe { CGImageGetHeight(image.0) };
    if width == 0 || height == 0 {
        return Err(format!("{} has no pixels", path.display()));
    }

    let rgba = render_straight_rgba(image.0, width, height)?;
    let (rgba, width, height) = downscale_nearest(rgba, width, height, MAX_EDGE as u32);
    let file_width = if file_width == 0 { width } else { file_width };
    let file_height = if file_height == 0 { height } else { file_height };

    Ok(Decoded {
        rgba,
        width,
        height,
        file_width,
        file_height,
        frame_count,
    })
}

fn file_dimensions(source: *mut c_void) -> Option<(u32, u32)> {
    let props = Released(unsafe { CGImageSourceCopyPropertiesAtIndex(source, 0, std::ptr::null()) });
    if props.0.is_null() {
        return None;
    }
    let width = dict_u32(props.0, unsafe { kCGImagePropertyPixelWidth })?;
    let height = dict_u32(props.0, unsafe { kCGImagePropertyPixelHeight })?;
    Some((width, height))
}

fn dict_u32(dict: *mut c_void, key: *const c_void) -> Option<u32> {
    let value = unsafe { CFDictionaryGetValue(dict, key) };
    if value.is_null() {
        return None;
    }
    let mut number: i64 = 0;
    let ok = unsafe {
        CFNumberGetValue(
            value,
            K_CF_NUMBER_SINT64,
            &mut number as *mut i64 as *mut c_void,
        )
    };
    if ok == 0 || number <= 0 {
        return None;
    }
    u32::try_from(number).ok()
}

fn render_straight_rgba(image: *mut c_void, width: usize, height: usize) -> Result<Vec<u8>, String> {
    let row_bytes = width
        .checked_mul(4)
        .ok_or_else(|| "Image is too large".to_owned())?;
    let space = Released(unsafe { CGColorSpaceCreateWithName(kCGColorSpaceSRGB) });
    let space = if space.0.is_null() {
        Released(unsafe { CGColorSpaceCreateDeviceRGB() })
    } else {
        space
    };
    if space.0.is_null() {
        return Err("Could not create a color space".to_owned());
    }

    // Premultiplied last + 32-bit big endian is the RGBA layout Quartz accepts.
    let bitmap_info = K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST | K_CG_BITMAP_BYTE_ORDER_32_BIG;
    let context = Released(unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            width,
            height,
            8,
            row_bytes,
            space.0,
            bitmap_info,
        )
    });
    if context.0.is_null() {
        return Err("Could not allocate a bitmap".to_owned());
    }

    let rect = CGRect {
        origin: CGPoint { x: 0.0, y: 0.0 },
        size: CGSize {
            width: width as f64,
            height: height as f64,
        },
    };
    unsafe {
        // Drawing into this bitmap context already stores row 0 at the top.
        // A y-flip here turns the image upside down (covered by the decode test).
        CGContextSetInterpolationQuality(context.0, K_CG_INTERPOLATION_HIGH);
        CGContextClearRect(context.0, rect);
        CGContextDrawImage(context.0, rect, image);
    }

    let stride = unsafe { CGBitmapContextGetBytesPerRow(context.0) };
    let data = unsafe { CGBitmapContextGetData(context.0) };
    if data.is_null() || stride < row_bytes {
        return Err("Could not read decoded pixels".to_owned());
    }
    let bytes = unsafe { std::slice::from_raw_parts(data, stride.saturating_mul(height)) };
    Ok(unpremultiply(bytes, width, height, stride))
}

fn unpremultiply(data: &[u8], width: usize, height: usize, stride: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        let row = &data[y * stride..y * stride + width * 4];
        for px in row.chunks_exact(4) {
            let alpha = px[3];
            if alpha == 0 || alpha == 255 {
                out.extend_from_slice(px);
            } else {
                let alpha = u16::from(alpha);
                out.push(((u16::from(px[0]) * 255) / alpha).min(255) as u8);
                out.push(((u16::from(px[1]) * 255) / alpha).min(255) as u8);
                out.push(((u16::from(px[2]) * 255) / alpha).min(255) as u8);
                out.push(px[3]);
            }
        }
    }
    out
}

fn downscale_nearest(rgba: Vec<u8>, width: usize, height: usize, max_edge: u32) -> (Vec<u8>, u32, u32) {
    let longest = width.max(height);
    if longest <= max_edge as usize {
        return (rgba, width as u32, height as u32);
    }
    let scale = max_edge as f64 / longest as f64;
    let new_w = ((width as f64) * scale).round().max(1.0) as usize;
    let new_h = ((height as f64) * scale).round().max(1.0) as usize;
    let mut out = vec![0u8; new_w * new_h * 4];
    for y in 0..new_h {
        let src_y = (y * height) / new_h;
        for x in 0..new_w {
            let src_x = (x * width) / new_w;
            let src = (src_y * width + src_x) * 4;
            let dst = (y * new_w + x) * 4;
            out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    (out, new_w as u32, new_h as u32)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

const K_CF_NUMBER_SINT32: i32 = 3;
const K_CF_NUMBER_SINT64: i32 = 4;
const K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST: u32 = 1;
const K_CG_BITMAP_BYTE_ORDER_32_BIG: u32 = 4 << 12;
const K_CG_INTERPOLATION_HIGH: i32 = 3;

#[link(name = "CoreFoundation", kind = "framework")]
#[link(name = "CoreGraphics", kind = "framework")]
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *mut c_void);
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        buffer: *const u8,
        buf_len: isize,
        is_directory: u8,
    ) -> *mut c_void;
    fn CFNumberCreate(allocator: *const c_void, the_type: i32, value_ptr: *const c_void) -> *mut c_void;
    fn CFNumberGetValue(number: *const c_void, the_type: i32, value_ptr: *mut c_void) -> u8;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *mut c_void;
    fn CFDictionaryGetValue(dict: *mut c_void, key: *const c_void) -> *const c_void;

    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
    ) -> *mut c_void;
    fn CGBitmapContextGetData(context: *mut c_void) -> *mut u8;
    fn CGBitmapContextGetBytesPerRow(context: *mut c_void) -> usize;
    fn CGContextSetInterpolationQuality(context: *mut c_void, quality: i32);
    fn CGContextClearRect(context: *mut c_void, rect: CGRect);
    fn CGContextDrawImage(context: *mut c_void, rect: CGRect, image: *mut c_void);
    fn CGImageGetWidth(image: *mut c_void) -> usize;
    fn CGImageGetHeight(image: *mut c_void) -> usize;

    fn CGImageSourceCreateWithURL(url: *mut c_void, options: *const c_void) -> *mut c_void;
    fn CGImageSourceGetCount(source: *mut c_void) -> usize;
    fn CGImageSourceCopyPropertiesAtIndex(
        source: *mut c_void,
        index: usize,
        options: *const c_void,
    ) -> *mut c_void;
    fn CGImageSourceCreateThumbnailAtIndex(
        source: *mut c_void,
        index: usize,
        options: *mut c_void,
    ) -> *mut c_void;

    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    static kCGColorSpaceSRGB: *const c_void;
    static kCGImageSourceCreateThumbnailFromImageAlways: *const c_void;
    static kCGImageSourceCreateThumbnailWithTransform: *const c_void;
    static kCGImageSourceThumbnailMaxPixelSize: *const c_void;
    static kCGImagePropertyPixelWidth: *const c_void;
    static kCGImagePropertyPixelHeight: *const c_void;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_png(path: &Path, width: u32, height: u32, pixels: &[u8]) {
        // Minimal PNG writer so the test does not need another crate.
        fn crc(data: &[u8]) -> u32 {
            crc32(data)
        }
        fn crc32(data: &[u8]) -> u32 {
            let mut crc: u32 = 0xFFFF_FFFF;
            for byte in data {
                crc ^= u32::from(*byte);
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
                }
            }
            !crc
        }
        fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
            let mut out = Vec::new();
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            let mut crc_input = Vec::new();
            crc_input.extend_from_slice(kind);
            crc_input.extend_from_slice(data);
            out.extend_from_slice(&crc(&crc_input).to_be_bytes());
            out
        }
        let mut raw = Vec::new();
        for y in 0..height as usize {
            raw.push(0);
            raw.extend_from_slice(&pixels[y * width as usize * 4..(y + 1) * width as usize * 4]);
        }
        let compressed = deflate_store(&raw);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut png = Vec::new();
        png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
        png.extend(chunk(b"IHDR", &ihdr));
        png.extend(chunk(b"IDAT", &compressed));
        png.extend(chunk(b"IEND", &[]));
        std::fs::write(path, png).unwrap();
    }

    /// zlib wrapper around an uncompressed deflate stored block.
    fn deflate_store(data: &[u8]) -> Vec<u8> {
        fn adler32(data: &[u8]) -> u32 {
            let mut a: u32 = 1;
            let mut b: u32 = 0;
            for byte in data {
                a = (a + u32::from(*byte)) % 65521;
                b = (b + a) % 65521;
            }
            (b << 16) | a
        }
        let mut out = vec![0x78, 0x01];
        let mut remaining = data;
        while !remaining.is_empty() {
            let take = remaining.len().min(65535);
            let last = take == remaining.len();
            out.push(if last { 1 } else { 0 });
            out.extend_from_slice(&(take as u16).to_le_bytes());
            out.extend_from_slice(&(!take as u16).to_le_bytes());
            out.extend_from_slice(&remaining[..take]);
            remaining = &remaining[take..];
        }
        out.extend_from_slice(&adler32(data).to_be_bytes());
        out
    }

    #[test]
    fn decodes_top_left_pixel_and_orientation_size() {
        let path = std::env::temp_dir().join(format!("imgviewer-decode-{}.png", std::process::id()));
        let mut pixels = Vec::new();
        // 2x2: top row red, bottom row blue.
        pixels.extend_from_slice(&[255, 0, 0, 255, 255, 0, 0, 255]);
        pixels.extend_from_slice(&[0, 0, 255, 255, 0, 0, 255, 255]);
        write_png(&path, 2, 2, &pixels);

        let decoded = decode_file(&path).unwrap_or_else(|err| panic!("{err}"));
        assert_eq!((decoded.width, decoded.height), (2, 2));
        assert_eq!(decoded.file_width, 2);
        assert_eq!(decoded.file_height, 2);
        assert_eq!(&decoded.rgba[0..4], &[255, 0, 0, 255], "top-left should be red");
        assert_eq!(&decoded.rgba[8..12], &[0, 0, 255, 255], "bottom-left should be blue");
        let _ = std::fs::remove_file(&path);
    }
}
