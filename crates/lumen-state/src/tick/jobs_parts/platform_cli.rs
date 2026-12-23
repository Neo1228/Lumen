//! PlatformCli: background jobs and pollers. See [`super`] for the format.
//!
//! Only the PlatformCli owner edits this file. Add `slot("name", &["Struct.field"], &["poll_x"],
//! Some(x_pending), poll_x, true)` rows and the wrapper functions they name.

use super::{JobSlot, slot};
use crate::State;

pub(super) const SLOTS: &[JobSlot] = &[slot(
    "orchestration_runs",
    &[],
    &["poll_orchestration"],
    Some(orchestration_pending),
    poll_orchestration,
    false,
)];

fn orchestration_pending(state: &State) -> bool {
    state.orchestration_pending()
}

fn poll_orchestration(state: &mut State) -> bool {
    state.poll_orchestration()
}
