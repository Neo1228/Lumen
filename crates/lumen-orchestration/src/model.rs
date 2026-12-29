//! Orchestration records: runs, tasks, gates, dispatches and messages.
//!
//! Everything here is plain serde data and is persisted line by line in the run's JSONL log, so a
//! restarted process rebuilds the same state by replaying the records.

use serde::{Deserialize, Serialize};

/// Longest task goal or prompt kept, in characters.
pub const MAX_TEXT_CHARS: usize = 8_000;
/// Most tasks one run may hold.
pub const MAX_TASKS: usize = 128;
/// Most attempts one task may make (1 initial + retries).
pub(crate) const MAX_RETRIES: u32 = 8;
/// Most acceptance criteria one spec gate may carry.
pub(crate) const MAX_CRITERIA: usize = 32;

/// Truncate `text` to `max` characters, marking the cut.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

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

/// A precondition that must pass after the worker reports success.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GateSpec {
    /// A command run in the task's worktree; exit code 0 passes. No shell is involved.
    Tests {
        #[serde(default)]
        command: Vec<String>,
    },
    /// A reviewer agent inspects the worktree and answers with an approval JSON object.
    Review {
        #[serde(default)]
        prompt: String,
    },
    /// Numbered acceptance criteria. It passes when every bound check passes and every other
    /// criterion is approved.
    Spec(AcceptanceSpec),
}

/// What a task has to achieve, and how that is judged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptanceSpec {
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub non_goals: Vec<String>,
    /// A criterion's number is its position, starting at 1.
    pub criteria: Vec<Criterion>,
    /// Who approves the criteria no command checks.
    #[serde(default)]
    pub verify: SpecVerifier,
}

impl AcceptanceSpec {
    /// The numbered criteria.
    pub fn numbered(&self) -> impl Iterator<Item = (u32, &Criterion)> {
        (1..).zip(&self.criteria)
    }

    /// Numbers of the criteria no command checks.
    pub fn unbound(&self) -> Vec<u32> {
        self.numbered()
            .filter(|(_, criterion)| criterion.check.is_empty())
            .map(|(number, _)| number)
            .collect()
    }
}

/// One acceptance criterion.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Criterion {
    pub text: String,
    /// The command that proves it, as an argument vector (no shell); empty needs an approval.
    #[serde(default, deserialize_with = "command_words")]
    pub check: Vec<String>,
}

/// A command given as one line split at spaces, or as its argument vector.
fn command_words<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Command {
        Line(String),
        Words(Vec<String>),
    }
    Ok(match Option::<Command>::deserialize(input)? {
        Some(Command::Line(line)) => line.split_whitespace().map(str::to_owned).collect(),
        Some(Command::Words(words)) => words,
        None => Vec::new(),
    })
}

/// Who approves the criteria of a spec gate that no command checks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecVerifier {
    /// A person answers (`lumen orchestrate gate`, or Approve and Reject in the app).
    #[default]
    Person,
    /// The reviewer agent, started afresh; a person may still answer first.
    Session,
}

/// What judged one criterion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CriterionJudge {
    Check,
    Person,
    Session,
}

impl CriterionJudge {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Person => "person",
            Self::Session => "session",
        }
    }
}

/// The recorded judgement of one criterion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CriterionResult {
    pub number: u32,
    pub passed: bool,
    pub by: CriterionJudge,
    /// What the check printed, or the note of whoever judged.
    #[serde(default)]
    pub detail: String,
    pub at: u64,
}

impl GateSpec {
    /// `tests` with the default `cargo test` command.
    pub fn default_tests() -> Self {
        Self::Tests {
            command: vec!["cargo".into(), "test".into()],
        }
    }

    /// `review` with an empty extra prompt.
    pub fn default_review() -> Self {
        Self::Review {
            prompt: String::new(),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Tests { .. } => "tests",
            Self::Review { .. } => "review",
            Self::Spec(_) => "spec",
        }
    }
}

