//! Delete to the Recycle Bin (Windows) or the desktop's trash (Linux, the freedesktop.org trash
//! in ~/.local/share/Trash), and bring a deleted picture back from there.

use std::path::Path;

/// Moves the file to the Recycle Bin / trash, where it can be restored.
pub fn delete(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| format!("could not move it to the Recycle Bin: {e}"))
}

/// Restores the most recently deleted file whose original place was `path`.
pub fn restore(path: &Path) -> Result<(), String> {
    use trash::os_limited::{list, restore_all};
    let items = list().map_err(|e| format!("could not read the Recycle Bin: {e}"))?;
    let item = items
        .into_iter()
        .filter(|item| same_path(&item.original_path(), path))
        .max_by_key(|item| item.time_deleted)
        .ok_or_else(|| "it is no longer in the Recycle Bin".to_string())?;
    restore_all([item]).map_err(|e| match e {
        trash::Error::RestoreCollision { .. } => "a file with that name is there again".to_string(),
        other => format!("could not restore it: {other}"),
    })
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deletes a file to the real Recycle Bin and restores it. It touches the user's bin (one
    /// small file, put back at once), so it runs only when asked: cargo test -- --ignored
    #[test]
    #[ignore]
    fn a_deleted_file_comes_back_from_the_recycle_bin() {
        let dir = std::env::temp_dir().join(format!("imageview-recycle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("recycle-test.txt");
        std::fs::write(&path, b"imageview recycle test").unwrap();
        delete(&path).unwrap();
        assert!(!path.exists());
        restore(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"imageview recycle test");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
