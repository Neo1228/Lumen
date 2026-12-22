//! Android: SDK discovery, `adb` output parsing and the argument lists of every `adb` call.
//!
//! Input goes through `adb shell input` (taps, swipes, key events, text), which needs no helper
//! on the device. Documented in the Android Debug Bridge guide:
//! <https://developer.android.com/tools/adb>.

use std::path::{Path, PathBuf};

use super::model::{Backend, Device, DeviceState, EmulatorError, GesturePhase, GesturePoint};

/// Android SDK tools found on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sdk {
    /// `None` when only a standalone `adb` was found (distro `android-tools`).
    pub(super) root: Option<PathBuf>,
    pub(super) adb: String,
    /// `None` without the SDK `emulator` package: devices work, AVDs cannot be started.
    pub(super) emulator: Option<String>,
}

/// Where lookups come from; replaced in tests.
pub(super) struct SdkEnv<'a> {
    pub(super) var: &'a dyn Fn(&str) -> Option<String>,
    pub(super) home: &'a Path,
    pub(super) os: &'a str,
    pub(super) exists: &'a dyn Fn(&Path) -> bool,
    pub(super) on_path: &'a dyn Fn(&str) -> Option<PathBuf>,
}

fn exe(name: &str, os: &str) -> String {
    if os == "windows" {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn default_root(env: &SdkEnv<'_>) -> PathBuf {
    match env.os {
        "windows" => (env.var)("LOCALAPPDATA")
            .map_or_else(|| env.home.join("AppData").join("Local"), PathBuf::from)
            .join("Android")
            .join("Sdk"),
        "macos" => env.home.join("Library").join("Android").join("sdk"),
        _ => env.home.join("Android").join("Sdk"),
    }
}

/// Find `adb` (and the `emulator`) the way the reference app does: `ANDROID_HOME`,
/// `ANDROID_SDK_ROOT`, the platform's default SDK folder, then `PATH`. A full SDK wins over a
/// root that only has `adb`.
pub(super) fn discover_sdk(env: &SdkEnv<'_>) -> Option<Sdk> {
    let mut roots: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .filter_map(|name| (env.var)(name))
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .collect();
    roots.push(default_root(env));
    let found: Vec<Sdk> = roots
        .into_iter()
        .filter_map(|root| {
            let adb = root.join("platform-tools").join(exe("adb", env.os));
            if !(env.exists)(&adb) {
                return None;
            }
            let emulator = root.join("emulator").join(exe("emulator", env.os));
            let emulator = (env.exists)(&emulator).then(|| emulator.to_string_lossy().into_owned());
            Some(Sdk {
                adb: adb.to_string_lossy().into_owned(),
                root: Some(root),
                emulator,
            })
        })
        .collect();
    if let Some(full) = found.iter().find(|sdk| sdk.emulator.is_some()) {
        return Some(full.clone());
    }
    if let Some(first) = found.into_iter().next() {
        return Some(first);
    }
    (env.on_path)(&exe("adb", env.os)).map(|adb| Sdk {
        root: None,
        adb: adb.to_string_lossy().into_owned(),
        emulator: None,
    })
}

/// One line of `adb devices -l`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AdbDevice {
    pub(super) serial: String,
    pub(super) state: String,
    pub(super) model: Option<String>,
}

impl AdbDevice {
    pub(super) fn is_emulator(&self) -> bool {
        self.serial.starts_with("emulator-")
    }
}

pub(super) fn parse_adb_devices(stdout: &str) -> Vec<AdbDevice> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() || line == "List of devices attached" || line.starts_with('*') {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let Some(serial) = tokens.first() else {
            continue;
        };
        // "no permissions" is two tokens before the key:value metadata.
        let (state, rest) = if tokens.get(1) == Some(&"no") && tokens.get(2) == Some(&"permissions")
        {
            ("no permissions".to_owned(), &tokens[3.min(tokens.len())..])
        } else {
            (
                tokens.get(1).copied().unwrap_or_default().to_owned(),
                &tokens[2.min(tokens.len())..],
            )
        };
        let model = rest
            .iter()
            .find_map(|token| token.strip_prefix("model:"))
            .map(str::to_owned);
        out.push(AdbDevice {
            serial: (*serial).to_owned(),
            state,
            model,
        });
    }
    out
}

/// Lines of `emulator -list-avds`, without its log noise.
pub(super) fn parse_avd_list(stdout: &str) -> Vec<String> {
    const PREFIXES: [&str; 6] = ["INFO", "WARNING", "ERROR", "DEBUG", "VERBOSE", "PANIC"];
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("No AVD")
                && !PREFIXES.iter().any(|prefix| {
                    line.strip_prefix(prefix)
                        .is_some_and(|rest| rest.starts_with(char::is_whitespace))
                })
        })
        .map(str::to_owned)
        .collect()
}

