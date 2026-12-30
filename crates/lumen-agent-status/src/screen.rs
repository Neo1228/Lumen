//! Screen rules: whether the bottom of a terminal shows an agent's dialog that
//! waits for an answer. A fallback for agents whose hooks do not say so; it can
//! only ever report "waiting", never working or done.

/// Non-empty lines from the bottom that may hold the question of a dialog.
const DIALOG_LINES: usize = 20;
/// The key hints close a dialog. Requiring them this low keeps a dialog that is
/// only quoted in the conversation, above the input box, from matching.
const FOOTER_LINES: usize = 3;

struct Rule {
    agent: &'static str,
    /// One of these is in the footer.
    footer: &'static [&'static str],
    /// And one of these is in the dialog; empty when the footer says enough.
    dialog: &'static [&'static str],
}

const RULES: &[Rule] = &[
    Rule {
        agent: "claude",
        footer: &["esc to cancel", "differently (esc)"],
        dialog: &["do you want to ", "enter to select", "enter to confirm"],
    },
    Rule {
        agent: "codex",
        footer: &[
            "press enter to confirm or esc to cancel",
            "enter to submit answer",
            "enter to submit all",
        ],
        dialog: &[],
    },
    Rule {
        agent: "gemini",
        footer: &["(esc)", "waiting for user confirmation"],
        dialog: &[
            "apply this change?",
            "allow execution",
            "do you want to proceed?",
        ],
    },
    Rule {
        agent: "qwen",
        footer: &["(esc)", "waiting for user confirmation"],
        dialog: &[
            "apply this change?",
            "allow execution",
            "do you want to proceed?",
        ],
    },
    Rule {
        agent: "opencode",
        footer: &["enter confirm", "enter submit", "enter toggle"],
        dialog: &["permission required", "esc dismiss"],
    },
    Rule {
        agent: "cursor",
        footer: &["(y)", "(esc or n)", "keep (n)"],
        dialog: &[
            "run this command?",
            "write to this file?",
            "waiting for approval",
        ],
    },
    Rule {
        agent: "amp",
        footer: &["deny with feedback", "allow all for", "allow file for"],
        dialog: &[
            "waiting for approval",
            "run this command?",
            "allow editing file:",
            "allow creating file:",
            "confirm tool call",
        ],
    },
    Rule {
        agent: "droid",
        footer: &["esc to cancel"],
        dialog: &["> yes, allow"],
    },
];

/// Whether `screen` (the live terminal rows) shows `agent` waiting for an answer.
#[must_use]
pub fn screen_awaits_answer(agent: &str, screen: &str) -> bool {
    let Some(rule) = RULES.iter().find(|rule| rule.agent == agent) else {
        return false;
    };
    let lines: Vec<String> = screen
        .lines()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .take(DIALOG_LINES)
        .map(str::to_lowercase)
        .collect();
    let holds = |lines: &[String], needles: &[&str]| {
        lines
            .iter()
            .any(|line| needles.iter().any(|needle| line.contains(needle)))
    };
    holds(&lines[..lines.len().min(FOOTER_LINES)], rule.footer)
        && (rule.dialog.is_empty() || holds(&lines, rule.dialog))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIALOGS: &[(&str, &str)] = &[
        (
            "claude",
            include_str!("../tests/screens/claude-waiting.txt"),
        ),
        ("codex", include_str!("../tests/screens/codex-waiting.txt")),
        (
            "gemini",
            include_str!("../tests/screens/gemini-waiting.txt"),
        ),
        ("qwen", include_str!("../tests/screens/qwen-waiting.txt")),
        (
            "opencode",
            include_str!("../tests/screens/opencode-waiting.txt"),
        ),
        (
            "cursor",
            include_str!("../tests/screens/cursor-waiting.txt"),
        ),
        ("amp", include_str!("../tests/screens/amp-waiting.txt")),
        ("droid", include_str!("../tests/screens/droid-waiting.txt")),
    ];
    /// Ordinary output, including dialogs quoted above an idle input box.
    const ORDINARY: &str = include_str!("../tests/screens/ordinary.txt");

    #[test]
    fn each_agent_dialog_is_recognised_and_ordinary_output_never_is() {
        assert_eq!(DIALOGS.len(), RULES.len());
        for (agent, screen) in DIALOGS {
            assert!(screen_awaits_answer(agent, screen), "{agent} dialog missed");
            assert!(
                !screen_awaits_answer(agent, ORDINARY),
                "{agent} false alarm"
            );
            let answered = format!("{screen}\nran it\nall done\n> \n? for shortcuts\nready");
            assert!(
                !screen_awaits_answer(agent, &answered),
                "{agent} stale dialog"
            );
        }
        assert!(!screen_awaits_answer("unknown", DIALOGS[0].1));
    }
}
