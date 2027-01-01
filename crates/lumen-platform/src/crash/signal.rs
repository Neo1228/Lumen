//! Native crash detection without in-process signal handlers.
//!
//! A fatal signal (SIGSEGV, SIGABRT, SIGBUS, SIGILL, SIGFPE) terminates the process before a
//! Rust panic hook can run. This module keeps a session marker (`crashes/session.json`) while a
//! desktop run is alive: a clean shutdown removes it, so on the next start the leftover marker
//! proves the previous process ended abnormally. The OS crash reporter's own report (macOS
//! DiagnosticReports `.ips`, Windows WER `Report.wer`) is then read and a compact **dump** copy
//! is stored under `crashes/dumps/` beside a `source: "signal"` report with the exception type,
//! signal name and the faulting frame. Everything is plain `std` file I/O (no unsafe code).

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::redact;
use super::store::{Report, Store};

/// Session marker file name under `crashes/`.
const SESSION_FILE: &str = "session.json";
/// Largest OS crash report copied into `crashes/dumps/`.
const DUMP_MAX_BYTES: u64 = 256 * 1024;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Marker {
    pid: u32,
    started: u64,
    version: String,
}

/// Holds the session marker; dropping it is the clean-exit signal. The marker stays locked
/// while the process lives, which is how another window tells it from a crashed run.
#[derive(Debug)]
pub struct SessionGuard {
    path: PathBuf,
    _lock: Option<File>,
}

impl std::fmt::Debug for Marker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Marker")
            .field("pid", &self.pid)
            .field("started", &self.started)
            .field("version", &self.version)
            .finish()
    }
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn crashes_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("crashes")
}

/// One marker per process: several windows run at once.
fn marker_path(data_dir: &Path) -> PathBuf {
    crashes_dir(data_dir).join(format!("session-{}.json", std::process::id()))
}

fn is_marker(name: &str) -> bool {
    name == SESSION_FILE || (name.starts_with("session-") && name.ends_with(".json"))
}

/// Create the marker already locked, so no other window ever sees it unlocked while we live.
fn write_marker(path: &Path, json: &[u8]) -> std::io::Result<File> {
    let tmp = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    file.try_lock()?;
    file.write_all(json)?;
    std::fs::rename(&tmp, path)?;
    Ok(file)
}

/// Write the session marker for this process.
#[must_use]
pub fn begin_session(data_dir: &Path) -> SessionGuard {
    let path = marker_path(data_dir);
    let marker = Marker {
        pid: std::process::id(),
        started: lumen_core::timeutil::now_secs(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    };
    if let Some(dir) = path.parent() {
        let _ = lumen_core::fsutil::ensure_private_dir(dir);
    }
    let lock = serde_json::to_vec(&marker)
        .ok()
        .and_then(|json| write_marker(&path, &json).ok());
    SessionGuard { path, _lock: lock }
}

/// Inspect the markers of earlier runs and record a report for each run that ended abnormally;
/// a marker whose process still holds it is left alone. Idempotent: a marker is removed before
/// its report is written.
pub fn recover_previous(data_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(crashes_dir(data_dir)) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if entry.file_name().to_str().is_some_and(is_marker) {
            recover_marker(data_dir, &entry.path());
        }
    }
}

fn recover_marker(data_dir: &Path, path: &Path) {
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
    else {
        return;
    };
    if file.try_lock().is_err() {
        return;
    }
    let Ok(text) = std::io::read_to_string(&file) else {
        return;
    };
    // Another window that started at the same moment may have taken it first.
    if std::fs::remove_file(path).is_err() {
        return;
    }
    let Ok(marker) = serde_json::from_str::<Marker>(&text) else {
        return;
    };
    if marker.pid == std::process::id() || marker.started == 0 {
        return;
    }
    let store = Store::new(data_dir);
    let crash = find_os_crash_log(marker.started, marker.pid);
    let mut details = serde_json::json!({
        "pid": marker.pid,
        "session_started": marker.started,
        "session_version": marker.version,
    });
    let (message, location, reason, backtrace) = match crash {
        Some(found) => {
            let dump = save_dump(data_dir, &found.path);
            if let Some(path) = &dump {
                details["dump"] = serde_json::json!(path.display().to_string());
            }
            details["crash_log"] = serde_json::json!(found.path.display().to_string());
            if let Some(exception) = &found.exception {
                details["exception"] = serde_json::json!(exception);
            }
            let reason = found.reason.clone().unwrap_or_else(|| "signal".to_owned());
            let message = format!(
                "native crash in previous session: {} ({})",
                found.summary, reason
            );
            (
                message,
                found.frame.unwrap_or_default(),
                reason,
                found.excerpt.unwrap_or_default(),
            )
        }
        None => (
            "previous session ended abnormally (fatal signal, kill or power loss)".to_owned(),
            String::new(),
            "abnormal_exit".to_owned(),
            String::new(),
        ),
    };
    let time = marker.started;
    let mut report = Report::new(
        &message,
        &location,
        "main",
        &backtrace,
        super::recent(),
        time,
    );
    report.source = "signal".to_owned();
    report.process_type = "main".to_owned();
    report.reason = redact::redact(&reason);
    report.details = Some(details);
    let _ = store.add(report);
}

