//! Local crash records: a panic writes `crash.json` in the data directory (never sent anywhere)
//! and the next start shows it with an open-folder button until dismissed.

use std::borrow::Cow;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use lumen_core::textutil::truncate_with;
use lumen_input::KeyInput;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

/// File written by the panic hook and read on the next start.
pub(crate) const CRASH_FILE: &str = "crash.json";
const MESSAGE_MAX: usize = 4000;
/// Larger records are treated as damaged text, never read whole into memory.
const MAX_FILE_BYTES: u64 = 64 * 1024;

/// One local crash record. Every field is optional so a damaged record still loads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashReport {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub thread: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub time: u64,
}

impl CrashReport {
    /// Path of the record in `data_dir`.
    pub fn file_path(&self, data_dir: &Path) -> PathBuf {
        crash_path(data_dir)
    }
}

/// Where the last crash record is written.
pub(crate) fn crash_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CRASH_FILE)
}

/// Install the process panic hook: write the local crash file, then run the previous hook.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = crate::default_data_dir();
        write_crash(&dir, &report_from_panic(info));
        previous(info);
    }));
}

fn report_from_panic(info: &std::panic::PanicHookInfo<'_>) -> CrashReport {
    let payload = info.payload();
    let message: Cow<'_, str> = if let Some(text) = payload.downcast_ref::<&str>() {
        Cow::Borrowed(text)
    } else if let Some(text) = payload.downcast_ref::<String>() {
        Cow::Borrowed(text.as_str())
    } else {
        Cow::Borrowed("panic")
    };
    let location = info
        .location()
        .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
        .unwrap_or_default();
    let thread = std::thread::current()
        .name()
        .unwrap_or("unnamed")
        .to_owned();
    CrashReport {
        message: truncate_with(message.trim(), MESSAGE_MAX, "…"),
        location,
        thread,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        time: lumen_core::timeutil::now_secs(),
    }
}

/// Marker-prefixed tokens and `name=value` credential pairs masked before a panic message is
/// kept in `crash.json`: a panic text may quote a request header, URL or config line.
fn scrub_secrets(text: &str) -> String {
    const MARKERS: [&str; 4] = ["bearer ", "sk-", "ghp_", "xoxb-"];
    const WORDS: [&str; 6] = [
        "authorization",
        "api_key",
        "apikey",
        "token",
        "password",
        "secret",
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let hit = MARKERS
            .iter()
            .filter_map(|marker| lower.find(marker).map(|at| (at, *marker)))
            .min_by_key(|(at, _)| *at);
        let Some((at, marker)) = hit else {
            out.push_str(rest);
            break;
        };
        let value_start = at + if marker == "bearer " { marker.len() } else { 0 };
        let tail = &rest[value_start..];
        let len = tail
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | ',' | ';' | ')'))
            .unwrap_or(tail.len());
        if marker != "bearer " && len < 16 {
            out.push_str(&rest[..at + marker.len()]);
            rest = &rest[at + marker.len()..];
            continue;
        }
        out.push_str(&rest[..value_start]);
        out.push_str("***");
        rest = &tail[len..];
    }
    let mut masked = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let hit = WORDS
            .iter()
            .filter_map(|word| lower.find(word).map(|at| (at, word.len())))
            .min_by_key(|(at, _)| *at);
        let Some((at, word_len)) = hit else {
            masked.push_str(rest);
            break;
        };
        let after = at + word_len;
        let tail = &rest[after..];
        let trimmed = tail.trim_start_matches(['"', '\'', ' ']);
        let Some(separator) = trimmed.chars().next().filter(|ch| matches!(ch, '=' | ':')) else {
            masked.push_str(&rest[..after]);
            rest = tail;
            continue;
        };
        let value = trimmed[separator.len_utf8()..].trim_start_matches([' ', '"', '\'']);
        let value_start = rest.len() - value.len();
        let len = value
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | ',' | ';' | '&' | '}'))
            .unwrap_or(value.len());
        masked.push_str(&rest[..value_start]);
        masked.push_str("***");
        rest = &value[len..];
    }
    masked
}

/// Write `report` to `data_dir/crash.json`; errors are ignored (a panic hook must not panic).
/// The file is owner-only and replaced atomically, and credential-shaped text is masked.
pub(crate) fn write_crash(data_dir: &Path, report: &CrashReport) {
    if lumen_core::fsutil::ensure_private_dir(data_dir).is_err() {
        return;
    }
    let safe = CrashReport {
        message: truncate_with(scrub_secrets(&report.message).trim(), MESSAGE_MAX, "…"),
        ..report.clone()
    };
    if let Ok(text) = serde_json::to_string_pretty(&safe) {
        let _ = lumen_core::fsutil::write_private(&crash_path(data_dir), text);
    }
}

/// Open `path` in the system file browser, without a shell.
pub(crate) fn open_folder(path: &Path) -> bool {
    if !path.is_dir() && fs::create_dir_all(path).is_err() {
        return false;
    }
    #[cfg(target_os = "macos")]
    let command = {
        let mut command = Command::new("open");
        command.arg(path);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let command = {
        let mut command = Command::new("xdg-open");
        command.arg(path);
        command
    };
    #[cfg(windows)]
    let command = {
        let mut command = Command::new("explorer");
        command.arg(path);
        command
    };
    spawn_reaped(command).is_some()
}

/// Spawn a short-lived launcher process and reap it off the UI thread (a dropped `Child`
/// stays a zombie on Unix until the editor exits).
pub(crate) fn spawn_reaped(mut command: Command) -> Option<u32> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let pid = child.id();
    let _ = std::thread::Builder::new()
        .name("reap-launcher".to_owned())
        .spawn(move || {
            let _ = child.wait();
        });
    Some(pid)
}

