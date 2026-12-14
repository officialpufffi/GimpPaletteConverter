use crate::palette::Palette;
use std::{borrow::Cow, path::PathBuf};

pub enum Content {
    Palette(Palette),
    File(PathBuf),
    Image {
        width: usize,
        height: usize,
        pixels: Vec<u8>,
    },
}

#[derive(Default)]
pub struct Clipboard {
    native: Option<arboard::Clipboard>,
}

pub struct PasteShortcut {
    command_until: f64,
    handled: bool,
}

impl Default for PasteShortcut {
    fn default() -> Self {
        Self {
            command_until: f64::NEG_INFINITY,
            handled: false,
        }
    }
}

impl PasteShortcut {
    pub fn request(
        &mut self,
        command: bool,
        released_v: bool,
        text_event: bool,
        time: f64,
    ) -> bool {
        if command {
            self.command_until = time + 0.25;
        }
        let requested = text_event || (released_v && !self.handled && time <= self.command_until);
        if text_event {
            self.handled = true;
        }
        if released_v {
            *self = Self::default();
        }
        requested
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

fn text_content(text: &str) -> Result<Option<Content>, String> {
    let text = text.trim().trim_start_matches('\u{feff}');
    if text.starts_with("GIMP Palette") {
        return Palette::parse(text, "Clipboard palette")
            .map(Content::Palette)
            .map(Some);
    }
    let lines: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    if lines.len() == 1 {
        let value = lines[0].trim_matches('"');
        let path = if value.starts_with("file:") {
            url::Url::parse(value)
                .ok()
                .and_then(|url| url.to_file_path().ok())
        } else {
            Some(PathBuf::from(value))
        };
        if let Some(path) = path.filter(|path| path.is_file()) {
            return Ok(Some(Content::File(path)));
        }
    }
    crate::formats::clipboard_palette(text).map(|palette| palette.map(Content::Palette))
}

impl Clipboard {
    pub fn close(&mut self) {
        self.native = None;
    }
    fn native(&mut self) -> Result<&mut arboard::Clipboard, String> {
        if self.native.is_none() {
            self.native = Some(
                arboard::Clipboard::new()
                    .map_err(|error| format!("Clipboard unavailable: {error}"))?,
            );
        }
        self.native
            .as_mut()
            .ok_or_else(|| "Clipboard unavailable.".into())
    }

    pub fn read(&mut self, pasted_text: Option<&str>) -> Result<Content, String> {
        if let Some(text) = pasted_text {
            if let Some(content) = text_content(text)? {
                return Ok(content);
            }
        }
        let native = self.native()?;
        if let Ok(files) = native.get().file_list() {
            if files.len() > 1 {
                return Err("Paste one palette or image file at a time.".into());
            }
            if let Some(path) = files.into_iter().next() {
                return Ok(Content::File(path));
            }
        }
        if let Ok(text) = native.get_text() {
            if let Some(content) = text_content(&text)? {
                return Ok(content);
            }
        }
        if let Ok(image) = native.get_image() {
            return Ok(Content::Image {
                width: image.width,
                height: image.height,
                pixels: image.bytes.into_owned(),
            });
        }
        Err(
            "Copy an image, a palette file/path, or GPL, HEX, CSV, JSON or SVG text, then paste again."
                .into(),
        )
    }

    pub fn copy_text(&mut self, text: String) -> Result<(), String> {
        self.native()?
            .set_text(text)
            .map_err(|error| format!("Could not copy palette: {error}"))
    }

    pub fn copy_image(
        &mut self,
        palette: &Palette,
        columns: usize,
        size: usize,
    ) -> Result<(), String> {
        let (width, height, pixels) = palette.rgba(columns, size)?;
        self.copy_pixels(width, height, pixels)
    }

    pub fn copy_pixels(
        &mut self,
        width: usize,
        height: usize,
        pixels: Vec<u8>,
    ) -> Result<(), String> {
        self.native()?
            .set_image(arboard::ImageData {
                width,
                height,
                bytes: Cow::Owned(pixels),
            })
            .map_err(|error| format!("Could not copy image: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_text_and_image_paste_shortcuts_without_double_pasting() {
        let mut shortcut = PasteShortcut::default();
        assert!(!shortcut.request(false, true, false, 0.0));
        assert!(shortcut.request(true, false, true, 1.0));
        assert!(!shortcut.request(true, true, false, 1.1));
        assert!(!shortcut.request(true, false, false, 2.0));
        assert!(shortcut.request(false, true, false, 2.1));
        assert!(!shortcut.request(false, true, false, 5.0));
        assert!(shortcut.request(false, false, true, 6.0));
        shortcut.reset();
        assert!(!shortcut.request(false, true, false, 6.1));
    }

    #[test]
    fn parses_clipboard_palettes_and_local_paths_without_accessing_the_clipboard() {
        let Content::Palette(palette) =
            text_content("\u{feff}GIMP Palette\nName: Clipboard\nColumns: 1\n255 0 0 Red\n")
                .unwrap()
                .unwrap()
        else {
            panic!("expected palette");
        };
        assert_eq!(palette.colors, [[255, 0, 0]]);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("palette with spaces.gpl");
        std::fs::write(&path, "GIMP Palette\n0 0 0\n").unwrap();
        for value in [
            format!("\"{}\"", path.display()),
            url::Url::from_file_path(&path).unwrap().to_string(),
        ] {
            let Content::File(actual) = text_content(&value).unwrap().unwrap() else {
                panic!("expected file");
            };
            assert_eq!(actual, path);
        }
        assert!(
            text_content("https://example.com/image.png")
                .unwrap()
                .is_none()
        );
        assert!(text_content("not a file or palette").unwrap().is_none());
        assert!(text_content("GIMP Palette\n256 0 0\n").is_err());
    }

    #[test]
    fn pastes_all_palette_text_formats_and_paths_containing_commas() {
        let palette = Palette {
            name: "Clipboard formats".into(),
            columns: 2,
            colors: vec![[11, 22, 33], [44, 55, 66]],
        };
        for format in crate::formats::Format::ALL
            .into_iter()
            .filter(|format| *format != crate::formats::Format::Png)
        {
            let text = crate::formats::text(&palette, format, 2, 1).unwrap();
            let Content::Palette(imported) = text_content(&text).unwrap().unwrap() else {
                panic!("expected palette text");
            };
            assert_eq!(imported.colors, palette.colors);
        }
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("palette, example.csv");
        std::fs::write(&path, "hex\n#FF0000\n").unwrap();
        let Content::File(imported) = text_content(&path.to_string_lossy()).unwrap().unwrap()
        else {
            panic!("expected file path");
        };
        assert_eq!(imported, path);
    }
}
