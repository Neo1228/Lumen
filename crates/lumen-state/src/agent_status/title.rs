//! Terminal-title fallback classifier: Claude's `✳` idle glyph and braille / quarter-circle
//! spinners, Gemini's `✦ ⏲ ◇ ✋`, Grok's frames, and the agent-name gated keyword rules.

use super::model::AgentStatusState;

/// What a terminal title proves, without a hook or OSC report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleStatus {
    Working,
    Permission,
    Idle,
}

const GEMINI_WORKING: char = '\u{2726}';
const GEMINI_SILENT_WORKING: char = '\u{23f2}';
const GEMINI_IDLE: char = '\u{25c7}';
const GEMINI_PERMISSION: char = '\u{270b}';
const CLAUDE_IDLE: char = '\u{2733}';

/// Agent names that anchor the keyword rules. A title without one is ordinary shell output.
const AGENT_NAMES: &[&str] = &[
    "claude",
    "codex",
    "gemini",
    "opencode",
    "cursor agent",
    "copilot",
    "grok",
    "aider",
    "goose",
    "amp",
    "droid",
    "factory",
    "kimi",
    "kiro",
    "qoder",
    "qwen",
    "crush",
    "muse",
    "hermes",
    "antigravity",
    "opencode2",
    "kilo",
    "cline",
    "devin",
    "zcode",
];

fn contains_braille_spinner(title: &str) -> bool {
    title
        .chars()
        .any(|c| (0x2800..=0x28ff).contains(&(c as u32)))
}

fn contains_quarter_circle_spinner(title: &str) -> bool {
    title
        .chars()
        .any(|c| (0x25d0..=0x25d3).contains(&(c as u32)))
}

fn contains_spinner_glyph(title: &str) -> bool {
    contains_braille_spinner(title) || contains_quarter_circle_spinner(title)
}

/// Title segments split on the multiplexer / wrapper separators; a permission suffix must name
/// an agent in the same segment.
fn title_segments(title: &str) -> impl Iterator<Item = &str> {
    title.split(" | ")
}

fn has_agent_name(segment: &str) -> bool {
    let lower = segment.to_ascii_lowercase();
    AGENT_NAMES.iter().any(|name| lower.contains(name))
}

fn has_legacy_claude_family(segment: &str) -> bool {
    let lower = segment.to_ascii_lowercase();
    [
        "claude",
        "codex",
        "gemini",
        "opencode",
        "cursor",
        "copilot",
        "grok",
        "aider",
        "goose",
        "amp",
        "kimi",
        "kiro",
        "qoder",
        "qwen",
        "crush",
        "muse",
        "kilo",
        "cline",
        "devin",
        "zcode",
    ]
    .iter()
    .any(|name| lower.contains(name))
}

fn leading_gemini_glyph(title: &str) -> Option<TitleStatus> {
    let trimmed = title.trim_start();
    let glyph = trimmed.chars().next()?;
    if !matches!(
        glyph,
        GEMINI_PERMISSION | GEMINI_WORKING | GEMINI_SILENT_WORKING | GEMINI_IDLE
    ) {
        return None;
    }
    Some(match glyph {
        GEMINI_PERMISSION => TitleStatus::Permission,
        GEMINI_IDLE => TitleStatus::Idle,
        _ => TitleStatus::Working,
    })
}

fn grok_frame_status(title: &str) -> Option<TitleStatus> {
    let trimmed = title.trim();
    if trimmed == "Grok - action required" {
        return Some(TitleStatus::Permission);
    }
    if trimmed == "\u{280b} Grok" {
        return Some(TitleStatus::Working);
    }
    let action_required = trimmed.starts_with("! Action required")
        || trimmed.starts_with('\u{26a0}')
            && trimmed.starts_with("\u{26a0} Action required");
    let body = if action_required {
        trimmed.split_once(" - ").map(|(_, rest)| rest)?
    } else {
        trimmed
    };
    let mut parts = body.split(" - ");
    let first = parts.next()?;
    if !(first.chars().all(|c| (0x2800..=0x28ff).contains(&(c as u32)))
        || matches!(first, "|" | "/" | "\\" | "-"))
    {
        return None;
    }
    let rest: Vec<&str> = parts.collect();
    if rest.len() < 2 {
        return None;
    }
    let last = rest.last()?.trim();
    if !last.eq_ignore_ascii_case("grok") {
        return None;
    }
    Some(if action_required {
        TitleStatus::Permission
    } else {
        TitleStatus::Working
    })
}

fn has_permission_suffix_segment(title: &str) -> bool {
    title_segments(title).any(|segment| {
        let trimmed = segment.trim_end();
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("antigravity") {
            return false;
        }
        if !has_legacy_claude_family(segment) && !has_agent_name(segment) {
            return false;
        }
        let without_bracket = lower.strip_suffix(']').unwrap_or(&lower).trim_end();
        without_bracket.ends_with("action required")
            || without_bracket.ends_with("permission")
            || without_bracket.ends_with("waiting")
    })
}

