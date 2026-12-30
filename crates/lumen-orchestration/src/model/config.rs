//! Orchestration settings.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::{AgentConfig, AgentKind, AgentRole, MAX_RETRIES, MAX_TEXT_CHARS, truncate};

/// Settings for orchestration, persisted at `<data>/orchestration/config.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OrchestrationConfig {
    /// Active tasks allowed at once.
    pub max_concurrent: u32,
    /// Agents running at once on this computer, over all runs.
    pub max_agents: u32,
    /// What a run may cost, in millionths of a dollar at API list price; 0 is no limit.
    pub budget_microusd: u64,
    /// Retries after the first failed attempt.
    pub max_retries: u32,
    /// Per-task worker timeout in seconds, 0 means no timeout.
    pub timeout_secs: u64,
    /// The instructions the coordinator's prompt starts with.
    pub coordinator_prompt: String,
    /// Extra instructions for every worker.
    pub worker_prompt: String,
    /// Extra instructions for every reviewer.
    pub reviewer_prompt: String,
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
            max_agents: 4,
            budget_microusd: 0,
            max_retries: 1,
            timeout_secs: 1_800,
            coordinator_prompt: "Break the goal into small, independent tasks. Return one JSON object: {\"tasks\":[{\"id\":\"t1\",\"title\":\"short title\",\"prompt\":\"what the worker must do\",\"deps\":[],\"gate\":\"tests|review|none\"}]} with acyclic dependencies.".to_owned(),
            worker_prompt: String::new(),
            reviewer_prompt: String::new(),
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

/// Memory with which only two agents run at once by default.
const SMALL_MACHINE: u64 = 8 << 30;

/// The computer's memory; `None` where it cannot be asked.
fn installed_memory() -> Option<u64> {
    static MEMORY: OnceLock<Option<u64>> = OnceLock::new();
    *MEMORY.get_or_init(|| {
        if let Ok(info) = std::fs::read_to_string("/proc/meminfo") {
            let line = info.lines().find(|line| line.starts_with("MemTotal:"))?;
            let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
            return Some(kib.saturating_mul(1024));
        }
        if !cfg!(target_os = "macos") {
            return None;
        }
        let out = lumen_common::proc::command("/usr/sbin/sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()?;
        String::from_utf8(out.stdout).ok()?.trim().parse().ok()
    })
}

impl OrchestrationConfig {
    /// What a computer without settings gets: agents through the provider backends, and no
    /// more of them than its memory carries. Runs made before keep what they recorded.
    #[must_use]
    pub fn fresh() -> Self {
        Self::fresh_for(installed_memory())
    }

    /// [`Self::fresh`] for a computer with `memory` bytes; `None` where that is not known.
    fn fresh_for(memory: Option<u64>) -> Self {
        let small = memory.is_some_and(|bytes| bytes <= SMALL_MACHINE);
        Self {
            worker_kind: AgentKind::Provider,
            reviewer_kind: AgentKind::Provider,
            max_agents: if small { 2 } else { 4 },
            ..Self::default()
        }
    }

    /// Whether there is a coordinator prompt of the person's own that workers and reviewers
    /// were once given and no longer are, with nothing set for them in its place.
    #[must_use]
    pub fn coordinator_prompt_went_elsewhere(&self) -> bool {
        self.coordinator_prompt != Self::default().coordinator_prompt
            && self.worker_prompt.is_empty()
            && self.reviewer_prompt.is_empty()
    }

    /// Clamp numeric fields to their supported ranges.
    pub fn sanitize(&mut self) {
        self.max_concurrent = self.max_concurrent.clamp(1, 16);
        self.max_agents = self.max_agents.clamp(1, 32);
        self.max_retries = self.max_retries.min(MAX_RETRIES);
        self.timeout_secs = self.timeout_secs.min(86_400);
        self.ask_wait_secs = self.ask_wait_secs.min(86_400);
        self.max_worker_depth = self.max_worker_depth.clamp(1, 8);
        for prompt in [
            &mut self.coordinator_prompt,
            &mut self.worker_prompt,
            &mut self.reviewer_prompt,
        ] {
            *prompt = truncate(prompt, MAX_TEXT_CHARS);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_computer_runs_two_agents_at_once_by_default() {
        let agents = |memory| OrchestrationConfig::fresh_for(memory).max_agents;
        assert_eq!(agents(Some(SMALL_MACHINE)), 2);
        assert_eq!(agents(Some(SMALL_MACHINE + 1)), 4);
        assert_eq!(agents(None), 4);
    }

    #[test]
    fn a_changed_coordinator_prompt_with_nothing_in_its_place_is_worth_saying() {
        let mut config = OrchestrationConfig::default();
        assert!(!config.coordinator_prompt_went_elsewhere());
        config.coordinator_prompt = "Always write tests.".to_owned();
        assert!(config.coordinator_prompt_went_elsewhere());
        config.worker_prompt = "Always write tests.".to_owned();
        assert!(!config.coordinator_prompt_went_elsewhere());
    }
}