impl State {
    /// The crash record waiting to be shown, if the previous run left one.
    #[must_use]
    pub fn crash_report(&self) -> Option<&CrashReport> {
        self.crash_report.as_ref()
    }

    /// Read `crash.json` from the data directory at startup.
    pub(crate) fn load_crash_report(&mut self) {
        let path = crash_path(&self.data_dir);
        let Ok(file) = fs::File::open(&path) else {
            return;
        };
        let mut bytes = Vec::new();
        if file
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            return;
        }
        let oversized = bytes.len() as u64 > MAX_FILE_BYTES;
        if oversized {
            bytes.truncate(MAX_FILE_BYTES as usize);
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.trim().is_empty() {
            return;
        }
        let report = if oversized {
            CrashReport {
                message: truncate_with(text.trim(), MESSAGE_MAX, "…"),
                ..CrashReport::default()
            }
        } else {
            serde_json::from_str::<CrashReport>(&text).unwrap_or(CrashReport {
                message: truncate_with(text.trim(), MESSAGE_MAX, "…"),
                ..CrashReport::default()
            })
        };
        self.crash_report = Some(report);
    }

    /// Dismiss the crash dialog and remove the local crash file.
    pub fn dismiss_crash_report(&mut self) {
        if self.crash_report.take().is_some() {
            let _ = fs::remove_file(crash_path(&self.data_dir));
        }
    }

    /// Open the data folder that holds the crash record.
    pub fn open_crash_folder(&mut self) {
        let dir = self.data_dir.clone();
        if open_folder(&dir) {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.opened_arg0",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(dir.display()))),
                )],
            ));
        } else {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_open_arg0",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(dir.display()))),
                )],
            ));
        }
    }

    /// Keys while the crash dialog is open: Escape/Enter dismiss it, everything else is consumed.
    pub(crate) fn crash_key(&mut self, key: &KeyInput) -> bool {
        if self.crash_report.is_none() {
            return false;
        }
        if matches!(key, KeyInput::Escape | KeyInput::Enter) {
            self.dismiss_crash_report();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-crash", name)
    }

    #[test]
    fn crash_file_loads_on_next_start_and_dismiss_removes_it() {
        let dir = temp_dir("roundtrip");
        let data = dir.join("data");
        let report = CrashReport {
            message: "boom".to_owned(),
            location: "src/lib.rs:10:5".to_owned(),
            thread: "main".to_owned(),
            version: "0.1.0".to_owned(),
            time: 1700000000,
        };
        write_crash(&data, &report);
        let path = crash_path(&data);
        assert!(path.is_file());
        let mut state = State::new_with_data_dir(data.clone());
        assert_eq!(state.crash_report(), Some(&report));
        assert!(state.modal_open());
        assert!(state.crash_key(&KeyInput::Escape));
        assert!(state.crash_report().is_none());
        assert!(!path.exists());
        assert!(!state.modal_open());
        let fresh = State::new_with_data_dir(data);
        assert!(fresh.crash_report().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_file_still_shows_raw_text_and_enter_dismisses() {
        let dir = temp_dir("damaged");
        let data = dir.join("data");
        assert!(fs::create_dir_all(&data).is_ok());
        assert!(fs::write(crash_path(&data), "not json").is_ok());
        let mut state = State::new_with_data_dir(data);
        let report = state.crash_report().cloned().unwrap_or_default();
        assert_eq!(report.message, "not json");
        assert!(state.modal_key(&KeyInput::Enter));
        assert!(state.crash_report().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_record_masks_credentials_and_is_owner_only() {
        let dir = temp_dir("secrets");
        let data = dir.join("data");
        let report = CrashReport {
            message: "request failed: Authorization: Bearer abc.def.ghi api_key=topsecret123 sk-proj-ABCDEFGHIJKLMNOPQRSTUV"
                .to_owned(),
            location: "src/net.rs:4:9".to_owned(),
            thread: "main".to_owned(),
            version: "0.1.0".to_owned(),
            time: 1,
        };
        write_crash(&data, &report);
        let path = crash_path(&data);
        let raw = fs::read_to_string(&path).unwrap_or_default();
        for leaked in ["abc.def.ghi", "topsecret123", "ABCDEFGHIJKLMNOPQRSTUV"] {
            assert!(!raw.contains(leaked), "{leaked} leaked: {raw}");
        }
        assert!(raw.contains("***"), "{raw}");
        assert!(raw.contains("api_key=***"), "{raw}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path)
                .map(|meta| meta.permissions().mode() & 0o777)
                .unwrap_or(0);
            assert_eq!(mode, 0o600);
        }
        // No temp files remain beside the record.
        let names: Vec<_> = fs::read_dir(&data)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["crash.json"], "{names:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_crash_file_is_read_bounded() {
        let dir = temp_dir("oversized");
        let data = dir.join("data");
        assert!(fs::create_dir_all(&data).is_ok());
        let huge = "a".repeat((MAX_FILE_BYTES as usize) + 5000);
        assert!(fs::write(crash_path(&data), huge).is_ok());
        let state = State::new_with_data_dir(data);
        let report = state.crash_report().cloned().unwrap_or_default();
        assert!(report.message.chars().count() <= MESSAGE_MAX + 1);
        assert!(report.message.chars().count() >= MESSAGE_MAX);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A dropped `Child` stays a zombie after it exits; `spawn_reaped` must collect it.
    #[cfg(unix)]
    #[test]
    fn launcher_children_are_reaped_not_left_zombies() {
        let pid = spawn_reaped(Command::new("true")).expect("spawn true");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let output = Command::new("ps")
                .args(["-o", "stat=", "-p", &pid.to_string()])
                .output();
            let stat = output
                .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
                .unwrap_or_default();
            if stat.is_empty() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "child {pid} was not reaped: {stat}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
