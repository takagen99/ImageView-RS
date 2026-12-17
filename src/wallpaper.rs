//! Set as wallpaper, as IrfanView offers it: centred, fill, tiled, stretched, stretched
//! proportionally, and back to the previous wallpaper.
//!
//! The picture is written to ImageView's own folder first (the edited pixels when it was edited),
//! since the desktop keeps reading the file. Before ImageView first changes the wallpaper, the
//! one in use is copied there too, so "Previous wallpaper" can put it back even after Windows
//! has overwritten its own cached copy.

use std::path::{Path, PathBuf};

use image::RgbaImage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Centered,
    Fill,
    Tiled,
    Stretched,
    /// Stretched keeping the proportions (Windows "Fit", GNOME "scaled").
    Fit,
}

impl Mode {
    pub fn parse(name: &str) -> Option<Mode> {
        Some(match name {
            "centered" => Mode::Centered,
            "fill" => Mode::Fill,
            "tiled" => Mode::Tiled,
            "stretched" => Mode::Stretched,
            "fit" => Mode::Fit,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Centered => "centered",
            Mode::Fill => "fill",
            Mode::Tiled => "tiled",
            Mode::Stretched => "stretched",
            Mode::Fit => "stretched (proportional)",
        }
    }
}

fn dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("ImageView");
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
        })
        .join("imageview");
    base.join("wallpaper")
}

