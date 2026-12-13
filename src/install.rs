//! `--install-desktop` / `--uninstall-desktop`: register ImageView with the desktop.
//!
//! Windows: one file type per format (ImageViewRS.JPEG, ...), each with its own icon, listed in
//! "Open with" and in Settings > Default apps. The type names differ from the C++ ImageView's
//! (ImageView.JPEG), so the two can be installed side by side. Linux: a .desktop entry that
//! lists the image MIME types, and the app icon.

use std::path::{Path, PathBuf};

/// (icon name, label, extensions, MIME type) for each format ImageView registers.
pub const FORMATS: &[(&str, &str, &[&str], &str)] = &[
    ("jpeg", "JPEG", &["jpg", "jpeg", "jfif"], "image/jpeg"),
    ("png", "PNG", &["png"], "image/png"),
    ("gif", "GIF", &["gif"], "image/gif"),
    ("webp", "WEBP", &["webp"], "image/webp"),
    ("avif", "AVIF", &["avif"], "image/avif"),
    ("bmp", "BMP", &["bmp"], "image/bmp"),
    ("tiff", "TIFF", &["tif", "tiff"], "image/tiff"),
    ("ico", "ICO", &["ico"], "image/vnd.microsoft.icon"),
    ("svg", "SVG", &["svg"], "image/svg+xml"),
    ("qoi", "QOI", &["qoi"], "image/qoi"),
    ("pbm", "PBM", &["pbm"], "image/x-portable-bitmap"),
    ("pgm", "PGM", &["pgm"], "image/x-portable-graymap"),
    ("ppm", "PPM", &["ppm", "pnm"], "image/x-portable-pixmap"),
];

/// The icons, built into the program so it stays one file (Windows registers one per format;
/// Linux installs the app icon only).
#[cfg(windows)]
const ICONS: &[(&str, &[u8])] = &[
    ("jpeg", include_bytes!("../assets/filetypes/jpeg.ico")),
    ("png", include_bytes!("../assets/filetypes/png.ico")),
    ("gif", include_bytes!("../assets/filetypes/gif.ico")),
    ("webp", include_bytes!("../assets/filetypes/webp.ico")),
    ("avif", include_bytes!("../assets/filetypes/avif.ico")),
    ("bmp", include_bytes!("../assets/filetypes/bmp.ico")),
    ("tiff", include_bytes!("../assets/filetypes/tiff.ico")),
    ("ico", include_bytes!("../assets/filetypes/ico.ico")),
    ("svg", include_bytes!("../assets/filetypes/svg.ico")),
    ("qoi", include_bytes!("../assets/filetypes/qoi.ico")),
    ("pbm", include_bytes!("../assets/filetypes/pbm.ico")),
    ("pgm", include_bytes!("../assets/filetypes/pgm.ico")),
    ("ppm", include_bytes!("../assets/filetypes/ppm.ico")),
];
#[cfg(windows)]
const APP_ICON_ICO: &[u8] = include_bytes!("../assets/app.ico");
#[cfg(not(windows))]
const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app.png");

/// Writes `data` to `path` unless it already holds exactly that.
fn write_if_changed(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|old| old == data) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, data)
}

#[cfg(windows)]
pub use windows::{install, uninstall};

#[cfg(not(windows))]
pub use linux::{install, uninstall};

#[cfg(windows)]
mod windows {
    use super::*;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

    const PREFIX: &str = "ImageViewRS";
    const APP_KEY: &str = r"Software\ImageViewRS";
    const CAPABILITIES: &str = r"Software\ImageViewRS\Capabilities";
    const DESCRIPTION: &str = "Fast, lightweight image viewer and editor";

