//! Switches for tests of [`super`]: one layer of protection taken away, so that the other is seen
//! to hold alone, and a helper that is slow to go.

use std::ffi::OsString;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::Duration;

/// What keeps a helper from files, the network and other processes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Layer {
    Sandbox = 1,
    /// The limits on open files and processes that the helper puts on itself.
    Limits = 2,
    /// Ending with an exit instead of a signal. Without it the system writes a crash report.
    QuietAbort = 4,
}

static OFF: AtomicU8 = AtomicU8::new(0);
static LINGER_MS: AtomicU64 = AtomicU64::new(0);
static LOOKS: AtomicU64 = AtomicU64::new(0);
const NO_LIMITS: &str = "__lumen-no-limits";
const LOUD_ABORT: &str = "__lumen-loud-abort";

/// How often this process has looked at its helpers.
#[must_use]
pub fn looks() -> u64 {
    LOOKS.load(Ordering::Relaxed)
}

pub(super) fn count_look() {
    LOOKS.fetch_add(1, Ordering::Relaxed);
}

/// Start the next helpers of this process without `layer`.
pub fn take_away(layer: Layer) {
    OFF.fetch_or(layer as u8, Ordering::Relaxed);
}

pub(super) fn is_off(layer: Layer) -> bool {
    OFF.load(Ordering::Relaxed) & layer as u8 != 0
}

/// Have every helper that was ended take `time` to go, like one that is stuck in the kernel.
pub fn linger_for(time: Duration) {
    let time = u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
    LINGER_MS.store(time, Ordering::Relaxed);
}

pub(super) fn linger() {
    std::thread::sleep(Duration::from_millis(LINGER_MS.load(Ordering::Relaxed)));
}

/// On the command line of every helper that this process starts, also of the one inside a
/// sandbox that has process numbers of its own.
#[must_use]
pub fn token() -> String {
    format!("__lumen-of-{}", std::process::id())
}

pub(super) fn arguments() -> Vec<OsString> {
    let mut args = vec![token().into()];
    if is_off(Layer::Limits) {
        args.push(NO_LIMITS.into());
    }
    if is_off(Layer::QuietAbort) {
        args.push(LOUD_ABORT.into());
    }
    args
}

/// In the helper: whether it was started without its limits.
#[cfg(unix)]
pub(super) fn without_limits() -> bool {
    std::env::args_os().any(|arg| arg == NO_LIMITS)
}

/// In the helper: whether it ends with the signal of an abort.
#[cfg(unix)]
pub(super) fn with_loud_abort() -> bool {
    std::env::args_os().any(|arg| arg == LOUD_ABORT)
}

/// In the helper: whether the system may write what is in its memory into a dump.
#[must_use]
pub fn may_be_dumped() -> bool {
    #[cfg(target_os = "linux")]
    return rustix::process::dumpable_behavior()
        != Ok(rustix::process::DumpableBehavior::NotDumpable);
    #[cfg(not(target_os = "linux"))]
    false
}
