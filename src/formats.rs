use crate::palette::Palette;
use serde_json::{Value, json};
use std::{fmt::Write as _, fs, io::Read, path::Path};

const MAX_TEXT: usize = 16 * 1024 * 1024;
const MAX_COLORS: usize = 65_536;
pub const PALETTE_EXTENSIONS: &[&str] = &["gpl", "hex", "csv", "json", "svg"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Png,
    Gpl,
    Hex,
    Csv,
    Json,
    Svg,
}

impl Format {
    pub const ALL: [Self; 6] = [
        Self::Png,
        Self::Gpl,
        Self::Hex,
        Self::Csv,
        Self::Json,
        Self::Svg,
    ];
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Gpl => "gpl",
            Self::Hex => "hex",
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Svg => "svg",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Gpl => "GPL",
            Self::Hex => "HEX",
            Self::Csv => "CSV",
            Self::Json => "JSON",
            Self::Svg => "SVG",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.extension().eq_ignore_ascii_case(name))
    }
    pub fn from_path(path: &Path) -> Option<Self> {
        path.extension()
            .and_then(|value| value.to_str())
            .and_then(Self::from_name)
    }
    pub fn has_layout(self) -> bool {
        matches!(self, Self::Png | Self::Svg)
    }
}

pub fn is_palette(path: &Path) -> bool {
    Format::from_path(path).is_some_and(|format| format != Format::Png)
}

pub fn read(path: &Path) -> Result<Palette, String> {
    let format = Format::from_path(path)
        .filter(|format| *format != Format::Png)
        .ok_or("Choose a GPL, HEX, CSV, JSON or SVG palette.")?;
    let file = fs::File::open(path).map_err(|error| format!("Could not open palette: {error}"))?;
    let mut text = String::new();
    file.take(MAX_TEXT as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|error| format!("Could not read palette: {error}"))?;
    parse(
        &text,
        format,
        &path.file_stem().unwrap_or_default().to_string_lossy(),
    )
}

fn finish(name: String, columns: usize, colors: Vec<[u8; 3]>) -> Result<Palette, String> {
    if colors.is_empty() || colors.len() > MAX_COLORS {
        return Err("A palette must contain between 1 and 65,536 colors.".into());
    }
    if columns > 256 {
        return Err("Palette columns must be between 0 and 256.".into());
    }
    Ok(Palette {
        name,
        columns: columns.min(colors.len()),
        colors,
    })
}

fn push(colors: &mut Vec<[u8; 3]>, color: [u8; 3]) -> Result<(), String> {
    if colors.len() >= MAX_COLORS {
        return Err("The palette exceeds 65,536 colors.".into());
    }
    colors.push(color);
    Ok(())
}

fn hex(color: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2])
}

fn hex_color(value: &str) -> Result<[u8; 3], String> {
    let value = value
        .trim()
        .strip_prefix('#')
        .or_else(|| value.trim().strip_prefix("0x"))
        .unwrap_or(value.trim());
    if !matches!(value.len(), 3 | 6) || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Expected an RGB HEX color such as #FF8800.".into());
    }
    let expanded = if value.len() == 3 {
        value.chars().flat_map(|ch| [ch, ch]).collect()
    } else {
        value.to_string()
    };
    Ok([
        u8::from_str_radix(&expanded[0..2], 16).unwrap(),
        u8::from_str_radix(&expanded[2..4], 16).unwrap(),
        u8::from_str_radix(&expanded[4..6], 16).unwrap(),
    ])
}

fn rgb_values(value: &Value) -> Result<[u8; 3], String> {
    let values = value
        .as_array()
        .filter(|values| values.len() == 3)
        .ok_or("RGB must contain three integers between 0 and 255.")?;
    let mut color = [0; 3];
    for (channel, value) in color.iter_mut().zip(values) {
        *channel = value
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .ok_or("RGB values must be integers between 0 and 255.")?;
    }
    Ok(color)
}

