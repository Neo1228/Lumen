//! Single registry of the state's per-frame pollers and background jobs.
//!
//! [`JOBS`] is the ordered list `State::tick` runs. Each [`JobSlot`] names the fields it owns
//! (`covers_fields`) and the poll functions it drives (`covers_polls`), and supplies
//! [`PendingJob::is_pending`] so `has_pending_io`, `idle_poll_interval` and
//! `settle_background_jobs` read the same registry. Adding a job means adding one slot here; the
//! registration test fails when a worker field or `poll_*` function is left out.

use std::sync::LazyLock;
use std::sync::atomic::Ordering;

use crate::State;

mod agents;
mod chat;
mod editor;
mod git;
mod platform;
mod terminal;

/// One registered job or tick step.
pub(crate) trait PendingJob {
    /// Stable identifier, also used by diagnostics and the registration test.
    fn name(&self) -> &'static str;
    /// True while work that only a poll notices finishing is in flight.
    fn is_pending(&self, state: &State) -> bool;
    /// Advance the poll once; true when something visible changed.
    fn poll(&self, state: &mut State) -> bool;
    /// Whether `settle_background_jobs` waits for this slot. Long-lived streams and timers do not.
    fn settle(&self) -> bool;
}

/// A registered tick step.
#[derive(Clone, Copy)]
pub(crate) struct JobSlot {
    pub(crate) name: &'static str,
    /// Source fields this slot owns (used by the registration test).
    #[allow(dead_code, reason = "read by the registration test")]
    pub(crate) covers_fields: &'static [&'static str],
    /// `poll_*` functions this slot drives (used by the registration test).
    #[allow(dead_code, reason = "read by the registration test")]
    pub(crate) covers_polls: &'static [&'static str],
    pending: Option<fn(&State) -> bool>,
    poll: fn(&mut State) -> bool,
    settle: bool,
}

impl PendingJob for JobSlot {
    fn name(&self) -> &'static str {
        self.name
    }

    fn is_pending(&self, state: &State) -> bool {
        self.pending.is_some_and(|pending| pending(state))
    }

    fn poll(&self, state: &mut State) -> bool {
        (self.poll)(state)
    }

    fn settle(&self) -> bool {
        self.settle
    }
}

const fn slot(
    name: &'static str,
    covers_fields: &'static [&'static str],
    covers_polls: &'static [&'static str],
    pending: Option<fn(&State) -> bool>,
    poll: fn(&mut State) -> bool,
    settle: bool,
) -> JobSlot {
    JobSlot {
        name,
        covers_fields,
        covers_polls,
        pending,
        poll,
        settle,
    }
}

/// The ordered tick registry. A slot is polled every tick in this order; `is_pending` feeds
/// `has_pending_io`; slots with `settle` are awaited by `settle_background_jobs`.
pub(crate) static JOBS: LazyLock<Vec<JobSlot>> = LazyLock::new(|| {
    vec![
        platform::WORKBENCH_SAVE,
        platform::SAVE_WORKER,
        editor::FILE_JOBS,
        platform::FLUSH_SAVE,
        platform::HYDRATE_COLD,
        platform::EVICT_COLD,
        platform::VIEW_JOBS,
        platform::KEEPAWAKE,
        platform::STATUS_AGE,
        git::AGENT_HANDOFF,
        git::WORKSPACE_REVEAL,
        platform::TOASTS,
        chat::CLIPBOARD_IMAGE,
        chat::ATTACH_PICKER,
        platform::PLUGIN_CALLS,
        platform::TOOLTIP,
        platform::RECOVERY,
        chat::SLASH_POPUP,
        chat::MENTION_POPUP,
        platform::EXTERNAL_QUEUES,
        editor::FORMAT_JOB,
        editor::VIEWER_EXT,
        agents::AUTOMATION_JOB,
        editor::LSP_JOB,
        editor::DEBUG,
        editor::QUICK_JOB,
        editor::RANKING,
        editor::GREP_JOB,
        chat::SEARCH_PANEL,
        editor::EDITOR_DISK,
        agents::AUTOMATIONS,
        terminal::TERMINAL_RESTORE,
        platform::EXTENSIONS_LOAD,
        terminal::TERMINAL_SESSION,
        chat::TURN_EVENTS,
        chat::HOOK_FAILURES,
        chat::APPROVAL_GATE,
        agents::AGENTS,
        agents::AGENT_LAUNCH,
        platform::ASYNC_IO,
        git::NOTES,
        editor::DAP,
        git::TASKS,
        chat::HELD_TURNS,
        git::WORKSPACE_INFO,
        git::SCM,
        git::DIFF,
        git::NOTES_SAVE,
        git::NAV,
        platform::SETTINGS_UI,
        platform::BROWSER,
        chat::DICTATION,
        chat::CONTEXT,
        platform::PET,
        platform::THEMES,
        platform::AUTOSAVE_DRAFT,
        platform::PLATFORM,
        agents::AGENT_LIMITS,
        chat::MODEL_CATALOG,
        chat::AGENT_OPTIONS,
        chat::MCP_AUTH,
        chat::SHAKE_DETACH,
        platform::PERF_NOTICES,
        editor::BACKGROUND_BUFFERS,
        editor::SAVE_JOB,
        editor::FILE_DRAG,
        editor::MEDIA_PLAYER,
        platform::REMOTE_LOCKS,
        agents::ORCHESTRATION_RUNS,
        editor::QUICK_SYMBOL,
        agents::AGENT_STATUS,
        platform::IPC_WORKERS,
        agents::AGENT_HISTORY,
    ]
});

fn noop(_: &mut State) -> bool {
    false
}

impl State {
    /// True while any registered slot other than `ignored` is pending.
    pub(crate) fn pending_work_except(&self, ignored: &str) -> bool {
        JOBS.iter()
            .any(|slot| slot.name() != ignored && slot.is_pending(self))
    }
}

#[cfg(test)]
mod tests;
