//! One node of the task graph, and the plan that proposes nodes.

use serde::{Deserialize, Serialize};

use super::{
    AcceptanceSpec, CriterionResult, Dispatch, DispatchStatus, GateRun, GateSpec, SpecVerifier,
    TaskResult,
};

/// What a task is doing right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    #[default]
    Pending,
    Ready,
    Running,
    Verifying,
    Review,
    Passed,
    Failed,
    Cancelled,
}

impl TaskState {
    /// Terminal states never change again.
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Passed | Self::Failed | Self::Cancelled)
    }

    /// Active states occupy a concurrency slot.
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Verifying | Self::Review)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Ready => "ready",
            Self::Running => "running",
            Self::Verifying => "verifying",
            Self::Review => "review",
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// Why a task waits, and until when if that is known. Without a time it waits for a person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
    /// Every task of the same agent program waits too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub program_wide: bool,
}

/// Said on a task the budget holds.
pub const BUDGET_REACHED: &str = "the budget is reached: add to it for the run to go on";

/// The name of a task's branch and folder: its id made safe for both, and a short hash of the
/// exact id, so that ids which clean to the same text or differ only in case stay apart.
#[must_use]
pub fn task_name(id: &str) -> String {
    let clean: String = id
        .chars()
        .take(48)
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let mut hash = lumen_common::hash::sha256_hex(id.as_bytes());
    hash.truncate(8);
    format!("{clean}-{hash}")
}

/// One node of the task graph.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub prompt: String,
    #[serde(default)]
    pub deps: Vec<String>,
    /// Program override; empty uses the configured worker agent.
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub gates: Vec<GateSpec>,
    /// Who wrote the gate commands; see [`super::CommandOrigin`].
    #[serde(default, skip_serializing_if = "super::CommandOrigin::is_person")]
    pub command_origin: super::CommandOrigin,
    #[serde(default)]
    pub gate_index: u32,
    #[serde(default = "default_task_retries")]
    pub max_retries: u32,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub state: TaskState,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub worktree: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub gate_output: Option<String>,
    /// Judgements of the latest spec gate, by criterion number.
    #[serde(default)]
    pub criteria: Vec<CriterionResult>,
    #[serde(default)]
    pub dispatches: Vec<Dispatch>,
    /// Insertion order, so scheduling is deterministic.
    #[serde(default)]
    pub order: u64,
    /// Put back by a retry: until it ends again, an older failure or cancellation does not
    /// close the run.
    #[serde(default)]
    pub retried: bool,
    /// The gate command running now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate_run: Option<GateRun>,
    /// What keeps the task from being dispatched that no retry changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Blocked>,
    /// What the last failed attempt is remembered by, for the next one's prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<String>,
    /// No process starts for the task before this time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_before: Option<u64>,
    /// Infrastructure failures in a row.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub infra_failures: u32,
    /// Processes of the task that ended without a result.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub interruptions: u32,
    /// Its gate failed and then passed on the same commit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flaky: bool,
    /// The commit the task's worktree started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_commit: Option<String>,
    /// What the latest work of the task came to in git.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<TaskResult>,
    /// Files in which the results this task builds on conflict.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
    /// A person asked for the task's agent to resolve those conflicts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resolve_conflicts: bool,
    /// Times the task was started again for mail that arrived while it ran.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mail_relaunches: u32,
    /// Times an agent of the task was stopped at its share of the budget.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cap_stops: u32,
}

fn default_task_retries() -> u32 {
    1
}

fn default_timeout() -> u64 {
    1_800
}

impl Task {
    /// Latest dispatch, if any.
    pub fn last_dispatch(&self) -> Option<&Dispatch> {
        self.dispatches.last()
    }

    /// The spec of the gate the task is at, when that gate is one.
    pub fn current_spec(&self) -> Option<&AcceptanceSpec> {
        match self.gates.get(self.gate_index as usize) {
            Some(GateSpec::Spec(spec)) => Some(spec),
            _ => None,
        }
    }

    /// Whether the run's budget holds the task, before or after an agent was started for it.
    #[must_use]
    pub fn waits_for_budget(&self) -> bool {
        self.error.as_deref() == Some(BUDGET_REACHED)
            || self
                .blocked
                .as_ref()
                .is_some_and(|blocked| blocked.reason == BUDGET_REACHED)
    }

    /// The task waits for a person alone: no process works on it, so it takes no slot, cannot
    /// time out and survives a restart as it is.
    pub fn waits_for_person(&self) -> bool {
        self.state == TaskState::Review
            && self
                .current_spec()
                .is_some_and(|spec| spec.verify == SpecVerifier::Person)
            && self.active_dispatch().is_none()
    }

    /// The latest judgement of criterion `number`.
    pub fn judgement(&self, number: u32) -> Option<&CriterionResult> {
        self.criteria.iter().find(|result| result.number == number)
    }

    /// Latest running dispatch, if any.
    pub(crate) fn active_dispatch(&self) -> Option<&Dispatch> {
        self.dispatches
            .iter()
            .rev()
            .find(|dispatch| dispatch.status == DispatchStatus::Running)
    }

    /// Mutable latest running dispatch, if any.
    pub(crate) fn active_dispatch_mut(&mut self) -> Option<&mut Dispatch> {
        self.dispatches
            .iter_mut()
            .rev()
            .find(|dispatch| dispatch.status == DispatchStatus::Running)
    }
}

/// A task before it is added to a run (coordinator output or a manual plan).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSpec {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub deps: Vec<String>,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub gates: Vec<GateSpec>,
    #[serde(default)]
    pub max_retries: Option<u32>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

/// What a coordinator returns for a goal.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    #[serde(default)]
    pub tasks: Vec<TaskSpec>,
}
