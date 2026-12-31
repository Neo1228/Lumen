//! Orchestration records: runs, tasks, gates, dispatches and messages.
//!
//! Everything here is plain serde data and is persisted line by line in the run's JSONL log, so a
//! restarted process rebuilds the same state by replaying the records.

pub use lumen_common::text::ellipsize_chars as truncate;

/// Longest task goal or prompt kept, in characters.
pub const MAX_TEXT_CHARS: usize = 8_000;

/// Most tasks one run may hold.
pub const MAX_TASKS: usize = 128;

/// Most attempts one task may make (1 initial + retries).
pub(crate) const MAX_RETRIES: u32 = 8;

/// Most acceptance criteria one spec gate may carry.
pub(crate) const MAX_CRITERIA: usize = 32;

mod agent;
mod commands;
mod config;
mod config_guard;
mod dispatch;
mod event;
mod failure;
mod gate;
mod message;
mod permission;
mod result;
mod run;
mod task;
mod usage;

pub use agent::{AgentConfig, AgentKind, AgentRole};
pub use commands::{CommandOrigin, command_lines, planner_commands};
pub use config::OrchestrationConfig;
pub use dispatch::{Dispatch, DispatchKind, DispatchStatus, GateRun};
pub use event::{Event, apply_event};
pub use failure::{Failure, clip};
pub use gate::{
    AcceptanceSpec, Criterion, CriterionJudge, CriterionResult, GateSpec, SpecVerifier,
};
pub use lumen_core::pricing::usd;
pub use message::{Message, MessageKind};
pub use permission::{Decider, PermissionRequest, PermissionStatus};
pub use result::{Combined, MAX_RESULT_FILES, TaskResult};
pub use run::{RUN_FORMAT, Run, RunMeta, RunState};
pub use task::{BUDGET_REACHED, Blocked, Plan, Task, TaskSpec, TaskState, task_name};
pub use usage::{SessionRef, Spend, Usage};
