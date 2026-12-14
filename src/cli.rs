#[allow(dead_code)]
mod formats;
mod image_palette;
#[allow(dead_code)]
mod palette;
mod wheel;

use formats::Format;
use palette::ColorOrder;
#[cfg(test)]
use palette::Palette;
use std::{
    ffi::OsString,
    io::{self, BufRead, Write},
    path::PathBuf,
    process::ExitCode,
};

const HELP: &str = "GimpPaletteConverter CLI

Usage: GimpPaletteConverter-cli <palette|image> [OPTIONS]

The palette name and color count are printed before conversion.
Palettes: GPL, HEX, CSV, JSON, SVG. Images: PNG, JPEG, BMP, WebP.
Missing conversion options are requested interactively.

Options:
  -c, --columns <NUMBER>       Columns, up to the number of colors (maximum 256)
  -s, --swatch-size <PIXELS>   PNG swatch size, 1 to 256 pixels (default: 1)
  -m, --max-colors <NUMBER>   Image color limit, 1 to 2048 (default: 256)
      --sort <ORDER>         original, hex, color or wheel (default: original)
      --reverse              Reverse the color order without changing RGB values
      --format <FORMAT>     png, gpl, hex, csv, json or svg
  -o, --output <FILE>         Output file; its extension selects the format
  -f, --force                 Overwrite an existing output file
  -h, --help                  Show this help
  -V, --version               Show the application version

Examples:
  GimpPaletteConverter-cli palette.gpl
  GimpPaletteConverter-cli palette.gpl -c 8 -s 1 -o palette.png
  GimpPaletteConverter-cli image.png -m 256 -c 16 -o image.gpl
";

#[derive(Debug, Default)]
struct Options {
    source: PathBuf,
    columns: Option<usize>,
    size: Option<usize>,
    output: Option<PathBuf>,
    force: bool,
    maximum_colors: Option<usize>,
    color_order: ColorOrder,
    reverse_order: bool,
    output_format: Option<Format>,
}

#[derive(Debug)]
enum Command {
    Convert(Options),
    Help,
    Version,
}