fn json_color(value: &Value) -> Result<[u8; 3], String> {
    match value {
        Value::String(value) => hex_color(value),
        Value::Array(_) => rgb_values(value),
        Value::Object(object) => {
            let rgb = object.get("rgb").map(rgb_values).transpose()?;
            let hex = object
                .get("hex")
                .map(|value| {
                    value
                        .as_str()
                        .ok_or_else(|| "HEX must be a string.".to_string())
                        .and_then(hex_color)
                })
                .transpose()?;
            if let (Some(rgb), Some(hex)) = (rgb, hex) {
                if rgb != hex {
                    return Err("HEX and RGB describe different colors.".into());
                }
            }
            rgb.or(hex).map(Ok).unwrap_or_else(|| {
                rgb_values(&json!([object.get("r"), object.get("g"), object.get("b")]))
            })
        }
        _ => Err("Expected a HEX color, RGB array or color object.".into()),
    }
}

fn parse_json(text: &str, fallback: &str) -> Result<Palette, String> {
    let root: Value =
        serde_json::from_str(text).map_err(|error| format!("Invalid JSON palette: {error}"))?;
    let values = root
        .as_array()
        .or_else(|| root.get("colors").and_then(Value::as_array))
        .ok_or("JSON must be a color array or an object containing a colors array.")?;
    let name = match root.get("name") {
        Some(value) => value.as_str().ok_or("Palette name must be a string.")?,
        None => fallback,
    };
    let columns = match root.get("columns") {
        Some(value) => value
            .as_u64()
            .filter(|value| *value <= 256)
            .ok_or("Columns must be an integer between 0 and 256.")?
            as usize,
        None => 0,
    };
    let mut colors = Vec::new();
    for value in values {
        push(&mut colors, json_color(value)?)?;
    }
    finish(name.into(), columns, colors)
}

fn parse_csv(text: &str, fallback: &str) -> Result<Palette, String> {
    let first = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    let delimiter = if first.contains(';') && !first.contains(',') {
        b';'
    } else {
        b','
    };
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let mut colors = Vec::new();
    let mut hex_index = None;
    let mut rgb_indices = None;
    for (index, record) in reader.records().enumerate() {
        let record = record.map_err(|error| format!("Invalid CSV: {error}"))?;
        if record.iter().all(str::is_empty) {
            continue;
        }
        if index == 0 {
            let lower: Vec<_> = record.iter().map(str::to_ascii_lowercase).collect();
            let find = |names: &[&str]| {
                lower
                    .iter()
                    .position(|field| names.contains(&field.as_str()))
            };
            hex_index = find(&["hex", "color", "colour"]);
            if let (Some(r), Some(g), Some(b)) = (
                find(&["r", "red"]),
                find(&["g", "green"]),
                find(&["b", "blue"]),
            ) {
                rgb_indices = Some([r, g, b]);
            }
            if hex_index.is_some() || rgb_indices.is_some() {
                continue;
            }
            match record.len() {
                1 => hex_index = Some(0),
                3 => rgb_indices = Some([0, 1, 2]),
                4 => {
                    hex_index = Some(0);
                    rgb_indices = Some([1, 2, 3]);
                }
                _ => return Err("CSV needs a HEX column or red, green and blue columns.".into()),
            }
        }
        let hex = hex_index
            .map(|column| {
                record
                    .get(column)
                    .ok_or_else(|| "Missing HEX field.".to_string())
                    .and_then(hex_color)
            })
            .transpose()?;
        let rgb = rgb_indices
            .map(|indices| {
                let mut color = [0; 3];
                for (channel, column) in color.iter_mut().zip(indices) {
                    *channel = record
                        .get(column)
                        .and_then(|value| value.parse::<u8>().ok())
                        .ok_or("CSV RGB values must be integers between 0 and 255.")?;
                }
                Ok::<_, String>(color)
            })
            .transpose()?;
        if let (Some(hex), Some(rgb)) = (hex, rgb) {
            if hex != rgb {
                return Err(format!("HEX and RGB differ in CSV row {}.", index + 1));
            }
        }
        push(&mut colors, hex.or(rgb).ok_or("CSV has no color columns.")?)?;
    }
    finish(fallback.into(), 0, colors)
}

