//! Edits to the picture on screen, and saving it.

use std::io::BufWriter;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageFormat, RgbaImage};

/// JPEG quality for wallpaper copies (saves use the one in Settings), as HakuView uses.
pub const JPEG_QUALITY: u8 = 95;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    RotateLeft,
    RotateRight,
    FlipHorizontal,
    FlipVertical,
}

pub fn apply(op: Op, pixels: &RgbaImage) -> RgbaImage {
    match op {
        Op::RotateLeft => imageops::rotate270(pixels),
        Op::RotateRight => imageops::rotate90(pixels),
        Op::FlipHorizontal => imageops::flip_horizontal(pixels),
        Op::FlipVertical => imageops::flip_vertical(pixels),
    }
}

/// The part of `pixels` inside the rectangle, clamped to the picture; `None` if nothing is left.
pub fn crop(pixels: &RgbaImage, x: i64, y: i64, w: i64, h: i64) -> Option<RgbaImage> {
    let (pw, ph) = (i64::from(pixels.width()), i64::from(pixels.height()));
    let (x0, y0) = (x.clamp(0, pw), y.clamp(0, ph));
    let (x1, y1) = ((x + w).clamp(0, pw), (y + h).clamp(0, ph));
    if x1 - x0 < 1 || y1 - y0 < 1 {
        return None;
    }
    Some(
        imageops::crop_imm(
            pixels,
            x0 as u32,
            y0 as u32,
            (x1 - x0) as u32,
            (y1 - y0) as u32,
        )
        .to_image(),
    )
}

/// The picture scaled to `width` × `height` (Lanczos when shrinking, Catmull-Rom when enlarging).
pub fn resize(pixels: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    let shrinking = u64::from(width) * u64::from(height)
        < u64::from(pixels.width()) * u64::from(pixels.height());
    let filter = if shrinking {
        FilterType::Lanczos3
    } else {
        FilterType::CatmullRom
    };
    imageops::resize(pixels, width.max(1), height.max(1), filter)
}

/// Formats Save and Save As can write, by extension.
pub fn format_for(path: &Path) -> Option<ImageFormat> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "jfif" => Some(ImageFormat::Jpeg),
        "png" => Some(ImageFormat::Png),
        "webp" => Some(ImageFormat::WebP),
        "bmp" => Some(ImageFormat::Bmp),
        "gif" => Some(ImageFormat::Gif),
        "tif" | "tiff" => Some(ImageFormat::Tiff),
        "ico" => Some(ImageFormat::Ico),
        "qoi" => Some(ImageFormat::Qoi),
        "pbm" | "pgm" | "ppm" | "pnm" => Some(ImageFormat::Pnm),
        _ => None,
    }
}

/// Save As choices: (label, extensions).
pub const SAVE_FILTERS: &[(&str, &[&str])] = &[
    ("JPEG", &["jpg", "jpeg"]),
    ("PNG", &["png"]),
    ("WebP (lossless)", &["webp"]),
    ("BMP", &["bmp"]),
    ("TIFF", &["tif", "tiff"]),
    ("GIF", &["gif"]),
    ("ICO (up to 256 × 256)", &["ico"]),
    ("QOI", &["qoi"]),
];

