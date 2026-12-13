//! Remembers the window's place: position, size and whether it was maximized, saved when
//! ImageView closes and put back when it starts.

use std::path::PathBuf;

use slint::{PhysicalPosition, PhysicalSize, Window};

/// The window as it was left: the normal (not maximized) bounds, and the maximized flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Placement {
    pub fn to_text(self) -> String {
        format!(
            "{} {} {} {} {}\n",
            self.x,
            self.y,
            self.width,
            self.height,
            u8::from(self.maximized)
        )
    }

    pub fn parse(text: &str) -> Option<Placement> {
        let mut it = text.split_whitespace();
        let p = Placement {
            x: it.next()?.parse().ok()?,
            y: it.next()?.parse().ok()?,
            width: it.next()?.parse().ok()?,
            height: it.next()?.parse().ok()?,
            maximized: it.next()? == "1",
        };
        // A window smaller than this was not left that way on purpose.
        (p.width >= 200 && p.height >= 150).then_some(p)
    }
}

fn file() -> PathBuf {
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
    base.join("window.txt")
}

fn load() -> Option<Placement> {
    Placement::parse(&std::fs::read_to_string(file()).ok()?)
}

/// Puts the window back where it was left, if that place is still on a screen.
pub fn restore(window: &Window) {
    let Some(p) = load() else { return };
    if on_a_screen(&p) {
        window.set_position(PhysicalPosition::new(p.x, p.y));
    }
    window.set_size(PhysicalSize::new(p.width, p.height));
    if p.maximized {
        window.set_maximized(true);
    }
}

/// Saves where the window is. A window closed in full screen or minimised keeps the place saved
/// before; one closed maximized keeps its normal bounds from before and is marked maximized.
pub fn save(window: &Window) {
    if window.is_fullscreen() || window.is_minimized() {
        return;
    }
    let placement = if window.is_maximized() {
        let Some(mut before) = load() else { return };
        before.maximized = true;
        before
    } else {
        let (pos, size) = (window.position(), window.size());
        Placement {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
            maximized: false,
        }
    };
    let path = file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, placement.to_text());
}

/// Whether the window's title bar would be on some screen (a monitor may have been unplugged).
#[cfg(windows)]
fn on_a_screen(p: &Placement) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
    // The top strip of the window, where it is dragged from.
    let strip = RECT {
        left: p.x,
        top: p.y,
        right: p.x + p.width as i32,
        bottom: p.y + 40,
    };
    // SAFETY: MonitorFromRect only reads the rectangle passed.
    !unsafe { MonitorFromRect(&strip, MONITOR_DEFAULTTONULL) }.is_null()
}

/// Elsewhere the desktop keeps windows on screen itself (and Wayland ignores positions).
#[cfg(not(windows))]
fn on_a_screen(_: &Placement) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_placement_reads_back_and_odd_ones_are_refused() {
        let p = Placement {
            x: -1200,
            y: 80,
            width: 1180,
            height: 780,
            maximized: true,
        };
        assert_eq!(Placement::parse(&p.to_text()), Some(p));
        assert_eq!(Placement::parse("10 10 50 50 0"), None); // too small to have been meant
        assert_eq!(Placement::parse("garbage"), None);
        assert_eq!(Placement::parse(""), None);
    }
}
