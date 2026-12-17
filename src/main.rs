// A console window would flash on every start from Explorer.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod decode;
mod edit;
mod folder;
mod info;
mod install;
mod recycle;
mod settings;
mod status;
mod wallpaper;
mod window_state;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use image::RgbaImage;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::{CloseRequestResponse, ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use folder::Folder;
use settings::{Background, OpenZoom, Settings};

slint::include_modules!();

/// How many decoded pictures stay in memory: the one on screen and its neighbours.
const CACHE_SIZE: usize = 5;
/// Wheel travel, in pixels, that changes the picture (one notch of a mouse wheel is more).
const WHEEL_STEP: f32 = 50.0;
/// Undo steps kept; each is a full copy of the picture.
const UNDO_LIMIT: usize = 20;
/// How long the start waits, once the window is ready, for the picture decoding alongside it
/// before it opens the window with "Loading" (the picture follows when it is ready).
const EARLY_WAIT: std::time::Duration = std::time::Duration::from_millis(200);

/// A decoded picture, in the form the window shows, and the facts the footer shows about it.
struct Picture {
    path: PathBuf,
    pixels: SharedPixelBuffer<Rgba8Pixel>,
    bits_per_pixel: u16,
    file_size: u64,
    modified: Option<std::time::SystemTime>,
    created: Option<std::time::SystemTime>,
    load_ms: u128,
}

impl Picture {
    fn from_loaded(loaded: decode::Loaded) -> Picture {
        let (w, h) = loaded.pixels.dimensions();
        Picture {
            path: loaded.path,
            pixels: SharedPixelBuffer::clone_from_slice(loaded.pixels.as_raw(), w, h),
            bits_per_pixel: loaded.bits_per_pixel,
            file_size: loaded.file_size,
            modified: loaded.modified,
            created: loaded.created,
            load_ms: loaded.load_ms,
        }
    }

    fn to_rgba(&self) -> RgbaImage {
        RgbaImage::from_raw(
            self.pixels.width(),
            self.pixels.height(),
            self.pixels.as_bytes().to_vec(),
        )
        .unwrap_or_default()
    }
}

/// The picture on screen once it has been edited, and the steps back.
struct Editing {
    pixels: RgbaImage,
    undo: Vec<RgbaImage>,
}

#[derive(Default)]
struct State {
    folder: Folder,
    cache: Vec<Arc<Picture>>,
    /// Paths being decoded in the background, so a neighbour is not decoded twice.
    pending: Vec<PathBuf>,
    wheel: f32,
    /// The picture on screen, as decoded (before any edit).
    shown: Option<Arc<Picture>>,
    editing: Option<Editing>,
    /// Pictures deleted to the Recycle Bin this session, last one last: Ctrl+Z brings them back.
    deleted: Vec<PathBuf>,
    /// The folder's current picture, when it is still being decoded in the background: it is
    /// shown as soon as it arrives.
    waiting: Option<PathBuf>,
    settings: Settings,
}

impl State {
    fn cached(&mut self, path: &Path) -> Option<Arc<Picture>> {
        let i = self.cache.iter().position(|p| p.path == path)?;
        let picture = self.cache.remove(i);
        self.cache.push(picture.clone()); // most recently used last
        Some(picture)
    }

    fn remember(&mut self, picture: Arc<Picture>) {
        self.cache.retain(|p| p.path != picture.path);
        self.cache.push(picture);
        if self.cache.len() > CACHE_SIZE {
            self.cache.remove(0);
        }
    }

    fn forget(&mut self, path: &Path) {
        self.cache.retain(|p| p.path != path);
    }

