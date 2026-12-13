//! The footer's facts about the picture on screen, written as IrfanView shows them.

use std::time::SystemTime;

use chrono::{DateTime, Local, Timelike};

/// '512 B', '164.8 KB', '9.0 MB', as HakuView writes sizes.
pub fn human_size(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if value < 1024.0 {
            return if unit == "B" {
                format!("{} B", value as u64)
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.0;
    }
    format!("{value:.1} TB")
}

/// '2048 × 1536 × 24 BPP'.
pub fn dimensions(width: u32, height: u32, bits_per_pixel: u16) -> String {
    format!("{width} × {height} × {bits_per_pixel} BPP")
}

/// The file's date in the system's short date format, then the time with seconds.
pub fn file_date(modified: SystemTime) -> String {
    let local: DateTime<Local> = modified.into();
    format!(
        "{} {:02}:{:02}:{:02}",
        short_date(&local),
        local.hour(),
        local.minute(),
        local.second()
    )
}

#[cfg(windows)]
fn short_date(local: &DateTime<Local>) -> String {
    use chrono::Datelike;
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx};

    let st = SYSTEMTIME {
        wYear: local.year() as u16,
        wMonth: local.month() as u16,
        wDayOfWeek: local.weekday().num_days_from_sunday() as u16,
        wDay: local.day() as u16,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };
    let mut buf = [0u16; 64];
    // SAFETY: `st` and `buf` outlive the call, and the length passed is the buffer's.
    let len = unsafe {
        GetDateFormatEx(
            std::ptr::null(),
            DATE_SHORTDATE,
            &st,
            std::ptr::null(),
            buf.as_mut_ptr(),
            buf.len() as i32,
            std::ptr::null(),
        )
    };
    if len > 1 {
        String::from_utf16_lossy(&buf[..len as usize - 1])
    } else {
        local.format("%Y-%m-%d").to_string()
    }
}

#[cfg(not(windows))]
fn short_date(local: &DateTime<Local>) -> String {
    local.format("%Y-%m-%d").to_string()
}

/// The footer line left of the date: position, name, dimensions, zoom and file / memory size,
/// joined with middle dots.
pub fn line(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Datelike;

    #[test]
    fn sizes_and_lines_read_as_hakuview_writes_them() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(168_755), "164.8 KB");
        assert_eq!(human_size(9_437_184), "9.0 MB");
        assert_eq!(dimensions(2048, 1536, 24), "2048 × 1536 × 24 BPP");
        assert_eq!(
            line(&["[1 / 2]", "a.jpg", "", "45%"]),
            "[1 / 2] · a.jpg · 45%"
        );
    }

    #[test]
    fn the_date_ends_with_the_time() {
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_785_000_000);
        let local: DateTime<Local> = t.into();
        let text = file_date(t);
        assert!(
            text.ends_with(&local.format(" %H:%M:%S").to_string()),
            "{text}"
        );
        assert!(text.contains(&local.year().to_string()), "{text}");
    }
}
