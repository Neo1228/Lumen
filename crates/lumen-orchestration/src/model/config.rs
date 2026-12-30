//! Orchestration settings.

use serde::{Deserialize, Serialize};

use super::{AgentConfig, AgentKind, AgentRole, MAX_RETRIES, MAX_TEXT_CHARS, truncate};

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
    /// Run a failed tests gate once more on the same work; a pass then marks the task flaky.
    pub gate_rerun: bool,
    /// How long an agent waits for a permission answer before its process is ended to free its
    /// slot; the answer starts a new one. 0 waits on.
    pub ask_wait_secs: u64,
    /// Let someone at a terminal approve gates, permissions and folder reviews while the app
    /// is closed. A terminal does not prove a person.
    pub terminal_approvals: bool,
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
            gate_rerun: true,
            ask_wait_secs: 600,
            terminal_approvals: true,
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
        self.ask_wait_secs = self.ask_wait_secs.min(86_400);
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