fn local_property<'a>(node: roxmltree::Node<'a, 'a>, key: &str) -> Option<&'a str> {
    node.attribute("style")
        .and_then(|style| {
            style
                .split(';')
                .filter_map(|entry| entry.split_once(':'))
                .filter(|(name, _)| name.trim() == key)
                .last()
                .map(|(_, value)| value.trim().trim_end_matches("!important").trim())
        })
        .or_else(|| node.attribute(key))
}

fn property<'a>(node: roxmltree::Node<'a, 'a>, key: &str) -> Option<&'a str> {
    node.ancestors()
        .filter(|node| node.is_element())
        .filter_map(|node| local_property(node, key))
        .find(|value| *value != "inherit")
}

fn parse_svg(text: &str, fallback: &str) -> Result<Palette, String> {
    let document =
        roxmltree::Document::parse(text).map_err(|error| format!("Invalid SVG: {error}"))?;
    let root = document.root_element();
    if root.tag_name().name() != "svg" {
        return Err("Expected an SVG document.".into());
    }
    let name = root
        .attribute("data-palette-name")
        .or_else(|| {
            root.children()
                .find(|node| node.has_tag_name("title"))
                .and_then(|node| node.text())
        })
        .unwrap_or(fallback);
    let columns = root
        .attribute("data-palette-columns")
        .map(|value| {
            value
                .parse::<usize>()
                .map_err(|_| "Invalid SVG palette columns.")
        })
        .transpose()?
        .unwrap_or(0);
    let mut colors = Vec::new();
    for node in root.descendants().filter(|node| node.is_element()) {
        let tag = node.tag_name().name();
        if !matches!(
            tag,
            "rect"
                | "path"
                | "circle"
                | "ellipse"
                | "polygon"
                | "polyline"
                | "line"
                | "text"
                | "use"
                | "stop"
        ) {
            continue;
        }
        if node
            .ancestors()
            .filter(|node| node.is_element())
            .any(|node| {
                local_property(node, "opacity")
                    .is_some_and(|value| value.parse::<f32>().is_ok_and(|value| value == 0.0))
                    || local_property(node, "display") == Some("none")
            })
        {
            continue;
        }
        for key in if tag == "stop" {
            &["stop-color"][..]
        } else {
            &["fill", "stroke"][..]
        } {
            if property(
                node,
                if *key == "stop-color" {
                    "stop-opacity"
                } else if *key == "fill" {
                    "fill-opacity"
                } else {
                    "stroke-opacity"
                },
            )
            .is_some_and(|value| value.parse::<f32>().is_ok_and(|value| value == 0.0))
            {
                continue;
            }
            let value = property(node, key).unwrap_or(if *key == "stroke" || tag == "line" {
                "none"
            } else {
                "black"
            });
            if value == "none" || value.starts_with("url(") {
                continue;
            }
            let value = if value == "currentColor" {
                property(node, "color").unwrap_or("black")
            } else {
                value
            };
            let color: csscolorparser::Color = value
                .parse()
                .map_err(|_| format!("Unsupported SVG color: {value}"))?;
            let [r, g, b, alpha] = color.to_rgba8();
            if alpha != 0 {
                push(&mut colors, [r, g, b])?;
            }
        }
    }
    finish(name.into(), columns, colors)
}

pub fn parse(text: &str, format: Format, fallback: &str) -> Result<Palette, String> {
    if text.len() > MAX_TEXT {
        return Err("Palette text exceeds 16 MiB.".into());
    }
    let text = text.trim().trim_start_matches('\u{feff}').trim();
    match format {
        Format::Gpl => Palette::parse(text, fallback),
        Format::Hex => {
            let mut colors = Vec::new();
            for line in text.lines().map(str::trim).filter(|line| {
                !line.is_empty()
                    && !line.starts_with(';')
                    && !line.starts_with("//")
                    && !line.starts_with("# ")
            }) {
                push(&mut colors, hex_color(line)?)?;
            }
            finish(fallback.into(), 0, colors)
        }
        Format::Csv => parse_csv(text, fallback),
        Format::Json => parse_json(text, fallback),
        Format::Svg => parse_svg(text, fallback),
        Format::Png => Err("PNG input must be read as an image.".into()),
    }
}

