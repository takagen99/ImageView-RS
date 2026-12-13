//! Reading an image file into RGBA pixels, with the facts the footer shows about it.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use image::{ColorType, ImageFormat, RgbaImage};

/// A decoded picture and what the footer says about its file.
#[derive(Clone)]
pub struct Loaded {
    pub path: PathBuf,
    pub pixels: RgbaImage,
    /// Bits per pixel the file stores (24 for an RGB JPEG), as IrfanView shows it.
    pub bits_per_pixel: u16,
    pub file_size: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
    /// How long reading and decoding took.
    pub load_ms: u128,
}

pub fn load(path: &Path) -> Result<Loaded, String> {
    let started = std::time::Instant::now();
    let meta = std::fs::metadata(path).map_err(|e| format!("can't read the file: {e}"))?;
    if meta.len() == 0 {
        return Err("the file is empty (0 bytes)".into());
    }
    let is_svg = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    let (pixels, bits_per_pixel) = if is_svg {
        (render_svg(path)?, 32)
    } else {
        let reader = image::ImageReader::open(path)
            .map_err(|e| format!("can't read the file: {e}"))?
            .with_guessed_format()
            .map_err(|e| format!("can't read the file: {e}"))?;
        let format = reader.format();
        let mut reader = reader;
        reader.no_limits();
        let decoded = reader
            .decode()
            .map_err(|e| format!("not a valid image: {e}"))?;
        let bits = match format {
            Some(ImageFormat::Gif) => 8, // palette images, as the file stores them
            _ => bits_of(decoded.color()),
        };
        (decoded.into_rgba8(), bits)
    };
    Ok(Loaded {
        path: path.to_path_buf(),
        pixels,
        bits_per_pixel,
        file_size: meta.len(),
        modified: meta.modified().ok(),
        created: meta.created().ok(),
        load_ms: started.elapsed().as_millis(),
    })
}

/// Whether a GIF has more than one frame (saving over it would keep only the one shown).
pub fn is_animated_gif(path: &Path) -> bool {
    use image::AnimationDecoder;
    let is_gif = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
    let Ok(file) = std::fs::File::open(path).map(std::io::BufReader::new) else {
        return false;
    };
    is_gif
        && image::codecs::gif::GifDecoder::new(file)
            .map(|d| d.into_frames().take(2).count() > 1)
            .unwrap_or(false)
}

fn bits_of(color: ColorType) -> u16 {
    color.bits_per_pixel()
}

fn render_svg(path: &Path) -> Result<RgbaImage, String> {
    let data = std::fs::read(path).map_err(|e| format!("can't read the file: {e}"))?;
    // System fonts are loaded only when an SVG has text, and once per run.
    static FONTS: std::sync::OnceLock<resvg::usvg::FontdbResolver> = std::sync::OnceLock::new();
    let resolvers = resvg::usvg::Resolvers {
        font: FONTS.get_or_init(resvg::usvg::FontdbResolver::system),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default(), &resolvers)
        .map_err(|e| format!("not a valid SVG: {e}"))?;
    let size = tree.size();
    // Small icons are drawn larger (up to 8x, about 1024 px), drawings already that big as they are.
    let longest = size.width().max(size.height()).max(1.0);
    let scale = if longest < 1024.0 {
        (1024.0 / longest).min(8.0)
    } else {
        1.0
    };
    let (w, h) = (
        (size.width() * scale).ceil() as u32,
        (size.height() * scale).ceil() as u32,
    );
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(w.max(1), h.max(1)).ok_or("the SVG has no size")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia stores premultiplied alpha; the rest of ImageView works with straight alpha.
    let mut rgba = pixmap.take();
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    RgbaImage::from_raw(w.max(1), h.max(1), rgba).ok_or_else(|| "the SVG could not be drawn".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jpeg_reports_24_bits_and_its_size() {
        let dir = std::env::temp_dir().join(format!("imageview-decode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.jpg");
        image::RgbImage::from_pixel(40, 20, image::Rgb([200, 10, 10]))
            .save(&path)
            .unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(
            (
                loaded.pixels.width(),
                loaded.pixels.height(),
                loaded.bits_per_pixel
            ),
            (40, 20, 24)
        );
        assert_eq!(loaded.file_size, std::fs::metadata(&path).unwrap().len());

        std::fs::write(dir.join("empty.png"), b"").unwrap();
        assert!(matches!(load(&dir.join("empty.png")), Err(e) if e.contains("empty")));
        std::fs::write(dir.join("bad.png"), b"not a png").unwrap();
        assert!(load(&dir.join("bad.png")).is_err());

        std::fs::write(dir.join("s.svg"), br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="5"><rect width="10" height="5" fill="red"/></svg>"#).unwrap();
        let svg = load(&dir.join("s.svg")).unwrap();
        assert_eq!(svg.pixels.width(), 2 * svg.pixels.height());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
