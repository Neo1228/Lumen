//! Crash-loop detection and the safe-mode start.
//!
//! The first desktop window counts every start in `startup.json` and clears the count once it has
//! stayed up (or closed normally). Two starts in a row that never got that far put the next one in
//! safe mode (see [`lumen_common::safe_mode`] for what that switches off).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::State;

const BOOT_FILE: &str = "startup.json";
/// Unfinished starts in a row that switch safe mode on.
const CRASH_LOOP_AT: u32 = 2;
/// How long a window has to stay up for its start to count as fine.
pub const STARTUP_GRACE: Duration = Duration::from_secs(30);
/// A "Restart normally" older than this was cancelled at the quit question.
const RESTART_VALID_SECS: u64 = 120;

/// The data directory whose start record this process keeps: set in the first window only.
static RECORD: OnceLock<PathBuf> = OnceLock::new();
/// When "Restart normally" was pressed (Unix seconds; 0 is never).
static RESTART_AT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
struct Boot {
    #[serde(default)]
    unfinished: u32,
    /// The first window runs in safe mode; further windows follow it.
    #[serde(default)]
    safe: bool,
}

fn read(data_dir: &Path) -> Boot {
    fs::read(data_dir.join(BOOT_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write(data_dir: &Path, boot: Boot) {
    if lumen_core::fsutil::ensure_private_dir(data_dir).is_ok()
        && let Ok(text) = serde_json::to_string(&boot)
    {
        // Without the record the next start is simply a normal one.
        let _ = lumen_core::fsutil::write_private(&data_dir.join(BOOT_FILE), text);
    }
}

/// Count the first window's start and say whether it must run in safe mode. `forced` is the
/// `--safe-mode` flag.
fn begin_start(data_dir: &Path, forced: bool) -> bool {
    let before = read(data_dir).unfinished;
    let safe = forced || before >= CRASH_LOOP_AT;
    write(
        data_dir,
        Boot {
            unfinished: before.saturating_add(1),
            safe,
        },
    );
    safe
}

/// Safe mode for a further window: its own flag, or what the first window runs in.
fn joins_safe_start(data_dir: &Path, forced: bool) -> bool {
    forced || read(data_dir).safe
}

/// Decide for this window and switch the process to safe mode if it must run in it.
/// `further` is a `--new-window` process.
pub fn enter_for_window(data_dir: &Path, forced: bool, further: bool) {
    let safe = if further {
        joins_safe_start(data_dir, forced)
    } else {
        let _ = RECORD.set(data_dir.to_path_buf());
        begin_start(data_dir, forced)
    };
    if safe {
        lumen_common::safe_mode::enter();
    }
}

/// The window stayed up: forget the unfinished starts.
pub fn start_succeeded(data_dir: &Path) {
    let safe = read(data_dir).safe;
    write(
        data_dir,
        Boot {
            unfinished: 0,
            safe,
        },
    );
}

/// The app is quitting normally: the first window drops its record.
pub fn end_start() {
    if let Some(data_dir) = RECORD.get() {
        forget_start(data_dir);
    }
}

fn forget_start(data_dir: &Path) {
    let _ = fs::remove_file(data_dir.join(BOOT_FILE));
}

/// Whether the closed app should start again, without safe mode.
#[must_use]
pub fn restart_requested() -> bool {
    let at = RESTART_AT.load(Ordering::Acquire);
    at != 0 && lumen_core::timeutil::now_secs().saturating_sub(at) < RESTART_VALID_SECS
}

impl State {
    /// Whether the banner for a safe-mode window shows.
    #[must_use]
    pub fn safe_mode(&self) -> bool {
        self.app.safe_mode
    }

    /// Close this window and start a normal one. Unsaved work still asks first.
    pub fn restart_normally(&mut self) {
        RESTART_AT.store(lumen_core::timeutil::now_secs(), Ordering::Release);
        self.request_window_command(lumen_input::WindowCommand::Close);
    }

    /// Scenes: show the window as a safe-mode start.
    pub(crate) fn scene_safe_mode(&mut self) {
        self.app.safe_mode = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-safe-mode", name)
    }

    #[test]
    fn safe_mode_starts_after_two_unfinished_starts() {
        let data = dir("loop");
        assert!(!begin_start(&data, false));
        assert!(!begin_start(&data, false));
        assert!(begin_start(&data, false), "the third start is safe");
        assert!(
            begin_start(&data, false),
            "and stays safe until one succeeds"
        );
        start_succeeded(&data);
        assert!(!begin_start(&data, false));
    }

    #[test]
    fn safe_mode_is_not_triggered_by_healthy_or_closed_starts() {
        let data = dir("healthy");
        for _ in 0..3 {
            assert!(!begin_start(&data, false));
            start_succeeded(&data);
        }
        for _ in 0..3 {
            assert!(!begin_start(&data, false));
            forget_start(&data);
        }
    }

    #[test]
    fn safe_mode_never_follows_quits_through_the_exit_path() {
        // Quit within the grace period: only the exit hook runs.
        let data = dir("exit-path");
        RECORD
            .set(data.to_path_buf())
            .expect("only this test keeps a record");
        for _ in 0..4 {
            assert!(!begin_start(&data, false));
            end_start();
        }
    }

    #[test]
    fn safe_mode_is_forced_by_the_flag_and_followed_by_further_windows() {
        let data = dir("forced");
        assert!(!joins_safe_start(&data, false));
        assert!(begin_start(&data, true));
        assert!(joins_safe_start(&data, false));
        start_succeeded(&data);
        assert!(joins_safe_start(&data, false));
        forget_start(&data);
        assert!(!joins_safe_start(&data, false));
    }

    #[test]
    fn safe_mode_survives_a_damaged_record() {
        let data = dir("damaged");
        fs::write(data.join(BOOT_FILE), "{").expect("write");
        assert!(!begin_start(&data, false));
    }
}
