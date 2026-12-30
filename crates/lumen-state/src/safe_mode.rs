//! Crash-loop detection and the safe-mode start.
//!
//! The first desktop window counts every start in `startup.json` and clears the count once it has
//! stayed up (or closed normally). Three starts in a row that never got that far put the next one
//! in safe mode (see [`lumen_common::safe_mode`] for what that switches off). The count does not
//! ask for a panic record, because a native crash or a hang a user has to kill leaves none; three
//! keeps two force quits, a reboot or a developer's Ctrl-C from triggering it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::State;

const BOOT_FILE: &str = "startup.json";
/// Unfinished starts in a row that switch safe mode on.
const CRASH_LOOP_AT: u32 = 3;
/// How long a window has to stay up for its start to count as fine.
pub const STARTUP_GRACE: Duration = Duration::from_secs(30);
/// A "Restart normally" older than this was cancelled at the quit question.
const RESTART_VALID_SECS: u64 = 120;

/// The data directory whose start record this process keeps: set in the first window only.
static RECORD: OnceLock<PathBuf> = OnceLock::new();
/// This process is a `--new-window` one: it cannot replace the first window.
static FURTHER_WINDOW: AtomicBool = AtomicBool::new(false);
static RESTART: Mutex<Restart> = Mutex::new(Restart {
    at: 0,
    vetoed: false,
});

/// A pressed "Restart normally".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Restart {
    /// Unix seconds; 0 is not pressed.
    at: u64,
    /// The close it asked for was vetoed, so the quit question is or was open.
    vetoed: bool,
}

impl Restart {
    /// The window was asked to close; `approved` is the quit question's answer "quit", `allowed`
    /// whether the window closes now. After a veto only that answer keeps the restart: any other
    /// close is a plain quit.
    const fn on_close(&mut self, approved: bool, allowed: bool) {
        if self.vetoed && !approved {
            self.at = 0;
        }
        self.vetoed = !allowed;
    }
}

fn restart() -> std::sync::MutexGuard<'static, Restart> {
    RESTART.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether this process may offer "Restart normally".
pub(crate) fn first_window() -> bool {
    !FURTHER_WINDOW.load(Ordering::Acquire)
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
struct Boot {
    #[serde(default)]
    unfinished: u32,
    /// The first window runs in safe mode; further windows follow it.
    #[serde(default)]
    safe: bool,
}

fn read(data_dir: &Path) -> Boot {
    // lossy-read: a boot counter.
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
    FURTHER_WINDOW.store(further, Ordering::Release);
    let safe = if further {
        joins_safe_start(data_dir, forced)
    } else {
        let _ = RECORD.set(data_dir.to_path_buf());
        begin_start(data_dir, forced)
    };
    if safe {
        lumen_common::safe_mode::enter();
        lumen_platform::logging::event("warn", "safe_mode_start", &[]);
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
    let at = restart().at;
    at != 0 && lumen_core::timeutil::now_secs().saturating_sub(at) < RESTART_VALID_SECS
}

impl State {
    /// Whether the banner for a safe-mode window shows.
    #[must_use]
    pub fn safe_mode(&self) -> bool {
        self.app.safe_mode
    }

    /// Whether the banner offers "Restart normally": only the first window can be replaced.
    #[must_use]
    pub fn offers_normal_restart(&self) -> bool {
        self.app.restart_offered
    }

    /// The window wants to close: [`State::allow_close`], dropping a restart the user backed out
    /// of at the quit question.
    pub fn close_requested(&mut self) -> bool {
        let approved = self.code.tools.exit.close_approved();
        let allowed = self.allow_close();
        if allowed {
            self.orchestration_note_quit();
        }
        restart().on_close(approved, allowed);
        allowed
    }

    /// Close this window and start a normal one. Unsaved work still asks first.
    pub fn restart_normally(&mut self) {
        *restart() = Restart {
            at: lumen_core::timeutil::now_secs(),
            vetoed: false,
        };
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

    fn dir(name: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-safe-mode", name)
    }

    #[test]
    fn safe_mode_starts_after_three_unfinished_starts() {
        let data = dir("loop");
        for _ in 0..3 {
            assert!(!begin_start(&data, false));
        }
        assert!(begin_start(&data, false), "the fourth start is safe");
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

    #[test]
    fn safe_mode_restart_is_dropped_unless_the_quit_question_confirms_it() {
        let pressed = Restart {
            at: 7,
            vetoed: false,
        };
        // Closes at once.
        let mut restart = pressed;
        restart.on_close(false, true);
        assert_eq!(restart.at, 7);
        // Asked, then confirmed.
        let mut restart = pressed;
        restart.on_close(false, false);
        restart.on_close(true, true);
        assert_eq!(restart.at, 7);
        // Asked, cancelled, then a plain quit.
        let mut restart = pressed;
        restart.on_close(false, false);
        restart.on_close(false, true);
        assert_eq!(restart.at, 0);
    }
}
