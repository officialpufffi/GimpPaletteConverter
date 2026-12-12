# GimpPaletteConverter

A small Rust desktop app that converts GIMP `.gpl` palettes into PNG images. Open or drop a palette, choose the columns and swatch size, then save the PNG. Includes palette search and previews. Swatches default to one pixel; unused cells are transparent. Image-to-palette conversion is not implemented yet.

## Install

**Windows x64:** Download `GimpPaletteConverter.exe` from this repository's Releases page and run it. No installer or .NET runtime is required.

**Linux x64:** Download and extract the Linux archive from Releases, then run:

```bash
chmod +x GimpPaletteConverter
./GimpPaletteConverter
```

If no download is available yet, build from source below. Linux needs a graphical desktop with OpenGL and an XDG file chooser portal (usually included with GNOME/KDE). On Debian/Ubuntu, install missing runtime components with `sudo apt install libgl1 libxkbcommon0 libwayland-client0 xdg-desktop-portal xdg-desktop-portal-gtk`.

Palettes are discovered under `%APPDATA%\GIMP` on Windows and `$XDG_CONFIG_HOME/GIMP` (default: `~/.config/GIMP`) on Linux, including version subfolders. The usual Linux Flatpak configuration folder is also searched. Other palettes can be opened through **Browse files**.

## CLI

Builds include a separate console executable, `GimpPaletteConverter-cli.exe` on Windows and `GimpPaletteConverter-cli` on Linux. Pass a palette path to print its color count and enter columns, swatch size and output path interactively. Press Enter to accept a suggested value; swatch size defaults to 1 pixel.

```powershell
./GimpPaletteConverter-cli.exe "C:/Palettes/example.gpl"
./GimpPaletteConverter-cli.exe "C:/Palettes/example.gpl" --columns 8 --swatch-size 1 --output "palette.png"
```

```bash
./GimpPaletteConverter-cli ~/palettes/example.gpl
./GimpPaletteConverter-cli ~/palettes/example.gpl -c 8 -s 1 -o palette.png
```

Specify both numeric options to skip prompts. Output defaults to a PNG beside the input palette. Existing files require confirmation in interactive mode or `--force` without prompts. Use `--help` for all options. Passing a palette to the regular application continues to open its graphical preview. The CLI works without a graphical desktop.

## Build

Install the current stable [Rust toolchain](https://rustup.rs/) and download or clone this repository. Run commands from the project folder.

### Windows

Install Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK, then run in PowerShell:

```powershell
cargo test --locked
./build.ps1 -Release
```

Output: `dist/release/GimpPaletteConverter.exe` and `GimpPaletteConverter-cli.exe`.

### Linux

On Debian/Ubuntu, install the build dependencies (other distributions use equivalent packages):

```bash
sudo apt install build-essential pkg-config libx11-dev libxi-dev libxcursor-dev libxrandr-dev libxinerama-dev libgl1-mesa-dev libxkbcommon-dev libwayland-dev
cargo test --locked
bash build.sh --release
```

Output: `dist/release/GimpPaletteConverter` and `GimpPaletteConverter-cli`.
