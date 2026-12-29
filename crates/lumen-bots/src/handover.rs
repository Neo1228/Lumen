//! Hand a workspace to a bot: suggested names for a new bot, the one-line question when the owner
//! gave no goal, and the prompt that opens the bot's takeover turn.

use crate::model::NAME_MAX;

/// Longest goal kept in the takeover prompt, in characters.
pub(crate) const GOAL_MAX: usize = 4_000;
/// Branch prefixes that name the kind of change, not what the work is.
const BRANCH_KINDS: &[&str] = &[
    "fix", "feat", "feature", "chore", "refactor", "docs", "test", "perf", "build", "ci", "wip",
    "hotfix", "bugfix",
];

fn words(value: &str) -> Vec<&str> {
    value
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(value)
        .split(['-', '_', ' ', '.'])
        .filter(|word| !word.is_empty())
        .collect()
}

fn title_word(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn clip(text: &str, max: usize) -> String {
    text.chars()
        .filter(|ch| !ch.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// A bot name suggested from a workspace or branch name: `fix-relay-reconnect` -> `Relay Reconnect`.
#[must_use]
pub fn suggested_bot_name(workspace_name: &str) -> String {
    let all = words(workspace_name);
    let start = usize::from(
        all.len() > 1
            && all.first().is_some_and(|word| {
                BRANCH_KINDS
                    .iter()
                    .any(|kind| kind.eq_ignore_ascii_case(word))
            }),
    );
    let name = all[start..]
        .iter()
        .map(|word| title_word(word))
        .collect::<Vec<_>>()
        .join(" ");
    clip(&name, NAME_MAX)
}

/// The first task line from the workspace note, else the branch in words.
#[must_use]
pub fn suggested_purpose(comment: &str, branch: &str) -> String {
    if let Some(line) = comment.lines().map(str::trim).find(|line| !line.is_empty()) {
        return clip(line, 160);
    }
    let branch = branch.strip_prefix("refs/heads/").unwrap_or(branch);
    let words = suggested_bot_name(branch);
    if words.is_empty() {
        "Workspace takeover".to_owned()
    } else {
        words
    }
}

/// What the owner handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakeOver {
    /// Workspace or branch display name.
    pub workspace: String,
    /// Folder the workspace lives in (absolute where known).
    pub path: String,
    /// Agents already open in the workspace ("Codex", "Claude Code").
    pub agents: Vec<String>,
    /// What the owner wants done, in their words; empty asks the owner.
    pub goal: String,
}

/// The bot's one-line answer when no goal came with the workspace.
#[must_use]
pub(crate) fn ask_line(workspace: &str, agents: &[String]) -> String {
    let count = agents.len();
    let tail = if count == 0 {
        String::new()
    } else {
        format!(" ({count} {})", if count == 1 { "agent" } else { "agents" })
    };
    format!("I've taken over {workspace}{tail}. What should I do with it?")
}

/// The prompt that opens the bot's takeover turn.
#[must_use]
pub fn kickoff_prompt(takeover: &TakeOver) -> String {
    let workspace = clip(&takeover.workspace, 200);
    let workspace = if workspace.is_empty() {
        "the workspace".to_owned()
    } else {
        workspace
    };
    let mut lines = Vec::new();
    let path = takeover.path.trim();
    let where_at = if path.is_empty() {
        String::new()
    } else {
        format!(" at {path}")
    };
    lines.push(format!(
        "[Workspace taken over: {workspace}{where_at}.] The owner handed this workspace to you; it is now your working folder."
    ));
    if takeover.agents.is_empty() {
        lines.push("No agents are open in it.".to_owned());
    } else {
        lines.push(format!(
            "Its agents keep running and now report to you: {}.",
            takeover.agents.join(", ")
        ));
    }
    let goal = clip(&takeover.goal, GOAL_MAX);
    if goal.is_empty() {
        lines.push(format!(
            "The owner gave no goal yet. Do not run commands. Reply with exactly this line and nothing else, then wait: \"{}\"",
            ask_line(&workspace, &takeover.agents)
        ));
    } else {
        lines.push("Check where the workspace stands, tell the owner in a few lines, then start on the goal.".to_owned());
        lines.push(format!("Goal: {goal}"));
    }
    lines.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_drop_the_change_kind_and_capitalise_words() {
        assert_eq!(suggested_bot_name("fix-relay-reconnect"), "Relay Reconnect");
        assert_eq!(suggested_bot_name("feat/login-screen"), "Login Screen");
        assert_eq!(suggested_bot_name("release-notes"), "Release Notes");
        assert_eq!(suggested_bot_name("fix"), "Fix");
        assert_eq!(
            suggested_bot_name(&"x".repeat(80)).chars().count(),
            NAME_MAX
        );
    }

    #[test]
    fn purpose_prefers_the_note_then_the_branch() {
        assert_eq!(
            suggested_purpose("\n  finish the login flow\nmore", "feat/login"),
            "finish the login flow"
        );
        assert_eq!(
            suggested_purpose("", "refs/heads/fix-relay-start"),
            "Relay Start"
        );
        assert_eq!(suggested_purpose("", ""), "Workspace takeover");
    }

    #[test]
    fn takeover_prompt_asks_without_a_goal_and_works_with_one() {
        let base = TakeOver {
            workspace: "Relay".into(),
            path: "/work/relay".into(),
            agents: vec!["Codex".into()],
            goal: String::new(),
        };
        let ask = kickoff_prompt(&base);
        assert!(ask.contains("I've taken over Relay (1 agent). What should I do with it?"));
        assert!(ask.contains("/work/relay"));
        assert!(ask.contains("Codex"));
        let with_goal = kickoff_prompt(&TakeOver {
            goal: "Ship the release".into(),
            agents: Vec::new(),
            ..base
        });
        assert!(with_goal.contains("Goal: Ship the release"));
        assert!(with_goal.contains("No agents are open"));
        assert!(!with_goal.contains("What should I do with it?"));
    }
}
