use std::path::PathBuf;

use crate::UsageError;

/// Where `--tree` writes the element tree.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TreeTarget {
    /// Print to stdout (`--tree` without a path).
    Stdout,
    /// Write to this file.
    File(PathBuf),
}

#[derive(Default)]
pub(crate) struct Options {
    pub(crate) snap: Option<PathBuf>,
    pub(crate) tree: Option<TreeTarget>,
    pub(crate) script: Option<PathBuf>,
    pub(crate) scene: Option<String>,
    pub(crate) size: (f32, f32),
    pub(crate) at: Option<f64>,
    pub(crate) scale: f32,
    pub(crate) a11y: bool,
    pub(crate) help: bool,
    pub(crate) version: bool,
}

impl Options {
    pub(crate) fn headless(&self) -> bool {
        self.snap.is_some()
            || self.tree.is_some()
            || self.script.is_some()
            || self.a11y
            || self.help
            || self.version
    }
}

/// Version line printed by `--version`/`-V`: `lumen <version>`.
pub(crate) fn version_text() -> String {
    format!("lumen {}", env!("CARGO_PKG_VERSION"))
}

/// Largest accepted snapshot side in device pixels (typical GPU texture limit).
const MAX_SURFACE_PIXELS: f32 = 16384.0;

/// Largest accepted `--at` animation offset.
const MAX_AT_SECONDS: f64 = 86_400.0;

pub(crate) fn parse_args(default_size: (f32, f32)) -> Result<Options, UsageError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    parse_args_from(default_size, &args)
}

pub(crate) fn parse_args_from(
    default_size: (f32, f32),
    args: &[String],
) -> Result<Options, UsageError> {
    let mut options = Options {
        size: default_size,
        scale: 1.0,
        ..Options::default()
    };
    let mut index = 0usize;
    while let Some(arg) = args.get(index) {
        index += 1 + apply_flag(&mut options, arg, args.get(index + 1).map(String::as_str))?;
    }
    check_surface(&options)?;
    Ok(options)
}

/// The value after `flag`, unless it looks like another flag (`reject` prefix).
fn flag_value<'a>(
    next: Option<&'a str>,
    reject: &str,
    flag: &'static str,
    expected: &'static str,
) -> Result<&'a str, UsageError> {
    next.filter(|value| !value.starts_with(reject))
        .ok_or(UsageError::MissingValue { flag, expected })
}

/// Parse a number; the parse error carries no more than the flag and the text.
fn parse_number<T: std::str::FromStr>(flag: &'static str, text: &str) -> Result<T, UsageError> {
    text.parse::<T>()
        .ok()
        .ok_or_else(|| UsageError::InvalidValue {
            flag,
            value: text.to_owned(),
        })
}

