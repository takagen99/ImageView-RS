//! The choices made in the Settings panel, kept in `settings.txt` next to `window.txt`
//! (`%APPDATA%\ImageView`, or `~/.config/imageview`) as `name = value` lines.

use std::path::PathBuf;

/// How a picture is first shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenZoom {
    /// Large pictures shrink to the window; small ones stay at 100%.
    FitLarge,
    /// Every picture fits the window, small ones enlarged.
    FitAll,
    /// 100%: one picture pixel per screen pixel.
    Actual,
}

/// What is around the picture, and behind its transparent parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Background {
    Dark,
    Black,
    /// A checkerboard behind the picture, which shows its transparency.
    Checker,
}

/// JPEG qualities offered in the panel.
pub const JPEG_QUALITIES: [u8; 5] = [70, 80, 90, 95, 100];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// After the last picture comes the first (and before the first, the last).
    pub wrap: bool,
    /// The wheel zooms, and Ctrl + wheel changes the picture (the other way round when false).
    pub wheel_zooms: bool,
    pub open_zoom: OpenZoom,
    /// The next picture keeps the zoom and place of the one before.
    pub keep_zoom: bool,
    pub background: Background,
    pub start_fullscreen: bool,
    pub remember_window: bool,
    pub jpeg_quality: u8,
    pub confirm_delete: bool,
    /// Ask whether to save an edited picture before leaving it; when false, the edits are dropped.
    pub confirm_leave: bool,
    /// A picture saved over its file keeps the file's modified date.
    pub keep_date: bool,
    /// Draw with the GPU (OpenGL); the CPU renderer starts faster.
    pub gpu: bool,
    /// Pictures decoded ahead of browsing: next, previous, two ahead, two back.
    pub preload: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            wrap: true,
            wheel_zooms: false,
            open_zoom: OpenZoom::FitLarge,
            keep_zoom: false,
            background: Background::Dark,
            start_fullscreen: false,
            remember_window: true,
            jpeg_quality: 95,
            confirm_delete: false,
            confirm_leave: true,
            keep_date: false,
            gpu: true,
            preload: 3,
        }
    }
}

impl Settings {
    pub fn to_text(&self) -> String {
        let open_zoom = match self.open_zoom {
            OpenZoom::FitLarge => "fit-large",
            OpenZoom::FitAll => "fit-all",
            OpenZoom::Actual => "100%",
        };
        let background = match self.background {
            Background::Dark => "dark",
            Background::Black => "black",
            Background::Checker => "checkerboard",
        };
        let on = |b: bool| if b { "yes" } else { "no" };
        [
            ("wrap-around", on(self.wrap).to_string()),
            ("wheel-zooms", on(self.wheel_zooms).to_string()),
            ("open-zoom", open_zoom.to_string()),
            ("keep-zoom", on(self.keep_zoom).to_string()),
            ("background", background.to_string()),
            ("start-full-screen", on(self.start_fullscreen).to_string()),
            ("remember-window", on(self.remember_window).to_string()),
            ("jpeg-quality", self.jpeg_quality.to_string()),
            ("confirm-delete", on(self.confirm_delete).to_string()),
            ("confirm-leave", on(self.confirm_leave).to_string()),
            ("keep-file-date", on(self.keep_date).to_string()),
            ("renderer", if self.gpu { "gpu" } else { "cpu" }.to_string()),
            ("preload", self.preload.to_string()),
        ]
        .iter()
        .map(|(k, v)| format!("{k} = {v}\n"))
        .collect()
    }

    /// Reads the lines it knows; anything missing or unreadable keeps its default.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let yes = match value {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            };
            match (key, yes) {
                ("wrap-around", Some(b)) => s.wrap = b,
                ("wheel-zooms", Some(b)) => s.wheel_zooms = b,
                ("keep-zoom", Some(b)) => s.keep_zoom = b,
                ("start-full-screen", Some(b)) => s.start_fullscreen = b,
                ("remember-window", Some(b)) => s.remember_window = b,
                ("confirm-delete", Some(b)) => s.confirm_delete = b,
                ("confirm-leave", Some(b)) => s.confirm_leave = b,
                ("keep-file-date", Some(b)) => s.keep_date = b,
                ("open-zoom", _) => match value {
                    "fit-large" => s.open_zoom = OpenZoom::FitLarge,
                    "fit-all" => s.open_zoom = OpenZoom::FitAll,
                    "100%" => s.open_zoom = OpenZoom::Actual,
                    _ => {}
                },
                ("background", _) => match value {
                    "dark" => s.background = Background::Dark,
                    "black" => s.background = Background::Black,
                    "checkerboard" => s.background = Background::Checker,
                    _ => {}
                },
                ("renderer", _) => match value {
                    "gpu" => s.gpu = true,
                    "cpu" => s.gpu = false,
                    _ => {}
                },
                ("jpeg-quality", _) => {
                    if let Some(q) = value.parse().ok().filter(|q| (1..=100).contains(q)) {
                        s.jpeg_quality = q;
                    }
                }
                ("preload", _) => {
                    if let Some(n) = value.parse().ok().filter(|n| *n <= 4) {
                        s.preload = n;
                    }
                }
                _ => {}
            }
        }
        s
    }

    pub fn load() -> Settings {
        std::fs::read_to_string(file())
            .map(|t| Settings::parse(&t))
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = file();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.to_text())
    }
}

/// ImageView's own folder for what it keeps between runs.
pub fn config_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("ImageView");
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join("imageview");
    base
}

fn file() -> PathBuf {
    config_dir().join("settings.txt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_read_back_and_bad_lines_keep_defaults() {
        let s = Settings {
            wrap: false,
            wheel_zooms: true,
            open_zoom: OpenZoom::Actual,
            keep_zoom: true,
            background: Background::Checker,
            start_fullscreen: true,
            remember_window: false,
            jpeg_quality: 80,
            confirm_delete: true,
            confirm_leave: false,
            keep_date: true,
            gpu: false,
            preload: 1,
        };
        assert_eq!(Settings::parse(&s.to_text()), s);
        let odd = Settings::parse("jpeg-quality = 300\npreload = 9\nwrap-around = maybe\njunk\n");
        assert_eq!(odd, Settings::default());
        assert_eq!(Settings::parse(""), Settings::default());
    }
}