/// How one agent CLI is invoked: `program args... <prompt>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentConfig {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl AgentConfig {
    pub fn new(program: impl Into<String>, args: &[&str]) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.program.trim().is_empty()
    }
}

/// How a role's agent is run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", from = "String")]
pub enum AgentKind {
    /// `program args... <prompt>`, started directly. Nothing screens what it does.
    #[default]
    Command,
    /// A turn of the provider `program` names, through Lumen's own safety checks: administrator
    /// policy, gates, approvals, usage and the evidence ledger.
    Provider,
}

impl From<String> for AgentKind {
    /// A kind a newer Lumen wrote reads as the gated one, never as an ungated command.
    fn from(kind: String) -> Self {
        if kind == "command" {
            Self::Command
        } else {
            Self::Provider
        }
    }
}

impl AgentKind {
    /// What settings and command output call this kind.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Command => "command: ungated",
            Self::Provider => "provider: gated",
        }
    }
}

/// Roles that pick an agent CLI from settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentRole {
    Coordinator,
    Worker,
    Reviewer,
}

impl AgentRole {
    pub const ALL: [Self; 3] = [Self::Coordinator, Self::Worker, Self::Reviewer];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Coordinator => "coordinator",
            Self::Worker => "worker",
            Self::Reviewer => "reviewer",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Coordinator => "Coordinator agent",
            Self::Worker => "Worker agent",
            Self::Reviewer => "Reviewer agent",
        }
    }
}

/// Settings for orchestration, persisted at `<data>/orchestration/config.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OrchestrationConfig {
    /// Active tasks allowed at once.
    pub max_concurrent: u32,
    /// Retries after the first failed attempt.
    pub max_retries: u32,
    /// Per-task worker timeout in seconds, 0 means no timeout.
    pub timeout_secs: u64,
    /// Extra instructions prepended to every coordinator and worker prompt.
    pub coordinator_prompt: String,
    pub coordinator_agent: AgentConfig,
    pub worker_agent: AgentConfig,
    pub reviewer_agent: AgentConfig,
    /// How the worker agent runs; `command` unless opted in.
    pub worker_kind: AgentKind,
    /// How the reviewer agent runs; `command` unless opted in.
    pub reviewer_kind: AgentKind,
    /// Add a tests gate to tasks decomposed by the coordinator unless the plan sets gates.
    pub default_tests_gate: bool,
    /// Command for the default tests gate.
    pub test_command: Vec<String>,
    /// Add a reviewer gate after tests pass.
    pub default_review_gate: bool,
    /// Release the task's worktree after it passes.
    pub worker_auto_release: bool,
    /// Maximum nested worker depth (coordinator is depth 0; workers cannot exceed this).
    pub max_worker_depth: u32,
    /// Let a coordinator answer worker permission requests (with a reason). Off: only the user
    /// can answer them.
    pub coordinator_approvals: bool,
}

impl Default for OrchestrationConfig {
    fn default() -> Self {
        Self {
            max_concurrent: 3,
            max_retries: 1,
            timeout_secs: 1_800,
            coordinator_prompt: "Break the goal into small, independent tasks. Return one JSON object: {\"tasks\":[{\"id\":\"t1\",\"title\":\"short title\",\"prompt\":\"what the worker must do\",\"deps\":[],\"gate\":\"tests|review|none\"}]} with acyclic dependencies.".to_owned(),
            coordinator_agent: AgentConfig::new("claude", &["-p"]),
            worker_agent: AgentConfig::new("claude", &["-p"]),
            reviewer_agent: AgentConfig::new("claude", &["-p"]),
            worker_kind: AgentKind::Command,
            reviewer_kind: AgentKind::Command,
            default_tests_gate: false,
            test_command: vec!["cargo".into(), "test".into()],
            default_review_gate: false,
            worker_auto_release: true,
            max_worker_depth: 4,
            coordinator_approvals: false,
        }
    }
}