pub fn clipboard_palette(text: &str) -> Result<Option<Palette>, String> {
    let text = text.trim().trim_start_matches('\u{feff}').trim();
    let format = if text.starts_with("GIMP Palette") {
        Some(Format::Gpl)
    } else if text.starts_with('{') || text.starts_with('[') {
        Some(Format::Json)
    } else if text.starts_with('<') {
        Some(Format::Svg)
    } else if !text.is_empty()
        && text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .all(|line| hex_color(line).is_ok())
    {
        Some(Format::Hex)
    } else if text.contains(',') || text.contains(';') {
        Some(Format::Csv)
    } else {
        None
    };
    format
        .map(|format| parse(text, format, "Clipboard palette"))
        .transpose()
}

fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn text(
    palette: &Palette,
    format: Format,
    columns: usize,
    size: usize,
) -> Result<String, String> {
    if palette.colors.is_empty() || palette.colors.len() > MAX_COLORS {
        return Err("A palette must contain between 1 and 65,536 colors.".into());
    }
    if columns == 0 || columns > palette.max_columns() {
        return Err("Columns exceed the palette size or the limit of 256.".into());
    }
    match format {
        Format::Gpl => palette.to_gpl(columns),
        Format::Hex => Ok(palette.colors.iter().map(|&color| format!("{}\n", hex(color))).collect()),
        Format::Csv => {
            let mut writer = csv::Writer::from_writer(Vec::new());
            writer.write_record(["hex", "r", "g", "b"]).map_err(|error| error.to_string())?;
            for &[r, g, b] in &palette.colors { writer.write_record([hex([r, g, b]), r.to_string(), g.to_string(), b.to_string()]).map_err(|error| error.to_string())?; }
            String::from_utf8(writer.into_inner().map_err(|error| error.to_string())?).map_err(|error| error.to_string())
        }
        Format::Json => serde_json::to_string_pretty(&json!({"name": palette.name, "columns": columns, "colors": palette.colors.iter().map(|&color| json!({"hex": hex(color), "rgb": color})).collect::<Vec<_>>()})).map(|text| text + "\n").map_err(|error| error.to_string()),
        Format::Svg => {
            let (width, height) = palette.dimensions(columns, size)?;
            let mut output = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\" shape-rendering=\"crispEdges\" data-palette-name=\"{}\" data-palette-columns=\"{columns}\">\n<title>{}</title>\n", xml(&palette.name), xml(&palette.name));
            for (index, &color) in palette.colors.iter().enumerate() { writeln!(output, "<rect x=\"{}\" y=\"{}\" width=\"{size}\" height=\"{size}\" fill=\"{}\"/>", index % columns * size, index / columns * size, hex(color)).map_err(|error| error.to_string())?; }
            output.push_str("</svg>\n");
            Ok(output)
        }
        Format::Png => Err("PNG is copied and saved as image data, not text.".into()),
    }
}

