//! File-backed state under the data dir: paired devices, recent actions, the approvals queue
//! and the desktop state snapshot served to phones.

mod actions;
mod approvals;
mod devices;
pub(crate) mod fsio;
pub(crate) mod invite;
pub(super) mod snapshot;

pub(crate) use actions::ActionLog;
pub use approvals::take_approvals;
pub(crate) use approvals::{Decision, append_approval};
pub(crate) use devices::{AddError, Devices, sanitize_name};
pub(crate) use snapshot::state_body;

use std::sync::{Mutex, MutexGuard};

/// Lock `mutex`, recovering the data when a panicking thread poisoned it: the server must keep
/// serving after one bad request thread.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Cap for files read back into memory (device list, state snapshot, approvals queue).
pub(crate) const MAX_STATE_BYTES: u64 = 2 * 1024 * 1024;