fn stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Writes the picture for the desktop: the file itself when it is unedited and in a format the
/// desktop reads, else the pixels as PNG.
fn prepare(source: &Path, pixels: &RgbaImage, edited: bool) -> Result<PathBuf, String> {
    let folder = dir();
    std::fs::create_dir_all(&folder)
        .map_err(|e| format!("can't create {}: {e}", folder.display()))?;
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let target;
    if !edited && matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp") {
        target = folder.join(format!("wallpaper-{}.{ext}", stamp()));
        std::fs::copy(source, &target).map_err(|e| format!("can't copy the picture: {e}"))?;
    } else {
        target = folder.join(format!("wallpaper-{}.png", stamp()));
        crate::edit::save(pixels, &target, crate::edit::JPEG_QUALITY)?;
    }
    // Earlier wallpapers ImageView wrote are no longer shown; the saved previous one stays.
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for e in entries.filter_map(Result::ok) {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("wallpaper-") && e.path() != target {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(target)
}

/// After a restore: the copies ImageView wrote are no longer shown, except `in_use` (a saved copy
/// of the original, when Windows had only its cache of it).
fn clean_except(in_use: &str) {
    let Ok(entries) = std::fs::read_dir(dir()) else {
        return;
    };
    for e in entries.filter_map(Result::ok) {
        let name = e.file_name().to_string_lossy().into_owned();
        let ours = name.starts_with("wallpaper-") || name.starts_with("previous-");
        if ours && e.path().display().to_string() != in_use {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn is_ours(path: &str) -> bool {
    !path.is_empty() && Path::new(path).starts_with(dir())
}

/// Sets the picture as the desktop wallpaper.
pub fn set(source: &Path, pixels: &RgbaImage, edited: bool, mode: Mode) -> Result<String, String> {
    platform::remember_previous()?;
    let file = prepare(source, pixels, edited)?;
    platform::apply(&file, mode)?;
    Ok(format!("Wallpaper set ({})", mode.label()))
}

/// Puts back the wallpaper that was in use before ImageView changed it.
pub fn restore_previous() -> Result<String, String> {
    platform::restore()
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
        SystemParametersInfoW,
    };
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

    const DESKTOP: &str = r"Control Panel\Desktop";

    /// (WallpaperStyle, TileWallpaper) for each mode, as Windows reads them.
    pub fn style(mode: Mode) -> (&'static str, &'static str) {
        match mode {
            Mode::Centered => ("0", "0"),
            Mode::Tiled => ("0", "1"),
            Mode::Stretched => ("2", "0"),
            Mode::Fit => ("6", "0"),
            Mode::Fill => ("10", "0"),
        }
    }

    fn current_path() -> String {
        let mut buf = [0u16; 1024];
        // SAFETY: the buffer outlives the call and its length in characters is passed.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETDESKWALLPAPER,
                buf.len() as u32,
                buf.as_mut_ptr().cast(),
                0,
            )
        };
        if ok == 0 {
            return String::new();
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    fn desktop() -> Result<RegKey, String> {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(DESKTOP, KEY_READ | KEY_WRITE)
            .map_err(|e| format!("can't open the desktop settings: {e}"))
    }

    fn apply_raw(path: &str, style: &str, tile: &str) -> Result<(), String> {
        let key = desktop()?;
        key.set_value("WallpaperStyle", &style)
            .map_err(|e| e.to_string())?;
        key.set_value("TileWallpaper", &tile)
            .map_err(|e| e.to_string())?;
        let mut wide: Vec<u16> = path.encode_utf16().collect();
        wide.push(0);
        // SAFETY: `wide` is NUL-terminated and outlives the call.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                wide.as_mut_ptr().cast(),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        };
        if ok == 0 {
            Err(format!(
                "Windows refused the wallpaper: {}",
                std::io::Error::last_os_error()
            ))
        } else {
            Ok(())
        }
    }

    pub fn apply(file: &Path, mode: Mode) -> Result<(), String> {
        let (style, tile) = style(mode);
        apply_raw(&file.display().to_string(), style, tile)
    }

    /// Saves the wallpaper in use, unless it is one ImageView set (then the saved one is still
    /// the user's own).
    pub fn remember_previous() -> Result<(), String> {
        let path = current_path();
        let record = dir().join("previous.txt");
        if is_ours(&path) && record.exists() {
            return Ok(());
        }
        let key = desktop()?;
        let style: String = key
            .get_value("WallpaperStyle")
            .unwrap_or_else(|_| "10".into());
        let tile: String = key
            .get_value("TileWallpaper")
            .unwrap_or_else(|_| "0".into());
        std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
        // Windows rewrites TranscodedWallpaper when the wallpaper changes, so keep a copy.
        // Stamped names: the wallpaper in use may itself be an earlier copy kept here.
        let mut saved = String::new();
        if !path.is_empty() && Path::new(&path).is_file() {
            let ext = Path::new(&path)
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_else(|| "jpg".into());
            let copy = dir().join(format!("previous-{}.{ext}", stamp()));
            if std::fs::copy(&path, &copy).is_ok() {
                saved = copy.display().to_string();
            }
        }
        if let Ok(entries) = std::fs::read_dir(dir()) {
            for e in entries.filter_map(Result::ok) {
                let p = e.path().display().to_string();
                if e.file_name().to_string_lossy().starts_with("previous-")
                    && p != saved
                    && p != path
                {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        std::fs::write(&record, format!("{path}\n{saved}\n{style}\n{tile}\n"))
            .map_err(|e| e.to_string())
    }

    pub fn restore() -> Result<String, String> {
        let record = dir().join("previous.txt");
        let text = std::fs::read_to_string(&record)
            .map_err(|_| "ImageView has not changed the wallpaper yet".to_string())?;
        let lines: Vec<&str> = text.lines().collect();
        let [original, saved, style, tile] = lines[..] else {
            return Err("the saved wallpaper record is unreadable".into());
        };
        // The original file when it is still there and is not Windows' cache; else the copy.
        let use_original = !original.is_empty()
            && Path::new(original).is_file()
            && !original
                .to_ascii_lowercase()
                .contains("transcodedwallpaper");
        let path = if use_original { original } else { saved };
        apply_raw(path, style, tile)?;
        let _ = std::fs::remove_file(&record);
        clean_except(path);
        Ok(if path.is_empty() {
            "Wallpaper removed, as before".into()
        } else {
            "Previous wallpaper restored".into()
        })
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    const SCHEMA: &str = "org.gnome.desktop.background";

    fn get(key: &str) -> Option<String> {
        let out = std::process::Command::new("gsettings")
            .args(["get", SCHEMA, key])
            .output()
            .ok()?;
        out.status.success().then(|| {
            String::from_utf8_lossy(&out.stdout)
                .trim()
                .trim_matches('\'')
                .to_string()
        })
    }

    fn put(key: &str, value: &str) -> Result<(), String> {
        let status = std::process::Command::new("gsettings")
            .args(["set", SCHEMA, key, value])
            .status()
            .map_err(|e| format!("can't run gsettings (GNOME's settings tool): {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("gsettings could not set {key}"))
        }
    }

    pub fn options(mode: Mode) -> &'static str {
        match mode {
            Mode::Centered => "centered",
            Mode::Tiled => "wallpaper",
            Mode::Stretched => "stretched",
            Mode::Fit => "scaled",
            Mode::Fill => "zoom",
        }
    }

    pub fn apply(file: &Path, mode: Mode) -> Result<(), String> {
        let uri = format!("file://{}", file.display());
        put("picture-uri", &uri)?;
        let _ = put("picture-uri-dark", &uri); // GNOME 42+ shows this one in dark style
        put("picture-options", options(mode))
    }

    pub fn remember_previous() -> Result<(), String> {
        let record = dir().join("previous.txt");
        let uri = get("picture-uri").unwrap_or_default();
        if is_ours(uri.trim_start_matches("file://")) && record.exists() {
            return Ok(());
        }
        let dark = get("picture-uri-dark").unwrap_or_default();
        let options = get("picture-options").unwrap_or_else(|| "zoom".into());
        std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
        std::fs::write(&record, format!("{uri}\n{dark}\n{options}\n")).map_err(|e| e.to_string())
    }

    pub fn restore() -> Result<String, String> {
        let record = dir().join("previous.txt");
        let text = std::fs::read_to_string(&record)
            .map_err(|_| "ImageView has not changed the wallpaper yet".to_string())?;
        let lines: Vec<&str> = text.lines().collect();
        let [uri, dark, options] = lines[..] else {
            return Err("the saved wallpaper record is unreadable".into());
        };
        put("picture-uri", uri)?;
        if !dark.is_empty() {
            let _ = put("picture-uri-dark", dark);
        }
        put("picture-options", options)?;
        let _ = std::fs::remove_file(&record);
        clean_except(uri.trim_start_matches("file://"));
        Ok("Previous wallpaper restored".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_has_a_name_and_a_desktop_setting() {
        for name in ["centered", "fill", "tiled", "stretched", "fit"] {
            let mode = Mode::parse(name).unwrap();
            assert!(!mode.label().is_empty());
            #[cfg(windows)]
            assert!(!platform::style(mode).0.is_empty());
            #[cfg(not(windows))]
            assert!(!platform::options(mode).is_empty());
        }
        assert_eq!(Mode::parse("spanned"), None);
        #[cfg(windows)]
        assert_eq!(platform::style(Mode::Fill), ("10", "0"));
    }
}
