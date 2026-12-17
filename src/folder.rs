//! The images of one folder, in natural order, and the position of the one on screen.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// Extensions ImageView opens (lowercase, without the dot).
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "gif", "webp", "avif", "bmp", "tif", "tiff", "ico", "qoi", "pbm",
    "pgm", "ppm", "pnm", "svg",
];

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Compares file names as people read them: case-insensitive, with runs of digits compared by
/// value, so `img2.jpg` sorts before `img10.jpg`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.as_str(), b.as_str());
    loop {
        let (xt, xr) = split_text(x);
        let (yt, yr) = split_text(y);
        match xt.cmp(yt) {
            Ordering::Equal => {}
            other => return other,
        }
        let (xd, xr) = split_digits(xr);
        let (yd, yr) = split_digits(yr);
        match (xd.is_empty(), yd.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            (false, false) => {}
        }
        match cmp_digits(xd, yd) {
            Ordering::Equal => {}
            other => return other,
        }
        x = xr;
        y = yr;
    }
}

fn split_text(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    s.split_at(end)
}

fn split_digits(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s.split_at(end)
}

/// Two runs of digits by value, of any length: `007` equals `7`.
fn cmp_digits(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The images of a folder and which one is shown.
#[derive(Debug, Default)]
pub struct Folder {
    pub files: Vec<PathBuf>,
    pub index: usize,
}

impl Folder {
    /// The folder of `target` (a file or a folder), with `target` selected when it is a file.
    pub fn open(target: &Path) -> Folder {
        let (dir, selected) = if target.is_dir() {
            (target.to_path_buf(), None)
        } else {
            (
                target.parent().map(Path::to_path_buf).unwrap_or_default(),
                Some(target.to_path_buf()),
            )
        };
        let mut files = scan(&dir);
        let mut index = 0;
        if let Some(selected) = selected {
            match files.iter().position(|f| same_file(f, &selected)) {
                Some(i) => index = i,
                None => {
                    // Opened directly with an extension the folder scan skips: still show it.
                    files.push(selected.clone());
                    sort(&mut files);
                    index = files.iter().position(|f| *f == selected).unwrap_or(0);
                }
            }
        }
        Folder { files, index }
    }

    pub fn current(&self) -> Option<&Path> {
        self.files.get(self.index).map(PathBuf::as_path)
    }

    /// Moves by `step` files. Past either end it goes round when `wrap`, else it stays and
    /// gives `None`.
    pub fn step(&mut self, step: isize, wrap: bool) -> Option<&Path> {
        if self.files.is_empty() {
            return None;
        }
        let n = self.files.len() as isize;
        let to = self.index as isize + step;
        if !wrap && !(0..n).contains(&to) {
            return None;
        }
        self.index = to.rem_euclid(n) as usize;
        self.current()
    }

    pub fn go_to(&mut self, index: usize) -> Option<&Path> {
        if index < self.files.len() {
            self.index = index;
        }
        self.current()
    }

    /// Up to `count` neighbours worth decoding ahead: next first, then previous, then two ahead
    /// and two back. Past either end only when browsing goes round (`wrap`).
    pub fn neighbours(&self, count: usize, wrap: bool) -> Vec<PathBuf> {
        let n = self.files.len();
        if n < 2 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for offset in [1isize, -1, 2, -2].into_iter().take(count) {
            let to = self.index as isize + offset;
            if !wrap && !(0..n as isize).contains(&to) {
                continue;
            }
            let i = to.rem_euclid(n as isize) as usize;
            let path = &self.files[i];
            if i != self.index && !out.contains(path) {
                out.push(path.clone());
            }
        }
        out
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || (cfg!(windows)
            && a.to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy()))
}

fn sort(files: &mut [PathBuf]) {
    files.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));
}

/// The images directly in `dir`, hidden files left out, in natural order.
pub fn scan(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file() || t.is_symlink()))
        .map(|e| e.path())
        .filter(|p| is_image(p) && p.is_file())
        .collect();
    sort(&mut files);
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        v.sort_by(|a, b| natural_cmp(a, b));
        v
    }

    #[test]
    fn numbers_sort_by_value_and_case_is_ignored() {
        assert_eq!(
            sorted(&["img10.jpg", "IMG2.jpg", "img1.jpg", "img007.jpg", "a.png"]),
            ["a.png", "img1.jpg", "IMG2.jpg", "img007.jpg", "img10.jpg"]
        );
        assert_eq!(
            natural_cmp("x99999999999999999999999", "x100000000000000000000000"),
            Ordering::Less
        );
        assert_eq!(natural_cmp("2.jpg", "a.jpg"), Ordering::Less); // as Python's ['', 2, '.jpg'] < ['a.jpg']
    }

    #[test]
    fn stepping_wraps_or_stops_and_opening_selects_the_file() {
        let dir = std::env::temp_dir().join(format!("imageview-folder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b10.png", "b2.png", "notes.txt", ".hidden.png", "a.JPG"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let mut folder = Folder::open(&dir.join("b2.png"));
        let names: Vec<String> = folder.files.iter().map(|p| file_name(p)).collect();
        assert_eq!(names, ["a.JPG", "b2.png", "b10.png"]);
        assert_eq!(folder.index, 1);
        assert_eq!(folder.step(1, true).map(file_name), Some("b10.png".into()));
        assert_eq!(folder.neighbours(3, false).len(), 1); // only the one before
        assert_eq!(folder.neighbours(3, true).len(), 2); // the others, either way round
        assert_eq!(folder.step(1, false), None); // stops at the last
        assert_eq!(folder.index, 2);
        assert_eq!(folder.step(1, true).map(file_name), Some("a.JPG".into()));
        assert_eq!(folder.step(-1, true).map(file_name), Some("b10.png".into()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