/// Writes `pixels` to `path` in the format its extension names. The file is written next to the
/// target under another name, closed, then renamed over it: an interrupted save never leaves a
/// half-written picture, and Windows does not refuse the rename of an open file.
pub fn save(pixels: &RgbaImage, path: &Path, jpeg_quality: u8) -> Result<(), String> {
    let format = format_for(path).ok_or_else(|| {
        format!(
            "ImageView can't write .{} files",
            path.extension().and_then(|e| e.to_str()).unwrap_or("")
        )
    })?;
    if format == ImageFormat::Ico && (pixels.width() > 256 || pixels.height() > 256) {
        return Err("an icon can be at most 256 × 256 pixels: resize it first".into());
    }
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = temp_path(dir, path);
    let result = write(pixels, &temp, format, jpeg_quality).and_then(|()| {
        std::fs::rename(&temp, path).map_err(|e| format!("can't replace {}: {e}", path.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn temp_path(dir: &Path, target: &Path) -> PathBuf {
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = target
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    dir.join(format!(".{stem}.imageview-{}.{ext}", std::process::id()))
}

fn write(
    pixels: &RgbaImage,
    temp: &Path,
    format: ImageFormat,
    jpeg_quality: u8,
) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| format!("can't write the picture: {e}");
    let file = std::fs::File::create(temp).map_err(|e| fail(&e))?;
    let mut out = BufWriter::new(file);
    let opaque = !pixels.pixels().any(|p| p.0[3] != 255);
    match format {
        ImageFormat::Jpeg => {
            let rgb = flatten_on_white(pixels);
            JpegEncoder::new_with_quality(&mut out, jpeg_quality)
                .encode_image(&rgb)
                .map_err(|e| fail(&e))?;
        }
        // Formats without alpha, or where an opaque picture is smaller without it.
        ImageFormat::Bmp | ImageFormat::Pnm => {
            DynamicImage::ImageRgb8(flatten_on_white(pixels))
                .write_to(&mut out, format)
                .map_err(|e| fail(&e))?;
        }
        _ if opaque && matches!(format, ImageFormat::Png | ImageFormat::Tiff) => {
            DynamicImage::ImageRgb8(flatten_on_white(pixels))
                .write_to(&mut out, format)
                .map_err(|e| fail(&e))?;
        }
        _ => {
            DynamicImage::ImageRgba8(pixels.clone())
                .write_to(&mut out, format)
                .map_err(|e| fail(&e))?;
        }
    }
    // Closed here, before the rename.
    let file = out.into_inner().map_err(|e| fail(&e.error().to_string()))?;
    file.sync_all().map_err(|e| fail(&e))?;
    drop(file);
    Ok(())
}

/// The picture on a white background, for formats without transparency.
fn flatten_on_white(pixels: &RgbaImage) -> image::RgbImage {
    image::RgbImage::from_fn(pixels.width(), pixels.height(), |x, y| {
        let [r, g, b, a] = pixels.get_pixel(x, y).0;
        let a = u32::from(a);
        let mix = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> RgbaImage {
        // 3 × 2: the top-left pixel red, the rest blue.
        let mut img = RgbaImage::from_pixel(3, 2, image::Rgba([0, 0, 255, 255]));
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img
    }

    #[test]
    fn rotations_and_flips_move_the_corner() {
        let red = image::Rgba([255, 0, 0, 255]);
        let right = apply(Op::RotateRight, &sample());
        assert_eq!(right.dimensions(), (2, 3));
        assert_eq!(*right.get_pixel(1, 0), red); // top-left goes to top-right
        let left = apply(Op::RotateLeft, &sample());
        assert_eq!(*left.get_pixel(0, 2), red); // top-left goes to bottom-left
        assert_eq!(*apply(Op::FlipHorizontal, &sample()).get_pixel(2, 0), red);
        assert_eq!(*apply(Op::FlipVertical, &sample()).get_pixel(0, 1), red);
        assert_eq!(apply(Op::RotateLeft, &right), sample());
    }

    #[test]
    fn crop_clamps_to_the_picture() {
        let img = sample();
        assert_eq!(crop(&img, 1, 0, 5, 5).map(|c| c.dimensions()), Some((2, 2)));
        assert_eq!(
            crop(&img, -3, -3, 4, 4).map(|c| c.dimensions()),
            Some((1, 1))
        );
        assert!(crop(&img, 3, 0, 2, 2).is_none());
        assert_eq!(resize(&img, 6, 4).dimensions(), (6, 4));
    }

    #[test]
    fn save_writes_each_format_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("imageview-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = RgbaImage::from_pixel(16, 8, image::Rgba([10, 200, 30, 255]));
        for ext in [
            "jpg", "png", "webp", "bmp", "tif", "gif", "ico", "qoi", "ppm",
        ] {
            let path = dir.join(format!("out.{ext}"));
            std::fs::write(&path, b"old").unwrap(); // replaced, not appended to
            save(&img, &path, JPEG_QUALITY).unwrap_or_else(|e| panic!("{ext}: {e}"));
            let back = image::open(&path).unwrap_or_else(|e| panic!("{ext}: {e}"));
            assert_eq!((back.width(), back.height()), (16, 8), "{ext}");
        }
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "temporary files left behind");
        assert!(save(&img, &dir.join("x.svg"), JPEG_QUALITY).is_err());
        assert!(save(&RgbaImage::new(300, 10), &dir.join("big.ico"), JPEG_QUALITY).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
