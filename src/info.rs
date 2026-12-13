//! The Image information panel: what IrfanView's Image properties and HakuView's Media Inspector
//! show, in one view of sections. Encoding details come from the file's own headers, camera
//! details from its EXIF.

use std::path::Path;
use std::time::SystemTime;

use image::RgbaImage;

use crate::status;

/// One titled group of (label, value) rows.
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<(String, String)>,
}

/// What the panel describes: the picture on screen and where it came from.
pub struct Subject<'a> {
    pub path: &'a Path,
    /// Pixels on screen (edited, if they were).
    pub pixels: &'a RgbaImage,
    /// Size of the picture as decoded from the file.
    pub original: (u32, u32),
    pub bits_per_pixel: u16,
    pub file_size: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
    pub position: (usize, usize),
    pub load_ms: Option<u128>,
    pub edited: bool,
}

pub fn gather(s: &Subject) -> Vec<Section> {
    let bytes = std::fs::read(s.path).unwrap_or_default();
    let header = Header::read(&bytes, s.path);
    let (w, h) = s.pixels.dimensions();
    let (ow, oh) = s.original;

    let mut file = vec![
        row(
            "Name",
            s.path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
        row(
            "Folder",
            s.path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        ),
        row("Full path", s.path.display().to_string()),
        row("Format", header.format.clone()),
        row(
            "Disk size",
            format!(
                "{} ({} bytes)",
                status::human_size(s.file_size),
                group(s.file_size)
            ),
        ),
    ];
    if let Some(m) = s.modified {
        file.push(row("Modified", status::file_date(m)));
    }
    if let Some(c) = s.created {
        file.push(row("Created", status::file_date(c)));
    }
    file.push(row(
        "Folder position",
        format!("{} / {}", s.position.0, s.position.1),
    ));

    let mut picture = vec![row(
        "Size",
        format!("{ow} × {oh} px ({})", megapixels(ow, oh)),
    )];
    if s.edited && (w, h) != (ow, oh) {
        picture.push(row(
            "Current size",
            format!("{w} × {h} px ({}, edited)", megapixels(w, h)),
        ));
    }
    picture.push(row("Aspect ratio", aspect(w, h)));
    picture.push(row("Colours", colours(s.bits_per_pixel)));
    let translucent = s.pixels.pixels().any(|p| p.0[3] != 255);
    picture.push(row(
        "Transparency",
        if translucent {
            "yes".into()
        } else {
            "none".into()
        },
    ));
    picture.push(row("Unique colours", group(unique_colours(s.pixels))));
    if let Some((dx, dy)) = header.dpi.filter(|(x, y)| *x > 0.0 && *y > 0.0) {
        picture.push(row(
            "Resolution",
            format!("{} × {} DPI", trim(dx), trim(dy)),
        ));
        let (iw, ih) = (f64::from(w) / dx, f64::from(h) / dy);
        picture.push(row(
            "Print size",
            format!(
                "{:.1} × {:.1} cm; {:.2} × {:.2} inches",
                iw * 2.54,
                ih * 2.54,
                iw,
                ih
            ),
        ));
    }
    let memory = u64::from(w) * u64::from(h) * 4;
    picture.push(row(
        "Memory",
        format!("{} ({} bytes)", status::human_size(memory), group(memory)),
    ));

    let mut encoding: Vec<(String, String)> = header.details.clone();
    if s.file_size > 0 && ow > 0 && oh > 0 {
        let raw = u64::from(ow) * u64::from(oh) * u64::from(s.bits_per_pixel.max(8)) / 8;
        let ratio = raw as f64 / s.file_size as f64;
        let saved = 100.0 * (1.0 - s.file_size as f64 / raw as f64);
        encoding.push(row(
            "Compression",
            format!("{ratio:.1}:1 ({saved:.1}% smaller than raw)"),
        ));
        let bpp = s.file_size as f64 * 8.0 / (f64::from(ow) * f64::from(oh));
        encoding.push(row("Bits per pixel on disk", format!("{bpp:.2}")));
    }
    if let Some(ms) = s.load_ms {
        encoding.push(row("Loaded in", format!("{ms} ms")));
    }

    let mut sections = vec![
        Section {
            title: "File",
            rows: file,
        },
        Section {
            title: "Picture",
            rows: picture,
        },
        Section {
            title: "Encoding",
            rows: encoding,
        },
    ];
    let camera = exif_rows(&bytes);
    if !camera.is_empty() {
        sections.push(Section {
            title: "Camera (EXIF)",
            rows: camera,
        });
    }
    sections
}

/// The sections as plain text, for the clipboard.
pub fn as_text(sections: &[Section]) -> String {
    let mut out = String::new();
    for section in sections {
        out.push_str(&format!("[{}]\n", section.title));
        for (label, value) in &section.rows {
            out.push_str(&format!("{label}: {value}\n"));
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

fn row(label: &str, value: String) -> (String, String) {
    (label.to_string(), value)
}

/// 9437224 -> "9,437,224".
pub fn group(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn trim(v: f64) -> String {
    if (v - v.round()).abs() < 0.01 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.2}")
    }
}

fn megapixels(w: u32, h: u32) -> String {
    format!("{:.2} MP", f64::from(w) * f64::from(h) / 1_000_000.0)
}

/// "4:3 (1.33:1)".
fn aspect(w: u32, h: u32) -> String {
    if w == 0 || h == 0 {
        return "-".into();
    }
    let g = gcd(w, h);
    format!("{}:{} ({:.2}:1)", w / g, h / g, f64::from(w) / f64::from(h))
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn colours(bits: u16) -> String {
    match bits {
        1 => "2 (1 BPP)".into(),
        8 => "256 (8 BPP)".into(),
        16 => "65,536 (16 BPP)".into(),
        24 => "16.7 million (24 BPP)".into(),
        32 => "16.7 million + alpha (32 BPP)".into(),
        b => format!("{b} BPP"),
    }
}

/// Distinct RGB colours (alpha ignored, as IrfanView counts), with one bit per possible colour.
pub fn unique_colours(pixels: &RgbaImage) -> u64 {
    let mut seen = vec![0u64; (1 << 24) / 64];
    let mut count = 0;
    for p in pixels.pixels() {
        let [r, g, b, _] = p.0;
        let i = (usize::from(r) << 16) | (usize::from(g) << 8) | usize::from(b);
        let (word, bit) = (i / 64, 1u64 << (i % 64));
        if seen[word] & bit == 0 {
            seen[word] |= bit;
            count += 1;
        }
    }
    count
}

/// What the file's own headers say about how it was written.
#[derive(Debug, Default)]
pub struct Header {
    pub format: String,
    pub details: Vec<(String, String)>,
    pub dpi: Option<(f64, f64)>,
}

impl Header {
    pub fn read(bytes: &[u8], path: &Path) -> Header {
        if bytes.starts_with(&[0xFF, 0xD8]) {
            jpeg(bytes)
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            png(bytes)
        } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            webp(bytes)
        } else if bytes.starts_with(b"GIF8") {
            gif(path)
        } else {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_uppercase())
                .unwrap_or_default();
            Header {
                format: ext,
                ..Header::default()
            }
        }
    }
}

/// libjpeg's standard luminance table, which quality 50 uses as is.
const STD_LUMA: [u16; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

fn jpeg(b: &[u8]) -> Header {
    let mut h = Header {
        format: "JPEG".into(),
        ..Header::default()
    };
    let mut process = None;
    let mut subsampling = None;
    let mut quality = None;
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            break;
        }
        let marker = b[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
        let seg = &b[(i + 4).min(b.len())..(i + 2 + len).min(b.len())];
        match marker {
            0xE0 if seg.starts_with(b"JFIF\0") && seg.len() >= 12 => {
                let unit = seg[7];
                let (x, y) = (
                    f64::from(u16::from_be_bytes([seg[8], seg[9]])),
                    f64::from(u16::from_be_bytes([seg[10], seg[11]])),
                );
                h.dpi = match unit {
                    1 => Some((x, y)),
                    2 => Some((x * 2.54, y * 2.54)),
                    _ => None,
                };
            }
            0xDB => {
                // Quantisation tables: estimate the quality from the first (luminance) one.
                if quality.is_none() && !seg.is_empty() {
                    let precision16 = seg[0] >> 4 == 1;
                    let table: Vec<u16> = if precision16 {
                        seg[1..]
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .take(64)
                            .map(|c| u16::from_be_bytes(*c))
                            .collect()
                    } else {
                        seg[1..].iter().take(64).map(|&v| u16::from(v)).collect()
                    };
                    if table.len() == 64 {
                        quality = Some(estimate_quality(&table));
                    }
                }
            }
            0xC0..=0xCF if marker != 0xC4 && marker != 0xC8 && marker != 0xCC => {
                process = Some(match marker {
                    0xC0 => "baseline",
                    0xC1 => "extended sequential",
                    0xC2 | 0xC6 | 0xCA | 0xCE => "progressive",
                    _ => "lossless",
                });
                if seg.len() >= 6 {
                    let comps = usize::from(seg[5]);
                    let factors: Vec<(u8, u8)> = (0..comps)
                        .filter_map(|c| seg.get(6 + c * 3 + 1))
                        .map(|f| (f >> 4, f & 0x0F))
                        .collect();
                    subsampling = Some(match factors.as_slice() {
                        [_] => "none (greyscale)".to_string(),
                        [(2, 2), (1, 1), (1, 1)] => "4:2:0".into(),
                        [(2, 1), (1, 1), (1, 1)] => "4:2:2".into(),
                        [(1, 2), (1, 1), (1, 1)] => "4:4:0".into(),
                        [(4, 1), (1, 1), (1, 1)] => "4:1:1".into(),
                        [(1, 1), (1, 1), (1, 1)] => "4:4:4 (none)".into(),
                        other => format!("{other:?}"),
                    });
                }
            }
            0xDA | 0xD9 => break, // image data follows
            _ => {}
        }
        i += 2 + len;
    }
    if let Some(p) = process {
        h.details.push(("Encoding".into(), p.into()));
    }
    if let Some(q) = quality {
        h.details
            .push(("Quality (estimated)".into(), q.to_string()));
    }
    if let Some(s) = subsampling {
        h.details.push(("Chroma subsampling".into(), s));
    }
    h
}

/// Where each entry of a quantisation table, as the file stores it (zig-zag order), sits in the
/// 8 × 8 block (row order, as `STD_LUMA` is written).
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// The quality whose libjpeg luminance table is closest to `table` (given in the file's zig-zag
/// order): exact for files libjpeg-style encoders wrote, the nearest match for others.
pub fn estimate_quality(table: &[u16]) -> u32 {
    let distance = |quality: u32| -> u64 {
        let scale = if quality < 50 {
            5000 / quality
        } else {
            200 - 2 * quality
        };
        table
            .iter()
            .zip(ZIGZAG)
            .map(|(&q, at)| {
                let expected = ((u32::from(STD_LUMA[at]) * scale + 50) / 100).clamp(1, 255);
                u64::from(u32::from(q).abs_diff(expected))
            })
            .sum()
    };
    (1..=100)
        .min_by_key(|&q| (distance(q), 100 - q))
        .unwrap_or(75)
}

fn png(b: &[u8]) -> Header {
    let mut h = Header {
        format: "PNG".into(),
        ..Header::default()
    };
    let mut i = 8;
    let mut animated = false;
    while i + 8 <= b.len() {
        let len = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let kind = &b[i + 4..i + 8];
        let data = &b[(i + 8).min(b.len())..(i + 8 + len).min(b.len())];
        match kind {
            b"IHDR" if data.len() >= 13 => {
                let colour = match data[9] {
                    0 => "greyscale",
                    2 => "RGB",
                    3 => "indexed (palette)",
                    4 => "greyscale + alpha",
                    6 => "RGBA",
                    _ => "unknown",
                };
                h.details.push(("Colour type".into(), colour.into()));
                h.details
                    .push(("Bit depth".into(), format!("{} bits per channel", data[8])));
                h.details.push((
                    "Interlaced".into(),
                    if data[12] == 1 { "yes (Adam7)" } else { "no" }.into(),
                ));
            }
            b"pHYs" if data.len() >= 9 && data[8] == 1 => {
                let x =
                    f64::from(u32::from_be_bytes([data[0], data[1], data[2], data[3]])) * 0.0254;
                let y =
                    f64::from(u32::from_be_bytes([data[4], data[5], data[6], data[7]])) * 0.0254;
                h.dpi = Some((x, y));
            }
            b"acTL" => animated = true,
            b"IDAT" | b"IEND" => break,
            _ => {}
        }
        i += 12 + len;
    }
    if animated {
        h.format = "PNG (animated, APNG)".into();
    }
    h
}

fn webp(b: &[u8]) -> Header {
    let mut h = Header {
        format: "WebP".into(),
        ..Header::default()
    };
    let kind = b.get(12..16).unwrap_or_default();
    let (encoding, animated) = match kind {
        b"VP8 " => ("lossy", false),
        b"VP8L" => ("lossless", false),
        b"VP8X" => {
            let flags = b.get(20).copied().unwrap_or(0);
            let lossless = b.windows(4).any(|w| w == b"VP8L");
            (
                if lossless { "lossless" } else { "lossy" },
                flags & 0x02 != 0,
            )
        }
        _ => ("unknown", false),
    };
    h.details.push(("Encoding".into(), encoding.into()));
    if animated {
        h.details.push(("Animated".into(), "yes".into()));
    }
    h
}

fn gif(path: &Path) -> Header {
    use image::AnimationDecoder;
    let mut h = Header {
        format: "GIF".into(),
        ..Header::default()
    };
    let frames = std::fs::File::open(path)
        .ok()
        .and_then(|f| image::codecs::gif::GifDecoder::new(std::io::BufReader::new(f)).ok())
        .map(|d| d.into_frames().take(10_000).count());
    if let Some(n) = frames {
        h.details.push((
            "Frames".into(),
            if n > 1 {
                format!("{n} (animated)")
            } else {
                "1".into()
            },
        ));
    }
    h
}

/// Camera facts from EXIF, when the file has them.
fn exif_rows(bytes: &[u8]) -> Vec<(String, String)> {
    use exif::{In, Tag};
    let Ok(data) = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(bytes)) else {
        return Vec::new();
    };
    let field = |tag: Tag| {
        data.get_field(tag, In::PRIMARY)
            .map(|f| f.display_value().with_unit(&data).to_string())
    };
    let mut rows = Vec::new();
    for (label, tag) in [
        ("Camera make", Tag::Make),
        ("Camera model", Tag::Model),
        ("Lens", Tag::LensModel),
        ("Taken", Tag::DateTimeOriginal),
        ("Exposure", Tag::ExposureTime),
        ("Aperture", Tag::FNumber),
        ("ISO", Tag::PhotographicSensitivity),
        ("Focal length", Tag::FocalLength),
        ("Flash", Tag::Flash),
        ("Orientation", Tag::Orientation),
        ("Software", Tag::Software),
    ] {
        if let Some(v) = field(tag) {
            let v = v.trim_matches('"').trim().to_string();
            if !v.is_empty() {
                rows.push((label.to_string(), v));
            }
        }
    }
    if let (Some(lat), Some(lon)) = (field(Tag::GPSLatitude), field(Tag::GPSLongitude)) {
        let ns = field(Tag::GPSLatitudeRef).unwrap_or_default();
        let ew = field(Tag::GPSLongitudeRef).unwrap_or_default();
        rows.push(("GPS location".into(), format!("{lat} {ns}, {lon} {ew}")));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_ratios_read_as_irfanview_writes_them() {
        assert_eq!(group(9_437_224), "9,437,224");
        assert_eq!(group(999), "999");
        assert_eq!(aspect(2048, 1536), "4:3 (1.33:1)");
        assert_eq!(megapixels(2048, 1536), "3.15 MP");
        let mut img = RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]));
        img.put_pixel(0, 0, image::Rgba([9, 9, 9, 0]));
        assert_eq!(unique_colours(&img), 2);
    }

    #[test]
    fn jpeg_headers_give_quality_process_and_subsampling() {
        let dir = std::env::temp_dir().join(format!("imageview-info-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbImage::from_fn(64, 48, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 5) as u8, 90])
        });
        for q in [50u8, 84, 95] {
            let path = dir.join(format!("q{q}.jpg"));
            let mut out = std::fs::File::create(&path).unwrap();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q)
                .encode_image(&img)
                .unwrap();
            drop(out);
            let h = Header::read(&std::fs::read(&path).unwrap(), &path);
            let get = |k: &str| {
                h.details
                    .iter()
                    .find(|(l, _)| l == k)
                    .map(|(_, v)| v.clone())
            };
            let estimated: i32 = get("Quality (estimated)").unwrap().parse().unwrap();
            assert!(
                (estimated - i32::from(q)).abs() <= 1,
                "quality {q} read as {estimated}"
            );
            assert_eq!(get("Encoding").as_deref(), Some("baseline"));
            assert!(get("Chroma subsampling").is_some());
        }
        let png = dir.join("a.png");
        image::RgbaImage::new(3, 2).save(&png).unwrap();
        let h = Header::read(&std::fs::read(&png).unwrap(), &png);
        assert!(
            h.details
                .iter()
                .any(|(l, v)| l == "Colour type" && v == "RGBA"),
            "{h:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