    /// The pixels on screen: the edited ones, or the decoded picture's.
    fn pixels(&self) -> Option<RgbaImage> {
        match (&self.editing, &self.shown) {
            (Some(e), _) => Some(e.pixels.clone()),
            (None, Some(p)) => Some(p.to_rgba()),
            _ => None,
        }
    }
}

type Shared = Rc<RefCell<State>>;

thread_local! {
    /// The UI thread's state, for preload results that arrive through the event loop
    /// (an `Rc` cannot travel with them from the decoding thread).
    static UI_STATE: RefCell<Weak<RefCell<State>>> = const { RefCell::new(Weak::new()) };
}

fn main() {
    let first = std::env::args_os().nth(1);
    let desktop = match first.as_ref().and_then(|a| a.to_str()) {
        Some("--install-desktop") => Some(install::install()),
        Some("--uninstall-desktop") => Some(install::uninstall()),
        _ => None,
    };
    if let Some(result) = desktop {
        // The program has no console on Windows: say how it went in a message box.
        let (level, text) = match &result {
            Ok(text) => (MessageLevel::Info, text.clone()),
            Err(text) => (MessageLevel::Error, text.clone()),
        };
        println!("{text}");
        if std::env::var_os("IMAGEVIEW_QUIET").is_none() {
            MessageDialog::new()
                .set_level(level)
                .set_title("ImageView")
                .set_description(text)
                .set_buttons(MessageButtons::Ok)
                .show();
        }
        std::process::exit(i32::from(result.is_err()));
    }

    // The picture asked for decodes while the window and OpenGL start (about 100 ms), not after.
    let target = std::env::args_os().nth(1).map(PathBuf::from);
    let early = target.as_ref().filter(|p| p.is_file()).map(|path| {
        let (sender, receiver) = std::sync::mpsc::channel();
        let path = path.clone();
        std::thread::spawn(move || {
            let _ = sender.send(decode::load(&path).map(Picture::from_loaded));
        });
        receiver
    });

    let settings = Settings::load();
    choose_renderer(settings.gpu);
    let app = AppWindow::new().expect("the window opens");
    show_settings(&app, &settings);
    let state: Shared = Rc::new(RefCell::new(State {
        settings,
        ..State::default()
    }));
    UI_STATE.with(|cell| *cell.borrow_mut() = Rc::downgrade(&state));

    if let Some(target) = target {
        state.borrow_mut().folder = Folder::open(&target);
        if let Some(receiver) = early {
            take_early(&app, &state, receiver);
        }
    }
    show_current(&app, &state);

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_settings_changed(move || {
        if let Some(app) = weak.upgrade() {
            settings_changed(&app, &st, settings_from(&app));
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_reset_settings(move || {
        if let Some(app) = weak.upgrade() {
            let defaults = Settings::default();
            show_settings(&app, &defaults);
            settings_changed(&app, &st, defaults);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_navigate(move |step| {
        if let Some(app) = weak.upgrade() {
            step_by(&app, &st, step as isize);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_wheel_navigate(move |delta| {
        let Some(app) = weak.upgrade() else { return };
        let step = {
            let mut s = st.borrow_mut();
            s.wheel += delta;
            if s.wheel.abs() < WHEEL_STEP {
                return;
            }
            // Scroll down (negative delta) = next picture, scroll up = previous, as in ImageView.
            let step = if s.wheel < 0.0 { 1 } else { -1 };
            s.wheel = 0.0;
            step
        };
        step_by(&app, &st, step);
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_open_file(move || {
        let Some(app) = weak.upgrade() else { return };
        if !confirm_leave(&app, &st) {
            return;
        }
        let start = st
            .borrow()
            .folder
            .current()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open picture")
            .add_filter("Pictures", folder::IMAGE_EXTENSIONS)
            .add_filter("All files", &["*"]);
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            open_path(&app, &st, &path);
        }
    });

    let weak = app.as_weak();
    app.on_toggle_fullscreen(move || {
        if let Some(app) = weak.upgrade() {
            let on = !app.window().is_fullscreen();
            set_fullscreen(&app, on);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_edit(move |op| {
        let Some(app) = weak.upgrade() else { return };
        let op = match op.as_str() {
            "rotate-left" => edit::Op::RotateLeft,
            "rotate-right" => edit::Op::RotateRight,
            "flip-h" => edit::Op::FlipHorizontal,
            "flip-v" => edit::Op::FlipVertical,
            _ => return,
        };
        let Some(pixels) = st.borrow().pixels() else {
            return;
        };
        change(&app, &st, edit::apply(op, &pixels));
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_apply_crop(move || {
        if let Some(app) = weak.upgrade() {
            apply_crop(&app, &st);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_resize_to(move |w, h| {
        let Some(app) = weak.upgrade() else { return };
        let parse = |s: &str| {
            s.trim()
                .parse::<u32>()
                .ok()
                .filter(|v| (1..=65_535).contains(v))
        };
        let (Some(w), Some(h)) = (parse(&w), parse(&h)) else {
            warn("Width and height must be whole numbers from 1 to 65535.");
            return;
        };
        let Some(pixels) = st.borrow().pixels() else {
            return;
        };
        app.invoke_close_panels();
        if (w, h) != pixels.dimensions() {
            change(&app, &st, edit::resize(&pixels, w, h));
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_undo(move || {
        if let Some(app) = weak.upgrade() {
            undo(&app, &st);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_save(move || {
        if let Some(app) = weak.upgrade() {
            save(&app, &st);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_save_as(move || {
        if let Some(app) = weak.upgrade() {
            save_as(&app, &st);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_wallpaper(move |mode| {
        if let Some(app) = weak.upgrade() {
            set_wallpaper(&app, &st, mode.as_str());
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_toggle_info(move || {
        let Some(app) = weak.upgrade() else { return };
        let show = !app.get_showing_info();
        app.set_showing_info(show);
        if show {
            app.set_showing_settings(false);
            refresh_info(&app, &st);
        } else {
            app.invoke_close_panels(); // gives the keyboard back to the picture
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_copy_info(move || {
        let Some(app) = weak.upgrade() else { return };
        let Some(sections) = info_sections(&st) else {
            return;
        };
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(info::as_text(&sections))) {
            Ok(()) => notify(&app, "Information copied"),
            Err(e) => warn(&format!("Could not copy to the clipboard: {e}")),
        }
    });

    let st = state.clone();
    app.on_show_in_folder(move || {
        if let Some(path) = st.borrow().folder.current() {
            show_in_folder(path);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_key(move |text, ctrl, shift| {
        if let Some(app) = weak.upgrade() {
            handle_key(&app, &st, text.as_str(), ctrl, shift);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.window()
        .on_close_requested(move || match weak.upgrade() {
            Some(app) if !confirm_leave(&app, &st) => CloseRequestResponse::KeepWindowShown,
            Some(app) => {
                save_window(&app, &st);
                CloseRequestResponse::HideWindow
            }
            None => CloseRequestResponse::HideWindow,
        });

    // Where the window was left last time, before it first shows.
    let (remember, fullscreen) = {
        let s = &state.borrow().settings;
        (s.remember_window, s.start_fullscreen)
    };
    if remember {
        window_state::restore(app.window());
    }
    if fullscreen {
        set_fullscreen(&app, true);
    }
    // Once the window is on screen (its first frame drawn), the title bar and the taskbar take
    // the exe's own icon frames.
    #[cfg(windows)]
    {
        let mut done = false;
        let _ = app.window().set_rendering_notifier(move |s, _| {
            if !done && matches!(s, slint::RenderingState::AfterRendering) {
                done = true;
                slint::Timer::single_shot(std::time::Duration::ZERO, use_exe_icons);
            }
        });
    }
    app.run().expect("the event loop runs");
}

fn handle_key(app: &AppWindow, state: &Shared, text: &str, ctrl: bool, shift: bool) {
    use slint::platform::Key;
    let is = |key: Key| text == slint::SharedString::from(key).as_str();
    let letter = |c: &str| !ctrl && text.eq_ignore_ascii_case(c);
    if is(Key::Return) && app.get_cropping() {
        apply_crop(app, state);
    } else if is(Key::Escape) {
        if app.get_cropping() || app.get_resizing() {
            app.invoke_close_panels();
        } else if app.get_showing_settings() {
            app.invoke_toggle_settings();
        } else if app.get_has_zoom_box() {
            app.invoke_clear_zoom_box();
        } else if app.get_showing_info() {
            app.invoke_toggle_info();
        } else if app.window().is_fullscreen() {
            set_fullscreen(app, false);
        } else if confirm_leave(app, state) {
            save_window(app, state);
            let _ = app.hide();
        }
    } else if is(Key::RightArrow) || is(Key::PageDown) || text == " " {
        step_by(app, state, 1);
    } else if is(Key::LeftArrow) || is(Key::PageUp) || is(Key::Backspace) {
        step_by(app, state, -1);
    } else if is(Key::Home) {
        go_to(app, state, 0);
    } else if is(Key::End) {
        let last = state.borrow().folder.files.len().saturating_sub(1);
        go_to(app, state, last);
    } else if is(Key::F11) || letter("f") {
        app.invoke_toggle_fullscreen();
    } else if ctrl && shift && wallpaper_key(text).is_some() {
        // IrfanView's wallpaper shortcuts (its Ctrl+Shift+S, Stretched, is Save as here).
        if app.get_has_picture() || text.eq_ignore_ascii_case("p") {
            set_wallpaper(app, state, wallpaper_key(text).unwrap_or_default());
        }
    } else if letter("i") && app.get_has_picture() {
        app.invoke_toggle_info();
    } else if ctrl && shift && text.eq_ignore_ascii_case("s") {
        save_as(app, state);
    } else if ctrl && text.eq_ignore_ascii_case("s") {
        save(app, state);
    } else if is(Key::Delete) && !ctrl {
        delete_current(app, state);
    } else if ctrl && text.eq_ignore_ascii_case("z") {
        undo(app, state);
    } else if ctrl && text.eq_ignore_ascii_case("o") {
        app.invoke_open_file();
    } else if ctrl && text.eq_ignore_ascii_case("r") {
        if app.get_has_picture() {
            app.invoke_open_resize();
        }
    } else if letter("r") {
        app.invoke_edit("rotate-right".into());
    } else if letter("l") {
        app.invoke_edit("rotate-left".into());
    } else if letter("h") {
        app.invoke_edit("flip-h".into());
    } else if letter("v") {
        app.invoke_edit("flip-v".into());
    } else if letter("c") && app.get_has_picture() {
        app.invoke_start_crop();
    } else if text == "0" {
        app.invoke_fit_to_window();
    } else if text == "1" {
        app.invoke_actual_size();
    } else if text == "+" || text == "=" {
        app.invoke_zoom_center(1.25);
    } else if text == "-" {
        app.invoke_zoom_center(0.8);
    }
}

fn warn(text: &str) {
    MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("ImageView")
        .set_description(text)
        .set_buttons(MessageButtons::Ok)
        .show();
}

fn current_name(state: &Shared) -> String {
    let s = state.borrow();
    s.folder
        .current()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Asks to save an edited picture before it is left; false when the user cancels.
fn confirm_leave(app: &AppWindow, state: &Shared) -> bool {
    if state.borrow().editing.is_none() {
        return true;
    }
    if !state.borrow().settings.confirm_leave {
        state.borrow_mut().editing = None; // "Ask to save changes" is off: they are dropped
        return true;
    }
    let answer = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("ImageView")
        .set_description(format!("Save changes to {}?", current_name(state)))
        .set_buttons(MessageButtons::YesNoCancel)
        .show();
    match answer {
        MessageDialogResult::Yes => save(app, state),
        MessageDialogResult::No => {
            state.borrow_mut().editing = None;
            true
        }
        _ => false,
    }
}

fn open_path(app: &AppWindow, state: &Shared, path: &Path) {
    {
        let mut s = state.borrow_mut();
        s.editing = None;
        s.folder = Folder::open(path);
    }
    show_current(app, state);
}

fn step_by(app: &AppWindow, state: &Shared, step: isize) {
    if !confirm_leave(app, state) {
        return;
    }
    let moved = {
        let mut s = state.borrow_mut();
        let wrap = s.settings.wrap;
        s.folder.step(step, wrap).is_some()
    };
    if moved {
        // Moving away from the end takes "First picture" / "Last picture" off at once.
        if matches!(app.get_notice().as_str(), "First picture" | "Last picture") {
            app.set_notice("".into());
        }
        show_current(app, state);
    } else if state.borrow().folder.files.len() > 1 {
        notify(
            app,
            if step > 0 {
                "Last picture"
            } else {
                "First picture"
            },
        );
    }
}

fn go_to(app: &AppWindow, state: &Shared, index: usize) {
    if !confirm_leave(app, state) {
        return;
    }
    if state.borrow_mut().folder.go_to(index).is_some() {
        show_current(app, state);
    }
}

/// Replaces the picture on screen with an edited version, keeping the previous one for undo.
fn change(app: &AppWindow, state: &Shared, pixels: RgbaImage) {
    {
        let mut s = state.borrow_mut();
        let Some(before) = s.pixels() else { return };
        let editing = s.editing.get_or_insert_with(|| Editing {
            pixels: before.clone(),
            undo: Vec::new(),
        });
        editing.undo.push(before);
        if editing.undo.len() > UNDO_LIMIT {
            editing.undo.remove(0);
        }
        editing.pixels = pixels;
    }
    show_edited(app, state);
}

/// Ctrl+Z and the Undo button: an unsaved edit first, else the last deletion.
fn undo(app: &AppWindow, state: &Shared) {
    if state.borrow().editing.is_none() {
        restore_deleted(app, state);
        return;
    }
    let back_to_file = {
        let mut s = state.borrow_mut();
        let Some(editing) = s.editing.as_mut() else {
            return;
        };
        let Some(previous) = editing.undo.pop() else {
            return;
        };
        editing.pixels = previous;
        editing.undo.is_empty()
    };
    if back_to_file {
        // Every edit undone: the picture is the file again, not "modified".
        state.borrow_mut().editing = None;
        show_current(app, state);
    } else {
        show_edited(app, state);
    }
}

fn apply_crop(app: &AppWindow, state: &Shared) {
    let (x, y, w, h) = (
        app.get_sel_x(),
        app.get_sel_y(),
        app.get_sel_w(),
        app.get_sel_h(),
    );
    let Some(pixels) = state.borrow().pixels() else {
        return;
    };
    let cropped = edit::crop(
        &pixels,
        x.round() as i64,
        y.round() as i64,
        w.round() as i64,
        h.round() as i64,
    );
    app.invoke_close_panels();
    if let Some(cropped) = cropped.filter(|c| c.dimensions() != pixels.dimensions()) {
        change(app, state, cropped);
        app.invoke_fit_to_window();
    }
}

/// Shows the edited pixels, with the footer and title saying so.
fn show_edited(app: &AppWindow, state: &Shared) {
    let s = state.borrow();
    let Some(editing) = &s.editing else { return };
    let (w, h) = editing.pixels.dimensions();
    app.set_picture(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
        editing.pixels.as_raw(),
        w,
        h,
    )));
    app.set_has_picture(true);
    app.set_modified(true);
    app.set_can_undo(!editing.undo.is_empty());
    let position = format!("[{} / {}]", s.folder.index + 1, s.folder.files.len());
    let name = s
        .folder
        .current()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let bits = s.shown.as_ref().map_or(32, |p| p.bits_per_pixel);
    app.set_status_before_zoom(
        status::line(&[&position, &name, &status::dimensions(w, h, bits)]).into(),
    );
    let file_size = s
        .shown
        .as_ref()
        .map_or(String::new(), |p| status::human_size(p.file_size));
    let memory = status::human_size(u64::from(w) * u64::from(h) * 4);
    app.set_status_after_zoom(format!("{file_size} / {memory}").into());
    app.set_window_title(format!("* {name}  {position} — ImageView").into());
    drop(s);
    refresh_info(app, state);
}

/// Saves the edited picture over its file. False when it could not be saved.
fn save(app: &AppWindow, state: &Shared) -> bool {
    let (pixels, path) = {
        let s = state.borrow();
        match (&s.editing, s.folder.current()) {
            (Some(e), Some(p)) => (e.pixels.clone(), p.to_path_buf()),
            _ => return true,
        }
    };
    if edit::format_for(&path).is_none() {
        return save_as(app, state); // SVG and other formats ImageView reads but can't write
    }
    if decode::is_animated_gif(&path) {
        let answer = MessageDialog::new()
            .set_level(MessageLevel::Warning)
            .set_title("ImageView")
            .set_description(
                "This GIF is animated. Saving over it keeps only the frame you see. Save anyway?",
            )
            .set_buttons(MessageButtons::YesNo)
            .show();
        if answer != MessageDialogResult::Yes {
            return false;
        }
    }
    let (quality, keep_date) = {
        let s = &state.borrow().settings;
        (s.jpeg_quality, s.keep_date)
    };
    let date = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if let Err(e) = edit::save(&pixels, &path, quality) {
        warn(&format!("Could not save {}:\n{e}", path.display()));
        return false;
    }
    if let Some(date) = date.filter(|_| keep_date) {
        let _ = std::fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_modified(date));
    }
    {
        let mut s = state.borrow_mut();
        s.editing = None;
        s.forget(&path);
    }
    show_current(app, state);
    true
}

/// Saves the picture on screen under a new name or format, then shows that file.
fn save_as(app: &AppWindow, state: &Shared) -> bool {
    let Some(pixels) = state.borrow().pixels() else {
        return false;
    };
    let current = state.borrow().folder.current().map(Path::to_path_buf);
    let mut dialog = rfd::FileDialog::new().set_title("Save picture as");
    for (label, exts) in edit::SAVE_FILTERS {
        dialog = dialog.add_filter(*label, exts);
    }
    if let Some(current) = &current {
        if let Some(dir) = current.parent() {
            dialog = dialog.set_directory(dir);
        }
        let stem = current
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = edit::format_for(current)
            .and_then(|_| current.extension())
            .map_or("jpg".into(), |e| e.to_string_lossy().into_owned());
        dialog = dialog.set_file_name(format!("{stem}.{ext}"));
    }
    let Some(mut target) = dialog.save_file() else {
        return false;
    };
    if target.extension().is_none() {
        target.set_extension("jpg");
    }
    let quality = state.borrow().settings.jpeg_quality;
    if let Err(e) = edit::save(&pixels, &target, quality) {
        warn(&format!("Could not save {}:\n{e}", target.display()));
        return false;
    }
    {
        let mut s = state.borrow_mut();
        s.editing = None;
        s.forget(&target);
    }
    open_path(app, state, &target); // rescans the folder, so the new file is part of browsing
    true
}

/// Shows the folder's current file, decoding it now unless a neighbour preload already did.
fn show_current(app: &AppWindow, state: &Shared) {
    let (path, position, several) = {
        let mut s = state.borrow_mut();
        s.waiting = None;
        let position = format!("[{} / {}]", s.folder.index + 1, s.folder.files.len());
        (
            s.folder.current().map(Path::to_path_buf),
            position,
            s.folder.files.len() > 1,
        )
    };
    app.set_has_files(several);
    app.set_modified(false);
    app.set_can_undo(!state.borrow().deleted.is_empty()); // a deletion can be undone
    app.invoke_close_panels();
    let Some(path) = path else {
        state.borrow_mut().shown = None;
        app.set_has_picture(false);
        app.set_status_before_zoom("No file loaded".into());
        app.set_status_after_zoom("".into());
        app.set_status_date("".into());
        app.set_window_title("ImageView".into());
        return;
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    app.set_window_title(format!("{name}  {position} — ImageView").into());

    let cached = state.borrow_mut().cached(&path);
    let decoding = cached.is_none() && state.borrow().pending.contains(&path);
    if decoding {
        // A neighbour already being decoded (or the start's picture): not a second time.
        show_loading(app, state, &path, &position, &name);
        preload_neighbours(app, state);
        return;
    }
    let picture = match cached {
        Some(p) => Ok(p),
        None => decode::load(&path).map(|l| Arc::new(Picture::from_loaded(l))),
    };
    match picture {
        Ok(picture) => {
            {
                let mut s = state.borrow_mut();
                s.remember(picture.clone());
                s.shown = Some(picture.clone());
            }
            let (w, h) = (picture.pixels.width(), picture.pixels.height());
            let had_picture = app.get_has_picture();
            app.set_picture(Image::from_rgba8(picture.pixels.clone()));
            app.set_has_picture(true);
            app.invoke_picture_shown(had_picture);
            let dims = status::dimensions(w, h, picture.bits_per_pixel);
            app.set_status_before_zoom(status::line(&[&position, &name, &dims]).into());
            let memory = status::human_size(u64::from(w) * u64::from(h) * 4);
            app.set_status_after_zoom(
                format!("{} / {}", status::human_size(picture.file_size), memory).into(),
            );
            app.set_status_date(
                picture
                    .modified
                    .map(status::file_date)
                    .unwrap_or_default()
                    .into(),
            );
        }
        Err(reason) => {
            state.borrow_mut().shown = None;
            app.set_has_picture(false);
            app.set_message(
                format!("Can't open {name}\n\n{reason}\n\nLeft / Right to keep browsing").into(),
            );
            app.set_status_before_zoom(status::line(&[&position, &name]).into());
            app.set_status_after_zoom("".into());
            app.set_status_date("".into());
        }
    }
    refresh_info(app, state);
    preload_neighbours(app, state);
}

/// Takes the picture decoded during the start: at once when it is ready by then (or nearly);
/// else the window opens saying it is loading, and the picture follows when it arrives.
fn take_early(
    app: &AppWindow,
    state: &Shared,
    receiver: std::sync::mpsc::Receiver<Result<Picture, String>>,
) {
    use std::sync::mpsc::RecvTimeoutError;
    // The folder's own path for it, which the cache and browsing go by.
    let Some(path) = state.borrow().folder.current().map(Path::to_path_buf) else {
        return;
    };
    match receiver.recv_timeout(EARLY_WAIT) {
        Ok(Ok(mut picture)) => {
            picture.path = path;
            state.borrow_mut().remember(Arc::new(picture));
        }
        // show_current decodes it again, and says why it can't be opened.
        Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {}
        Err(RecvTimeoutError::Timeout) => {
            state.borrow_mut().pending.push(path.clone());
            let weak = app.as_weak();
            std::thread::spawn(move || {
                let decoded = receiver
                    .recv()
                    .unwrap_or_else(|_| Err("the picture could not be decoded".into()));
                decoded_in_background(weak, path, decoded);
            });
        }
    }
}

/// Hands a picture decoded on another thread to the UI thread: it joins the cache, and shows
/// when it is the one the window is waiting for.
fn decoded_in_background(
    weak: slint::Weak<AppWindow>,
    path: PathBuf,
    decoded: Result<Picture, String>,
) {
    let _ = slint::invoke_from_event_loop(move || {
        let Some(app) = weak.upgrade() else { return };
        let Some(state) = UI_STATE.with(|cell| cell.borrow().upgrade()) else {
            return;
        };
        let show = {
            let mut s = state.borrow_mut();
            s.pending.retain(|p| p != &path);
            if let Ok(mut picture) = decoded {
                picture.path = path.clone();
                s.remember(Arc::new(picture));
            }
            s.waiting.as_ref() == Some(&path)
        };
        // A failed decode is not cached: show_current tries once more and says why.
        if show {
            show_current(&app, &state);
        }
    });
}

/// The folder's current picture is still being decoded in the background: says so, and
/// `decoded_in_background` shows it when it arrives. The picture before stays on screen
/// meanwhile, but edits, saving and the information panel see none.
fn show_loading(app: &AppWindow, state: &Shared, path: &Path, position: &str, name: &str) {
    {
        let mut s = state.borrow_mut();
        s.waiting = Some(path.to_path_buf());
        s.shown = None;
    }
    // Plain dots: an ellipsis character could make the first text layout search other fonts.
    if app.get_has_picture() {
        app.set_status_before_zoom(status::line(&[position, name]).into());
        app.set_status_after_zoom("loading...".into());
    } else {
        app.set_message(format!("Loading {name} ...").into());
        app.set_status_before_zoom(status::line(&[position, name, "loading..."]).into());
        app.set_status_after_zoom("".into());
    }
    app.set_status_date("".into());
    refresh_info(app, state);
}

/// Decodes the next and previous pictures on background threads, so browsing waits for none.
fn preload_neighbours(app: &AppWindow, state: &Shared) {
    let wanted: Vec<PathBuf> = {
        let s = state.borrow();
        s.folder
            .neighbours(usize::from(s.settings.preload), s.settings.wrap)
            .into_iter()
            .filter(|p| !s.cache.iter().any(|c| &c.path == p) && !s.pending.contains(p))
            .collect()
    };
    for path in wanted {
        state.borrow_mut().pending.push(path.clone());
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let decoded = decode::load(&path).map(Picture::from_loaded);
            decoded_in_background(weak, path, decoded);
        });
    }
}

fn wallpaper_key(text: &str) -> Option<&'static str> {
    match text.to_ascii_lowercase().as_str() {
        "c" => Some("centered"),
        "f" => Some("fill"),
        "t" => Some("tiled"),
        "x" => Some("fit"),
        "p" => Some("previous"),
        _ => None,
    }
}

/// A short message in the footer, cleared after a few seconds unless another replaced it.
fn notify(app: &AppWindow, text: &str) {
    app.set_notice(text.into());
    let weak = app.as_weak();
    let shown = slint::SharedString::from(text);
    slint::Timer::single_shot(std::time::Duration::from_secs(4), move || {
        if let Some(app) = weak.upgrade().filter(|a| a.get_notice() == shown) {
            app.set_notice("".into());
        }
    });
}

fn set_wallpaper(app: &AppWindow, state: &Shared, mode: &str) {
    let result = if mode == "previous" {
        wallpaper::restore_previous()
    } else {
        let Some(mode) = wallpaper::Mode::parse(mode) else {
            return;
        };
        let (path, pixels, edited) = {
            let s = state.borrow();
            (
                s.folder.current().map(Path::to_path_buf),
                s.pixels(),
                s.editing.is_some(),
            )
        };
        let (Some(path), Some(pixels)) = (path, pixels) else {
            return;
        };
        wallpaper::set(&path, &pixels, edited, mode)
    };
    match result {
        Ok(text) => notify(app, &text),
        Err(e) => warn(&format!("Could not change the wallpaper: {e}")),
    }
}

/// The information sections for the picture on screen.
fn info_sections(state: &Shared) -> Option<Vec<info::Section>> {
    let s = state.borrow();
    let path = s.folder.current()?;
    let shown = s.shown.as_ref()?;
    let pixels = s.pixels()?;
    let subject = info::Subject {
        path,
        pixels: &pixels,
        original: (shown.pixels.width(), shown.pixels.height()),
        bits_per_pixel: shown.bits_per_pixel,
        file_size: shown.file_size,
        modified: shown.modified,
        created: shown.created,
        position: (s.folder.index + 1, s.folder.files.len()),
        load_ms: Some(shown.load_ms),
        edited: s.editing.is_some(),
    };
    Some(info::gather(&subject))
}

/// Fills the information panel, when it is open, for the picture on screen.
fn refresh_info(app: &AppWindow, state: &Shared) {
    if !app.get_showing_info() {
        return;
    }
    let rows: Vec<InfoRow> = info_sections(state)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|section| {
            std::iter::once(InfoRow {
                heading: true,
                label: section.title.into(),
                value: "".into(),
            })
            .chain(section.rows.into_iter().map(|(label, value)| InfoRow {
                heading: false,
                label: label.into(),
                value: value.into(),
            }))
        })
        .collect();
    app.set_info_rows(std::rc::Rc::new(slint::VecModel::from(rows)).into());
}

/// Opens the file manager at the picture (selected, on Windows).
fn show_in_folder(path: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    #[cfg(not(windows))]
    if let Some(dir) = path.parent() {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

/// Full screen with nothing but the picture: the bars start hidden and slide in together at
/// either edge.
fn set_fullscreen(app: &AppWindow, on: bool) {
    app.set_show_bars(false);
    app.set_bars_pinned(false);
    app.set_fullscreen(on);
    app.window().set_fullscreen(on);
}

/// Draws with the GPU (OpenGL, through FemtoVG) when it can: it waits for the screen's refresh,
/// so a fast pan in full screen does not tear, and it scales the picture on the graphics card.
/// Falls back to the software renderer where OpenGL is missing (a remote desktop, no drivers);
/// IMAGEVIEW_RENDERER=software asks for it.
fn choose_renderer(gpu_setting: bool) {
    let wanted = std::env::var("IMAGEVIEW_RENDERER")
        .unwrap_or_else(|_| if gpu_setting { "femtovg" } else { "software" }.into());
    let gpu = wanted != "software"
        && slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("femtovg".into())
            .select()
            .is_ok();
    if !gpu {
        let _ = slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("software".into())
            .select();
    }
}

/// Del: moves the picture on screen to the Recycle Bin and shows the next one.
fn delete_current(app: &AppWindow, state: &Shared) {
    let Some(path) = state.borrow().folder.current().map(Path::to_path_buf) else {
        return;
    };
    if state.borrow().settings.confirm_delete {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let answer = MessageDialog::new()
            .set_level(MessageLevel::Warning)
            .set_title("ImageView")
            .set_description(format!("Move {name} to the Recycle Bin?"))
            .set_buttons(MessageButtons::YesNo)
            .show();
        if answer != MessageDialogResult::Yes {
            return;
        }
    }
    if let Err(e) = recycle::delete(&path) {
        warn(&format!("Could not delete {}:\n{e}", path.display()));
        return;
    }
    {
        let mut s = state.borrow_mut();
        s.editing = None; // unsaved edits of a deleted picture go with it
        s.forget(&path);
        let i = s.folder.index;
        s.folder.files.remove(i);
        // The next picture takes its place; after the last one, the one before.
        s.folder.index = i.min(s.folder.files.len().saturating_sub(1));
        s.deleted.push(path.clone());
    }
    show_current(app, state);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    notify(app, &format!("Deleted {name} (Ctrl+Z brings it back)"));
}

/// Brings the last deleted picture back from the Recycle Bin and shows it.
fn restore_deleted(app: &AppWindow, state: &Shared) {
    let Some(path) = state.borrow_mut().deleted.pop() else {
        return;
    };
    match recycle::restore(&path) {
        Ok(()) => {
            open_path(app, state, &path); // rescans the folder, so it is in its place again
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            notify(app, &format!("Restored {name}"));
        }
        Err(e) => {
            show_current(app, state);
            warn(&format!("Could not bring back {}:\n{e}", path.display()));
        }
    }
}

/// Puts the settings into the Settings panel, which the window's behaviour follows.
fn show_settings(app: &AppWindow, s: &Settings) {
    app.set_setting_wrap(s.wrap);
    app.set_setting_wheel(i32::from(s.wheel_zooms));
    app.set_setting_open_zoom(match s.open_zoom {
        OpenZoom::FitLarge => 0,
        OpenZoom::FitAll => 1,
        OpenZoom::Actual => 2,
    });
    app.set_setting_keep_zoom(s.keep_zoom);
    app.set_setting_background(match s.background {
        Background::Dark => 0,
        Background::Black => 1,
        Background::Checker => 2,
    });
    app.set_setting_start_fullscreen(s.start_fullscreen);
    app.set_setting_remember_window(s.remember_window);
    // The offered quality nearest the one in the file.
    let jpeg = settings::JPEG_QUALITIES
        .iter()
        .enumerate()
        .min_by_key(|(_, q)| q.abs_diff(s.jpeg_quality))
        .map_or(3, |(i, _)| i);
    app.set_setting_jpeg(jpeg as i32);
    app.set_setting_confirm_delete(s.confirm_delete);
    app.set_setting_confirm_leave(s.confirm_leave);
    app.set_setting_keep_date(s.keep_date);
    app.set_setting_renderer(i32::from(!s.gpu));
    app.set_setting_preload(i32::from(s.preload));
}

/// The settings as the Settings panel shows them.
fn settings_from(app: &AppWindow) -> Settings {
    Settings {
        wrap: app.get_setting_wrap(),
        wheel_zooms: app.get_setting_wheel() == 1,
        open_zoom: match app.get_setting_open_zoom() {
            1 => OpenZoom::FitAll,
            2 => OpenZoom::Actual,
            _ => OpenZoom::FitLarge,
        },
        keep_zoom: app.get_setting_keep_zoom(),
        background: match app.get_setting_background() {
            1 => Background::Black,
            2 => Background::Checker,
            _ => Background::Dark,
        },
        start_fullscreen: app.get_setting_start_fullscreen(),
        remember_window: app.get_setting_remember_window(),
        jpeg_quality: settings::JPEG_QUALITIES
            .get(app.get_setting_jpeg() as usize)
            .copied()
            .unwrap_or(95),
        confirm_delete: app.get_setting_confirm_delete(),
        confirm_leave: app.get_setting_confirm_leave(),
        keep_date: app.get_setting_keep_date(),
        gpu: app.get_setting_renderer() == 0,
        preload: app.get_setting_preload().clamp(0, 4) as u8,
    }
}

/// Keeps and saves changed settings, and applies the ones Rust acts on at once.
fn settings_changed(app: &AppWindow, state: &Shared, new: Settings) {
    let open_zoom_changed = state.borrow().settings.open_zoom != new.open_zoom;
    if let Err(e) = new.save() {
        warn(&format!("Could not save the settings: {e}"));
    }
    state.borrow_mut().settings = new;
    if open_zoom_changed && app.get_has_picture() {
        app.invoke_picture_shown(false); // the picture on screen follows the new choice
    }
    preload_neighbours(app, state); // more pictures ahead, or going round, may want some now
}

/// Saves the window's place on closing, unless "Remember window position" is off.
fn save_window(app: &AppWindow, state: &Shared) {
    if state.borrow().settings.remember_window {
        window_state::save(app.window());
    }
}

/// Gives the window the icon frames built into imageview.exe (resource 1, assets/app.ico), each
/// at the size Windows wants for the title bar and the taskbar at the window's DPI. The window
/// icon Slint sets is one 256 px picture, which Windows shrinks to 16 px with a smear.
#[cfg(windows)]
fn use_exe_icons() {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, ICON_BIG, ICON_SMALL, IMAGE_ICON, IsWindowVisible, LR_DEFAULTCOLOR,
        LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SendMessageW, WM_SETICON,
    };

    // Called for each window of the UI thread; ImageView's is the visible one.
    unsafe extern "system" fn set_icons(hwnd: HWND, _: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: plain Win32 calls on a window of this thread; the icons are loaded from this
        // exe's resources and stay alive for the program's life (shared resource handles).
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let module = GetModuleHandleW(std::ptr::null());
            let dpi = GetDpiForWindow(hwnd);
            for (which, cx, cy) in [
                (ICON_SMALL, SM_CXSMICON, SM_CYSMICON),
                (ICON_BIG, SM_CXICON, SM_CYICON),
            ] {
                let icon = LoadImageW(
                    module,
                    1 as windows_sys::core::PCWSTR, // MAKEINTRESOURCE(1)
                    IMAGE_ICON,
                    GetSystemMetricsForDpi(cx, dpi),
                    GetSystemMetricsForDpi(cy, dpi),
                    LR_DEFAULTCOLOR,
                );
                if !icon.is_null() {
                    SendMessageW(hwnd, WM_SETICON, which as usize, icon as isize);
                }
            }
        }
        1
    }
    // SAFETY: enumerates this thread's windows with a callback that only sets their icons.
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(set_icons), 0);
    }
}
