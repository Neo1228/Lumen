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
        prompt: "Pass this task to another agent with `lumen orchestrate`. Tell it what we want, what is done and what is left. Confirm that it accepted, then end your turn.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "worktree-handoff",
        title: "settings.orchestration_ex_worktree",
        summary: "settings.orchestration_ex_worktree_desc",
        prompt: "An agent already works in the worktree `search-index`. Give it the rest of this task with `lumen orchestrate`, naming the files and how to tell that it is finished. End your turn once it accepted.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "child-sequence",
        title: "settings.orchestration_ex_sequence",
        summary: "settings.orchestration_ex_sequence_desc",
        prompt: "Move the upload queue to the new storage API step by step with `lumen orchestrate`: first the design, then the migration, last the removal of the old code. One agent per step; begin a step only when the one before it passed its checks.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "child-parallel",
        title: "settings.orchestration_ex_parallel",
        summary: "settings.orchestration_ex_parallel_desc",
        prompt: "Find out why exports are slow. With `lumen orchestrate`, let one agent profile the query, one the file writer and one the progress updates, all at once. Compare what they found.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "child-worktrees",
        title: "settings.orchestration_ex_split",
        summary: "settings.orchestration_ex_split_desc",
        prompt: "Add CSV import with `lumen orchestrate`. Use a worktree and a pull request for each part: the parser, the import dialog, the error report. Keep every pull request small enough to review in one sitting.", // i18n-ignore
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