fn main() -> ExitCode {
    let result = run(
        std::env::args_os().skip(1).collect(),
        &mut io::stdin().lock(),
        &mut io::stdout().lock(),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse(arguments: Vec<OsString>) -> Result<Command, String> {
    if arguments.is_empty() {
        return Ok(Command::Help);
    }
    let mut args = arguments.into_iter();
    let mut options = Options::default();
    let mut source = None;
    let mut positional = false;
    while let Some(argument) = args.next() {
        if !positional {
            match argument.to_str() {
                Some("--") => {
                    positional = true;
                    continue;
                }
                Some("-h" | "--help") => return Ok(Command::Help),
                Some("-V" | "--version") => return Ok(Command::Version),
                Some("-f" | "--force") => {
                    options.force = true;
                    continue;
                }
                Some("--reverse") => {
                    options.reverse_order = true;
                    continue;
                }
                Some(
                    "-c" | "--columns" | "-s" | "--swatch-size" | "-m" | "--max-colors" | "-o"
                    | "--output" | "--sort" | "--format",
                ) => {
                    let value = args.next().ok_or_else(|| {
                        format!("{} requires a value.", argument.to_string_lossy())
                    })?;
                    match argument.to_str() {
                        Some("-c" | "--columns") => {
                            options.columns = Some(parse_number(&value, "Columns")?)
                        }
                        Some("-s" | "--swatch-size") => {
                            options.size = Some(parse_number(&value, "Swatch size")?)
                        }
                        Some("-m" | "--max-colors") => {
                            options.maximum_colors = Some(parse_number(&value, "Maximum colors")?)
                        }
                        Some("--sort") => {
                            options.color_order = match value.to_str() {
                                Some("original") => ColorOrder::Original,
                                Some("hex") => ColorOrder::ColorCode,
                                Some("color") => ColorOrder::ColorGroups,
                                Some("wheel") => ColorOrder::ColorWheel,
                                _ => {
                                    return Err(
                                        "Sort must be original, hex, color or wheel.".into()
                                    );
                                }
                            };
                        }
                        Some("--format") => {
                            options.output_format = Some(
                                value
                                    .to_str()
                                    .and_then(Format::from_name)
                                    .ok_or("Format must be png, gpl, hex, csv, json or svg.")?,
                            )
                        }
                        _ => options.output = Some(PathBuf::from(value)),
                    }
                    continue;
                }
                Some(flag) if flag.starts_with('-') => {
                    return Err(format!("Unknown option: {flag}. Use --help for usage."));
                }
                _ => {}
            }
        }
        if source.replace(PathBuf::from(argument)).is_some() {
            return Err("Choose one source file per conversion.".into());
        }
    }
    options.source = source.ok_or("A palette or image path is required. Use --help for usage.")?;
    Ok(Command::Convert(options))
}

fn parse_number(value: &OsString, name: &str) -> Result<usize, String> {
    value
        .to_str()
        .and_then(|text| text.parse().ok())
        .filter(|number| *number > 0)
        .ok_or_else(|| format!("{name} must be a positive whole number."))
}

fn line(input: &mut impl BufRead, output: &mut impl Write, prompt: &str) -> Result<String, String> {
    write!(output, "{prompt}")
        .and_then(|_| output.flush())
        .map_err(|error| error.to_string())?;
    let mut answer = String::new();
    if input
        .read_line(&mut answer)
        .map_err(|error| error.to_string())?
        == 0
    {
        return Err("Input ended. Supply all conversion options to run without prompts.".into());
    }
    Ok(answer.trim().to_owned())
}

fn ask_number(
    input: &mut impl BufRead,
    output: &mut impl Write,
    name: &str,
    default: usize,
    maximum: usize,
) -> Result<usize, String> {
    loop {
        let answer = line(
            input,
            output,
            &format!("{name} (1–{maximum}) [{default}]: "),
        )?;
        if answer.is_empty() {
            return Ok(default);
        }
        if let Ok(value) = answer.parse::<usize>() {
            if (1..=maximum).contains(&value) {
                return Ok(value);
            }
        }
        writeln!(output, "Enter a whole number between 1 and {maximum}.")
            .map_err(|error| error.to_string())?;
    }
}

fn run(
    arguments: Vec<OsString>,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<(), String> {
    let options = match parse(arguments)? {
        Command::Help => return write!(output, "{HELP}").map_err(|error| error.to_string()),
        Command::Version => {
            return writeln!(
                output,
                "GimpPaletteConverter {}",
                env!("GPC_DISPLAY_VERSION")
            )
            .map_err(|error| error.to_string());
        }
        Command::Convert(options) => options,
    };
    if !formats::is_palette(&options.source) {
        return run_image(options, input, output);
    }
    if options.maximum_colors.is_some() {
        return Err("--max-colors is only available for image-to-palette conversion.".into());
    }
    let format = output_format(&options, Format::Png)?;
    let mut palette = formats::read(&options.source)?;
    writeln!(
        output,
        "Palette: {}\nColors: {}",
        palette.name,
        palette.colors.len()
    )
    .map_err(|error| error.to_string())?;
    let interactive = options.columns.is_none()
        || (format.has_layout()
            && options.size.is_none()
            && options.color_order != ColorOrder::ColorWheel);
    let default_columns = if palette.columns > 0 {
        palette.columns
    } else {
        (palette.colors.len() as f64).sqrt().ceil() as usize
    }
    .clamp(1, palette.max_columns());
    if options
        .columns
        .is_some_and(|value| value > palette.max_columns())
    {
        return Err(format!(
            "Columns must be between 1 and {} for this palette.",
            palette.max_columns()
        ));
    }
    if options.size.is_some_and(|value| value > 256) {
        return Err("Swatch size must be between 1 and 256 pixels.".into());
    }
    if options.color_order == ColorOrder::ColorWheel && options.size.is_some_and(|value| value != 1)
    {
        return Err("Color wheel layouts use one pixel per color. Set --swatch-size to 1.".into());
    }
    let columns = match options.columns {
        Some(value) => value,
        None => ask_number(
            input,
            output,
            "Columns",
            default_columns,
            palette.max_columns(),
        )?,
    };
    let size = match options.size {
        Some(value) => value,
        None if options.color_order == ColorOrder::ColorWheel || !format.has_layout() => 1,
        None => ask_number(input, output, "Swatch size (px)", 1, 256)?,
    };
    palette.columns = columns;
    palette.apply_order(
        &palette.colors.clone(),
        options.color_order,
        options.reverse_order,
    );
    if format.has_layout() {
        palette.dimensions(columns, size)?;
    }
    let Some(destination) = destination(&options, interactive, format.extension(), input, output)?
    else {
        return Ok(());
    };
    formats::save(&palette, &destination, format, columns, size)?;
    writeln!(
        output,
        "Saved {} ({} colors, {}).",
        destination.display(),
        palette.colors.len(),
        format.label()
    )
    .map_err(|error| error.to_string())
}

fn run_image(
    options: Options,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<(), String> {
    let format = output_format(&options, Format::Gpl)?;
    if options.size.is_some() && !format.has_layout() {
        return Err("--swatch-size only applies to PNG and SVG output.".into());
    }
    if options.size.is_some_and(|size| {
        size > 256 || (options.color_order == ColorOrder::ColorWheel && size != 1)
    }) {
        return Err("Swatch size must be 1–256 pixels, or 1 for Color wheel.".into());
    }
    if options
        .maximum_colors
        .is_some_and(|value| value > image_palette::MAX_COLORS)
    {
        return Err("Maximum colors must be between 1 and 2048.".into());
    }
    let image = image_palette::ImageColors::read(&options.source)?;
    writeln!(
        output,
        "Image: {} ({} × {} px)\nSource colors: {}",
        options.source.display(),
        image.width,
        image.height,
        image.total_colors
    )
    .map_err(|error| error.to_string())?;
    let maximum = match options.maximum_colors {
        Some(value) => value,
        None => ask_number(
            input,
            output,
            "Maximum colors",
            image_palette::DEFAULT_COLORS,
            image_palette::MAX_COLORS,
        )?,
    };
    let name = options
        .source
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    let mut palette = image.palette(&name, maximum)?;
    writeln!(
        output,
        "Palette: {}\nColors: {}",
        palette.name,
        palette.colors.len()
    )
    .map_err(|error| error.to_string())?;
    let columns = match options.columns {
        Some(value) if value <= palette.max_columns() => value,
        Some(_) => {
            return Err(format!(
                "Columns must be between 1 and {} for this palette.",
                palette.max_columns()
            ));
        }
        None => ask_number(
            input,
            output,
            "Columns",
            palette.columns.clamp(1, palette.max_columns()),
            palette.max_columns(),
        )?,
    };
    palette.columns = columns;
    palette.apply_order(
        &palette.colors.clone(),
        options.color_order,
        options.reverse_order,
    );
    let interactive = options.maximum_colors.is_none() || options.columns.is_none();
    let Some(destination) = destination(&options, interactive, format.extension(), input, output)?
    else {
        return Ok(());
    };
    formats::save(
        &palette,
        &destination,
        format,
        columns,
        options.size.unwrap_or(1),
    )?;
    writeln!(
        output,
        "Saved {} ({} colors).",
        destination.display(),
        palette.colors.len()
    )
    .map_err(|error| error.to_string())
}

fn output_format(options: &Options, default: Format) -> Result<Format, String> {
    if let Some(format) = options.output_format {
        return Ok(format);
    }
    match options.output.as_ref().and_then(|path| path.extension()) {
        Some(extension) => extension
            .to_str()
            .and_then(Format::from_name)
            .ok_or_else(|| "Output extension must be png, gpl, hex, csv, json or svg.".into()),
        None => Ok(default),
    }
}

fn destination(
    options: &Options,
    interactive: bool,
    extension: &str,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<Option<PathBuf>, String> {
    let mut destination = match &options.output {
        Some(path) => path.clone(),
        None if interactive => {
            let default = options.source.with_extension(extension);
            let answer = line(
                input,
                output,
                &format!(
                    "Output {} [{}]: ",
                    extension.to_uppercase(),
                    default.display()
                ),
            )?;
            if answer.is_empty() {
                default
            } else {
                PathBuf::from(answer)
            }
        }
        None => options.source.with_extension(extension),
    };
    if destination.extension().is_none() {
        destination.set_extension(extension);
    }
    if !destination
        .extension()
        .is_some_and(|value| value.eq_ignore_ascii_case(extension))
    {
        return Err(format!(
            "The output filename must have a .{extension} extension."
        ));
    }
    if destination.exists() {
        if std::fs::canonicalize(&destination)
            .ok()
            .zip(std::fs::canonicalize(&options.source).ok())
            .is_some_and(|(output, source)| output == source)
        {
            return Err("The output must not overwrite the source file.".into());
        }
        if !options.force {
            if !interactive {
                return Err("Output already exists. Use --force to overwrite it.".into());
            }
            let answer = line(
                input,
                output,
                &format!("Overwrite {}? [y/N]: ", destination.display()),
            )?;
            if !answer.eq_ignore_ascii_case("y") && !answer.eq_ignore_ascii_case("yes") {
                writeln!(output, "Cancelled. No file was written.")
                    .map_err(|error| error.to_string())?;
                return Ok(None);
            }
        }
    }
    Ok(Some(destination))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_options_and_rejects_bad_input() {
        let Command::Convert(options) = parse(args(&[
            "palette.gpl",
            "-c",
            "3",
            "-s",
            "1",
            "-o",
            "image.png",
        ]))
        .unwrap() else {
            panic!("expected conversion");
        };
        assert_eq!(options.columns, Some(3));
        assert_eq!(options.size, Some(1));
        assert_eq!(options.output, Some(PathBuf::from("image.png")));
        for values in [
            vec!["palette.gpl", "-c"],
            vec!["palette.gpl", "-s", "0"],
            vec!["--unknown"],
            vec!["one.gpl", "two.gpl"],
        ] {
            assert!(parse(args(&values)).is_err());
        }
        assert!(matches!(parse(args(&["--help"])), Ok(Command::Help)));
        let Command::Convert(options) =
            parse(args(&["image.png", "--sort", "hex", "-m", "2048"])).unwrap()
        else {
            panic!("expected conversion");
        };
        assert_eq!(options.color_order, ColorOrder::ColorCode);
        assert_eq!(options.maximum_colors, Some(2048));
        assert!(parse(args(&["image.png", "--sort", "unknown"])).is_err());
        let Command::Convert(options) = parse(args(&["image.png", "--sort", "color"])).unwrap()
        else {
            panic!("expected conversion");
        };
        assert_eq!(options.color_order, ColorOrder::ColorGroups);
        let Command::Convert(options) =
            parse(args(&["image.png", "--sort", "wheel", "--reverse"])).unwrap()
        else {
            panic!("expected conversion");
        };
        assert_eq!(options.color_order, ColorOrder::ColorWheel);
        assert!(options.reverse_order);
    }

    #[test]
    fn validates_prompt_input_and_handles_end_of_input() {
        let mut output = Vec::new();
        assert_eq!(
            ask_number(&mut &b"0\n99\n3\n"[..], &mut output, "Columns", 2, 3).unwrap(),
            3
        );
        assert_eq!(
            ask_number(&mut &b"\n"[..], &mut output, "Size", 1, 256).unwrap(),
            1
        );
        assert!(ask_number(&mut &b""[..], &mut output, "Size", 1, 256).is_err());
    }

    #[test]
    fn image_conversion_round_trip_and_option_validation() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.png");
        let pixels = image::RgbaImage::from_raw(
            4,
            1,
            vec![255, 0, 0, 255, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 128],
        )
        .unwrap();
        pixels.save(&source).unwrap();
        let mut arguments = vec![source.clone().into_os_string()];
        arguments.extend(args(&["--max-colors", "512", "--columns", "2"]));
        let mut output = Vec::new();
        run(arguments.clone(), &mut &b""[..], &mut output).unwrap();
        assert!(String::from_utf8_lossy(&output).contains("Colors: 2"));
        let destination = source.with_extension("gpl");
        let palette = Palette::read(&destination).unwrap();
        assert_eq!(palette.colors, [[255, 0, 0], [0, 0, 255]]);
        assert_eq!(palette.columns, 2);
        assert!(String::from_utf8_lossy(&output).contains("Source colors: 2"));
        let sorted = directory.path().join("sorted.gpl");
        let mut sorted_arguments = vec![source.clone().into_os_string()];
        sorted_arguments.extend(args(&["-m", "2048", "-c", "2", "--sort", "hex", "-o"]));
        sorted_arguments.push(sorted.clone().into_os_string());
        run(sorted_arguments, &mut &b""[..], &mut Vec::new()).unwrap();
        assert_eq!(
            Palette::read(&sorted).unwrap().colors,
            [[0, 0, 255], [255, 0, 0]]
        );
        assert!(
            run(arguments.clone(), &mut &b""[..], &mut Vec::new())
                .unwrap_err()
                .contains("already exists")
        );
        arguments.push("--force".into());
        run(arguments, &mut &b""[..], &mut Vec::new()).unwrap();
        let round_trip = directory.path().join("roundtrip.png");
        let mut arguments = vec![destination.into_os_string()];
        arguments.extend(args(&["-c", "2", "-s", "1", "-o"]));
        arguments.push(round_trip.clone().into_os_string());
        run(arguments, &mut &b""[..], &mut Vec::new()).unwrap();
        let rendered = image::open(round_trip).unwrap().into_rgba8();
        assert_eq!(rendered.into_raw(), [255, 0, 0, 255, 0, 0, 255, 255]);
        for flags in [
            vec!["-m", "2049", "-c", "2"],
            vec!["-m", "512", "-c", "3"],
            vec!["-s", "1"],
        ] {
            let mut arguments = vec![source.clone().into_os_string()];
            arguments.extend(args(&flags));
            assert!(run(arguments, &mut &b""[..], &mut Vec::new()).is_err());
        }
        let interactive = directory.path().join("interactive.gpl");
        run(
            vec![
                source.into_os_string(),
                "-o".into(),
                interactive.clone().into_os_string(),
            ],
            &mut &b"512\n2\n"[..],
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(Palette::read(&interactive).unwrap().colors, palette.colors);
    }

    #[test]
    fn interactive_export_and_overwrite_protection() {
        let directory = std::env::temp_dir().join(format!("gpc-cli-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let source = directory.join("sample.gpl");
        std::fs::write(
            &source,
            "GIMP Palette\nName: Sample\n255 0 0 Red\n0 0 255 Blue\n",
        )
        .unwrap();
        let mut output = Vec::new();
        run(
            vec![source.clone().into_os_string()],
            &mut &b"2\n1\n\n"[..],
            &mut output,
        )
        .unwrap();
        assert!(String::from_utf8_lossy(&output).contains("Colors: 2"));
        let png_path = source.with_extension("png");
        let decoder = png::Decoder::new(std::io::BufReader::new(
            std::fs::File::open(&png_path).unwrap(),
        ));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(&pixels[..8], &[255, 0, 0, 255, 0, 0, 255, 255]);
        drop(reader);
        let mut arguments = vec![source.into_os_string()];
        arguments.extend(args(&["-c", "2", "-s", "1"]));
        assert!(
            run(arguments.clone(), &mut &b""[..], &mut Vec::new())
                .unwrap_err()
                .contains("already exists")
        );
        arguments.push("--force".into());
        run(arguments, &mut &b""[..], &mut Vec::new()).unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn exports_a_pixel_wheel_using_columns_without_a_swatch_prompt() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("wheel.gpl");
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
        Palette {
            name: "Wheel".into(),
            columns: 3,
            colors: original.clone(),
        }
        .save_gpl(&source, 3)
        .unwrap();
        let mut arguments = vec![source.into_os_string()];
        arguments.extend(args(&["--sort", "wheel", "--columns", "3"]));
        run(arguments, &mut &b""[..], &mut Vec::new()).unwrap();
        let image = image::open(directory.path().join("wheel.png"))
            .unwrap()
            .into_rgba8();
        assert_eq!(image.dimensions(), (3, 3));
        assert_eq!(image.get_pixel(1, 1).0, [255, 255, 255, 255]);
        let mut actual: Vec<_> = image
            .pixels()
            .map(|pixel| {
                assert_eq!(pixel[3], 255);
                [pixel[0], pixel[1], pixel[2]]
            })
            .collect();
        actual.sort();
        let mut expected = original;
        expected.sort();
        assert_eq!(actual, expected);
    }

    #[test]
    fn converts_every_new_file_format_and_preserves_overwrite_protection() {
        let directory = tempfile::tempdir().unwrap();
        let palette = Palette {
            name: "Formats".into(),
            columns: 2,
            colors: vec![[255, 0, 0], [0, 255, 0], [0, 0, 255]],
        };
        for format in [Format::Hex, Format::Csv, Format::Json, Format::Svg] {
            let source = directory
                .path()
                .join(format!("source.{}", format.extension()));
            formats::save(&palette, &source, format, 2, 1).unwrap();
            let png = source.with_extension("png");
            let mut arguments = vec![source.clone().into_os_string()];
            arguments.extend(args(&["-c", "2", "-s", "1", "-o"]));
            arguments.push(png.clone().into_os_string());
            run(arguments, &mut &b""[..], &mut Vec::new()).unwrap();
            assert_eq!(
                image::open(&png).unwrap().into_rgba8().get_pixel(0, 0).0,
                [255, 0, 0, 255]
            );
            std::fs::remove_file(png).unwrap();
            let target = directory
                .path()
                .join(format!("export.{}", format.extension()));
            let mut arguments = vec![source.clone().into_os_string()];
            arguments.extend(args(&["-c", "2", "-o"]));
            arguments.push(target.clone().into_os_string());
            if format.has_layout() {
                arguments.extend(args(&["-s", "1"]));
            }
            run(arguments.clone(), &mut &b""[..], &mut Vec::new()).unwrap();
            assert_eq!(formats::read(&target).unwrap().colors, palette.colors);
            assert!(
                run(arguments, &mut &b""[..], &mut Vec::new())
                    .unwrap_err()
                    .contains("already exists")
            );
            let mut same_source = vec![source.clone().into_os_string()];
            same_source.extend(args(&["-c", "2", "-s", "1", "-f", "-o"]));
            same_source.push(source.into_os_string());
            assert!(
                run(same_source, &mut &b""[..], &mut Vec::new())
                    .unwrap_err()
                    .contains("source")
            );
        }
        let source = directory.path().join("image.png");
        image::RgbImage::from_raw(2, 1, vec![255, 0, 0, 0, 255, 0])
            .unwrap()
            .save(&source)
            .unwrap();
        for format in [Format::Hex, Format::Csv, Format::Json, Format::Svg] {
            let target = directory
                .path()
                .join(format!("image.{}", format.extension()));
            let mut arguments = vec![source.clone().into_os_string()];
            arguments.extend(args(&["-m", "256", "-c", "2", "-o"]));
            arguments.push(target.clone().into_os_string());
            run(arguments, &mut &b""[..], &mut Vec::new()).unwrap();
            assert_eq!(
                formats::read(&target).unwrap().colors,
                [[255, 0, 0], [0, 255, 0]]
            );
        }
        let source = directory.path().join("explicit.gpl");
        palette.save_gpl(&source, 2).unwrap();
        let target = directory.path().join("explicit-output");
        let mut arguments = vec![source.into_os_string()];
        arguments.extend(args(&["--columns", "2", "--format", "json", "--output"]));
        arguments.push(target.clone().into_os_string());
        run(arguments, &mut &b""[..], &mut Vec::new()).unwrap();
        assert_eq!(
            formats::read(&target.with_extension("json"))
                .unwrap()
                .colors,
            palette.colors
        );
    }
}
