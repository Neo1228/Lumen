//! Bounded structured file logging and startup diagnostics.
//!
//! Desktop and daemon runs append one line per event to `<data_dir>/logs/lumen.log`:
//! `[<unix-secs>] [<level>] <event> key=value ...` (values redacted through the crash redactor).
//! The file is capped at [`MAX_BYTES`] and rotated to `.log.1..`.[`KEEP`]. With
//! `LUMEN_STARTUP_DIAGNOSTICS=1` each milestone also prints one `[startup] event=... ms=...` line
//! to stderr so a slow launch can be timed without a debugger.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use crate::crash::redact;

/// Log file name under `<data_dir>/logs`.
pub const LOG_FILE: &str = "lumen.log";
/// Rotate once the active file would grow past this many bytes.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// Rotated generations kept beside the active file.
pub const KEEP: u8 = 3;

struct Sink {
    dir: PathBuf,
}

static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

fn process_start() -> Instant {
    *START.get_or_init(Instant::now)
}

/// Directory holding the log file.
#[must_use]
pub fn log_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("logs")
}

/// Whether startup diagnostics are enabled for this process.
#[must_use]
pub fn startup_enabled() -> bool {
    std::env::var("LUMEN_STARTUP_DIAGNOSTICS").is_ok_and(|value| {
        let value = value.trim();
        value == "1" || value.eq_ignore_ascii_case("true")
    })
}

/// Enable file logging under `data_dir` (idempotent; the first directory wins).
pub fn init(data_dir: &Path) {
    let _ = process_start();
    let _ = SINK.get_or_init(|| {
        Mutex::new(Sink {
            dir: log_dir(data_dir),
        })
    });
}

/// Log file recording events, when [`init`] was called.
#[must_use]
pub fn log_path(data_dir: &Path) -> PathBuf {
    log_dir(data_dir).join(LOG_FILE)
}

/// Format one log line (values redacted and newlines flattened).
#[must_use]
pub fn format_line(level: &str, event: &str, fields: &[(&str, &str)]) -> String {
    let mut line = format!(
        "[{}] [{}] {}",
        lumen_core::timeutil::now_secs(),
        level,
        event
    );
    for (key, value) in fields {
        let value = value.replace(['\n', '\r'], " ");
        line.push(' ');
        line.push_str(key);
        line.push('=');
        line.push_str(&value);
    }
    redact::redact(&line)
}

/// Append one structured event to the log file; a write error is ignored (logging never fails a
/// caller). Rotates before the line would exceed [`MAX_BYTES`].
pub fn event(level: &str, event: &str, fields: &[(&str, &str)]) {
    let Some(sink) = SINK.get() else {
        return;
    };
    let line = format_line(level, event, fields);
    let Ok(sink) = sink.lock() else {
        return;
    };
    let dir = sink.dir.clone();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(LOG_FILE);
    rotate_if_needed(&dir, &path, line.len() as u64 + 1);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{line}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
}

fn rotate_if_needed(dir: &Path, path: &Path, incoming: u64) {
    let size = fs::metadata(path).map_or(0, |meta| meta.len());
    if size.saturating_add(incoming) <= MAX_BYTES {
        return;
    }
    for generation in (1..KEEP).rev() {
        let from = dir.join(format!("{LOG_FILE}.{generation}"));
        let to = dir.join(format!("{LOG_FILE}.{}", generation + 1));
        if from.exists() {
            let _ = fs::rename(&from, &to);
        }
    }
    if path.exists() {
        let _ = fs::rename(path, dir.join(format!("{LOG_FILE}.1")));
    }
}

/// Read at most `max_lines` recent log lines (oldest first), for diagnostics and `logs` commands.
#[must_use]
pub fn recent_lines(data_dir: &Path, max_lines: usize) -> Vec<String> {
    let path = log_path(data_dir);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if lines.len() > max_lines {
        lines.drain(..lines.len() - max_lines);
    }
    lines
}

/// Print and record one startup milestone. No-op unless `LUMEN_STARTUP_DIAGNOSTICS` is set (the
/// file log still records the event).
pub fn startup_mark(milestone: &str) {
    let ms = process_start().elapsed().as_millis();
    let ms_text = ms.to_string();
    event("info", "startup", &[("event", milestone), ("ms", &ms_text)]);
    if startup_enabled() {
        eprintln!("[startup] event={milestone} ms={ms}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_line_redacts_secrets_and_flattens_newlines() {
        let line = format_line(
            "warn",
            "update_failed",
            &[("reason", "token=abc123\nline"), ("stage", "download")],
        );
        assert!(line.starts_with('['), "{line}");
        assert!(line.contains("[warn] update_failed"));
        assert!(line.contains("stage=download"));
        assert!(!line.contains('\n'));
        assert!(!line.contains("abc123"), "{line}");
    }

    #[test]
    fn rotation_keeps_the_active_file_bounded_and_old_generations() {
        let dir = lumen_core::testutil::short_temp_dir().join("logs");
        fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(LOG_FILE);
        fs::write(&path, vec![b'x'; MAX_BYTES as usize]).expect("seed");
        rotate_if_needed(&dir, &path, 16);
        assert!(!path.exists());
        assert!(dir.join(format!("{LOG_FILE}.1")).is_file());
        fs::write(&path, b"small\n").expect("new active");
        rotate_if_needed(&dir, &path, MAX_BYTES);
        assert!(dir.join(format!("{LOG_FILE}.1")).is_file());
        assert!(dir.join(format!("{LOG_FILE}.2")).is_file());
    }
}