/// `(width, height)` from `wm size`; the override wins when both are printed.
pub(super) fn parse_wm_size(stdout: &str) -> Option<(u32, u32)> {
    let find = |label: &str| {
        let rest = stdout.split(label).nth(1)?;
        let rest = rest.trim_start();
        let (w, tail) = rest.split_once('x')?;
        let width = w.trim().parse::<u32>().ok()?;
        let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
        Some((width, digits.parse::<u32>().ok()?))
    };
    find("Override size:").or_else(|| find("Physical size:"))
}

/// Device merge: running devices first, then AVDs that are not running.
pub(super) fn merge_devices(
    running: &[AdbDevice],
    avd_by_serial: &[(String, String)],
    avds: &[String],
) -> Vec<Device> {
    let mut devices = Vec::new();
    for device in running.iter().filter(|device| device.state == "device") {
        let avd = avd_by_serial
            .iter()
            .find(|(serial, _)| *serial == device.serial)
            .map(|(_, name)| name.clone());
        devices.push(Device {
            backend: Backend::Android,
            id: device.serial.clone(),
            name: avd
                .or_else(|| device.model.clone())
                .unwrap_or_else(|| device.serial.clone()),
            state: DeviceState::Booted,
            detail: if device.is_emulator() {
                "emulator"
            } else {
                "device"
            }
            .to_owned(),
            available: true,
        });
    }
    for avd in avds {
        if avd_by_serial.iter().any(|(_, name)| name == avd) {
            continue;
        }
        devices.push(Device {
            backend: Backend::Android,
            id: avd.clone(),
            name: avd.clone(),
            state: DeviceState::Shutdown,
            detail: "avd".to_owned(),
            available: true,
        });
    }
    devices
}

/// The first line of `adb -s <serial> emu avd name` that is not the trailing `OK`.
pub(super) fn first_status_free_line(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && *line != "OK")
        .map(str::to_owned)
}

pub(super) fn shell(serial: &str, command: &[&str]) -> Vec<String> {
    let mut args = vec!["-s".to_owned(), serial.to_owned(), "shell".to_owned()];
    args.extend(command.iter().map(|part| (*part).to_owned()));
    args
}

/// Normalised 0..1 to a device pixel: the last addressable pixel is `dimension - 1`.
pub(super) fn to_pixel(normalized: f64, dimension: u32) -> u32 {
    let max = dimension.saturating_sub(1);
    let scaled = (normalized * f64::from(dimension)).round();
    if scaled <= 0.0 {
        0
    } else if scaled >= f64::from(max) {
        max
    } else {
        // In range 0..max, checked above.
        scaled as u32
    }
}

/// Straight swipe between the first and last point; `adb input` cannot follow a path.
pub(super) fn swipe_args(
    serial: &str,
    points: &[GesturePoint],
    size: (u32, u32),
) -> Option<Vec<String>> {
    let first = points
        .iter()
        .find(|point| point.phase == GesturePhase::Begin)?;
    let last = points
        .iter()
        .rev()
        .find(|point| point.phase == GesturePhase::End)?;
    let (x1, y1) = (to_pixel(first.x, size.0), to_pixel(first.y, size.1));
    let (x2, y2) = (to_pixel(last.x, size.0), to_pixel(last.y, size.1));
    Some(shell(
        serial,
        &[
            "input",
            "swipe",
            &x1.to_string(),
            &y1.to_string(),
            &x2.to_string(),
            &y2.to_string(),
            "300",
        ],
    ))
}

/// Android `KEYCODE_*` for a button name, with the aliases agents use.
pub(super) fn button_keycode(name: &str) -> Result<u32, EmulatorError> {
    Ok(match name {
        "enter" => 66,
        "tab" => 61,
        "backspace" => 67,
        "forward_delete" => 112,
        "dpad_up" => 19,
        "dpad_down" => 20,
        "dpad_left" => 21,
        "dpad_right" => 22,
        "move_home" => 122,
        "move_end" => 123,
        "page_up" => 92,
        "page_down" => 93,
        "home" => 3,
        "back" => 4,
        "recents" | "app_switch" | "recent" | "overview" => 187,
        "power" | "lock" => 26,
        "volume_up" | "volup" => 24,
        "volume_down" | "voldown" => 25,
        other => {
            return Err(EmulatorError::failed(format!(
                "Unknown Android hardware button: {other}"
            )));
        }
    })
}

