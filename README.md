# GimpPaletteConverter

A small Rust desktop app that converts GIMP `.gpl` palettes into PNG images and extracts GIMP palettes from images. File actions and conversion controls are separated, with consistent control heights. Open or drop a file, or paste with **Ctrl+V**. Clipboard actions are below the preview on the left; **Clear** is on the right. **Reset** restores the default column count; enable **Auto reset** to update columns automatically when the palette color count changes.

![GimpPaletteConverter main window in dark mode](assets/app-screenshot.png)

Choose **Original order**, **Color code (HEX)**, **Color groups** or **Color wheel**. Color groups start with neutrals from black to white, then group similar hues from dark to light. Color wheel keeps the rectangular pixel grid: white or the nearest available color is placed near the center, with stronger colors arranged by hue around rectangular rings toward the edge. Every palette entry is used exactly once. **Reverse** reverses list order or the wheel's direction without changing RGB values or moving the light center to the edge.

For color wheels, **Columns** still controls the image width and every color occupies one pixel in PNG exports and image clipboard copies. The preview scales this grid to fit the window. Changing columns recalculates the arrangement. GPL exports store the same row order and column count. Unused cells at the end of the last row remain transparent.

**Palette → PNG:** Choose columns and swatch size, then save the PNG. Swatches default to one pixel; unused cells are transparent.

**Image → Palette:** Open a PNG, JPEG, BMP or WebP image and choose a maximum of 1–2048 colors (default 256). The original image's total unique RGB color count is shown separately from the extracted palette size. Images within the chosen limit keep their exact RGB colors, with duplicates removed. Larger palettes contain the requested number of distinct representative source colors: an image with 884 colors produces 512 palette colors when 512 is selected. Original order follows the first appearance of colors or color groups in the image. Fully transparent pixels are ignored; partially transparent pixels keep their RGB values, since `.gpl` does not store transparency. Choose the palette columns and save the `.gpl` file. Image input is limited to 32 million pixels and 16,384 pixels per side.

**Export and clipboard:** Choose PNG, GPL, HEX, CSV, JSON or SVG using the small arrow beside **Save**. **Save** and **Copy to clipboard** use the same format, columns and color order. PNG is copied as an image; the other formats are copied as text. Paste images, copied files, local paths or GPL/HEX/CSV/JSON/SVG text with Ctrl+V. Clipboard data on Linux may require the app to stay open when no clipboard manager is running.

## Palette formats

| Format | Import and export |
| --- | --- |
| HEX | One RGB color per line, such as `#FF8800`. Imports also accept short HEX and bare RGB HEX values. |
| CSV | `hex,r,g,b` columns. Imports also accept HEX-only or RGB-only columns, optional headers and semicolon separators. |
| JSON | Name, columns and color objects containing HEX and RGB. Imports also accept arrays of HEX strings or RGB arrays. |
| SVG | Vector swatch grid with name and columns. Imports extract solid fill/stroke colors, inline/inherited styles and gradient-stop colors. External stylesheets and embedded images are not rendered. |

All palette formats preserve color order and duplicate entries. JSON, SVG and GPL preserve palette name and columns; HEX and CSV contain the color list. Open these files with **Open palette…**, drop them into the preview or paste their text.

## Install

**Windows x64:** Download the Windows installer (`*-setup.exe`) from Releases. It installs the GUI and CLI for your user under `%LOCALAPPDATA%\Programs\GimpPaletteConverter`, creates a Start menu entry for Windows Search, and adds an uninstaller under Installed apps. It adds a CLI launcher to your user PATH automatically; open a new terminal to use it from any folder. No administrator rights or .NET runtime are required. Installing a newer version replaces the existing installation; development installers use a separate folder and Start menu entry. Uninstalling removes the installed files, shortcut and installer-added PATH entry, while keeping your settings and other PATH entries.

For portable use, download `GimpPaletteConverter.exe` and optionally `GimpPaletteConverter-cli.exe` instead. Run them directly; they create no Start menu shortcuts or installation entries. Shortcuts created by older builds are not automatically removed.

