//! Multi-agent orchestration for Lumen: a coordinator decomposes a goal into a task graph with
//! dependencies, the runtime dispatches each task to an agent CLI in its own git worktree,
//! collects results and mailbox messages through a JSONL store and loopback API, evaluates gates
//! (tests and review), retries failed attempts with timeouts, and recovers after a restart by
//! replaying the store. See the crate layout in `docs/architecture/crates.md`.

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations)]
#![warn(
    clippy::too_many_lines,
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

pub mod actor;
pub mod agent;
mod check;
pub mod decompose;
pub mod error;
pub mod graph;
pub mod ledger;
pub mod mcp;
pub mod model;
mod provider;
pub mod quit;
pub mod runtime;
pub mod server;
pub mod store;

pub use decompose::{PLANNING_CANCELLED, decompose_with_agent, load_plan_file, parse_plan};
pub use error::OrchestrationError;
pub use graph::{Outcome, validate_specs};
pub use model::{
    AcceptanceSpec, AgentConfig, AgentKind, AgentRole, Combined, Criterion, CriterionJudge,
    CriterionResult, Decider, Dispatch, DispatchKind, DispatchStatus, Event, GateSpec, Message,
    MessageKind, OrchestrationConfig, PermissionRequest, PermissionStatus, Plan, Run, RunMeta,
    RunState, SessionRef, SpecVerifier, Spend, Task, TaskSpec, TaskState, Usage, task_name,
};
pub use model::{CommandOrigin, command_lines, planner_commands};
pub use provider::{
    Approve, PERMISSION_WAIT, ProviderHost, ProviderTask, Verdict, set_provider_host,
};
pub use runtime::{
    Continuation, DispatchStep, Orchestrator, Outgoing, combined_preview, open_questions,
};
pub use server::{ServerHandle, start_server};
pub use store::{
    ApiEndpoint, PermissionWaiter, PersonWait, RunSummary, Store, fresh_id, now_secs, summarize,
};
