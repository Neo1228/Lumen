//! SettingsA: background jobs and pollers. See [`super`] for the format.
//!
//! Only the SettingsA owner edits this file. Add `slot("name", &["Struct.field"], &["poll_x"],
//! Some(x_pending), poll_x, true)` rows and the wrapper functions they name.

#[allow(
    unused_imports,
    reason = "`slot` is unused while the owner has not added a job yet"
)]
use super::{JobSlot, slot};

pub(super) const SLOTS: &[JobSlot] = &[slot(
    "perf_notices",
    &["PerfNotices.disk_job"],
    &["poll_disk_notice"],
    None,
    perf_notices_tick,
    false,
)];

fn perf_notices_tick(state: &mut crate::State) -> bool {
    state.check_perf_notices()
}