**Linux x64:** Download and extract the Linux archive from Releases, then run:

```bash
bash install.sh
```

The Linux installer copies both executables under `~/.local/share/GimpPaletteConverter` and links their commands into `~/.local/bin`, without `sudo`. When needed, it adds this directory to PATH for Bash, Zsh or Fish. Open a new terminal after installation, then run `GimpPaletteConverter` or `GimpPaletteConverter-cli`. Use `bash install.sh --uninstall` from the extracted archive to remove the installation; add `--dev` for development builds. Settings and shared PATH configuration are kept. Use `--help` for custom prefix and PATH options. For portable use, skip installation and run `./GimpPaletteConverter` directly.

If no download is available yet, build from source below. Linux needs a graphical desktop with OpenGL and an XDG file chooser portal (usually included with GNOME/KDE). On Debian/Ubuntu, install missing runtime components with `sudo apt install libgl1 libxkbcommon0 libwayland-client0 xdg-desktop-portal xdg-desktop-portal-gtk`.

Palettes are discovered under `%APPDATA%\GIMP` on Windows and `$XDG_CONFIG_HOME/GIMP` (default: `~/.config/GIMP`) on Linux, including version subfolders. The usual Linux Flatpak configuration folder is also searched. Other palettes can be opened through **Browse files**.

## Settings

The gear button in the upper right opens a centered settings page in the main view. There is no floating settings window. Use **Back to palette**, Escape, or the gear to return. Choose Light or Dark, enable automatic update checks and installation, or use **Check for updates**. Settings are saved in `%APPDATA%\GimpPaletteConverter\settings.json` on Windows and `$XDG_CONFIG_HOME/GimpPaletteConverter/settings.json` (default: `~/.config/GimpPaletteConverter/settings.json`) on Linux.

**Check automatically** checks at startup and once a day while the app is open. **Automatic updates** also downloads newer stable releases and installs them when the app closes. Enabling it enables automatic checks; disabling automatic checks disables automatic updates. Automatic installation is paused in development builds, where updates must be started manually.

Manual checks always offer **Update now**, **Skip this version**, and **Remind me later** when a newer stable release exists, including skipped or deferred releases. Reminders allow 1–30 days (default 3); older settings are clamped to this limit. **Update now** downloads and verifies the update, which installs on exit. The **Update ready** dialog offers **Restart now** to install and reopen the app, or **Close app** to install without restarting. Dismiss the dialog with × to keep working and install later. A scheduled update can be cancelled in Settings. Skipping or postponing the same version also cancels its scheduled installation.

Development builds include a **Debug** menu with previews of both update dialogs. Preview buttons never download, install, close or restart the app. The debug menu and preview controls are excluded from release builds.

The updater supports Windows x64 and Linux x64 and requires a writable application folder. It uses the Windows GUI/CLI executables or the Linux archive attached to the GitHub release, verifies GitHub's SHA-256 asset digests, and updates a companion CLI only when already installed beside the GUI. Settings are preserved. Private repositories cannot be checked anonymously; unavailable or unverifiable assets can be downloaded manually through the release link. Installation errors are shown on the next launch.

## CLI

Builds include a separate console executable, `GimpPaletteConverter-cli.exe` on Windows and `GimpPaletteConverter-cli` on Linux. Pass a palette or image path to convert interactively. By default, palettes produce PNG and images produce GPL. Select another output through the filename extension or `--format png|gpl|hex|csv|json|svg`. Press Enter to accept a suggested value; swatch size defaults to 1 pixel and the image color limit defaults to 256.

After installation, run `GimpPaletteConverter-cli` from any folder. Development installations use `GimpPaletteConverter-cli-dev` on both platforms. Portable executables can still be run by their full or relative path.

