use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Palette {
    pub name: String,
    pub columns: usize,
    pub colors: Vec<[u8; 3]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorOrder {
    #[default]
    Original,
    ColorCode,
    ColorGroups,
    ColorWheel,
}

impl ColorOrder {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original order",
            Self::ColorCode => "Color code (HEX)",
            Self::ColorGroups => "Color groups",
            Self::ColorWheel => "Color wheel",
        }
    }
}

fn color_group_key(color: &[u8; 3]) -> (u8, u32, u32, [u8; 3]) {
    let [r, g, b] = color.map(i32::from);
    let high = r.max(g).max(b);
    let low = r.min(g).min(b);
    let difference = high - low;
    let lightness = (299 * r + 587 * g + 114 * b) as u32;
    if difference <= 8 || difference * 100 <= high * 12 {
        return (0, lightness, difference as u32, *color);
    }
    let hue = if high == r {
        60 * (g - b) / difference
    } else if high == g {
        120 + 60 * (b - r) / difference
    } else {
        240 + 60 * (r - g) / difference
    }
    .rem_euclid(360);
    let family = ((hue + 15) % 360 / 30 + 1) as u8;
    (
        family,
        lightness,
        (255 - difference * 255 / high) as u32,
        *color,
    )
}

impl Palette {
    pub fn read(path: &Path) -> Result<Self, String> {
        let content =
            fs::read_to_string(path).map_err(|e| format!("Could not read palette: {e}"))?;
        Self::parse(
            &content,
            &path.file_stem().unwrap_or_default().to_string_lossy(),
        )
    }

    pub fn parse(content: &str, fallback: &str) -> Result<Self, String> {
        let mut lines = content.trim_start_matches('\u{feff}').lines();
        if lines.next().map(str::trim) != Some("GIMP Palette") {
            return Err("This is not a GIMP palette. Choose a .gpl file.".into());
        }
        let mut palette = Self {
            name: fallback.into(),
            columns: 0,
            colors: Vec::new(),
        };
        for (index, line) in lines.enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix("Name:") {
                palette.name = name.trim().into();
            } else if let Some(columns) = line.strip_prefix("Columns:") {
                palette.columns = columns
                    .trim()
                    .parse()
                    .map_err(|_| format!("Invalid column count on line {}.", index + 2))?;
            } else {
                let mut fields = line.split_whitespace();
                let mut color = [0; 3];
                for channel in &mut color {
                    *channel = fields
                        .next()
                        .and_then(|v| v.parse::<u8>().ok())
                        .ok_or_else(|| {
                            format!(
                                "Invalid RGB color on line {}. Values must be between 0 and 255.",
                                index + 2
                            )
                        })?;
                }
                palette.colors.push(color);
                if palette.colors.len() > 65_536 {
                    return Err("The palette exceeds 65,536 colors.".into());
                }
            }
        }
        if palette.colors.is_empty() {
            return Err("This palette has no colors.".into());
        }
        Ok(palette)
    }

    pub fn max_columns(&self) -> usize {
        self.colors.len().clamp(1, 256)
    }

    pub fn save_gpl(&self, path: &Path, columns: usize) -> Result<(), String> {
        let content = self.to_gpl(columns)?;
        fs::write(path, content).map_err(|error| format!("Could not save palette: {error}"))
    }

    pub fn to_gpl(&self, columns: usize) -> Result<String, String> {
        if self.colors.is_empty() || self.colors.len() > 65_536 {
            return Err("A GIMP palette must contain between 1 and 65,536 colors.".into());
        }
        if columns == 0 || columns > self.max_columns() {
            return Err(format!(
                "Columns must be between 1 and {}.",
                self.max_columns()
            ));
        }
        let name = self.name.replace(['\r', '\n'], " ");
        let mut content = format!("GIMP Palette\nName: {name}\nColumns: {columns}\n#\n");
        for (index, [r, g, b]) in self.colors.iter().enumerate() {
            use std::fmt::Write as _;
            writeln!(content, "{r:3} {g:3} {b:3}\tColor {}", index + 1)
                .map_err(|error| error.to_string())?;
        }
        Ok(content)
    }

    pub fn apply_order(&mut self, original: &[[u8; 3]], order: ColorOrder, reverse: bool) {
        self.colors = original.to_vec();
        match order {
            ColorOrder::Original => {}
            ColorOrder::ColorCode => self.colors.sort_unstable(),
            ColorOrder::ColorGroups => self.colors.sort_by_key(color_group_key),
            ColorOrder::ColorWheel => {
                self.colors = crate::wheel::arrange(
                    original,
                    self.columns.clamp(1, self.max_columns()),
                    reverse,
                );
                return;
            }
        }
        if reverse {
            self.colors.reverse();
        }
    }

    pub fn dimensions(&self, columns: usize, size: usize) -> Result<(usize, usize), String> {
        if !(1..=256).contains(&columns) || !(1..=256).contains(&size) {
            return Err("Columns and swatch size must be between 1 and 256.".into());
        }
        if columns > self.colors.len() {
            return Err("Columns cannot exceed the number of palette colors.".into());
        }
        let width = columns * size;
        let height = self.colors.len().div_ceil(columns) * size;
        if width > 16384 || height > 16384 || width * height > 32_000_000 {
            return Err("Image too large. Reduce the columns or swatch size (maximum 16,384 px per side and 32 megapixels).".into());
        }
        Ok((width, height))
    }

    pub fn rgba(&self, columns: usize, size: usize) -> Result<(usize, usize, Vec<u8>), String> {
        let (width, height) = self.dimensions(columns, size)?;
        let mut pixels = vec![0; width * height * 4];
        for (index, color) in self.colors.iter().enumerate() {
            for y in 0..size {
                for x in 0..size {
                    let offset =
                        (((index / columns * size + y) * width) + index % columns * size + x) * 4;
                    pixels[offset..offset + 3].copy_from_slice(color);
                    pixels[offset + 3] = 255;
                }
            }
        }
        Ok((width, height, pixels))
    }

    pub fn save(&self, path: &Path, columns: usize, size: usize) -> Result<(), String> {
        let (width, height, pixels) = self.rgba(columns, size)?;
        save_rgba(path, width, height, &pixels)
    }
}

