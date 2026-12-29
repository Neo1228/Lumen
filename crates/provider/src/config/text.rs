use crate::types::{ChatMessage, Role};

/// Longest CLI explanatory error text shown in a chat error event, in characters.
pub(crate) const ERROR_TEXT_CHARS: usize = 512;
/// Longest tool activity detail shown in the transcript, in characters.
pub(crate) const DETAIL_TEXT_CHARS: usize = 300;
/// Longest trailing child-process stderr kept for an exit failure, in bytes.
pub(crate) const STDERR_TEXT_BYTES: usize = 1024;

/// Truncate a string to at most `max` characters on a UTF-8 boundary, appending an ellipsis mark.
pub(crate) fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push_str("…[truncated]");
    out
}

/// The newest user message when it is a slash command (`/name args`). An agent CLI only runs a
/// command that starts its input, so such a message is sent as typed, without history or
/// instructions around it. A path like `/usr/lib is broken` is not a command.
pub(crate) fn slash_command(messages: &[ChatMessage]) -> Option<&str> {
    let text = messages
        .iter()
        .rev()
        .find(|msg| msg.role == Role::User)?
        .content
        .trim();
    let name = text.strip_prefix('/')?.split_whitespace().next()?;
    name.chars()
        .all(|ch| ch.is_alphanumeric() || "-_:.".contains(ch))
        .then_some(text)
}

/// How a compaction summary starts (`lumen_core::session::COMPACT_MARKER`, and the marker of
/// earlier builds).
const SUMMARY_MARKERS: [&str; 2] = [
    "[Compacted earlier session context]",
    "[Compacted earlier conversation]",
];

fn is_summary(msg: &ChatMessage) -> bool {
    msg.role == Role::System
        && SUMMARY_MARKERS
            .iter()
            .any(|marker| msg.content.starts_with(marker))
}

/// The prompt of a fresh agent session: instructions, every compaction summary, and the newest
/// `max_history` other messages.
pub(crate) fn build_prompt(system: &str, messages: &[ChatMessage], max_history: usize) -> String {
    let mut out = String::new();
    if !system.trim().is_empty() {
        out.push_str("System instructions:\n");
        out.push_str(system.trim());
        out.push_str("\n\n");
    }
    let others = messages.iter().filter(|msg| !is_summary(msg)).count();
    let mut skip = others.saturating_sub(max_history);
    let omitted = skip > 0;
    let mut noted = false;
    for msg in messages {
        if !is_summary(msg) {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if omitted && !noted {
                out.push_str("(Earlier conversation omitted.)\n\n");
                noted = true;
            }
        }
        let role = match msg.role {
            Role::User => "User",
            Role::Assistant => "Assistant",
            Role::System => "System",
        };
        out.push_str(role);
        out.push_str(":\n");
        out.push_str(&msg.content);
        out.push_str("\n\n");
    }
    out
}

pub(crate) fn truncate_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…[truncated]", &s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(role: Role, content: String) -> ChatMessage {
        ChatMessage {
            role,
            content,
            images: Vec::new(),
            rounds: Vec::new(),
        }
    }

    #[test]
    fn a_fresh_prompt_keeps_the_compaction_summary_past_the_history_window() {
        let marker = lumen_core::session::COMPACT_MARKER;
        assert!(SUMMARY_MARKERS.contains(&marker));
        let mut messages = vec![message(Role::System, format!("{marker}\nwe chose sqlite"))];
        for n in 0..30 {
            messages.push(message(Role::User, format!("question {n}")));
        }
        let prompt = build_prompt("be brief", &messages, 12);
        assert!(prompt.contains("we chose sqlite"), "{prompt}");
        assert!(prompt.contains("(Earlier conversation omitted.)"));
        assert!(prompt.contains("question 29") && prompt.contains("question 18"));
        assert!(!prompt.contains("question 17\n"), "{prompt}");
        let summary = prompt.find("we chose sqlite").unwrap_or(usize::MAX);
        assert!(summary < prompt.find("(Earlier").unwrap_or(0));
    }
}
