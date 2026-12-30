//! The agents orchestration can run and the starter prompts it offers.

use super::*;

/// Agent programs offered when cycling the default agent rows in Settings.
pub const ORCHESTRATION_AGENTS: &[&str] = &[
    "claude",
    "codex",
    "gemini",
    "opencode",
    "cursor-agent",
    "copilot",
    "droid",
    "aider",
    "goose",
    "amp",
];

/// One "How to use it" starter: id, title id, summary id and the prompt an agent receives.
#[derive(Clone, Copy, Debug)]
pub struct OrchestrationStarter {
    pub id: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub prompt: &'static str,
}

/// The "How to use it" cards of the Orchestration pane. Prompts are agent input, not UI text.
pub const ORCHESTRATION_STARTERS: [OrchestrationStarter; 5] = [
    OrchestrationStarter {
        id: "handoff",
        title: "settings.orchestration_ex_handoff",
        summary: "settings.orchestration_ex_handoff_desc",
        prompt: "Use `lumen orchestrate` to hand off this billing settings task to the idle Claude agent. Include the goal, current context, and next steps. Report delivery, then stop.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "worktree-handoff",
        title: "settings.orchestration_ex_worktree",
        summary: "settings.orchestration_ex_worktree_desc",
        prompt: "Use `lumen orchestrate` to hand off the cleanup to the agent in the settings-polish worktree. Send the goal, files, and expected result. Report delivery, then stop.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "child-sequence",
        title: "settings.orchestration_ex_sequence",
        summary: "settings.orchestration_ex_sequence_desc",
        prompt: "Use `lumen orchestrate` to run this auth refactor in phases: plan, backend, UI, then tests. Start each child agent after the previous phase is done.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "child-parallel",
        title: "settings.orchestration_ex_parallel",
        summary: "settings.orchestration_ex_parallel_desc",
        prompt: "Use `lumen orchestrate` to split this auth refactor across parallel child agents: API contract, backend call sites, UI flow, and test gaps.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "child-worktrees",
        title: "settings.orchestration_ex_split",
        summary: "settings.orchestration_ex_split_desc",
        prompt: "Use `lumen orchestrate` to split this onboarding update into smaller PRs, each in its own child worktree: setup state, settings UI, copy, and tests.", // i18n-ignore
    },
];

/// The agent configuration for `program`, using the preset arguments when known.
pub fn orchestration_agent_for(program: &str) -> AgentConfig {
    let args = ORCHESTRATION_AGENTS
        .contains(&program)
        .then(|| lumen_agents::spec(program))
        .flatten()
        .map_or(&[][..], |spec| spec.headless_args);
    AgentConfig {
        program: program.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
    }
}

/// Next preset agent program after `current` (`delta` steps, wrapping).
pub fn orchestration_next_agent(current: &str, delta: i32) -> &'static str {
    let count = ORCHESTRATION_AGENTS.len() as i32;
    let position = ORCHESTRATION_AGENTS
        .iter()
        .position(|known| *known == current)
        .map_or(0, |index| index as i32);
    let next = (position + delta).rem_euclid(count.max(1));
    ORCHESTRATION_AGENTS
        .get(next as usize)
        .copied()
        .map_or("claude", |program| program)
}
