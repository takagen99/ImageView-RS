# Build and install ImageView on Linux (arm64, NVIDIA GB10 / DGX Spark)

These steps build ImageView from source on the machine itself and install it as a Debian
package (`.deb`). They are written for an NVIDIA GB10 / DGX Spark running DGX OS (based on
Ubuntu 24.04, arm64), and work the same on other Ubuntu or Debian arm64 and x64 machines.

Building takes a few minutes the first time (Rust compiles all dependencies), then about a
minute after a change.

## 1. Install the build tools

```sh
sudo apt update
sudo apt install -y git curl build-essential pkg-config \
    libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev
```

Install Rust with rustup (accept the defaults), then load it into the current shell:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustc --version        # 1.88 or newer
```

Install `cargo-deb`, which turns the build into a `.deb`:

```sh
cargo install cargo-deb
```

## 2. Get the source

```sh
git clone https://github.com/takagen99/ImageView-RS.git
cd ImageView-RS
```

If the repository is private, GitHub asks for your user name and a personal access token
(Settings > Developer settings > Personal access tokens) instead of a password, or clone with
SSH: `git clone git@github.com:takagen99/ImageView-RS.git`.

## 3. Build and test

```sh
cargo test --release      # 12 tests
cargo deb                 # builds the release program and the package
```

The package is written to `target/debian/`, for example
`target/debian/imageview_0.1.0-1_arm64.deb`.

## 4. Install

```sh
sudo apt install ./target/debian/imageview_*_arm64.deb
```

`apt` installs the libraries it needs as well. This puts:

| File | Where |
| --- | --- |
| The program | `/usr/bin/imageview` |
| Menu entry, and "Open with" for 12 image types | `/usr/share/applications/imageview.desktop` |
| Icon | `/usr/share/icons/hicolor/256x256/apps/imageview.png` |

Start it from the applications menu (ImageView), or:

```sh
imageview ~/Pictures/photo.jpg
```

## 5. Make it the default image viewer

```sh
xdg-mime default imageview.desktop image/jpeg image/png image/gif image/webp image/bmp image/tiff
```

Or in Files (Nautilus): right-click a picture > Open With > Other Application > ImageView,
and switch on "Always use for this file type".

## Update

```sh
cd ImageView-RS
git pull
cargo deb
sudo apt install ./target/debian/imageview_*_arm64.deb
```

## Remove

```sh
sudo apt remove imageview
```

## Notes for the GB10

- **Drawing** uses the GPU through OpenGL (NVIDIA's driver on DGX OS), which keeps panning in
  full screen free of tearing. Where OpenGL is not available (for example over a remote
  desktop without GPU), ImageView draws with the CPU instead. To choose the CPU renderer
  yourself: `IMAGEVIEW_RENDERER=software imageview`.
- **Wallpaper** uses GNOME's settings (`gsettings`, `org.gnome.desktop.background`), which DGX
  OS's desktop is. Other desktops are not supported yet.
- **Open and Save as dialogs** use the desktop's file chooser portal (`xdg-desktop-portal`), which
  GNOME has.

## Troubleshooting

| Message | Fix |
| --- | --- |
| `cargo: command not found` | Run `source "$HOME/.cargo/env"`, or open a new terminal. |
| `The system library 'fontconfig' required by crate 'yeslogic-fontconfig-sys' was not found` | `sudo apt install libfontconfig1-dev pkg-config` |
| `failed to run custom build command for 'xkbcommon-dl'` or a missing `xkbcommon` | `sudo apt install libxkbcommon-dev libxkbcommon-x11-dev` |
| Window does not open: `Failed to create OpenGL context` | Check the NVIDIA driver (`nvidia-smi`), or run with `IMAGEVIEW_RENDERER=software`. |
| `rustc ... is not supported by the following package` | `rustup update` |
| The Open dialog does not appear | `sudo apt install xdg-desktop-portal-gnome`, then log out and in. |
