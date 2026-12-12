#[allow(dead_code)]
mod palette;

use palette::Palette;
use std::{
    ffi::OsString,
    io::{self, BufRead, Write},
    path::PathBuf,
    process::ExitCode,
};

const HELP: &str = "GimpPaletteConverter CLI

Usage: GimpPaletteConverter-cli <palette.gpl> [OPTIONS]

The palette name and color count are printed before conversion.
Missing columns or swatch size are requested interactively.

Options:
  -c, --columns <NUMBER>       Columns, up to the number of colors (maximum 256)
  -s, --swatch-size <PIXELS>   Swatch size, 1 to 256 pixels (default: 1)
  -o, --output <FILE.png>     Output file (default: beside the source palette)
  -f, --force                 Overwrite an existing output file
  -h, --help                  Show this help
  -V, --version               Show the application version

Examples:
  GimpPaletteConverter-cli palette.gpl
  GimpPaletteConverter-cli palette.gpl -c 8 -s 1 -o palette.png
";

#[derive(Debug, Default)]
struct Options {
    source: PathBuf,
    columns: Option<usize>,
    size: Option<usize>,
    output: Option<PathBuf>,
    force: bool,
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
                Some("-c" | "--columns" | "-s" | "--swatch-size" | "-o" | "--output") => {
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
            return Err("Choose one palette file per conversion.".into());
        }
    }
    options.source = source.ok_or("A palette path is required. Use --help for usage.")?;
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
        return Err(
            "Input ended. Supply --columns and --swatch-size to run without prompts.".into(),
        );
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
    let palette = Palette::read(&options.source)?;
    writeln!(
        output,
        "Palette: {}\nColors: {}",
        palette.name,
        palette.colors.len()
    )
    .map_err(|error| error.to_string())?;
    let interactive = options.columns.is_none() || options.size.is_none();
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
        None => ask_number(input, output, "Swatch size (px)", 1, 256)?,
    };
    let (width, height) = palette.dimensions(columns, size)?;
    let mut destination = match options.output {
        Some(path) => path,
        None if interactive => {
            let default = options.source.with_extension("png");
            let answer = line(
                input,
                output,
                &format!("Output PNG [{}]: ", default.display()),
            )?;
            if answer.is_empty() {
                default
            } else {
                PathBuf::from(answer)
            }
        }
        None => options.source.with_extension("png"),
    };
    if destination.extension().is_none() {
        destination.set_extension("png");
    }
    if !destination
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    {
        return Err("The output filename must have a .png extension.".into());
    }
    if destination.exists() {
        if std::fs::canonicalize(&destination).ok() == std::fs::canonicalize(&options.source).ok() {
            return Err("The output must not overwrite the source palette.".into());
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
                return Ok(());
            }
        }
    }
    palette.save(&destination, columns, size)?;
    writeln!(
        output,
        "Saved {} ({width} × {height} px).",
        destination.display()
    )
    .map_err(|error| error.to_string())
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
}
