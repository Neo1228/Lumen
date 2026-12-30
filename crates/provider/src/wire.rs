//! Helpers for OpenAI-compatible JSON bodies shared by the provider adapters.

use crate::types::{ChatEvent, ToolActivity};
use lumen_common::ToolStatus;
use std::collections::HashSet;

use lumen_core::session::ToolRound;
use serde_json::{Value, json};

use crate::config::truncate_chars;
use crate::types::{ChatMessage, ImageAttachment, Role};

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
    let mut ids = CallIds::default();
    let mut pending: Option<(Role, String, Vec<ImageAttachment>)> = None;
    let flush = |out: &mut Vec<Value>,
                 pending: &mut Option<(Role, String, Vec<ImageAttachment>)>| {
        if let Some((role, content, images)) = pending.take() {
            out.push(json!({"role": role.as_str(), "content": text_or_parts(&content, &images)}));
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
        if !msg.rounds.is_empty() {
            flush(&mut out, &mut pending);
            round_messages(&mut out, &msg.rounds, &mut ids);
            out.push(json!({"role": "assistant", "content": closing_text(&msg.content)}));
            continue;
        }
        match pending.take() {
            Some((role, mut content, mut images)) if role == msg.role => {
                if !content.is_empty() && !msg.content.is_empty() {
                    content.push_str("\n\n");
                }
                content.push_str(&msg.content);
                for image in &msg.images {
                    if images.len() < crate::images::MAX_IMAGES_PER_MESSAGE {
                        images.push(image.clone());
                    }
                }
                pending = Some((role, content, images));
            }
            Some((role, content, images)) => {
                out.push(
                    json!({"role": role.as_str(), "content": text_or_parts(&content, &images)}),
                );
                pending = Some((msg.role, msg.content.clone(), msg.images.clone()));
            }
            None => pending = Some((msg.role, msg.content.clone(), msg.images.clone())),
        }
    }
    flush(&mut out, &mut pending);
    out
}

/// Each round as it went out: the assistant message with its calls, then one `tool` message each.
fn round_messages(out: &mut Vec<Value>, rounds: &[ToolRound], ids: &mut CallIds) {
    for round in rounds {
        let named: Vec<String> = round.calls.iter().map(|call| ids.next(&call.id)).collect();
        let calls: Vec<Value> = round
            .calls
            .iter()
            .zip(&named)
            .map(|(call, id)| {
                json!({"id": id, "type": "function",
                    "function": {"name": call.name, "arguments": call.arguments}})
            })
            .collect();
        let content = Some(&round.text).filter(|text| !text.is_empty());
        let mut assistant = json!({"role": "assistant", "content": content, "tool_calls": calls});
        if !round.reasoning.is_empty() {
            assistant["responses_items"] = Value::Array(round.reasoning.clone());
        }
        out.push(assistant);
        out.extend(
            round.calls.iter().zip(named).map(
                |(call, id)| json!({"role": "tool", "tool_call_id": id, "content": call.result}),
            ),
        );
    }
}

/// The reply that closes a replayed turn. One that ended on its calls still has to say
/// something, so the next prompt does not merge into their results.
pub(crate) fn closing_text(content: &str) -> &str {
    if content.is_empty() {
        "(the turn ended without a reply)"
    } else {
        content
    }
}

/// The call ids of one request. A replayed id is kept as recorded, so the request repeats the
/// bytes of the one that made the call; a missing or repeated one is renamed by position.
#[derive(Default)]
pub(crate) struct CallIds(HashSet<String>);

impl CallIds {
    pub(crate) fn next(&mut self, id: &str) -> String {
        let mut id = if id.is_empty() {
            format!("call_h{}", self.0.len())
        } else {
            id.to_owned()
        };
        while !self.0.insert(id.clone()) {
            id = format!("{id}_{}", self.0.len());
        }
        id
    }
}

