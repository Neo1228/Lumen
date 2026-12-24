use crate::types::{ChatMessage, Role};

/// Longest CLI explanatory error text shown in a chat error event, in characters.
pub(crate) const ERROR_TEXT_CHARS: usize = 512;
/// Longest tool activity detail shown in the transcript, in characters.
pub(crate) const DETAIL_TEXT_CHARS: usize = 300;
/// Longest command shown (and risk-checked) on an approval card, in characters.
pub(crate) const APPROVAL_TEXT_CHARS: usize = 4_000;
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

pub(crate) fn build_prompt(system: &str, messages: &[ChatMessage], max_history: usize) -> String {
    let mut out = String::new();
    if !system.trim().is_empty() {
        out.push_str("System instructions:\n");
        out.push_str(system.trim());
        out.push_str("\n\n");
    }
    let start = messages.len().saturating_sub(max_history);
    if start > 0 {
        out.push_str("(Earlier conversation omitted.)\n\n");
    }
    for msg in &messages[start..] {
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
