//! Graceful shutdown on termination signals.
//!
//! `unsafe` code is forbidden here, so the handlers come from `signal-hook`'s flag API: a signal
//! only sets an atomic flag. Long-running loops (the daemon tick, the desktop tick) poll
//! [`requested`] and unwind normally, so `Drop` impls run, debounced saves are flushed and the
//! endpoint files are removed. A second signal while the first is still being handled ends the
//! process at once with status 130, so a stuck shutdown can always be interrupted.
//!
//! What comes within a second of the first signal is the same request, not a second one, and
//! a hangup never is: a closing terminal sends `SIGHUP` twice within a millisecond,
//! once from the system and once from the shell, and `systemd` can send it right after its
//! `SIGTERM`. Nobody insisted then.
//!
//! On Windows the CRT `SIGINT` (Ctrl-C) and `SIGTERM` are handled; there is no `SIGHUP`, and
//! any second signal ends the process.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Once};
#[cfg(unix)]
use std::time::{Duration, Instant};

static REQUESTED: LazyLock<Arc<AtomicBool>> = LazyLock::new(|| Arc::new(AtomicBool::new(false)));
static ACKNOWLEDGED: AtomicBool = AtomicBool::new(false);
static INSTALL: Once = Once::new();

/// Exit status of a second signal.
const SECOND_SIGNAL_EXIT: i32 = 130;

/// How long after the first signal another one still belongs to it.
#[cfg(unix)]
const REPEAT_AFTER: Duration = Duration::from_secs(1);

/// Install handlers for SIGINT and SIGTERM, plus SIGHUP on Unix. Safe to call more than once;
/// only the first call registers anything. Call it from `main` of a long-running process, not from
/// a library or a test.
pub fn install() {
    INSTALL.call_once(|| {
        use signal_hook::consts::{SIGINT, SIGTERM};
        #[cfg(unix)]
        let watched = watch_for_a_second([SIGINT, SIGTERM, signal_hook::consts::SIGHUP]);
        #[cfg(not(unix))]
        let watched = false;
        // Without the watcher any second `SIGINT` or `SIGTERM` ends the process.
        register(SIGINT, !watched);
        register(SIGTERM, !watched);
        #[cfg(unix)]
        register(signal_hook::consts::SIGHUP, false);
    });
}

fn register(signal: std::ffi::c_int, second_exits: bool) {
    // Registered first so it sees the flag as it was before this signal set it: the first signal
    // only raises the flag, the second one exits.
    if second_exits {
        let _ = signal_hook::flag::register_conditional_shutdown(
            signal,
            SECOND_SIGNAL_EXIT,
            Arc::clone(&REQUESTED),
        );
    }
    let _ = signal_hook::flag::register(signal, Arc::clone(&REQUESTED));
}

/// Whether `signal`, coming `since_first` after the first one, asks to end the process at once.
#[cfg(unix)]
fn insists(signal: std::ffi::c_int, since_first: Duration) -> bool {
    signal != signal_hook::consts::SIGHUP && since_first >= REPEAT_AFTER
}

/// End the process on a signal that [`insists`]. A thread reads the signals, so that it can
/// tell their times apart; `false` when it could not be started.
#[cfg(unix)]
fn watch_for_a_second(signals: [std::ffi::c_int; 3]) -> bool {
    let Ok(mut signals) = signal_hook::iterator::Signals::new(signals) else {
        return false;
    };
    std::thread::Builder::new()
        .name("lumen-signals".to_owned())
        .spawn(move || {
            let mut first: Option<Instant> = None;
            for signal in signals.forever() {
                match first {
                    None => first = Some(Instant::now()),
                    Some(at) if insists(signal, at.elapsed()) => {
                        signal_hook::low_level::exit(SECOND_SIGNAL_EXIT);
                    }
                    Some(_) => {}
                }
            }
        })
        .is_ok()
}

/// Whether a shutdown was requested by a signal or by [`request`].
#[must_use]
pub fn requested() -> bool {
    REQUESTED.load(Ordering::Acquire)
}

/// True exactly once after a shutdown was requested, so a loop that reacts by closing a window
/// does not queue the close again every tick.
#[must_use]
pub fn take_request() -> bool {
    requested() && !ACKNOWLEDGED.swap(true, Ordering::AcqRel)
}

/// The shared flag, for loops that already take an `&AtomicBool` stop flag.
#[must_use]
pub fn flag() -> Arc<AtomicBool> {
    Arc::clone(&REQUESTED)
}

/// Ask for a shutdown from code (the same effect as a signal).
pub fn request() {
    REQUESTED.store(true, Ordering::Release);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// The signals of one test process are one sequence, so both facts are told in one test:
    /// two tests in one process would be each other's second signal.
    #[test]
    fn a_signal_raises_the_flag_and_the_hangups_of_a_closing_terminal_are_one_request() {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

        install();
        assert!(!requested());
        signal_hook::low_level::raise(SIGTERM).expect("raise");
        let raised = (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(5));
            requested()
        });
        assert!(raised, "the signal never reached the flag");

        // The system's and the shell's, and what a service manager sends along.
        for signal in [SIGHUP, SIGHUP, SIGTERM] {
            signal_hook::low_level::raise(signal).expect("raise");
        }
        // Long enough for the thread that reads them to have ended the process.
        std::thread::sleep(Duration::from_millis(300));
        assert!(requested());

        assert!(!insists(SIGTERM, Duration::from_millis(1)));
        assert!(!insists(SIGHUP, REPEAT_AFTER * 60), "nobody is there");
        assert!(insists(SIGINT, REPEAT_AFTER));
        assert!(insists(SIGTERM, REPEAT_AFTER * 2));
    }
}