impl OrchestrationConfig {
    /// Clamp numeric fields to their supported ranges.
    pub fn sanitize(&mut self) {
        self.max_concurrent = self.max_concurrent.clamp(1, 16);
        self.max_retries = self.max_retries.min(MAX_RETRIES);
        self.timeout_secs = self.timeout_secs.min(86_400);
        self.max_worker_depth = self.max_worker_depth.clamp(1, 8);
        self.coordinator_prompt = truncate(&self.coordinator_prompt, MAX_TEXT_CHARS);
        if self.test_command.is_empty() {
            self.test_command = vec!["cargo".into(), "test".into()];
        }
    }

    /// The configured agent for `role`.
    pub fn agent(&self, role: AgentRole) -> &AgentConfig {
        match role {
            AgentRole::Coordinator => &self.coordinator_agent,
            AgentRole::Worker => &self.worker_agent,
            AgentRole::Reviewer => &self.reviewer_agent,
        }
    }
}

/// One dispatch attempt of a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispatchStatus {
    Running,
    Exited,
    Done,
    Failed,
    Timeout,
    Interrupted,
    Cancelled,
}

/// What kind of agent a dispatch runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispatchKind {
    Worker,
    Reviewer,
}

/// One agent launch for a task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dispatch {
    pub id: String,
    pub task_id: String,
    pub kind: DispatchKind,
    pub agent: String,
    pub worktree: String,
    pub attempt: u32,
    pub status: DispatchStatus,
    pub started_at: u64,
    #[serde(default)]
    pub finished_at: Option<u64>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub result: Option<String>,
}

/// One node of the task graph.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

    /// The task waits for a person alone: no process works on it, so it takes no slot, cannot
    /// time out and survives a restart as it is.
    pub fn waits_for_person(&self) -> bool {
        self.state == TaskState::Review
            && self.current_spec().is_some()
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

/// Run lifecycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    #[default]
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl RunState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Message kinds carried by the local mailbox.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    #[default]
    Status,
    Dispatch,
    WorkerDone,
    Handoff,
    Question,
    Answer,
    Review,
    Gate,
    Note,
}

impl MessageKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dispatch" => Self::Dispatch,
            "worker_done" | "done" => Self::WorkerDone,
            "handoff" => Self::Handoff,
            "question" => Self::Question,
            "answer" => Self::Answer,
            "review" => Self::Review,
            "gate" => Self::Gate,
            "note" => Self::Note,
            _ => Self::Status,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Dispatch => "dispatch",
            Self::WorkerDone => "worker_done",
            Self::Handoff => "handoff",
            Self::Question => "question",
            Self::Answer => "answer",
            Self::Review => "review",
            Self::Gate => "gate",
            Self::Note => "note",
        }
    }
}

/// One mailbox message between two agents of a run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub run_id: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub kind: MessageKind,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub task_id: Option<String>,
    pub created_at: u64,
    #[serde(default)]
    pub read: bool,
    /// False when the message is held because the recipient is terminal or unavailable.
    #[serde(default = "default_true")]
    pub delivered: bool,
    /// True when delivery was held rather than handed to an active recipient.
    #[serde(default)]
    pub held: bool,
}

fn default_true() -> bool {
    true
}

/// Who answered a permission request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", from = "String")]
pub enum Decider {
    User,
    Coordinator,
    /// Nobody: the request's time ran out and it was denied.
    Timeout,
    /// Written by a newer Lumen; what was decided still stands.
    Other,
}

impl From<String> for Decider {
    fn from(label: String) -> Self {
        match label.as_str() {
            "user" => Self::User,
            "coordinator" => Self::Coordinator,
            "timeout" => Self::Timeout,
            _ => Self::Other,
        }
    }
}