/// The recorded arguments of a call as a JSON object, `{}` when they are not one.
pub(crate) fn call_arguments(arguments: &str) -> Value {
    serde_json::from_str(arguments)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// A plain string when there are no images, or an OpenAI content-part array with data URLs.
pub(crate) fn text_or_parts(text: &str, images: &[ImageAttachment]) -> Value {
    if images.is_empty() {
        return Value::String(text.to_string());
    }
    let mut parts: Vec<Value> = Vec::with_capacity(images.len() + 1);
    if !text.is_empty() {
        parts.push(json!({"type": "text", "text": text}));
    }
    for image in images {
        parts.push(json!({
            "type": "image_url",
            "image_url": {"url": format!("data:{};base64,{}", image.media_type, image.data)}
        }));
    }
    Value::Array(parts)
}

pub(crate) fn value_f64(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Prompt, cached-prompt and completion tokens plus any server-reported cost.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct UsageNumbers {
    /// Total prompt tokens, cached reads included.
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    /// Prompt tokens served from cache (a subset of `input_tokens`).
    pub(crate) cached_input_tokens: u64,
    pub(crate) cost_usd: f64,
}

impl UsageNumbers {
    pub(crate) fn reported(self) -> bool {
        self.input_tokens > 0
            || self.output_tokens > 0
            || self.cached_input_tokens > 0
            || self.cost_usd > 0.0
    }
}

fn nested_u64(usage: &Value, pointer: &str) -> Option<u64> {
    usage.pointer(pointer).and_then(Value::as_u64)
}

/// Parse every provider's usage shapes. Cached tokens are surfaced separately so cost tables can
/// bill them at the cached rate instead of the full input rate.
pub(crate) fn usage_numbers(usage: &Value) -> UsageNumbers {
    let cache_creation = usage
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read = usage
        .get("cache_read_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    // OpenAI-style totals already include cached reads; Anthropic reports them separately.
    let (input_tokens, cached_input_tokens) =
        if let Some(total) = usage.get("prompt_tokens").and_then(Value::as_u64) {
            let cached = nested_u64(usage, "/prompt_tokens_details/cached_tokens")
                .or_else(|| usage.get("prompt_cache_hit_tokens").and_then(Value::as_u64))
                .unwrap_or(0);
            (total, cached.min(total))
        } else if let Some(base) = usage.get("input_tokens").and_then(Value::as_u64) {
            (
                base.saturating_add(cache_creation)
                    .saturating_add(cache_read),
                cache_read,
            )
        } else {
            (
                cache_creation.saturating_add(cache_read),
                cache_read.min(cache_creation.saturating_add(cache_read)),
            )
        };
    let output_tokens = usage
        .get("completion_tokens")
        .or_else(|| usage.get("output_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cost_usd = usage
        .get("cost")
        .or_else(|| usage.get("total_cost"))
        .or_else(|| usage.get("total_cost_usd"))
        .map(|v| value_f64(Some(v)))
        .unwrap_or(0.0);
    UsageNumbers {
        input_tokens,
        output_tokens,
        cached_input_tokens,
        cost_usd,
    }
}

/// Why a model stopped writing, from the reason its provider gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Complete,
    /// The output limit: the text is cut and its tool calls may be too.
    Length,
    /// The provider refused to go on, with its own name for why.
    Safety(String),
    /// A tool the provider runs itself paused the reply: it goes back as it is.
    Pause,
}

pub(crate) fn stop_of(reason: Option<&str>) -> Stop {
    match reason {
        Some(
            "length"
            | "max_tokens"
            | "max_output_tokens"
            | "MAX_TOKENS"
            | "model_context_window_exceeded",
        ) => Stop::Length,
        Some(
            raw @ ("content_filter" | "refusal" | "SAFETY" | "RECITATION" | "BLOCKLIST"
            | "PROHIBITED_CONTENT" | "SPII" | "IMAGE_SAFETY"),
        ) => Stop::Safety(raw.to_string()),
        Some("pause_turn") => Stop::Pause,
        _ => Stop::Complete,
    }
}

/// Asks a model whose answer was cut to go on; what it wrote is sent back just before.
pub(crate) const CONTINUE_PROMPT: &str = "Your previous reply was cut off. Continue exactly where \
    it stopped, without repeating any of it. Make any tool call again from the start.";

/// Keep a reply that was cut off and ask for the rest, for wires whose content is plain text.
pub(crate) fn push_cut_text(messages: &mut Vec<Value>, text: &str) {
    if !text.is_empty() {
        messages.push(json!({"role": "assistant", "content": text}));
    }
    messages.push(json!({"role": "user", "content": CONTINUE_PROMPT}));
}

/// The transcript row that says why a reply stopped early.
pub(crate) const STOP_NOTICE_ROW: &str = "response_stopped";

/// The words of a stop that the user has to be told about.
pub(crate) fn stop_message(stop: &Stop) -> Option<String> {
    match stop {
        Stop::Complete | Stop::Pause => None,
        Stop::Length => Some("response stopped at the output token limit".to_string()),
        Stop::Safety(reason) => Some(format!(
            "response stopped by the provider's safety filter: {reason}"
        )),
    }
}

/// Say on the status line and on a transcript row, which outlasts it, why the reply stopped.
pub(crate) fn emit_stop_notice(emit: &mut dyn FnMut(ChatEvent), message: String) {
    emit(ChatEvent::Status(message.clone()));
    emit(ChatEvent::Tool(ToolActivity {
        id: String::new(),
        parent: String::new(),
        name: STOP_NOTICE_ROW.to_string(),
        detail: message,
        status: ToolStatus::Done,
        result: String::new(),
    }));
}

/// Convert an OpenAI function definition (`{type:function, function:{name,description,parameters}}`)
/// into its function object. Returns `None` for shapes that carry no name.
pub(crate) fn function_object(def: &Value) -> Option<&Value> {
    def.get("function").filter(|function| function.is_object())
}

#[cfg(test)]
pub(crate) fn usage_tokens(usage: &Value) -> (u64, u64, f64) {
    let numbers = usage_numbers(usage);
    (
        numbers.input_tokens,
        numbers.output_tokens,
        numbers.cost_usd,
    )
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
            images: Vec::new(),
            rounds: Vec::new(),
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
    fn image_attachments_become_data_url_content_parts() {
        let history = vec![ChatMessage {
            role: Role::User,
            content: "look".into(),
            images: vec![ImageAttachment {
                name: "shot.png".into(),
                media_type: "image/png".into(),
                data: "iVBORw0KGgo=".into(),
            }],
            rounds: Vec::new(),
        }];
        let json = messages_json("", &history);
        let parts = json[0]["content"].as_array().unwrap();
        assert_eq!(parts[0]["type"], json!("text"));
        assert_eq!(parts[0]["text"], json!("look"));
        assert_eq!(parts[1]["type"], json!("image_url"));
        assert_eq!(
            parts[1]["image_url"]["url"],
            json!("data:image/png;base64,iVBORw0KGgo=")
        );
    }

    #[test]
    fn an_assistant_only_history_does_not_start_the_wire_conversation_with_assistant() {
        let history = vec![msg(Role::Assistant, "stale")];
        let json = messages_json("system", &history);
        assert_eq!(json.len(), 1);
        assert_eq!(json[0]["role"], json!("system"));
    }
}