```powershell
GimpPaletteConverter-cli "C:/Palettes/example.gpl"
GimpPaletteConverter-cli "C:/Palettes/example.gpl" --columns 8 --swatch-size 1 --output "palette.png"
GimpPaletteConverter-cli "C:/Images/example.png" --max-colors 2048 --columns 16 --sort hex --output "sorted.gpl"
GimpPaletteConverter-cli "C:/Palettes/example.gpl" --sort wheel --columns 16 --output "wheel.png"
GimpPaletteConverter-cli "C:/Palettes/example.json" --columns 16 --output "palette.csv"
GimpPaletteConverter-cli "C:/Images/example.png" --max-colors 256 --columns 16 --format svg --output "palette.svg"
```

```bash
GimpPaletteConverter-cli ~/palettes/example.gpl
GimpPaletteConverter-cli ~/palettes/example.gpl -c 8 -s 1 -o palette.png
GimpPaletteConverter-cli ~/images/example.jpg -m 256 -c 16 -o image.gpl
```

To skip prompts, specify columns plus swatch size for palette-to-PNG/SVG exports, columns alone for text output or `--sort wheel` (swatch size is fixed to 1), or columns plus maximum colors for image input. Use `--sort original` (default), `--sort hex`, `--sort color` or `--sort wheel`, and add `--reverse` to reverse the sequence or wheel direction. Columns cannot exceed the extracted color count (maximum 256 columns). Output defaults beside the source. Existing files require confirmation in interactive mode or `--force` without prompts. Use `--help` for all options. Passing a palette or image to the regular application opens its graphical preview. The CLI works without a graphical desktop.

## Build

Install the current stable [Rust toolchain](https://rustup.rs/) and download or clone this repository. Run commands from the project folder. Development builds keep the current base version directly under `dist/dev/` and move other version groups to `dist/dev/archive/<base-version>/`. Existing archive entries are never overwritten, and numbering also checks the archive. Archiving happens only after a successful development build. Release builds keep the latest output in `dist/release/windows/` or `dist/release/linux/` and archive the previous output under `dist/release/archive/<version>/<platform>/`. Repeated builds of the same version receive numbered archive folders. New releases are packaged before replacing the current output; older outputs without a detectable version use a dated `unversioned` folder. Omit the release flag for development builds, or add `-IncludeSource` (Windows) / `--include-source` (Linux) to package the source files alongside the executables.

### Windows

Install Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK, then run in PowerShell:

```powershell
cargo test --locked
./build.ps1 -Release
```

Output: the portable GUI and CLI in `dist/release/windows/`.

To also create the Windows installer, install [Inno Setup](https://jrsoftware.org/isinfo.php), then run:

```powershell
./build.ps1 -Release -Installer
```

The setup EXE is placed beside the portable executables. Omit `-Release` for a development installer, or add `-IncludeSource` to include a source archive. Inno Setup is found through `PATH` or its usual installation folders; use `-InnoSetupCompiler "C:/path/to/ISCC.exe"` for a custom location. Builds without `-Installer` do not require Inno Setup.

To package existing release executables without compiling Rust again:

```powershell
./installer/build-installer.ps1 -BinaryDirectory ./dist/release/windows
```

GitHub Actions also packages a Windows installer alongside the portable executables. For each stable GitHub release, attach the setup EXE and both portable EXEs; the in-app updater continues to use the portable executables to update either installation in place. The version shown under Installed apps is refreshed by running a newer installer.

### Linux

On Debian/Ubuntu, install the build dependencies (other distributions use equivalent packages):

```bash
sudo apt install build-essential pkg-config libx11-dev libxi-dev libxcursor-dev libxrandr-dev libxinerama-dev libgl1-mesa-dev libxkbcommon-dev libwayland-dev
cargo test --locked
bash build.sh --release
```

Output: `dist/release/linux/GimpPaletteConverter-linux-x86_64.tar.gz`, containing the GUI, CLI and `install.sh`. The unpacked files are also kept in `dist/release/linux/`. Development builds use a `windows/` or `linux/` subfolder inside their build folder.