/// How a decider is written to the run log. An earlier Lumen knows only `user` and
/// `coordinator`, and would drop the whole line (or the snapshot of the whole run) for any
/// other word. A time-out is therefore written as `coordinator`, which no person is, with
/// `timed_out` beside it.
fn wire_decider(by: Decider) -> (Decider, bool) {
    match by {
        Decider::Timeout => (Decider::Coordinator, true),
        other => (other, false),
    }
}

fn read_decider(by: Decider, timed_out: bool) -> Decider {
    if timed_out { Decider::Timeout } else { by }
}

/// The `by` field of a [`Event::PermissionDecided`] record.
mod event_decider {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Decider;

    #[derive(Serialize, Deserialize)]
    struct Wire {
        by: Decider,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        timed_out: bool,
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde `with` modules require a reference"
    )]
    pub(super) fn serialize<S: Serializer>(by: &Decider, out: S) -> Result<S::Ok, S::Error> {
        let (by, timed_out) = super::wire_decider(*by);
        Wire { by, timed_out }.serialize(out)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Decider, D::Error> {
        let wire = Wire::deserialize(input)?;
        Ok(super::read_decider(wire.by, wire.timed_out))
    }
}

/// The `decided_by` field of a [`PermissionRequest`].
mod request_decider {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Decider;

    #[derive(Serialize, Deserialize)]
    struct Wire {
        #[serde(default)]
        decided_by: Option<Decider>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        timed_out: bool,
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde `with` modules require a reference"
    )]
    pub(super) fn serialize<S: Serializer>(
        by: &Option<Decider>,
        out: S,
    ) -> Result<S::Ok, S::Error> {
        let (decided_by, timed_out) = by.map_or((None, false), |by| {
            let (by, timed_out) = super::wire_decider(by);
            (Some(by), timed_out)
        });
        Wire {
            decided_by,
            timed_out,
        }
        .serialize(out)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        input: D,
    ) -> Result<Option<Decider>, D::Error> {
        let wire = Wire::deserialize(input)?;
        Ok(wire
            .decided_by
            .map(|by| super::read_decider(by, wire.timed_out)))
    }
}

impl Decider {
    pub const fn label(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Coordinator => "coordinator",
            Self::Timeout => "timeout",
            Self::Other => "other",
        }
    }
}

/// Where a permission request stands. The first answer wins; later answers are rejected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionStatus {
    #[default]
    Pending,
    Allowed,
    Denied,
}

impl PermissionStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Allowed => "allowed",
            Self::Denied => "denied",
        }
    }
}

/// A worker asking to do something its sandbox does not allow by default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub id: String,
    pub run_id: String,
    /// Task whose worker asked.
    pub task_id: String,
    /// What the worker wants to do (a command, path or tool name).
    pub action: String,
    /// Why the worker needs it.
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub status: PermissionStatus,
    #[serde(flatten, with = "request_decider")]
    pub decided_by: Option<Decider>,
    /// The deciding party's reason; required from a coordinator.
    #[serde(default)]
    pub decision_reason: String,
    pub created_at: u64,
    #[serde(default)]
    pub decided_at: Option<u64>,
}

/// Run metadata stored in the first log record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMeta {
    pub id: String,
    pub goal: String,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub base_branch: Option<String>,
    #[serde(default)]
    pub workspace: String,
    pub created_at: u64,
    #[serde(default)]
    pub depth: u32,
    #[serde(default)]
    pub config: OrchestrationConfig,
}

/// Rebuilt run state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub meta: RunMeta,
    #[serde(default)]
    pub state: RunState,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub messages: Vec<Message>,
    /// Broadcast read state per recipient mailbox (direct messages use `Message::read`).
    #[serde(default)]
    pub mailbox_reads: std::collections::BTreeMap<String, Vec<String>>,
    /// Worker permission requests, oldest first.
    #[serde(default)]
    pub permissions: Vec<PermissionRequest>,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub cancelled: bool,
}

