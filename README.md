<p align="center"><img src="docs/screenshots/app-icon.png" width="96" alt="ImageView icon"></p>

# ImageView-RS

[![Build](https://github.com/takagen99/ImageView-RS/actions/workflows/build.yml/badge.svg)](https://github.com/takagen99/ImageView-RS/actions/workflows/build.yml)

A fast, lightweight image viewer and editor for Windows and Linux (x64 and arm64, including the
NVIDIA GB10 / DGX Spark), written in Rust with [Slint](https://slint.dev). It continues
[ImageView](https://github.com/takagen99/ImageView) (C++, Windows only) on more systems, with
editing and information features from HakuView and IrfanView.

Measured on the development PC (Windows 11, 60 Hz screen, opening a 2048 × 1536 JPEG until the
window shows): about 173 ms with GPU drawing, 61 ms with CPU drawing, against 34 ms for the C++
ImageView and 270 ms for HakuView. The Windows program is one 15 MB file.

## Screenshots

![The main window: toolbar, picture, and the IrfanView-style footer](docs/screenshots/main-window.png)

| | |
| --- | --- |
| ![Image information panel](docs/screenshots/image-information.png) | ![Crop box with its size](docs/screenshots/crop.png) |
| **Image information** (I): file, picture, encoding and camera details | **Crop** (C): drag a box, then its edges, corners or inside |
| ![Resize panel](docs/screenshots/resize.png) | ![Set as wallpaper menu](docs/screenshots/wallpaper-menu.png) |
| **Resize** (Ctrl+R): keep proportions, 25/50/75% | **Set as wallpaper**, as in IrfanView |

![Full screen with the toolbar and footer shown](docs/screenshots/fullscreen.png)
*Full screen: only the picture, until the pointer reaches an edge or you click; then the toolbar
(with its close button) and the footer slide in together over it.*

**File types** get their own icons in Explorer once ImageView is registered (Windows):

![File-type icons for JPEG, PNG, GIF, WebP, BMP, TIFF, ICO, SVG, QOI, PBM, PGM and PPM](docs/screenshots/filetype-icons.png)

The sample pictures in these screenshots were drawn for them; the app icon is drawn by
`tools/make_app_icon.py`.

## What it does

- Opens JPEG, PNG, GIF, WebP, AVIF, BMP, TIFF, ICO, QOI, PBM/PGM/PPM and SVG. AVIF is decoded
  in pure Rust (zenavif, on rav1d), so no C library is needed; an animated AVIF shows its first
  frame. Save as writes AVIF to the other formats only.
- Browses the folder in natural order (`img2` before `img10`); the next and previous pictures
  are decoded in the background.
- Mouse wheel: down = next picture, up = previous, while the picture fits the window; zoomed
  past it, the wheel scrolls the picture (Shift + wheel sideways). Ctrl + wheel zooms at the
  pointer.
- Fit (shrinks large pictures, never enlarges small ones), 1:1, right- or middle-drag to pan.
- Zoom box, as in IrfanView: drag a box on the picture; over it the pointer becomes a
  magnifying glass, and a click zooms so the box fills the window. A click outside it or Esc
  clears it, and Crop (C) starts from it.
- Full screen shows only the picture: the toolbar and the footer slide in over it together when
  the pointer reaches the top or bottom edge, and slide away together when it moves back onto
  the picture. A click on the picture also brings them in, and they stay until the next click.
  The toolbar's top-right button enters full screen; in full screen the same place holds a
  close button that leaves it.
  The picture keeps its size and place while they show.
- Footer as in IrfanView: `[12 / 26] · name · 2048 × 1536 × 24 BPP · 45% · file size / memory`,
  and the file's date at the right edge.
- Edit: rotate, flip, crop (drag a box, then drag its edges, corners or inside), resize (with
  proportions and 25/50/75% presets), undo. Save keeps the format (JPEG at quality 95); Save as
  converts by extension. Leaving an edited picture asks whether to save it.
- Image information (I): one panel of sections with what IrfanView's Image properties and
  HakuView's Media Inspector show. File: name, folder, path, format, disk size, dates, position
  in the folder. Picture: size and megapixels, aspect ratio, colours, transparency, unique
  colours, DPI and print size, memory. Encoding, from the file's own headers: JPEG process
  (baseline/progressive), quality and chroma subsampling; PNG colour type, bit depth and
  interlacing; WebP lossy/lossless/animated; GIF frames; compression ratio, bits per pixel on
  disk, load time. Camera, from EXIF: make, model, lens, date taken, exposure, aperture, ISO,
  focal length, GPS. Copy puts it all on the clipboard as text; Show in folder opens the file
  manager there.
- Set as wallpaper, as in IrfanView: centered, fill, tiled, stretched, stretched (proportional),
  and Previous wallpaper. The picture (with any edits) is copied to ImageView's folder first, and
  the wallpaper in use is saved before the first change, so Previous puts it back. Windows sets
  the desktop's own styles; Linux sets GNOME's `org.gnome.desktop.background`.
- Del moves the picture to the Recycle Bin (Linux: the desktop's trash) and shows the next one;
  Ctrl+Z brings it back to its place, as many times as pictures were deleted.
- Remembers where the window was: position, size and maximized, saved on closing (in
  `%APPDATA%\ImageView\window.txt`, or `~/.config/imageview/window.txt`). A place that is no
  longer on a screen is not used; on Wayland the desktop places windows, so only the size is
  kept.
- File types with their own icons on Windows; a desktop entry on Linux.

Drawing uses the GPU (OpenGL, through Slint's FemtoVG renderer), which waits for the screen's
refresh, so fast panning in full screen does not tear. It costs start-up time: about 173 ms to
open a 2048 × 1536 JPEG, against 61 ms with the CPU renderer (same PC). Where OpenGL is missing
(remote desktop, no drivers) ImageView uses the CPU renderer; `IMAGEVIEW_RENDERER=software` asks
for it.

Not yet: HEIC (it needs a C library), drag and drop onto the window.

## Keys

| Key | Action |
| --- | --- |
| Right, Page Down, Space / Left, Page Up, Backspace | Next / previous picture |
| Home / End | First / last picture |
| 0 / 1 / + / - | Fit / 100% / zoom in / zoom out |
| F, F11, double-click, top-right button | Full screen |
| R / L / H / V | Rotate right / left, flip horizontal / vertical |
| C, then Enter or Esc | Crop: apply or cancel |
| Ctrl+R | Resize |
| Del | Delete the picture to the Recycle Bin (Linux: the trash) and show the next one |
| Ctrl+Z | Undo the last edit; with no edit pending, bring back the last deleted picture |
| Ctrl+S / Ctrl+Shift+S | Save / Save as |
| Ctrl+O | Open |
| I | Image information |
| Ctrl+Shift+C / F / T / X | Wallpaper: centered / fill / tiled / stretched (proportional); stretched has no key, since Ctrl+Shift+S is Save as |
| Ctrl+Shift+P | Previous wallpaper |
| Esc | Close a panel, clear the zoom box, leave full screen, or quit |

## Install

### Linux (Debian / Ubuntu, arm64 or x64), including the GB10

Build a `.deb` on the machine and install it: step by step in
**[docs/BUILD-LINUX.md](docs/BUILD-LINUX.md)**. In short:

```sh
sudo apt install -y git curl build-essential pkg-config libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh && source "$HOME/.cargo/env"
cargo install cargo-deb
git clone https://github.com/takagen99/ImageView-RS.git && cd ImageView-RS
cargo deb
sudo apt install ./target/debian/imageview_*.deb
```

### Windows

Install Rust with [rustup](https://rustup.rs) and the Visual Studio Build Tools ("Desktop
development with C++"), then:

```sh
git clone https://github.com/takagen99/ImageView-RS.git
cd ImageView-RS
cargo build --release
```

Copy `target\release\imageview.exe` to a folder of its own (for example
`%LOCALAPPDATA%\Programs\ImageView`), and register it from there:

```sh
imageview --install-desktop      # file types with their icons, "Open with", Default apps
imageview --uninstall-desktop    # removes them again
```

The file types are named `ImageViewRS.JPEG` and so on, so the C++ ImageView (`ImageView.JPEG`)
can stay installed beside it. Windows only lets you choose the default program yourself:
Settings > Default apps > ImageView > Set default, or Open with > Always.

Each push is built and tested on Windows and Linux by GitHub Actions; the run's page offers the
Windows program and the Linux `.deb` to download.

## Develop

```sh
cargo test --release
cargo clippy --release --all-targets -- -D warnings
cargo fmt
```

| Folder | What |
| --- | --- |
| `src/main.rs` | Window wiring, keys, browsing, editing state |
| `src/decode.rs` | Reading files into pixels (and SVG through resvg) |
| `src/edit.rs` | Rotate, flip, crop, resize, save |
| `src/folder.rs` | Folder listing in natural order |
| `src/info.rs` | Image information: headers, EXIF, unique colours |
| `src/status.rs` | Footer text |
| `src/wallpaper.rs` | Set as wallpaper (Windows, GNOME) |
| `src/recycle.rs` | Delete to and restore from the Recycle Bin / trash |
| `src/window_state.rs` | Remembering the window's place |
| `src/install.rs` | `--install-desktop` (Windows registry, Linux desktop entry) |
| `ui/app.slint` | The window: toolbar, picture, crop box, panels, footer |
| `packaging/linux/` | The desktop entry the `.deb` installs |
| `tools/make_app_icon.py` | Draws `assets/app.ico` and `assets/app.png` (needs Pillow) |
| `docs/screenshots/` | The pictures in this README |

## Licence

GPL-3.0-or-later ([LICENSE](LICENSE)), as ImageView. Slint is used under its GPLv3 licence. The
AVIF decoder, zenavif with rav1d-safe, is used under the AGPL-3.0, which GPLv3 section 13 allows
to be combined with it; the program as distributed is then also under the AGPL-3.0's terms. The
file-type icons are ImageView's, with PBM, PGM and PPM icons added in the same style, and an AVIF
icon made from the WebP one.