/// Apply one flag to `options`. `next` is the argument after it; the result is
/// how many extra arguments the flag consumed (0 or 1).
fn apply_flag(options: &mut Options, arg: &str, next: Option<&str>) -> Result<usize, UsageError> {
    match arg {
        "--snap" => {
            let value = flag_value(next, "--", "--snap", "a path")?;
            options.snap = Some(PathBuf::from(value));
        }
        "--tree" => {
            // `--tree` alone prints to stdout; a following non-flag is the output path.
            let path = next.filter(|value| !value.starts_with('-'));
            options.tree = Some(path.map_or(TreeTarget::Stdout, |path| {
                TreeTarget::File(PathBuf::from(path))
            }));
            return Ok(usize::from(path.is_some()));
        }
        "--script" => {
            let value = flag_value(next, "--", "--script", "a path")?;
            options.script = Some(PathBuf::from(value));
        }
        "--scene" => {
            options.scene = Some(flag_value(next, "-", "--scene", "a name")?.to_owned());
        }
        "--at" => {
            let value = next.ok_or(UsageError::MissingValue {
                flag: "--at",
                expected: "seconds",
            })?;
            let parsed = parse_number::<f64>("--at", value)?;
            if !parsed.is_finite() || !(0.0..=MAX_AT_SECONDS).contains(&parsed) {
                return Err(UsageError::AtOutOfRange {
                    max: MAX_AT_SECONDS,
                });
            }
            options.at = Some(parsed);
        }
        "--scale" => {
            let value = next.ok_or(UsageError::MissingValue {
                flag: "--scale",
                expected: "a number",
            })?;
            let parsed = parse_number::<f32>("--scale", value)?;
            if !parsed.is_finite() || parsed <= 0.0 {
                return Err(UsageError::ScaleNotPositive);
            }
            options.scale = parsed;
        }
        "--size" => {
            let value = next.ok_or(UsageError::MissingValue {
                flag: "--size",
                expected: "WxH",
            })?;
            options.size = parse_size(value)?;
        }
        "--a11y" => {
            options.a11y = true;
            return Ok(0);
        }
        "--help" | "-h" => {
            options.help = true;
            return Ok(0);
        }
        "--version" | "-V" => {
            options.version = true;
            return Ok(0);
        }
        "--window" | "--safe-mode" => return Ok(0),
        // Positional arguments (paths and lumen:// URLs) belong to the desktop app.
        other if !other.starts_with('-') => return Ok(0),
        other => return Err(UsageError::UnknownArgument(other.to_owned())),
    }
    Ok(1)
}

fn parse_size(value: &str) -> Result<(f32, f32), UsageError> {
    let (w, h) = value
        .split_once('x')
        .or_else(|| value.split_once('X'))
        .ok_or_else(|| UsageError::InvalidValue {
            flag: "--size",
            value: value.to_owned(),
        })?;
    let width = parse_number::<f32>("width", w)?;
    let height = parse_number::<f32>("height", h)?;
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(UsageError::SizeNotPositive);
    }
    Ok((width, height))
}

fn check_surface(options: &Options) -> Result<(), UsageError> {
    let (width, height) = (
        options.size.0 * options.scale,
        options.size.1 * options.scale,
    );
    if !(1.0..=MAX_SURFACE_PIXELS).contains(&width) || !(1.0..=MAX_SURFACE_PIXELS).contains(&height)
    {
        return Err(UsageError::SurfaceOutOfRange {
            width: options.size.0,
            height: options.size.1,
            scale: options.scale,
            max: MAX_SURFACE_PIXELS,
        });
    }
    Ok(())
}

pub(crate) fn help_text(title: &str, description: &str) -> String {
    let title = if title.trim().is_empty() {
        "Lumen app"
    } else {
        title.trim()
    };
    let description = description.trim();
    let heading = if description.is_empty() {
        title.to_owned()
    } else {
        format!("{title} — {description}")
    };
    format!(
        "{heading}\n\n\
Usage:\n\
\u{20}\u{20}<app>                                  open native window\n\
\u{20}\u{20}<app> --snap out.png [--at SECONDS]    render headless PNG\n\
\u{20}\u{20}<app> --tree [tree.txt]                dump element tree\n\
\u{20}\u{20}<app> --a11y                           print accessibility tree\n\
\u{20}\u{20}<app> --script events.json             replay input script\n\n\
Options:\n\
\u{20}\u{20}--scene NAME    apply a named scene modifier\n\
\u{20}\u{20}--size WxH      logical size\n\
\u{20}\u{20}--scale N       snapshot scale (default 1)\n\
\u{20}\u{20}--at SECONDS    advance animation clock before snapshot\n\
\u{20}\u{20}--tree [PATH]   print or write element tree\n\
\u{20}\u{20}--a11y          print accessibility tree\n\
\u{20}\u{20}--window        open native window (default)\n\
\u{20}\u{20}-h, --help      show this help\n\
\u{20}\u{20}-V, --version   show the version\n\n\
Headless mode (--snap/--tree/--script) needs no display server."
    )
}
