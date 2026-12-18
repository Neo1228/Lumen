//! Helpers for OpenAI-compatible JSON bodies shared by the provider adapters.

use serde_json::{Value, json};

use crate::config::truncate_chars;
use crate::types::{ChatMessage, Role};

const ERROR_TEXT_CHARS: usize = 512;

/// Wire messages for an OpenAI-compatible request: the system prompt, then the history
/// normalised for strict backends. Messages before the first user turn are dropped, and adjacent
/// messages of the same role are merged (separated by a blank line) so roles alternate even after
/// a failed or trimmed turn. System rows (compaction summaries) stay separate.
pub(crate) fn messages_json(system: &str, history: &[ChatMessage]) -> Vec<Value> {
    let mut out = Vec::with_capacity(history.len() + 1);
    if !system.trim().is_empty() {
        out.push(json!({"role": "system", "content": system}));
    }
    let mut seen_user = false;
    let mut pending: Option<(Role, String)> = None;
    let flush = |out: &mut Vec<Value>, pending: &mut Option<(Role, String)>| {
        if let Some((role, content)) = pending.take() {
            out.push(json!({"role": role.as_str(), "content": content}));
        }
    };
    for msg in history {
        if msg.role == Role::Assistant && !seen_user {
            continue;
        }
        if msg.role == Role::User {
            seen_user = true;
        }
        if msg.role == Role::System {
            flush(&mut out, &mut pending);
            out.push(json!({"role": "system", "content": msg.content}));
            continue;
        }
        match pending.take() {
            Some((role, mut content)) if role == msg.role => {
                content.push_str("\n\n");
                content.push_str(&msg.content);
                pending = Some((role, content));
            }
            Some((role, content)) => {
                out.push(json!({"role": role.as_str(), "content": content}));
                pending = Some((msg.role, msg.content.clone()));
            }
            None => pending = Some((msg.role, msg.content.clone())),
        }
    }
    flush(&mut out, &mut pending);
    out
}

pub(crate) fn value_f64(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub(crate) fn usage_tokens(usage: &Value) -> (u64, u64, f64) {
    let direct_input = usage
        .get("prompt_tokens")
        .or_else(|| usage.get("input_tokens"))
        .and_then(Value::as_u64);
    // Anthropic reports cache traffic separately; it is still prompt input for accounting.
    let cache_input = ["cache_creation_input_tokens", "cache_read_input_tokens"]
        .iter()
        .filter_map(|key| usage.get(*key).and_then(Value::as_u64))
        .fold(0u64, u64::saturating_add);
    let input = direct_input.unwrap_or(0).saturating_add(cache_input);
    let output = usage
        .get("completion_tokens")
        .or_else(|| usage.get("output_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cost = usage
        .get("cost")
        .or_else(|| usage.get("total_cost"))
        .or_else(|| usage.get("total_cost_usd"))
        .map(|v| value_f64(Some(v)))
        .unwrap_or(0.0);
    (input, output, cost)
}

/// Text of an OpenAI `content` field: a plain string or an array of `{text}` parts.
pub(crate) fn content_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect(),
        _ => String::new(),
    }
}

/// Reasoning text of a delta or message (`reasoning_content`, or the `reasoning` alias).
pub(crate) fn reasoning_text(node: &Value) -> Option<&str> {
    node.get("reasoning_content")
        .or_else(|| node.get("reasoning"))
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

pub(crate) fn error_text_from_value(value: &Value) -> String {
    let text = value
        .as_str()
        .or_else(|| value.get("message").and_then(Value::as_str));
    match text {
        Some(text) => truncate_chars(text, ERROR_TEXT_CHARS),
        None => truncate_chars(&value.to_string(), ERROR_TEXT_CHARS),
    }
}

/// Best readable message of an error body: `{"error": ...}`, `{"message": ...}` or the raw text.
pub(crate) fn extract_api_error(body: &str) -> String {
    let parsed = serde_json::from_str::<Value>(body).ok();
    if let Some(error) = parsed
        .as_ref()
        .and_then(|value| value.get("error"))
        .filter(|error| !error.is_null())
    {
        let message = error_text_from_value(error);
        if !message.is_empty() {
            return message;
        }
    }
    if let Some(message) = parsed
        .as_ref()
        .and_then(|value| value.get("message"))
        .and_then(Value::as_str)
        .filter(|message| !message.trim().is_empty())
    {
        return truncate_chars(message, ERROR_TEXT_CHARS);
    }
    match body.trim() {
        "" => "empty error response".to_string(),
        trimmed => truncate_chars(trimmed, ERROR_TEXT_CHARS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: Role, content: &str) -> ChatMessage {
        ChatMessage {
            role,
            content: content.to_string(),
        }
    }

    #[test]
    fn history_is_normalised_to_start_with_a_user_turn_and_alternate() {
        let history = vec![
            msg(Role::Assistant, "orphaned answer"),
            msg(Role::User, "first"),
            msg(Role::User, "second"),
            msg(Role::Assistant, "reply"),
            msg(Role::System, "summary"),
            msg(Role::User, "third"),
        ];
        let json = messages_json("system", &history);
        let roles: Vec<&str> = json
            .iter()
            .filter_map(|message| message.get("role").and_then(Value::as_str))
            .collect();
        assert_eq!(roles, ["system", "user", "assistant", "system", "user"]);
        assert_eq!(json[1]["content"], json!("first\n\nsecond"));
        assert_eq!(json[2]["content"], json!("reply"));
        assert_eq!(json[4]["content"], json!("third"));
    }

    #[test]
    fn an_assistant_only_history_does_not_start_the_wire_conversation_with_assistant() {
        let history = vec![msg(Role::Assistant, "stale")];
        let json = messages_json("system", &history);
        assert_eq!(json.len(), 1);
        assert_eq!(json[0]["role"], json!("system"));
    }
}