/// `user_rotation` value for an orientation name.
pub(super) fn rotation_of(orientation: &str) -> u8 {
    match orientation {
        "landscape_left" => 1,
        "portrait_upside_down" => 2,
        "landscape_right" => 3,
        _ => 0,
    }
}

/// `adb shell input text` chunks for `text`. The command takes `%s` for a space, cannot carry
/// a newline and crashes on non-ASCII, and has no escape for a literal `%s`, so a typed `%s` is
/// split across two calls.
pub(super) fn text_chunks(text: &str) -> Result<Vec<String>, EmulatorError> {
    if !text.chars().all(|ch| (' '..='~').contains(&ch)) {
        return Err(EmulatorError::unsupported(
            "Android typing goes through `adb shell input text`, which takes US ASCII on one line only.",
        ));
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut previous = '\0';
    for ch in text.chars() {
        if previous == '%' && ch == 's' {
            chunks.push(std::mem::take(&mut current));
        }
        current.push(if ch == ' ' { '%' } else { ch });
        if ch == ' ' {
            current.push('s');
        }
        previous = ch;
    }
    chunks.push(current);
    Ok(chunks
        .into_iter()
        .filter(|chunk| !chunk.is_empty())
        .collect())
}

/// Quote one word for the device's POSIX shell, which `adb shell` re-parses.
pub(super) fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

pub(super) fn logcat_args(serial: &str, lines: Option<u32>) -> Vec<String> {
    let mut args = vec![
        "-s".to_owned(),
        serial.to_owned(),
        "logcat".to_owned(),
        "-d".to_owned(),
        "-v".to_owned(),
        "threadtime".to_owned(),
    ];
    if let Some(lines) = lines {
        args.push("-t".to_owned());
        args.push(lines.to_string());
    }
    args
}

/// One logcat `threadtime` line split into its parts.
pub(super) fn parse_logcat_line(line: &str) -> serde_json::Value {
    fn token<'a>(rest: &mut &'a str) -> &'a str {
        let trimmed = rest.trim_start();
        let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        let (word, tail) = trimmed.split_at(end);
        *rest = tail;
        word
    }
    let trimmed = line.trim();
    let mut rest = trimmed;
    let (date, time) = (token(&mut rest), token(&mut rest));
    let (pid, tid) = (token(&mut rest), token(&mut rest));
    let level = token(&mut rest);
    if let (Ok(pid), Ok(tid), Some((tag, message))) = (
        pid.parse::<u32>(),
        tid.parse::<u32>(),
        rest.trim_start().split_once(':'),
    ) && date.len() == 5
        && time.len() == 12
        && level.len() == 1
        && level.chars().all(|c| c.is_ascii_uppercase())
    {
        return serde_json::json!({
            "timestamp": format!("{date} {time}"),
            "pid": pid,
            "tid": tid,
            "level": level,
            "tag": tag.trim(),
            "message": message.trim(),
        });
    }
    serde_json::json!({ "message": trimmed })
}

pub(super) fn launcher_query_args(serial: &str, package: &str) -> Vec<String> {
    shell(
        serial,
        &[
            "cmd",
            "package",
            "query-activities",
            "--brief",
            "-a",
            "android.intent.action.MAIN",
            "-c",
            "android.intent.category.LAUNCHER",
            &shell_quote(package),
        ],
    )
}

/// The `package/Activity` line of a `query-activities --brief` answer.
pub(super) fn parse_launcher_activity(output: &str, package: &str) -> Option<String> {
    let prefix = format!("{package}/");
    output
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with(&prefix))
        .map(str::to_owned)
}

pub(super) fn start_activity_args(serial: &str, component: &str, launcher: bool) -> Vec<String> {
    let quoted = shell_quote(component);
    if launcher {
        shell(
            serial,
            &[
                "am",
                "start",
                "-a",
                "android.intent.action.MAIN",
                "-c",
                "android.intent.category.LAUNCHER",
                "--activity-reset-task-if-needed",
                "-n",
                &quoted,
            ],
        )
    } else {
        shell(serial, &["am", "start", "-n", &quoted])
    }
}

pub(super) fn monkey_args(serial: &str, package: &str) -> Vec<String> {
    shell(
        serial,
        &[
            "monkey",
            "-p",
            package,
            "-c",
            "android.intent.category.LAUNCHER",
            "--pct-syskeys",
            "0",
            "1",
        ],
    )
}

/// A package name or permission: letters, digits, `.`, `_`, `-` and `$`-free so nothing reaches
/// the device shell unquoted.
pub(super) fn valid_identifier(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 256
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}