impl Run {
    pub fn new(meta: RunMeta) -> Self {
        Self {
            updated_at: meta.created_at,
            meta,
            state: RunState::Running,
            tasks: Vec::new(),
            messages: Vec::new(),
            mailbox_reads: std::collections::BTreeMap::new(),
            permissions: Vec::new(),
            cancelled: false,
        }
    }

    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub fn task_mut(&mut self, id: &str) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|task| task.id == id)
    }

    /// Short id used in branch and worktree names. It hashes the whole id: the last part of an id
    /// is a per-process counter, so every first run would otherwise get the same branch.
    pub fn short_id(&self) -> String {
        let mut short = lumen_common::hash::sha256_hex(self.meta.id.as_bytes());
        short.truncate(8);
        short
    }

    /// Next message id for this run.
    pub(crate) fn next_message_id(&self) -> String {
        format!("m{}", self.messages.len() + 1)
    }
}

/// One line of a run's JSONL log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    RunCreated {
        meta: RunMeta,
    },
    TaskAdded {
        task: Task,
    },
    TaskUpdated {
        task: Task,
    },
    MessageAdded {
        message: Message,
    },
    MessagesRead {
        ids: Vec<String>,
    },
    MessagesReadBy {
        agent: String,
        ids: Vec<String>,
    },
    RunUpdated {
        state: RunState,
        cancelled: bool,
        at: u64,
    },
    Recovery {
        at: u64,
        requeued: Vec<String>,
    },
    PermissionRequested {
        request: PermissionRequest,
    },
    PermissionDecided {
        id: String,
        allowed: bool,
        #[serde(flatten, with = "event_decider")]
        by: Decider,
        #[serde(default)]
        reason: String,
        at: u64,
    },
    /// The whole run at the time the log was compacted; follows its `RunCreated` record.
    Snapshot {
        run: Box<Run>,
    },
}

/// Apply one log record to the in-memory run. Unknown or stale records are ignored.
pub fn apply_event(run: &mut Run, event: Event) {
    match event {
        Event::Snapshot { run: snapshot } => *run = *snapshot,
        Event::RunCreated { meta } => {
            let created = meta.created_at;
            *run = Run::new(meta);
            run.updated_at = created;
        }
        Event::TaskAdded { task } => {
            if !run.tasks.iter().any(|known| known.id == task.id) {
                run.tasks.push(task);
            }
        }
        Event::TaskUpdated { task } => {
            if let Some(slot) = run.tasks.iter_mut().find(|known| known.id == task.id) {
                *slot = task;
            }
        }
        Event::MessageAdded { message } => {
            if !run.messages.iter().any(|known| known.id == message.id) {
                run.messages.push(message);
            }
        }
        Event::MessagesRead { ids } => {
            for message in &mut run.messages {
                if ids.iter().any(|id| id == &message.id) {
                    message.read = true;
                }
            }
        }
        Event::MessagesReadBy { agent, ids } => {
            let reads = run.mailbox_reads.entry(agent).or_default();
            for id in ids {
                if !reads.contains(&id) {
                    reads.push(id);
                }
            }
        }
        Event::RunUpdated {
            state,
            cancelled,
            at,
        } => {
            run.state = state;
            run.cancelled = cancelled;
            run.updated_at = at;
        }
        Event::Recovery { at, .. } => {
            run.updated_at = at;
        }
        Event::PermissionRequested { request } => {
            if !run.permissions.iter().any(|known| known.id == request.id) {
                run.updated_at = request.created_at;
                run.permissions.push(request);
            }
        }
        Event::PermissionDecided {
            id,
            allowed,
            by,
            reason,
            at,
        } => {
            // First answer counts: a decided request never changes again.
            if let Some(request) = run
                .permissions
                .iter_mut()
                .find(|known| known.id == id && known.status == PermissionStatus::Pending)
            {
                request.status = if allowed {
                    PermissionStatus::Allowed
                } else {
                    PermissionStatus::Denied
                };
                request.decided_by = Some(by);
                request.decision_reason = reason;
                request.decided_at = Some(at);
                run.updated_at = at;
            }
        }
    }
}
