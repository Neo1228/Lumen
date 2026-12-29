//! Fixup: background jobs and pollers. See [`super`] for the format.
//!
//! Only the Fixup owner edits this file. Add `slot("name", &["Struct.field"], &["poll_x"],
//! Some(x_pending), poll_x, true)` rows and the wrapper functions they name.

#[allow(
    unused_imports,
    reason = "`slot` is unused while the owner has not added a job yet"
)]
use super::{JobSlot, slot};

fn poll_quick_symbol(state: &mut crate::State) -> bool {
    state.poll_quick_job()
}

fn agent_status_tick(state: &mut crate::State) -> bool {
    state.agent_status_tick()
}

pub(super) const SLOTS: &[JobSlot] = &[
    slot(
        "quick_symbol",
        &["QuickSymbolJob.job", "Palette.quick_symbol_job"],
        &["poll_quick_job"],
        None,
        poll_quick_symbol,
        false,
    ),
    slot(
        "agent_status",
        &["AgentStatusTracker.presence_job"],
        &[],
        None,
        agent_status_tick,
        false,
    ),
];
