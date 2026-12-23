//! SidebarHome: background jobs and pollers. See [`super`] for the format.
//!
//! Only the SidebarHome owner edits this file. Add `slot("name", &["Struct.field"], &["poll_x"],
//! Some(x_pending), poll_x, true)` rows and the wrapper functions they name.

use super::{JobSlot, slot};
use crate::State;

fn limits_pending(state: &State) -> bool {
    state.agent_limits_refreshing()
}

pub(super) const SLOTS: &[JobSlot] = &[slot(
    "agent_limits",
    &["AgentHistoryState.limits_job"],
    &[],
    Some(limits_pending),
    State::agent_limits_tick,
    false,
)];
