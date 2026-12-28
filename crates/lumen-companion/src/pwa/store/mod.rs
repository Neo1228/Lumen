//! File-backed state under the data dir: paired devices, recent actions, the approvals queue
//! and the desktop state snapshot served to phones.

mod actions;
mod approvals;
mod attention;
mod content;
mod devices;
pub(crate) mod fsio;
pub(crate) mod invite;
pub(super) mod snapshot;

pub(crate) use actions::ActionLog;
pub use approvals::{
    Answer, approval_answer, claim_approval, release_approval, settle_approval, take_approvals,
    take_approvals_where,
};
pub(crate) use approvals::{Decision, Refused, answer_from_phone};
pub use attention::{AttentionCard, AttentionPublisher, publish_attention, waiting_approvals};
pub use content::{
    MAX_CONTENT_BYTES, has_approval_content, publish_approval_content, retire_approval_content,
};
pub(crate) use content::{part, seen_token};
#[cfg(test)]
pub(crate) use devices::MAX_DEVICES;
pub(crate) use devices::{AddError, DEVICE_LIFETIME_SECS, Devices, sanitize_name};
pub(crate) use snapshot::{readable_content, state_body, waiting_ids};

use std::sync::{Mutex, MutexGuard};

/// Lock `mutex`, recovering the data when a panicking thread poisoned it: the server must keep
/// serving after one bad request thread.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Cap for files read back into memory (device list, state snapshot, approvals queue).
pub(crate) const MAX_STATE_BYTES: u64 = 2 * 1024 * 1024;