pub fn save(
    palette: &Palette,
    path: &Path,
    format: Format,
    columns: usize,
    size: usize,
) -> Result<(), String> {
    if format == Format::Png {
        palette.save(path, columns, size)
    } else if format == Format::Gpl {
        palette.save_gpl(path, columns)
    } else {
        fs::write(path, text(palette, format, columns, size)?)
            .map_err(|error| format!("Could not save {}: {error}", format.label()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Palette {
        Palette {
            name: "Palette <&> \"quoted\" 'name'".into(),
            columns: 2,
            colors: vec![[255, 0, 0], [255, 0, 0], [0, 1, 2], [244, 55, 167]],
        }
    }

    #[test]
    fn all_text_formats_round_trip_colors_order_and_duplicates() {
        let palette = sample();
        let directory = tempfile::tempdir().unwrap();
        for format in Format::ALL
            .into_iter()
            .filter(|format| *format != Format::Png)
        {
            let output = text(&palette, format, 2, 1).unwrap();
            let parsed = parse(&output, format, "Fallback").unwrap();
            assert_eq!(parsed.colors, palette.colors, "{}", format.label());
            if matches!(format, Format::Gpl | Format::Json | Format::Svg) {
                assert_eq!(parsed.name, palette.name);
                assert_eq!(parsed.columns, 2);
            }
            let pasted = clipboard_palette(&output).unwrap().unwrap();
            assert_eq!(pasted.colors, palette.colors);
            let path = directory
                .path()
                .join(format!("palette.{}", format.extension()));
            save(&palette, &path, format, 2, 1).unwrap();
            assert_eq!(read(&path).unwrap().colors, palette.colors);
        }
    }

    #[test]
    fn reads_common_hex_csv_and_json_variants() {
        assert_eq!(
            parse("\u{feff}#f00\n00FF00\n0x0000ff\n", Format::Hex, "Test")
                .unwrap()
                .colors,
            [[255, 0, 0], [0, 255, 0], [0, 0, 255]]
        );
        for input in [
            "r,g,b\n255,0,0\n0,255,0",
            "Red;Green;Blue\n255;0;0\n0;255;0",
            "255,0,0\n0,255,0",
            "hex\n\"#FF0000\"\n#00FF00",
            "hex,r,g,b\n#FF0000,255,0,0\n#00FF00,0,255,0",
        ] {
            assert_eq!(
                parse(input, Format::Csv, "Test").unwrap().colors,
                [[255, 0, 0], [0, 255, 0]],
                "{input}"
            );
        }
        for input in [
            r##"["#FF0000", "#00FF00"]"##,
            "[[255,0,0],[0,255,0]]",
            r##"{"colors":[{"hex":"#FF0000"},{"rgb":[0,255,0]}]}"##,
            r#"{"colors":[{"r":255,"g":0,"b":0},{"r":0,"g":255,"b":0}]}"#,
        ] {
            assert_eq!(
                parse(input, Format::Json, "Test").unwrap().colors,
                [[255, 0, 0], [0, 255, 0]],
                "{input}"
            );
        }
    }

    #[test]
    fn svg_imports_inline_inherited_and_gradient_stop_colors() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><g fill="rebeccapurple"><rect/><rect style="fill: rgb(255,0,0)"/></g><path fill="none" stroke="#0f0"/><defs><linearGradient><stop stop-color="blue"/></linearGradient></defs><rect fill="transparent"/><g opacity="0"><rect fill="yellow"/></g></svg>"##;
        assert_eq!(
            parse(svg, Format::Svg, "Test").unwrap().colors,
            [[102, 51, 153], [255, 0, 0], [0, 255, 0], [0, 0, 255]]
        );
        assert!(
            parse(
                "<!DOCTYPE svg [<!ENTITY paint 'red'>]><svg><rect fill='&paint;'/></svg>",
                Format::Svg,
                "Test"
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_invalid_and_inconsistent_palette_data() {
        for (format, input) in [
            (Format::Hex, "#GG0000"),
            (Format::Hex, ""),
            (Format::Csv, "r,g,b\n256,0,0"),
            (Format::Csv, "hex,r,g,b\n#FF0000,0,255,0"),
            (Format::Json, "[[256,0,0]]"),
            (Format::Json, "[[-1,0,0]]"),
            (Format::Json, "{\"columns\":300,\"colors\":[\"#ff0000\"]}"),
            (Format::Json, "[{\"hex\":\"#FF0000\",\"rgb\":[0,255,0]}]"),
            (Format::Svg, "<html/>"),
            (Format::Svg, "<svg><rect"),
            (Format::Svg, "<svg><rect fill='none'/></svg>"),
        ] {
            assert!(
                parse(input, format, "Test").is_err(),
                "{}: {input}",
                format.label()
            );
        }
        assert!(parse(&"#000000\n".repeat(MAX_COLORS + 1), Format::Hex, "Test").is_err());
        assert!(parse(&" ".repeat(MAX_TEXT + 1), Format::Hex, "Test").is_err());
        assert!(
            clipboard_palette("unrelated clipboard text")
                .unwrap()
                .is_none()
        );
    }
}
