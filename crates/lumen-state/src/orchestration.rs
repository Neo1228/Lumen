//! Orchestration state for the app: settings helpers, the dashboard snapshot and the page switch.
//!
//! The engine and its JSONL store live in `lumen-orchestration`; this module reads the store into
//! [`OrchestrationUi`] for the view and writes the settings edits back to `config.json`.

mod catalog;
pub use catalog::{
    ORCHESTRATION_AGENTS, ORCHESTRATION_STARTERS, OrchestrationStarter, orchestration_agent_for,
    orchestration_next_agent,
};
mod driver;
mod fixture;
mod money;
mod plan_review;
mod results;
mod results_scene;
mod start;
mod waits;
use driver::*;
pub use money::{ORCHESTRATION_BUDGET_STEP, orchestration_out_of_budget};
pub use plan_review::{PlanCommand, PlanTaskReview};
pub use results::{orchestration_conflicted, orchestration_holds};
pub use start::{ORCHESTRATION_GOAL_KEY, ORCHESTRATION_TASK_KEY, OrchestrationStart};
pub(crate) use waits::ORCHESTRATION_PANE;
mod state;

use crate::approval_reading::permission_subject;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lumen_orchestration::Continuation;
use lumen_orchestration::model::{
    AgentConfig, AgentKind, AgentRole, Decider, OrchestrationConfig, PermissionRequest,
    PermissionStatus, Run, RunState, TaskState,
};
use lumen_orchestration::store::{RunSummary, Store};
use lumen_terminal::terminal::quote_path;

use crate::PageKind;
use crate::State;
use crate::status::StatusMessage;

/// Numeric settings steppers of the Orchestration pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrchestrationNumber {
    Concurrency,
    Agents,
    Budget,
    Retries,
    Timeout,
    Depth,
}

/// Snapshot the orchestration dashboard view reads.
#[derive(Debug, Default)]
pub(crate) struct OrchestrationUi {
    pub(crate) run: Option<Run>,
    pub(crate) runs: Vec<RunSummary>,
    pub(crate) recovered: Vec<String>,
    /// The run the dashboard shows; `None` follows the newest one.
    selected: Option<String>,
    /// The run whose Cancel button waits for its confirming press.
    cancel_armed: Option<String>,
    /// Agent programs the last check could not find, as `(role, program)`; `None` before the
    /// first check.
    pub(crate) check: Option<Vec<(AgentRole, String)>>,
    /// The engine the IPC methods drive, opened on first use so live worker results survive
    /// across calls. Local CLI runs without the app use their own engine.
    pub(crate) engine: Option<lumen_orchestration::Orchestrator>,
    /// Background schedulers of the runs this app started or recovered, by run id.
    drivers: BTreeMap<String, Driver>,
    /// Resumes running in the background, by run id: ending a leftover process takes seconds.
    resumes: BTreeMap<String, JoinHandle<Result<Vec<String>, String>>>,
    /// The runs that stood still at this start, until somebody carries them on.
    unresumed: Vec<lumen_orchestration::PersonWait>,
    /// Ending what this app started, once it closes.
    quit: Option<lumen_orchestration::quit::Quit>,
    /// When the drivers were last looked at.
    driven_at: Option<Instant>,
    results: results::ResultsUi,
    start: start::StartForm,
}