    fn data_dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("ImageView")
    }

    fn exe_name(exe: &Path) -> String {
        exe.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "imageview.exe".into())
    }

    fn set(path: &str, values: &[(&str, &str)]) -> std::io::Result<()> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path)?;
        for (name, value) in values {
            key.set_value(name, value)?;
        }
        Ok(())
    }

    pub fn install() -> Result<String, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let fail = |e: std::io::Error| format!("could not register ImageView: {e}");
        // Icons live next to the program's data, where Explorer can keep reading them.
        let dir = data_dir();
        let app_icon = dir.join("imageview.ico");
        write_if_changed(&app_icon, APP_ICON_ICO).map_err(fail)?;
        for (name, data) in ICONS {
            write_if_changed(&dir.join("icons").join(format!("{name}.ico")), data).map_err(fail)?;
        }
        let app_icon_ref = format!("{},0", app_icon.display());
        let open = format!("\"{}\" \"%1\"", exe.display());

        let mut associations = Vec::new();
        for (icon, label, exts, _mime) in FORMATS {
            let progid = format!("{PREFIX}.{label}");
            let base = format!(r"Software\Classes\{progid}");
            let type_name = format!("{label} Image");
            set(
                &base,
                &[
                    ("", type_name.as_str()),
                    ("FriendlyTypeName", type_name.as_str()),
                    ("PerceivedType", "image"),
                ],
            )
            .map_err(fail)?;
            let file_icon = format!(
                "{},0",
                dir.join("icons").join(format!("{icon}.ico")).display()
            );
            set(&format!(r"{base}\DefaultIcon"), &[("", file_icon.as_str())]).map_err(fail)?;
            set(
                &format!(r"{base}\Application"),
                &[
                    ("ApplicationName", "ImageView"),
                    ("ApplicationIcon", app_icon_ref.as_str()),
                    ("ApplicationDescription", DESCRIPTION),
                ],
            )
            .map_err(fail)?;
            set(
                &format!(r"{base}\shell\open\command"),
                &[("", open.as_str())],
            )
            .map_err(fail)?;
            for ext in *exts {
                let ext_key = format!(r"Software\Classes\.{ext}\OpenWithProgids");
                let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
                    .create_subkey(&ext_key)
                    .map_err(fail)?;
                key.set_raw_value(
                    &progid,
                    &winreg::RegValue {
                        bytes: Vec::new().into(),
                        vtype: winreg::enums::REG_NONE,
                    },
                )
                .map_err(fail)?;
                associations.push((format!(".{ext}"), progid.clone()));
            }
        }

        let app = format!(r"Software\Classes\Applications\{}", exe_name(&exe));
        set(&app, &[("FriendlyAppName", "ImageView")]).map_err(fail)?;
        set(
            &format!(r"{app}\DefaultIcon"),
            &[("", app_icon_ref.as_str())],
        )
        .map_err(fail)?;
        set(
            &format!(r"{app}\shell\open\command"),
            &[("", open.as_str())],
        )
        .map_err(fail)?;
        let _ =
            RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(format!(r"{app}\SupportedTypes"));
        let supported: Vec<(&str, &str)> = associations
            .iter()
            .map(|(ext, _)| (ext.as_str(), ""))
            .collect();
        set(&format!(r"{app}\SupportedTypes"), &supported).map_err(fail)?;

        // Settings > Default apps lists ImageView with these types.
        set(
            CAPABILITIES,
            &[
                ("ApplicationName", "ImageView"),
                ("ApplicationDescription", DESCRIPTION),
                ("ApplicationIcon", app_icon_ref.as_str()),
            ],
        )
        .map_err(fail)?;
        let _ = RegKey::predef(HKEY_CURRENT_USER)
            .delete_subkey_all(format!(r"{CAPABILITIES}\FileAssociations"));
        let pairs: Vec<(&str, &str)> = associations
            .iter()
            .map(|(e, p)| (e.as_str(), p.as_str()))
            .collect();
        set(&format!(r"{CAPABILITIES}\FileAssociations"), &pairs).map_err(fail)?;
        set(
            r"Software\RegisteredApplications",
            &[("ImageViewRS", CAPABILITIES)],
        )
        .map_err(fail)?;

        refresh_shell();
        Ok(format!(
            "Registered ImageView ({}) for {} formats. Pick it as the default in Settings > Default apps, or with Open with > Always.",
            exe.display(),
            FORMATS.len()
        ))
    }

    pub fn uninstall() -> Result<String, String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (_icon, label, exts, _mime) in FORMATS {
            let progid = format!("{PREFIX}.{label}");
            let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{progid}"));
            for ext in *exts {
                if let Ok(key) = hkcu.open_subkey_with_flags(
                    format!(r"Software\Classes\.{ext}\OpenWithProgids"),
                    KEY_READ | KEY_WRITE,
                ) {
                    let _ = key.delete_value(&progid);
                }
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            let _ = hkcu
                .delete_subkey_all(format!(r"Software\Classes\Applications\{}", exe_name(&exe)));
        }
        let _ = hkcu.delete_subkey_all(APP_KEY);
        if let Ok(key) =
            hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_READ | KEY_WRITE)
        {
            let _ = key.delete_value("ImageViewRS");
        }
        let _ = std::fs::remove_dir_all(data_dir().join("icons"));
        let _ = std::fs::remove_file(data_dir().join("imageview.ico"));
        refresh_shell();
        Ok("Removed ImageView's file types and Open with entries.".into())
    }

    fn refresh_shell() {
        use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
        // SAFETY: no item pointers are passed; this only tells Explorer associations changed.
        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
    }
}

#[cfg(not(windows))]
mod linux {
    use super::*;

    fn data_home() -> PathBuf {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            })
    }

    pub fn install() -> Result<String, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let fail = |e: std::io::Error| format!("could not register ImageView: {e}");
        let data = data_home();
        write_if_changed(
            &data.join("icons/hicolor/256x256/apps/imageview.png"),
            APP_ICON_PNG,
        )
        .map_err(fail)?;
        let mimes: Vec<&str> = FORMATS.iter().map(|f| f.3).collect();
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=ImageView\nComment=Fast, lightweight image viewer and editor\n\
             Exec=\"{}\" %f\nIcon=imageview\nTerminal=false\nCategories=Graphics;Viewer;\nMimeType={};\n",
            exe.display(),
            mimes.join(";")
        );
        let desktop = data.join("applications/imageview.desktop");
        write_if_changed(&desktop, entry.as_bytes()).map_err(fail)?;
        // Best effort: the menu and "Open with" pick the entry up without these too, a bit later.
        let _ = std::process::Command::new("update-desktop-database")
            .arg(data.join("applications"))
            .status();
        Ok(format!(
            "Added {} for {} image types. Make it the default with: xdg-mime default imageview.desktop image/jpeg image/png",
            desktop.display(),
            mimes.len()
        ))
    }

    pub fn uninstall() -> Result<String, String> {
        let data = data_home();
        let _ = std::fs::remove_file(data.join("applications/imageview.desktop"));
        let _ = std::fs::remove_file(data.join("icons/hicolor/256x256/apps/imageview.png"));
        Ok("Removed ImageView's desktop entry.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_has_its_icon_and_every_readable_extension_is_registered() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/filetypes");
        for (icon, ..) in FORMATS {
            assert!(
                dir.join(format!("{icon}.ico")).is_file(),
                "no icon file for {icon}"
            );
            #[cfg(windows)]
            assert!(
                ICONS.iter().any(|(name, _)| name == icon),
                "no built-in icon for {icon}"
            );
        }
        let registered: Vec<&str> = FORMATS.iter().flat_map(|f| f.2.iter().copied()).collect();
        for ext in crate::folder::IMAGE_EXTENSIONS {
            assert!(
                registered.contains(ext),
                ".{ext} is opened but not registered"
            );
        }
    }
}