pub fn save_rgba(path: &Path, width: usize, height: usize, pixels: &[u8]) -> Result<(), String> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(pixels).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    let file = fs::File::create(path).map_err(|e| format!("Could not save PNG: {e}"))?;
    let mut writer = BufWriter::new(file);
    writer
        .write_all(&bytes)
        .and_then(|_| writer.flush())
        .map_err(|e| format!("Could not save PNG: {e}"))
}

pub struct Entry {
    pub path: PathBuf,
    pub version: String,
    pub palette: Palette,
}

pub fn gimp_root() -> PathBuf {
    gimp_roots().into_iter().next().unwrap_or_default()
}

#[cfg(not(target_os = "linux"))]
fn gimp_roots() -> Vec<PathBuf> {
    vec![
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join("GIMP"),
    ]
}

#[cfg(target_os = "linux")]
fn gimp_roots() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    linux_gimp_roots(home.as_deref(), config.as_deref())
}

#[cfg(any(target_os = "linux", test))]
fn linux_gimp_roots(home: Option<&Path>, config: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let config = config.filter(|path| path.is_absolute());
    if let Some(config) = config
        .map(Path::to_path_buf)
        .or_else(|| home.map(|path| path.join(".config")))
    {
        roots.push(config.join("GIMP"));
    }
    if let Some(home) = home {
        let flatpak = home.join(".var/app/org.gimp.GIMP/config/GIMP");
        if !roots.contains(&flatpak) {
            roots.push(flatpak);
        }
    }
    roots
}

pub fn discover_installed() -> (Vec<Entry>, usize) {
    let mut entries = Vec::new();
    let mut skipped = 0;
    for root in gimp_roots() {
        let (found, errors) = discover(&root);
        entries.extend(found);
        skipped += errors;
    }
    (entries, skipped)
}