struct OsCrash {
    path: PathBuf,
    summary: String,
    reason: Option<String>,
    frame: Option<String>,
    excerpt: Option<String>,
    exception: Option<serde_json::Value>,
}

fn save_dump(data_dir: &Path, source: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(source).ok()?;
    if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
        return None;
    }
    let name = source.file_name()?.to_string_lossy();
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dir = crashes_dir(data_dir).join("dumps");
    lumen_core::fsutil::ensure_private_dir(&dir).ok()?;
    let target = dir.join(safe);
    let bytes = std::fs::read(source).ok()?;
    let keep = bytes.len().min(DUMP_MAX_BYTES as usize);
    lumen_core::fsutil::write_private(&target, &bytes[..keep]).ok()?;
    Some(target)
}

/// OS crash report of the process `pid` written after `since` (unix seconds), if any. A core
/// file on Linux does not say whose it is.
fn find_os_crash_log(since: u64, pid: u32) -> Option<OsCrash> {
    #[cfg(target_os = "macos")]
    {
        if let Some(found) = macos::find(since, pid) {
            return Some(found);
        }
    }
    #[cfg(windows)]
    {
        if let Some(found) = windows::find(since, pid) {
            return Some(found);
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(found) = linux::find(since) {
            return Some(found);
        }
    }
    let _ = (since, pid);
    None
}

fn file_modified_secs(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    pub(super) fn find(since: u64, pid: u32) -> Option<OsCrash> {
        let home = lumen_core::proc::home_dir()?;
        let dirs = [
            home.join("Library/Logs/DiagnosticReports"),
            PathBuf::from("/Library/Logs/DiagnosticReports"),
        ];
        let mut candidates: Vec<PathBuf> = Vec::new();
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let lower = name.to_ascii_lowercase();
                if !(lower.ends_with(".ips") || lower.ends_with(".crash")) {
                    continue;
                }
                if !lower.starts_with("lumen") && !lower.contains("lumen-") {
                    continue;
                }
                if file_modified_secs(&path) + 2 >= since {
                    candidates.push(path);
                }
            }
        }
        candidates.sort_by_key(|path| file_modified_secs(path));
        let other = |path: &&PathBuf| pid_of(path).is_some_and(|of| of != pid);
        let path = candidates.iter().rev().find(|path| !other(path))?;
        parse_ips(path).or_else(|| Some(plain_crash(path)))
    }

    /// The process a report is about. Lumen's helpers run from a copy of it and can crash on a
    /// hostile document; their reports have a similar name.
    pub(super) fn pid_of(path: &Path) -> Option<u32> {
        let text = std::fs::read_to_string(path).ok()?;
        let (_, body) = text.split_once('\n')?;
        let body: serde_json::Value = serde_json::from_str(body).ok()?;
        u32::try_from(body.get("pid")?.as_u64()?).ok()
    }

    fn parse_ips(path: &Path) -> Option<OsCrash> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut lines = text.lines();
        let header: serde_json::Value = lines.next().and_then(|l| serde_json::from_str(l).ok())?;
        let app = header
            .get("app_name")
            .or_else(|| header.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if !app.to_ascii_lowercase().contains("lumen") {
            return None;
        }
        let body_text = lines.collect::<Vec<_>>().join("\n");
        let body: serde_json::Value = serde_json::from_str(&body_text).ok()?;
        let exception = body.get("exception").cloned();
        let exc_type = exception
            .as_ref()
            .and_then(|e| e.get("type"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("crash");
        let signal = exception
            .as_ref()
            .and_then(|e| e.get("signal"))
            .and_then(serde_json::Value::as_str);
        let subtype = exception
            .as_ref()
            .and_then(|e| e.get("subtype"))
            .and_then(serde_json::Value::as_str);
        let termination = body
            .get("termination")
            .and_then(|t| t.get("indicator"))
            .and_then(serde_json::Value::as_str);
        let reason = signal
            .map(str::to_owned)
            .or_else(|| termination.map(str::to_owned))
            .or_else(|| Some(exc_type.to_owned()));
        let summary = match (signal, subtype) {
            (Some(signal), Some(subtype)) => format!("{exc_type} {subtype} ({signal})"),
            (Some(signal), None) => format!("{exc_type} ({signal})"),
            _ => exc_type.to_owned(),
        };
        let faulting = body
            .get("faultingThread")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize;
        let frame = body
            .get("threads")
            .and_then(|threads| threads.get(faulting))
            .and_then(|thread| thread.get("frames"))
            .and_then(|frames| frames.get(0))
            .map(|frame| {
                let symbol = frame
                    .get("symbol")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("?");
                let image = frame
                    .get("imageIndex")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                format!("{symbol} (image {image})")
            });
        let excerpt = Some(body_text.chars().take(4000).collect());
        Some(OsCrash {
            path: path.to_path_buf(),
            summary,
            reason,
            frame,
            excerpt,
            exception,
        })
    }

    fn plain_crash(path: &Path) -> OsCrash {
        // lossy-read: a crash report that is only read.
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let exception_line = text
            .lines()
            .find(|line| line.contains("Exception Type:") || line.contains("Exception:"))
            .map(str::trim)
            .unwrap_or("native crash")
            .to_owned();
        OsCrash {
            path: path.to_path_buf(),
            summary: exception_line.clone(),
            reason: exception_line
                .split('(')
                .nth(1)
                .map(|tail| tail.trim_end_matches(')').trim().to_owned()),
            frame: text
                .lines()
                .find(|line| line.trim_start().starts_with("0 "))
                .map(|line| line.trim().to_owned()),
            excerpt: Some(text.chars().take(4000).collect()),
            exception: None,
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod linux {
    use super::*;

    pub(super) fn find(since: u64) -> Option<OsCrash> {
        // Core files written by the kernel in a conventional location.
        let mut candidates: Vec<PathBuf> = Vec::new();
        for dir in [std::env::current_dir().ok(), lumen_core::proc::home_dir()]
            .into_iter()
            .flatten()
        {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if (name == "core" || name.starts_with("core."))
                    && file_modified_secs(&path) + 2 >= since
                {
                    candidates.push(path);
                }
            }
        }
        candidates.sort_by_key(|path| file_modified_secs(path));
        let path = candidates.pop()?;
        Some(OsCrash {
            path,
            summary: "core dump written".to_owned(),
            reason: Some("SIGSEGV/SIGABRT (core)".to_owned()),
            frame: None,
            excerpt: None,
            exception: None,
        })
    }
}

/// The process a `Report.wer` is about: the first part of its session id, in hexadecimal. Lumen's
/// helpers are the same program and can crash on a hostile document.
#[cfg(any(windows, test))]
fn wer_pid(path: &Path) -> Option<u32> {
    let (text, _) = lumen_common::text_encoding::decode(&std::fs::read(path).ok()?).ok()?;
    let id = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("AppSessionGuid="))?;
    u32::from_str_radix(id.split('-').next()?, 16).ok()
}

#[cfg(windows)]
mod windows {
    use super::*;

    pub(super) fn find(since: u64, pid: u32) -> Option<OsCrash> {
        let local = lumen_common::proc::login_env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
        let dir = local.join("Microsoft/Windows/WER/ReportArchive");
        let entries = std::fs::read_dir(&dir).ok()?;
        let mut candidates: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let folder = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.contains("lumen") {
                continue;
            }
            let report = folder.join("Report.wer");
            if report.is_file() && file_modified_secs(&report) + 2 >= since {
                candidates.push(report);
            }
        }
        candidates.sort_by_key(|path| file_modified_secs(path));
        let other = |path: &&PathBuf| wer_pid(path).is_some_and(|of| of != pid);
        let path = candidates.iter().rev().find(|path| !other(path))?.clone();
        // lossy-read: a crash report that is only read.
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut event_type = String::new();
        let mut sigs: Vec<String> = Vec::new();
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("EventType=") {
                event_type = value.trim().to_owned();
            }
            if line.starts_with("Sig[")
                && let Some((_, value)) = line.split_once('=')
            {
                sigs.push(value.trim().to_owned());
            }
        }
        let summary = if event_type.is_empty() {
            "Windows Error Reporting crash".to_owned()
        } else {
            format!("Windows Error Reporting: {event_type}")
        };
        Some(OsCrash {
            path,
            summary,
            reason: Some(sigs.first().cloned().unwrap_or_else(|| "crash".to_owned())),
            frame: None,
            excerpt: Some(text.chars().take(4000).collect()),
            exception: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A marker as a killed process leaves it: on disk, with no lock held.
    fn leftover(data_dir: &Path) -> PathBuf {
        std::fs::create_dir_all(crashes_dir(data_dir)).expect("crash dir");
        let path = crashes_dir(data_dir).join("session-999999.json");
        std::fs::write(&path, r#"{"pid":999999,"started":100,"version":"0"}"#).expect("marker");
        path
    }

    #[test]
    fn a_leftover_session_marker_becomes_a_signal_report_and_is_cleared() {
        let dir = lumen_common::testutil::short_temp_dir();
        let marker = leftover(&dir);
        recover_previous(&dir);
        assert!(!marker.exists());
        let reports = Store::new(&dir).all();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].source, "signal");
        assert!(reports[0].message.contains("previous session"));
        // A second recovery with no marker does nothing.
        recover_previous(&dir);
        assert_eq!(Store::new(&dir).all().len(), 1);
    }

    #[test]
    fn a_running_window_is_not_reported_as_crashed() {
        let dir = lumen_common::testutil::short_temp_dir();
        // Held by a live guard, under a name and pid that are not this call's own.
        let other = crashes_dir(&dir).join("session-1.json");
        std::fs::create_dir_all(crashes_dir(&dir)).expect("crash dir");
        let held = write_marker(&other, br#"{"pid":1,"started":100,"version":"0"}"#)
            .expect("locked marker");
        recover_previous(&dir);
        assert!(other.exists());
        assert!(Store::new(&dir).all().is_empty());
        drop(held);
        recover_previous(&dir);
        assert!(!other.exists());
        assert_eq!(Store::new(&dir).all().len(), 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_crash_report_says_which_process_it_is_about() {
        let dir = lumen_common::testutil::short_temp_dir();
        let report = dir.join("lumen-launcher.ips");
        std::fs::write(
            &report,
            "{\"app_name\":\"lumen-launcher\"}\n{\n\"pid\" : 42\n}",
        )
        .expect("report");
        assert_eq!(macos::pid_of(&report), Some(42));
        std::fs::write(&report, "Process: lumen\n").expect("report");
        assert_eq!(macos::pid_of(&report), None, "an old format still counts");
    }

    #[test]
    fn a_windows_report_says_which_process_it_is_about() {
        let dir = lumen_common::testutil::short_temp_dir();
        let report = dir.join("Report.wer");
        let text = "Version=1\r\nEventType=APPCRASH\r\n\
                    AppSessionGuid=00004ee0-0001-001f-e54e-acf94a7fd801\r\n";
        let mut utf16 = vec![0xff, 0xfe];
        utf16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        std::fs::write(&report, utf16).expect("report");
        assert_eq!(wer_pid(&report), Some(0x4ee0));
        std::fs::write(&report, "Version=1\r\n").expect("report");
        assert_eq!(wer_pid(&report), None, "one that does not say still counts");
    }

    #[test]
    fn a_dropped_guard_is_a_clean_exit() {
        let dir = lumen_common::testutil::short_temp_dir();
        {
            let _guard = begin_session(&dir);
        }
        assert!(!marker_path(&dir).exists());
        recover_previous(&dir);
        assert!(Store::new(&dir).all().is_empty());
    }
}
