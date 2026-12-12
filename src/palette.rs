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
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
            writer
                .write_image_data(&pixels)
                .map_err(|e| e.to_string())?;
            writer.finish().map_err(|e| e.to_string())?;
        }
        let file = fs::File::create(path).map_err(|e| format!("Could not save PNG: {e}"))?;
        let mut writer = BufWriter::new(file);
        writer
            .write_all(&bytes)
            .and_then(|_| writer.flush())
            .map_err(|e| format!("Could not save PNG: {e}"))
    }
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
