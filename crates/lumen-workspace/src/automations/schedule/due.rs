//! Which automations are due: scheduled slots after a cursor, limited by the catch-up policy.

use super::super::{Automation, AutomationStore, cursor};
use super::Spec;
use crate::error::WorkspaceError;

/// How many minutes late a `skip` run may still fire (busy app, stalled tick).
pub(crate) const MISSED_RUN_GRACE_MINUTES: u64 = 5;
/// Longest look-back of `once` / `all` (7 days): an app closed for a month runs a week's worth at most.
pub(crate) const MAX_CATCH_UP_MINUTES: u64 = 7 * 24 * 60;
/// Most slots `all` replays; older slots are dropped.
pub(crate) const MAX_CATCH_UP_RUNS: usize = 24;
/// A next-run search gives up after this many minutes (9 years: covers a `0 0 29 2 *` schedule).
const NEXT_RUN_HORIZON_MINUTES: i64 = 9 * 366 * 1_440;

/// What to do with scheduled slots missed while the app was closed or busy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CatchUp {
    /// Run a missed slot only while it is within `MISSED_RUN_GRACE_MINUTES`; otherwise drop it.
    #[default]
    Skip,
    /// One catch-up run for all slots missed in the last `MAX_CATCH_UP_MINUTES`.
    Once,
    /// One run per missed slot, oldest first, at most `MAX_CATCH_UP_RUNS`.
    All,
}

impl CatchUp {
    pub(super) fn parse(value: &str) -> Result<Self, WorkspaceError> {
        match value.to_ascii_lowercase().as_str() {
            "skip" => Ok(Self::Skip),
            "once" => Ok(Self::Once),
            "all" => Ok(Self::All),
            _ => Err(format!("invalid CATCHUP '{value}': expected skip, once or all").into()),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::Once => "once",
            Self::All => "all",
        }
    }
}

/// The slots (minutes since the epoch) an automation must run now, oldest first.
#[derive(Debug, PartialEq, Eq)]
pub(in super::super) struct Pending {
    pub(in super::super) minutes: Vec<i64>,
    pub(in super::super) catch_up: CatchUp,
}

/// Slots of `item` after its cursor up to `now_unix`, reduced by its catch-up policy.
///
/// The cursor is, in order: the persisted one, the last recorded run, `after_minute` (the caller's own
/// "looked up to here"). A cursor in the future (the clock was set back) is clamped to just before now: slots
/// that the rewound clock lives through are scheduled, nothing waits for the old time. A cursor in the
/// current minute (a run just finished) is kept, so a repeated minute never dispatches a slot twice.
pub(in super::super) fn pending_runs(
    item: &Automation,
    persisted: Option<u64>,
    after_minute: u64,
    now_unix: u64,
) -> Option<Pending> {
    let spec = Spec::parse(&item.schedule).ok()?;
    let cron = spec.compile().ok()?;
    let now_minute = (now_unix / 60) as i64;
    let cursor_minute = match persisted {
        Some(unix) => (unix / 60) as i64,
        None => {
            let last_run = item.last_run_unix.map_or(0, |unix| (unix / 60) as i64);
            last_run.max(after_minute as i64)
        }
    };
    let cursor_minute = if cursor_minute > now_minute {
        now_minute - 1
    } else {
        cursor_minute
    };
    let oldest = now_minute - MAX_CATCH_UP_MINUTES as i64;
    let after = match spec.catch_up {
        CatchUp::Skip => cursor_minute.max(now_minute - MISSED_RUN_GRACE_MINUTES as i64 - 1),
        _ => cursor_minute.max(oldest),
    };
    let mut slots = cron.fires_between(after, now_minute);
    let minutes = match spec.catch_up {
        CatchUp::Skip | CatchUp::Once => slots.pop().into_iter().collect(),
        CatchUp::All => {
            let excess = slots.len().saturating_sub(MAX_CATCH_UP_RUNS);
            slots.drain(..excess);
            slots
        }
    };
    Some(Pending {
        minutes,
        catch_up: spec.catch_up,
    })
}

/// Enabled automations due in any slot after their cursor up to `now_unix`, without a live run.
///
/// `after_minute` is the caller's own cursor, used only for automations that have no persisted one.
pub fn due_automations_since(
    store: &AutomationStore,
    after_minute: u64,
    now_unix: u64,
) -> Vec<String> {
    let cursors = cursor::cursors(&store.data_dir);
    store
        .items
        .iter()
        .filter(|item| item.enabled)
        .filter(|item| !cursor::lease_live(&store.data_dir, &item.id, now_unix))
        .filter(|item| {
            pending_runs(item, cursors.get(&item.id).copied(), after_minute, now_unix)
                .is_some_and(|pending| !pending.minutes.is_empty())
        })
        .map(|item| item.id.clone())
        .collect()
}

/// The first scheduled slot strictly after `after_unix` (unix seconds), if the schedule ever fires.
pub fn next_run_after(schedule: &str, after_unix: u64) -> Option<u64> {
    let cron = Spec::parse(schedule).ok()?.compile().ok()?;
    let after = (after_unix / 60) as i64;
    cron.next_after(after, NEXT_RUN_HORIZON_MINUTES)
        .map(|minute| minute as u64 * 60)
}

/// The schedule's catch-up policy (`Skip` when the schedule does not parse).
pub fn catch_up_of(schedule: &str) -> CatchUp {
    Spec::parse(schedule).map_or_else(|_| CatchUp::default(), |spec| spec.catch_up)
}

/// Is `schedule` due in the minute containing `now_unix`?
#[cfg(test)]
pub(crate) fn is_due(schedule: &str, now_unix: u64) -> bool {
    Spec::parse(schedule)
        .and_then(|spec| spec.compile())
        .is_ok_and(|cron| cron.fires_in((now_unix / 60) as i64))
}

/// Enabled automations due at `now_unix` that have not already run this minute.
#[cfg(test)]
pub(crate) fn due_automations(store: &AutomationStore, now_unix: u64) -> Vec<String> {
    let minute = now_unix / 60;
    store
        .items
        .iter()
        .filter(|item| {
            item.enabled
                && is_due(&item.schedule, now_unix)
                && item.last_run_unix.is_none_or(|last| last / 60 != minute)
        })
        .map(|item| item.id.clone())
        .collect()
}