fn has_boundary_keyword(title: &str, keywords: &[&str]) -> bool {
    let lower = title.to_ascii_lowercase();
    for keyword in keywords {
        let mut from = 0usize;
        while let Some(found) = lower[from..].find(keyword) {
            let start = from + found;
            let end = start + keyword.len();
            let before = lower[..start].chars().next_back();
            let after = lower[end..].chars().next();
            let boundary = |c: Option<char>| {
                c.is_none_or(|ch| {
                    !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '/' | '\\' | '-'))
                })
            };
            // Path or hyphenated fragments must not imply a state.
            let clean_before = boundary(before);
            let clean_after = after.is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'));
            if clean_before && clean_after {
                return true;
            }
            from = end.max(from + 1);
        }
    }
    false
}

/// Classify a terminal title into a working / permission / idle fact, or `None` when the title
/// proves no agent state.
pub fn classify_title(title: &str) -> Option<TitleStatus> {
    let title = title.trim();
    if title.is_empty() {
        return None;
    }
    let lower = title.to_ascii_lowercase();
    if lower == "claude agents" || lower.ends_with("/claude agents") {
        return None;
    }
    if let Some(status) = grok_frame_status(title) {
        return Some(status);
    }
    if title.eq_ignore_ascii_case("cursor agent") {
        return None;
    }
    if let Some(status) = leading_gemini_glyph(title) {
        return Some(status);
    }
    if title == CLAUDE_IDLE.to_string() || title.starts_with(&format!("{CLAUDE_IDLE} ")) {
        return Some(TitleStatus::Idle);
    }
    if contains_spinner_glyph(title) {
        return Some(TitleStatus::Working);
    }
    let any_agent = title_segments(title).any(has_agent_name);
    if !any_agent {
        return None;
    }
    if has_permission_suffix_segment(title) {
        return Some(TitleStatus::Permission);
    }
    if has_boundary_keyword(title, &["ready", "idle", "done"]) {
        return Some(TitleStatus::Idle);
    }
    if has_boundary_keyword(title, &["working", "thinking", "running"]) {
        return Some(TitleStatus::Working);
    }
    if title.starts_with(". ") {
        return Some(TitleStatus::Working);
    }
    if title.starts_with("* ") {
        return Some(TitleStatus::Idle);
    }
    Some(TitleStatus::Idle)
}

impl TitleStatus {
    /// The status state a title maps to, or `None` when it proves no state.
    pub const fn state(self) -> AgentStatusState {
        match self {
            TitleStatus::Working => AgentStatusState::Working,
            TitleStatus::Permission => AgentStatusState::Waiting,
            TitleStatus::Idle => AgentStatusState::Done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_glyphs_and_spinners() {
        assert_eq!(classify_title("\u{2733} Claude Code"), Some(TitleStatus::Idle));
        assert_eq!(classify_title("\u{2733}"), Some(TitleStatus::Idle));
        assert_eq!(
            classify_title("\u{280b} claude: fixing tests"),
            Some(TitleStatus::Working)
        );
        assert_eq!(
            classify_title("\u{25d0} claude - working"),
            Some(TitleStatus::Working)
        );
    }

    #[test]
    fn gemini_glyphs_win_over_keywords() {
        assert_eq!(
            classify_title("\u{2726} Gemini CLI"),
            Some(TitleStatus::Working)
        );
        assert_eq!(
            classify_title("\u{23f2} Gemini CLI"),
            Some(TitleStatus::Working)
        );
        assert_eq!(
            classify_title("\u{25c7} Gemini CLI"),
            Some(TitleStatus::Idle)
        );
        assert_eq!(
            classify_title("\u{270b} Gemini CLI"),
            Some(TitleStatus::Permission)
        );
    }

    #[test]
    fn grok_frames() {
        assert_eq!(
            classify_title("\u{280b} - Writing command - session - grok"),
            Some(TitleStatus::Working)
        );
        assert_eq!(
            classify_title("\u{26a0} Action required - \u{280b} - approval - grok"),
            Some(TitleStatus::Permission)
        );
        assert_eq!(
            classify_title("Grok - action required"),
            Some(TitleStatus::Permission)
        );
    }

    #[test]
    fn keyword_rules_need_an_agent_name_and_boundaries() {
        assert_eq!(classify_title("~/work/permission"), None);
        assert_eq!(classify_title("claude: ready"), Some(TitleStatus::Idle));
        assert_eq!(classify_title("codex - working"), Some(TitleStatus::Working));
        assert_eq!(
            classify_title("copilot: permission"),
            Some(TitleStatus::Permission)
        );
        assert_eq!(classify_title("bash: running tests"), None);
        assert_eq!(
            classify_title("aider - action required"),
            Some(TitleStatus::Permission)
        );
        assert_eq!(classify_title("reworking"), None);
    }

    #[test]
    fn management_title_is_not_an_agent_turn() {
        assert_eq!(classify_title("claude agents"), None);
    }
}
