//! Local persisted automations and a small schedule matcher for Lumen.
//!
//! Data lives under `$data_dir/automations.json` (definitions) and
//! `$data_dir/automations.runs.jsonl` (append-only run history). The schedule
//! matcher intentionally avoids extra dependencies: preset schedules expand to
//! 5-field cron strings evaluated in UTC, a fixed offset (`TZ=+09:00`) or an IANA region
//! (`TZ=America/New_York`, daylight saving followed, read from the system or embedded tz database), with a
//! per-schedule missed-run policy (`CATCHUP=skip|once|all`).
//!
//! Concerns: `store` definitions and selectors, `schedule` grammar, firing rule and due-checks,
//! `zone` tz database reader, `cursor` persisted dispatch cursor and run leases (shared by every
//! Lumen process on the data directory), `run` bounded precheck and run recording, `history` run log.

mod cursor;
mod history;
mod run;
mod schedule;
mod store;
#[cfg(test)]
mod test_support;
mod zone;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use history::{history, record_outcome};
pub use run::{
    begin_run, finish_run, finish_run_skipped, fresh_worktree_of, run_precheck, workspace_for_run,
};
pub use schedule::{CatchUp, catch_up_of, due_automations_since, next_run_after};
pub use store::{add, add_with_options, load, remove, save, set_agent, set_enabled, update};
pub use zone::{LocalZone, local_zone_name};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Automation {
    pub id: String,
    pub name: String,
    pub schedule: String,
    pub workspace: String,
    pub prompt: String,
    #[serde(default)]
    pub precheck: String,
    pub enabled: bool,
    #[serde(default)]
    pub last_run_unix: Option<u64>,
    /// Create a fresh git worktree for every run instead of reusing `workspace`.
    #[serde(default)]
    pub fresh_worktree: bool,
    /// Agent CLI id (a `lumen-agents` catalog id) that runs the prompt in a terminal tab; empty
    /// runs it in a Lumen chat.
    #[serde(default)]
    pub agent: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutomationRun {
    pub automation_id: String,
    pub started_unix: u64,
    pub status: RunStatus,
    pub detail: String,
}

/// Outcome of one recorded run. Persisted as the plain strings `ready` / `skipped_precheck`; a value
/// written by another build loads as [`RunStatus::Other`] and is saved back verbatim.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(from = "String", into = "String")]
pub enum RunStatus {
    /// Legacy: the precheck passed (older builds recorded this before launching).
    Ready,
    /// The precheck failed; the prompt was not launched.
    SkippedPrecheck,
    /// The target workspace was sleeping when the automation was due.
    SkippedSleeping,
    /// The target workspace was archived when the automation was due.
    SkippedArchived,
    /// The run could not prepare its workspace (such as a fresh worktree failed to create).
    Failed,
    /// The precheck passed and the launch is under way; replaced by `Dispatched` or `DispatchFailed`.
    Dispatching,
    /// The prompt reached its agent terminal or chat.
    Dispatched,
    /// The launch failed after the precheck passed (workspace gone, agent would not start).
    DispatchFailed,
    /// The launched agent finished its work.
    Completed,
    Other(String),
}

impl RunStatus {
    const READY: &'static str = "ready";
    const SKIPPED_PRECHECK: &'static str = "skipped_precheck";
    const SKIPPED_SLEEPING: &'static str = "skipped_sleeping";
    const SKIPPED_ARCHIVED: &'static str = "skipped_archived";
    const FAILED: &'static str = "failed";
    const DISPATCHING: &'static str = "dispatching";
    const DISPATCHED: &'static str = "dispatched";
    const DISPATCH_FAILED: &'static str = "dispatch_failed";
    const COMPLETED: &'static str = "completed";

    pub fn as_str(&self) -> &str {
        match self {
            Self::Ready => Self::READY,
            Self::SkippedPrecheck => Self::SKIPPED_PRECHECK,
            Self::SkippedSleeping => Self::SKIPPED_SLEEPING,
            Self::SkippedArchived => Self::SKIPPED_ARCHIVED,
            Self::Failed => Self::FAILED,
            Self::Dispatching => Self::DISPATCHING,
            Self::Dispatched => Self::DISPATCHED,
            Self::DispatchFailed => Self::DISPATCH_FAILED,
            Self::Completed => Self::COMPLETED,
            Self::Other(raw) => raw,
        }
    }
}

impl From<String> for RunStatus {
    fn from(raw: String) -> Self {
        match raw.as_str() {
            Self::READY => Self::Ready,
            Self::SKIPPED_PRECHECK => Self::SkippedPrecheck,
            Self::SKIPPED_SLEEPING => Self::SkippedSleeping,
            Self::SKIPPED_ARCHIVED => Self::SkippedArchived,
            Self::FAILED => Self::Failed,
            Self::DISPATCHING => Self::Dispatching,
            Self::DISPATCHED => Self::Dispatched,
            Self::DISPATCH_FAILED => Self::DispatchFailed,
            Self::COMPLETED => Self::Completed,
            _ => Self::Other(raw),
        }
    }
}

impl From<RunStatus> for String {
    fn from(status: RunStatus) -> Self {
        match status {
            RunStatus::Other(raw) => raw,
            known => known.as_str().to_string(),
        }
    }
}

impl std::fmt::Display for RunStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Default)]
pub struct AutomationStore {
    pub data_dir: PathBuf,
    pub items: Vec<Automation>,
}