pub fn discover(root: &Path) -> (Vec<Entry>, usize) {
    let mut entries = Vec::new();
    let mut skipped = 0;
    if let Ok(versions) = fs::read_dir(root) {
        for version in versions.flatten() {
            let folder = version.path().join("palettes");
            if folder.is_dir() {
                scan(
                    &folder,
                    &version.file_name().to_string_lossy(),
                    &mut entries,
                    &mut skipped,
                );
            }
        }
    }
    entries.sort_by(|a, b| {
        a.version.cmp(&b.version).then_with(|| {
            a.palette
                .name
                .to_lowercase()
                .cmp(&b.palette.name.to_lowercase())
        })
    });
    (entries, skipped)
}

fn scan(folder: &Path, version: &str, entries: &mut Vec<Entry>, skipped: &mut usize) {
    let Ok(files) = fs::read_dir(folder) else {
        *skipped += 1;
        return;
    };
    for file in files.flatten() {
        let path = file.path();
        if file.file_type().is_ok_and(|t| t.is_symlink()) {
            continue;
        }
        if path.is_dir() {
            scan(&path, version, entries, skipped);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("gpl"))
        {
            match Palette::read(&path) {
                Ok(palette) => entries.push(Entry {
                    path,
                    version: version.into(),
                    palette,
                }),
                Err(_) => *skipped += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = "GIMP Palette\nName: Sample\nColumns: 2\n# test\n255 0 0 Red\n0 255 0 Green\n0 0 255 Blue\n";

    #[test]
    fn linux_paths_follow_xdg_and_include_flatpak() {
        let home = std::env::temp_dir().join("gpc-home");
        let config = home.join("custom-config");
        assert_eq!(
            linux_gimp_roots(Some(&home), None),
            vec![
                home.join(".config/GIMP"),
                home.join(".var/app/org.gimp.GIMP/config/GIMP")
            ]
        );
        assert_eq!(
            linux_gimp_roots(Some(&home), Some(&config))[0],
            config.join("GIMP")
        );
        assert_eq!(
            linux_gimp_roots(Some(&home), Some(Path::new("relative")))[0],
            home.join(".config/GIMP")
        );
        assert!(linux_gimp_roots(None, None).is_empty());
        let flatpak_config = home.join(".var/app/org.gimp.GIMP/config");
        assert_eq!(
            linux_gimp_roots(Some(&home), Some(&flatpak_config)).len(),
            1
        );
    }

    #[test]
    fn parses_and_renders_exact_colors() {
        let palette = Palette::parse(SAMPLE, "fallback").unwrap();
        assert_eq!(palette.name, "Sample");
        assert_eq!(palette.columns, 2);
        let (width, height, rgba) = palette.rgba(2, 2).unwrap();
        assert_eq!((width, height), (4, 4));
        assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&rgba[8..12], &[0, 255, 0, 255]);
        assert_eq!(&rgba[32..36], &[0, 0, 255, 255]);
        assert_eq!(&rgba[60..64], &[0, 0, 0, 0]);
        assert_eq!(palette.dimensions(3, 1).unwrap(), (3, 1));
        assert_eq!(palette.max_columns(), 3);
        assert!(palette.dimensions(4, 1).is_err());
    }

    #[test]
    fn exports_gpl_without_changing_colors_or_allowing_header_injection() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("export.gpl");
        let mut palette = Palette::parse(SAMPLE, "test").unwrap();
        palette.name = "Image\nColumns: 256\rName: injected".into();
        palette.save_gpl(&path, 2).unwrap();
        let loaded = Palette::read(&path).unwrap();
        assert_eq!(loaded.colors, palette.colors);
        assert_eq!(loaded.columns, 2);
        assert_eq!(loaded.name, "Image Columns: 256 Name: injected");
        assert!(palette.save_gpl(&path, 0).is_err());
        assert!(palette.save_gpl(&path, 4).is_err());
    }

    #[test]
    fn sorts_hex_codes_and_restores_original_order_including_duplicates() {
        let original = vec![[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 0, 0]];
        let mut palette = Palette {
            name: "Sort".into(),
            columns: 2,
            colors: original.clone(),
        };
        palette.apply_order(&original, ColorOrder::ColorCode, false);
        assert_eq!(
            palette.colors,
            [[0, 0, 255], [0, 255, 0], [255, 0, 0], [255, 0, 0]]
        );
        let sorted = Palette::parse(&palette.to_gpl(2).unwrap(), "Test").unwrap();
        assert_eq!(sorted.colors, palette.colors);
        palette.apply_order(&original, ColorOrder::Original, false);
        assert_eq!(palette.colors, original);
    }

    #[test]
    fn groups_neutrals_black_to_white_and_hues_dark_to_light() {
        let original = vec![
            [0, 0, 255],
            [255, 255, 255],
            [255, 0, 0],
            [0, 64, 0],
            [0, 0, 0],
            [0, 255, 0],
            [64, 0, 0],
            [128, 128, 128],
            [0, 0, 64],
        ];
        let mut palette = Palette {
            name: "Groups".into(),
            columns: 3,
            colors: original.clone(),
        };
        palette.apply_order(&original, ColorOrder::ColorGroups, false);
        assert_eq!(
            palette.colors,
            [
                [0, 0, 0],
                [128, 128, 128],
                [255, 255, 255],
                [64, 0, 0],
                [255, 0, 0],
                [0, 64, 0],
                [0, 255, 0],
                [0, 0, 64],
                [0, 0, 255]
            ]
        );
        palette.apply_order(&original, ColorOrder::Original, false);
        assert_eq!(palette.colors, original);
    }

    #[test]
    fn exports_the_square_wheel_with_one_pixel_per_color() {
        let original = vec![
            [255, 0, 0],
            [255, 128, 0],
            [255, 255, 0],
            [0, 255, 0],
            [0, 255, 255],
            [0, 0, 255],
            [255, 0, 255],
            [255, 0, 128],
            [255, 255, 255],
        ];
        let mut palette = Palette {
            name: "Pixel wheel".into(),
            columns: 3,
            colors: original.clone(),
        };
        palette.apply_order(&original, ColorOrder::ColorWheel, false);
        let (width, height, rgba) = palette.rgba(3, 1).unwrap();
        assert_eq!((width, height), (3, 3));
        assert_eq!(&rgba[16..20], &[255, 255, 255, 255]);
        let mut actual: Vec<_> = rgba
            .chunks_exact(4)
            .map(|pixel| {
                assert_eq!(pixel[3], 255);
                [pixel[0], pixel[1], pixel[2]]
            })
            .collect();
        actual.sort();
        let mut expected = original.clone();
        expected.sort();
        assert_eq!(actual, expected);
        let reloaded = Palette::parse(&palette.to_gpl(3).unwrap(), "Test").unwrap();
        assert_eq!(reloaded.colors, palette.colors);
        palette.columns = 2;
        palette.apply_order(&original, ColorOrder::ColorWheel, false);
        let (width, height, rgba) = palette.rgba(2, 1).unwrap();
        assert_eq!((width, height), (2, 5));
        assert_eq!(
            rgba.chunks_exact(4).filter(|pixel| pixel[3] == 255).count(),
            9
        );
    }

    #[test]
    fn rejects_invalid_and_oversized_input() {
        for invalid in [
            "nope",
            "GIMP Palette\n",
            "GIMP Palette\n256 0 0",
            "GIMP Palette\n1 2",
            "GIMP Palette\nColumns: -1\n0 0 0",
        ] {
            assert!(Palette::parse(invalid, "test").is_err());
        }
        let palette = Palette::parse(SAMPLE, "test").unwrap();
        assert!(palette.dimensions(0, 32).is_err());
        assert!(palette.dimensions(256, 256).is_err());
    }

    #[test]
    fn exports_and_discovers_both_gimp_versions() {
        let root = std::env::temp_dir().join(format!("palette-rust-{}", std::process::id()));
        for version in ["2.10", "3.2"] {
            let folder = root.join(version).join("palettes");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("sample.gpl"), SAMPLE).unwrap();
        }
        fs::write(root.join("3.2/palettes/broken.gpl"), "bad").unwrap();
        let (entries, skipped) = discover(&root);
        assert_eq!(entries.len(), 2);
        assert_eq!(skipped, 1);
        assert_eq!(entries[0].version, "2.10");
        let output = root.join("palette.png");
        entries[0].palette.save(&output, 2, 2).unwrap();
        let decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(output).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        assert_eq!((info.width, info.height), (4, 4));
        assert_eq!(&data[60..64], &[0, 0, 0, 0]);
        fs::remove_dir_all(root).unwrap();
    }
}
