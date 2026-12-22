//! Graceful shutdown on termination signals.
//!
//! `unsafe` code is forbidden here, so the handlers come from `signal-hook`'s flag API: a signal
//! only sets an atomic flag. Long-running loops (the daemon tick, the desktop tick) poll
//! [`requested`] and unwind normally, so `Drop` impls run, debounced saves are flushed and the
//! endpoint files are removed. A second signal while the first is still being handled ends the
//! process at once with status 130, so a stuck shutdown can always be interrupted.
//!
//! On Windows the CRT `SIGINT` (Ctrl-C) and `SIGTERM` are handled; there is no `SIGHUP`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Once};

static REQUESTED: LazyLock<Arc<AtomicBool>> = LazyLock::new(|| Arc::new(AtomicBool::new(false)));
static ACKNOWLEDGED: AtomicBool = AtomicBool::new(false);
static INSTALL: Once = Once::new();

/// Exit status of a second signal.
const SECOND_SIGNAL_EXIT: i32 = 130;

/// Install handlers for SIGINT and SIGTERM, plus SIGHUP on Unix. Safe to call more than once;
/// only the first call registers anything. Call it from `main` of a long-running process, not from
/// a library or a test.
pub fn install() {
    INSTALL.call_once(|| {
        use signal_hook::consts::{SIGINT, SIGTERM};
        register(SIGINT);
        register(SIGTERM);
        #[cfg(unix)]
        register(signal_hook::consts::SIGHUP);
    });
}

fn register(signal: std::ffi::c_int) {
    // Registered first so it sees the flag as it was before this signal set it: the first signal
    // only raises the flag, the second one exits.
    let _ = signal_hook::flag::register_conditional_shutdown(
        signal,
        SECOND_SIGNAL_EXIT,
        Arc::clone(&REQUESTED),
    );
    let _ = signal_hook::flag::register(signal, Arc::clone(&REQUESTED));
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

    #[test]
    fn a_sigterm_raises_the_flag_without_ending_the_process() {
        install();
        assert!(!requested());
        signal_hook::low_level::raise(signal_hook::consts::SIGTERM).expect("raise");
        for _ in 0..200 {
            if requested() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the signal never reached the flag");
    }
}
