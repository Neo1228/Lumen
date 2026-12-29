//! Keeping the request of a tool loop small: head-and-tail bounding, clearing of old tool
//! results, overflow detection and repeated-failure detection. Shared by the native loop and the
//! direct API adapters, whose transcripts differ only in where a tool result sits.

use serde_json::{Value, json};

use lumen_core::session::{ToolExchange, ToolRound};

use super::reread::ReadGuard;
use crate::types::ProviderError;

/// Characters per token used for in-loop size estimates.
const CHARS_PER_TOKEN: usize = 4;
/// Share of the input budget at which old results are cleared, in percent.
const TRIGGER_PERCENT: usize = 70;
/// Most recent tool results kept, in characters (about 40k tokens).
const KEEP_CHARS: usize = 160_000;
/// Smallest saving worth breaking the provider's prompt cache for (about 20k tokens).
const MIN_SAVING_CHARS: usize = 80_000;
/// What an inline image counts as; its base64 length says nothing about its token cost.
const IMAGE_CHARS: usize = 6_000;
/// A result shorter than this is not worth replacing.
pub(super) const SMALL_RESULT_CHARS: usize = 600;
/// Start of a cleared result.
pub(super) const CLEARED: &str =
    "[older tool result cleared to save context; run the tool again if needed]";
/// Characters of the original kept in a cleared result, to say what it was.
const CLEARED_HINT_CHARS: usize = 120;
/// A tool argument longer than this is cut once its call is older than the kept results.
const ARGUMENT_CHARS: usize = 2_000;
/// What the note left in place of a cut argument counts as.
const ARGUMENT_NOTE_CHARS: usize = 80;
/// Fields that carry a provider's proof of its own reasoning: opaque, not billed as text and
/// never to be touched.
const SIGNATURE_KEYS: [&str; 2] = ["signature", "thoughtSignature"];
/// Identical failing calls before the model is told, and before the turn ends.
const REMIND_AFTER: usize = 3;
const STOP_AFTER: usize = 8;

/// Keep the first quarter and the last three quarters of `limit` characters of `text`.
#[must_use]
pub fn head_tail(text: &str, limit: usize) -> String {
    let total = text.chars().count();
    if total <= limit {
        return text.to_owned();
    }
    let head_chars = limit / 4;
    let tail_chars = limit - head_chars;
    let byte_at = |index: usize| {
        text.char_indices()
            .nth(index)
            .map_or(text.len(), |(byte, _)| byte)
    };
    let head_end = byte_at(head_chars);
    let tail_start = byte_at(total - tail_chars);
    let lines = text[head_end..tail_start].matches('\n').count();
    format!(
        "{}\n… [{} characters truncated, {lines} lines] …\n{}",
        &text[..head_end],
        total - limit,
        &text[tail_start..]
    )
}

/// Sizes, in characters, that decide when a transcript is trimmed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    trigger: usize,
    keep: usize,
    min_saving: usize,
    /// The size of the last request as the provider counted it, and how many messages it held.
    reported: Option<(usize, usize)>,
}

impl Limits {
    pub(crate) fn for_budget(input_tokens: usize) -> Self {
        let trigger = input_tokens.saturating_mul(CHARS_PER_TOKEN) / 100 * TRIGGER_PERCENT;
        Self {
            trigger,
            keep: KEEP_CHARS.min(trigger / 2),
            min_saving: MIN_SAVING_CHARS.min(trigger / 5),
            reported: None,
        }
    }

    pub(crate) fn for_model(provider: &str, model: &str) -> Self {
        Self::for_budget(crate::input_budget(crate::context_window(provider, model)))
    }

    /// Clear everything but the newest result, after the provider refused the request.
    fn emergency() -> Self {
        Self {
            trigger: 0,
            keep: 0,
            min_saving: 1,
            reported: None,
        }
    }

    /// Size the transcript by the provider's own count of the last request, which held its first
    /// `messages` messages, plus an estimate of what was appended since. `0` tokens (not
    /// reported) keeps the estimate of the whole request.
    pub(crate) fn reported(mut self, input_tokens: u64, messages: usize) -> Self {
        let size = usize::try_from(input_tokens)
            .unwrap_or(usize::MAX)
            .saturating_mul(CHARS_PER_TOKEN);
        self.reported = (size > 0).then_some((size, messages));
        self
    }

    /// Characters the next request of `messages` is taken to be.
    fn size_of(&self, messages: &[Value], fixed: usize) -> usize {
        match self.reported {
            Some((size, held)) if held <= messages.len() => {
                size.saturating_add(messages[held..].iter().map(chars).sum())
            }
            _ => fixed + messages.iter().map(chars).sum::<usize>(),
        }
    }
}

/// An inline image, `data:<mime>;base64,<bytes>`. Text that merely starts with "data:" (a
/// captured event stream) is text and counts in full.
fn is_data_url(text: &str) -> bool {
    text.strip_prefix("data:")
        .and_then(|rest| rest.split_once(";base64,"))
        .is_some_and(|(mime, _)| {
            !mime.is_empty()
                && mime
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"/+-.".contains(&byte))
        })
}

/// Approximate size of a request part; inline images count as a fixed amount.
pub(crate) fn chars(value: &Value) -> usize {
    match value {
        Value::String(text) if is_data_url(text) => IMAGE_CHARS,
        Value::String(text) => text.len(),
        Value::Array(items) => items.iter().map(chars).sum(),
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| {
                key.len()
                    + if SIGNATURE_KEYS.contains(&key.as_str()) && value.is_string() {
                        0
                    } else if key == "data" && value.is_string() {
                        IMAGE_CHARS
                    } else {
                        chars(value)
                    }
            })
            .sum(),
        _ => 4,
    }
}

/// The result texts of a transcript, oldest first, in any of the three wire shapes.
pub(super) fn result_slots(messages: &mut [Value]) -> Vec<&mut Value> {
    let mut slots = Vec::new();
    for message in messages {
        if message["role"] == "tool" {
            if let Some(content) = message.get_mut("content").filter(|c| c.is_string()) {
                slots.push(content);
            }
            continue;
        }
        let Some(map) = message.as_object_mut() else {
            continue;
        };
        for (key, list) in map {
            let Some(blocks) = list.as_array_mut() else {
                continue;
            };
            for block in blocks {
                if key == "content" && block["type"] == "tool_result" {
                    let Some(content) = block.get_mut("content") else {
                        continue;
                    };
                    if content.is_string() {
                        slots.push(content);
                    } else if let Some(text) = content.pointer_mut("/0/text") {
                        slots.push(text);
                    }
                } else if key == "parts"
                    && let Some(result) = block.pointer_mut("/functionResponse/response/result")
                    && result.is_string()
                {
                    slots.push(result);
                }
            }
        }
    }
    slots
}

/// Where one call or result sits: the message and, in the block shapes, the list and position.
#[derive(Clone, Copy)]
struct Place {
    message: usize,
    block: usize,
}

/// The id a call or result names itself by; `""` when the shape matches them by order.
fn id_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// The place of the call the next result answers: by id, else the oldest one open.
fn take_answered(open: &mut Vec<(Place, &str)>, id: &str) -> Option<Place> {
    let at = open.iter().position(|(_, open_id)| *open_id == id);
    at.or_else(|| (!open.is_empty()).then_some(0))
        .map(|at| open.remove(at).0)
}

/// `(result position, the call it answers)`, in transcript order.
fn answered_calls(messages: &[Value]) -> Vec<(usize, Place)> {
    let mut open: Vec<(Place, &str)> = Vec::new();
    let mut found = Vec::new();
    let mut results = 0usize;
    for (index, message) in messages.iter().enumerate() {
        let mut calls: Vec<(Place, &str)> = Vec::new();
        for (block, call) in message["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            calls.push((
                Place {
                    message: index,
                    block,
                },
                id_of(call, "id"),
            ));
        }
        for (block, part) in message["content"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if part["type"] == "tool_use" {
                calls.push((
                    Place {
                        message: index,
                        block,
                    },
                    id_of(part, "id"),
                ));
            }
        }
        for (block, part) in message["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if part.get("functionCall").is_some() {
                calls.push((
                    Place {
                        message: index,
                        block,
                    },
                    "",
                ));
            }
        }
        if !calls.is_empty() {
            open = calls;
            continue;
        }
        // The same results [`result_slots`] counts, in the same order.
        let mut answered: Vec<&str> = Vec::new();
        if message["role"] == "tool" {
            if message["content"].is_string() {
                answered.push(id_of(message, "tool_call_id"));
            }
        } else {
            for part in message["content"].as_array().into_iter().flatten() {
                if part["type"] == "tool_result"
                    && (part["content"].is_string() || part.pointer("/content/0/text").is_some())
                {
                    answered.push(id_of(part, "tool_use_id"));
                }
            }
            for part in message["parts"].as_array().into_iter().flatten() {
                if part
                    .pointer("/functionResponse/response/result")
                    .is_some_and(Value::is_string)
                {
                    answered.push("");
                }
            }
        }
        for id in answered {
            found.extend(take_answered(&mut open, id).map(|place| (results, place)));
            results += 1;
        }
    }
    found
}

/// How much cutting the long strings of `value` would save.
fn long_argument_chars(value: &Value) -> usize {
    match value {
        Value::String(text) if text.len() > ARGUMENT_CHARS => text.len() - ARGUMENT_NOTE_CHARS,
        Value::Array(items) => items.iter().map(long_argument_chars).sum(),
        Value::Object(map) => map.values().map(long_argument_chars).sum(),
        _ => 0,
    }
}

/// Replace every long string of `value` by a note of where it went.
fn cut_long_arguments(value: &mut Value) {
    match value {
        Value::String(text) if text.len() > ARGUMENT_CHARS => {
            let count = text.chars().count();
            *text = match crate::spill::put(text) {
                Some(id) => format!("[shaken: {count} chars; read_file shake:{id}]"),
                None => format!("[shaken: {count} chars]"),
            };
        }
        Value::Array(items) => items.iter_mut().for_each(cut_long_arguments),
        Value::Object(map) => map.values_mut().for_each(cut_long_arguments),
        _ => {}
    }
}

/// The arguments of the call at `place`, parsed, when they may be rewritten. `signed` is a
/// transcript with signed thinking, whose `tool_use` blocks stay as the model wrote them.
fn editable_arguments(messages: &[Value], place: Place, signed: bool) -> Option<Value> {
    let message = &messages[place.message];
    if let Some(call) = message["tool_calls"].get(place.block) {
        let text = call["function"]["arguments"].as_str()?;
        return serde_json::from_str(text).ok();
    }
    if let Some(part) = message["content"].get(place.block) {
        return (!signed).then(|| part["input"].clone());
    }
    let part = message["parts"].get(place.block)?;
    part.get("thoughtSignature")
        .is_none()
        .then(|| part["functionCall"]["args"].clone())
}

fn set_arguments(messages: &mut [Value], place: Place, arguments: Value) {
    let message = &mut messages[place.message];
    if message.get("tool_calls").is_some() {
        message["tool_calls"][place.block]["function"]["arguments"] =
            Value::String(arguments.to_string());
    } else if message.get("content").is_some_and(Value::is_array) {
        message["content"][place.block]["input"] = arguments;
    } else {
        message["parts"][place.block]["functionCall"]["args"] = arguments;
    }
}

fn has_signed_thinking(messages: &[Value]) -> bool {
    messages
        .iter()
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .any(|block| block["type"] == "thinking" || block["type"] == "redacted_thinking")
}

/// The stand-in for a cleared result: what it was, and where the whole of it went.
fn cleared_result(text: &str) -> String {
    let hint: String = text
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(CLEARED_HINT_CHARS)
        .collect();
    match crate::spill::put(text) {
        Some(id) => format!("{CLEARED}\n{hint}\n[full output: read_file shake:{id}]"),
        None => format!("{CLEARED}\n{hint}"),
    }
}

/// Replace old tool results with a stub and cut the long arguments of their calls, in one batch,
/// once the request passes the limit. `fixed` is the size of what is not in `messages` (system
/// prompt and tool definitions). Returns how many results and calls were cut.
pub(crate) fn trim(messages: &mut [Value], fixed: usize, limits: Limits) -> usize {
    if limits.size_of(messages, fixed) <= limits.trigger {
        return 0;
    }
    let lengths: Vec<usize> = result_slots(messages)
        .iter()
        .map(|slot| slot.as_str().map_or(0, str::len))
        .collect();
    let signed = has_signed_thinking(messages);
    // The long arguments of a call weigh on the request like its result does.
    let calls: Vec<(usize, Place, Value, usize)> = answered_calls(messages)
        .into_iter()
        .filter_map(|(at, place)| {
            let arguments = editable_arguments(messages, place, signed)?;
            let saving = long_argument_chars(&arguments);
            (saving > 0).then_some((at, place, arguments, saving))
        })
        .collect();
    let mut weights = lengths;
    for (at, _, _, saving) in &calls {
        if let Some(weight) = weights.get_mut(*at) {
            *weight += saving;
        }
    }
    let mut recent = 0usize;
    let mut cut = weights.len();
    // The newest result always stays.
    for (index, weight) in weights.iter().enumerate().rev() {
        recent += weight;
        if recent > limits.keep && index + 1 < weights.len() {
            break;
        }
        cut = index;
    }
    let clearable = |text: &str| text.len() > SMALL_RESULT_CHARS && !text.starts_with(CLEARED);
    let results_saving: usize = result_slots(messages)
        .iter()
        .take(cut)
        .filter_map(|slot| slot.as_str())
        .filter(|text| clearable(text))
        .map(|text| text.len() - CLEARED.len() - CLEARED_HINT_CHARS)
        .sum();
    let calls: Vec<(Place, Value, usize)> = calls
        .into_iter()
        .filter(|(at, ..)| *at < cut)
        .map(|(_, place, arguments, saving)| (place, arguments, saving))
        .collect();
    let arguments_saving: usize = calls.iter().map(|(_, _, saving)| saving).sum();
    if results_saving + arguments_saving < limits.min_saving {
        return 0;
    }
    let mut cleared = calls.len();
    for (place, mut arguments, _) in calls {
        cut_long_arguments(&mut arguments);
        set_arguments(messages, place, arguments);
    }
    for slot in result_slots(messages).into_iter().take(cut) {
        let Some(text) = slot.as_str().filter(|text| clearable(text)) else {
            continue;
        };
        *slot = json!(cleared_result(text));
        cleared += 1;
    }
    cleared
}

/// After an overflow reply: clear all but the newest result. `false` when nothing could go.
pub(crate) fn trim_after_overflow(messages: &mut [Value]) -> bool {
    trim(messages, 0, Limits::emergency()) > 0
}

/// Whether the provider refused the request for being longer than the model's window.
pub(crate) fn is_context_overflow(error: &ProviderError) -> bool {
    let text = error.to_string().to_ascii_lowercase();
    [
        "context_length_exceeded",
        "context length",
        "context window",
        "prompt is too long",
        "input is too long",
        "input token count",
        "request_too_large",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

/// Characters of a result, or of one call's arguments, kept in a [`ToolRound`]; about 8k tokens,
/// so nearly every result is sent back exactly as the model first read it.
const RECORD_CHARS: usize = 32_000;
/// The result of a call the turn ended before answering.
const NOT_RUN: &str = "[not run: the turn was stopped]";

/// The text of a wire `content` value: a string, or its first text part.
fn wire_text(content: &Value) -> &str {
    content
        .as_str()
        .or_else(|| content.pointer("/0/text").and_then(Value::as_str))
        .unwrap_or_default()
}

fn record_arguments(arguments: String) -> String {
    if arguments.len() <= RECORD_CHARS {
        return arguments;
    }
    let Ok(mut value) = serde_json::from_str::<Value>(&arguments) else {
        return "{}".to_string();
    };
    cut_long_arguments(&mut value);
    value.to_string()
}

fn record_result(text: &str) -> String {
    if text.chars().count() <= RECORD_CHARS {
        return text.to_owned();
    }
    let short = head_tail(text, RECORD_CHARS);
    match crate::spill::put(text) {
        Some(id) => format!("{short}\n[full output: read_file shake:{id}]"),
        None => short,
    }
}

/// The round that `messages` hold, in any of the three wire shapes: the assistant message with
/// its calls, then their results. `None` when the first message calls nothing.
pub(crate) fn tool_round(messages: &[Value]) -> Option<ToolRound> {
    let (assistant, answers) = messages.split_first()?;
    let mut round = ToolRound {
        reasoning: assistant["responses_items"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        ..ToolRound::default()
    };
    let mut call = |id: &str, name: &Value, arguments: String| {
        round.calls.push(ToolExchange {
            id: id.to_owned(),
            name: name.as_str().unwrap_or_default().to_owned(),
            arguments: record_arguments(arguments),
            result: NOT_RUN.to_string(),
        });
    };
    for part in assistant["tool_calls"].as_array().into_iter().flatten() {
        let function = &part["function"];
        let arguments = function["arguments"].as_str().unwrap_or("{}").to_owned();
        call(id_of(part, "id"), &function["name"], arguments);
    }
    if let Some(text) = assistant["content"].as_str() {
        round.text.push_str(text);
    }
    for block in assistant["content"].as_array().into_iter().flatten() {
        if block["type"] == "text" {
            round
                .text
                .push_str(block["text"].as_str().unwrap_or_default());
        } else if block["type"] == "tool_use" {
            call(
                id_of(block, "id"),
                &block["name"],
                block["input"].to_string(),
            );
        }
    }
    for part in assistant["parts"].as_array().into_iter().flatten() {
        if let Some(function) = part.get("functionCall") {
            call("", &function["name"], function["args"].to_string());
        } else if part["thought"] != true {
            round
                .text
                .push_str(part["text"].as_str().unwrap_or_default());
        }
    }
    if round.calls.is_empty() {
        return None;
    }
    let mut results: Vec<(&str, &str)> = Vec::new();
    for message in answers {
        if message["role"] == "tool" {
            results.push((
                id_of(message, "tool_call_id"),
                wire_text(&message["content"]),
            ));
        }
        for block in message["content"].as_array().into_iter().flatten() {
            if block["type"] == "tool_result" {
                results.push((id_of(block, "tool_use_id"), wire_text(&block["content"])));
            }
        }
        for part in message["parts"].as_array().into_iter().flatten() {
            if let Some(result) = part.pointer("/functionResponse/response/result") {
                results.push(("", result.as_str().unwrap_or_default()));
            }
        }
    }
    // By id where the wire has one, else in call order.
    let mut answered = vec![false; round.calls.len()];
    for (id, result) in results {
        let at = round
            .calls
            .iter()
            .enumerate()
            .position(|(at, call)| !answered[at] && call.id == id);
        if let Some(at) = at.or_else(|| answered.iter().position(|done| !done)) {
            answered[at] = true;
            round.calls[at].result = record_result(result);
        }
    }
    Some(round)
}

/// Attempts for one request, and the longest the server's `retry-after` is honored.
const SEND_ATTEMPTS: u32 = 3;
const RETRY_AFTER_MAX: std::time::Duration = std::time::Duration::from_secs(30);

/// POST `body`, trying again on a rate limit or server error before anything was streamed.
pub(crate) fn send_with_retry(
    cancel: &std::sync::atomic::AtomicBool,
    body: &Value,
    request: impl Fn() -> ureq::RequestBuilder<ureq::typestate::WithBody>,
) -> Result<ureq::http::Response<ureq::Body>, ProviderError> {
    let base_ms = crate::registry::retry_base_ms();
    let mut attempt = 0;
    loop {
        let response = crate::http::send_json(request(), body)?;
        let status = response.status().as_u16();
        attempt += 1;
        if attempt >= SEND_ATTEMPTS || !(status == 429 || (500..600).contains(&status)) {
            return Ok(response);
        }
        let after = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse().ok())
            .map(|secs| std::time::Duration::from_secs(secs).min(RETRY_AFTER_MAX));
        let wait = crate::registry::delay_before_retry(
            attempt - 1,
            base_ms,
            after,
            crate::registry::retry_jitter(),
        );
        if !crate::registry::sleep_with_cancel(wait, cancel) {
            return Err(ProviderError::Cancelled);
        }
    }
}

/// What to do about a call that keeps failing the same way.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Repeat {
    No,
    Remind(String),
    Stop,
}

/// What one tool loop has repeated: identical failing calls, and reads it already has.
#[derive(Default)]
pub(crate) struct RepeatGuard {
    last: String,
    count: usize,
    reads: ReadGuard,
}

impl RepeatGuard {
    pub(crate) fn note(&mut self, name: &str, args: &str, result: &str, failed: bool) -> Repeat {
        self.reads.note(name, args, result, failed);
        if !failed {
            self.count = 0;
            self.last.clear();
            return Repeat::No;
        }
        let key = format!("{name}\n{args}\n{result}");
        if key == self.last {
            self.count += 1;
        } else {
            self.last = key;
            self.count = 1;
        }
        if self.count >= STOP_AFTER {
            Repeat::Stop
        } else if self.count >= REMIND_AFTER {
            Repeat::Remind(format!(
                "\n[this exact call has failed {} times with the same error; change the arguments or the approach]",
                self.count
            ))
        } else {
            Repeat::No
        }
    }
}

impl RepeatGuard {
    /// [`trim`] with re-reads shortened first. An error ends a turn that only re-reads.
    pub(crate) fn trim(
        &mut self,
        messages: &mut [Value],
        fixed: usize,
        limits: Limits,
    ) -> Result<usize, ProviderError> {
        self.reads.trim(messages, fixed, limits)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap is a failed test")]
mod tests {
    use super::*;

    #[test]
    fn a_result_that_starts_with_data_is_not_an_image() {
        let capture = "data: {\"delta\":\"x\"}\n\n".repeat(10_000);
        assert_eq!(chars(&Value::String(capture.clone())), capture.len());
        let image = format!("data:image/png;base64,{}", "A".repeat(100_000));
        assert_eq!(chars(&Value::String(image)), IMAGE_CHARS);
    }

    #[test]
    fn head_tail_keeps_both_ends_on_char_boundaries() {
        let text = format!("start\n{}end é", "é\n".repeat(400));
        let cut = head_tail(&text, 100);
        assert!(cut.starts_with("start\n"));
        assert!(cut.ends_with("end é"));
        assert!(cut.contains(&format!("{} characters", text.chars().count() - 100)));
    }

    fn big() -> String {
        format!("exit code: 0\n{}", "x".repeat(5_000))
    }

    #[test]
    fn old_results_are_cleared_once_in_each_wire_shape() {
        let limits = Limits {
            trigger: 8_000,
            keep: 6_000,
            min_saving: 1_000,
            reported: None,
        };
        let shapes = [
            (0..4)
                .map(|i| json!({"role": "tool", "tool_call_id": i, "content": big()}))
                .collect::<Vec<_>>(),
            (0..4)
                .map(|i| json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": i, "content": big()}]}))
                .collect(),
            (0..4)
                .map(|_| json!({"role": "user", "parts": [{"functionResponse": {"response": {"result": big()}}}]}))
                .collect(),
        ];
        for mut messages in shapes {
            assert_eq!(trim(&mut messages, 0, limits), 3);
            let text = serde_json::to_string(&messages).unwrap();
            assert_eq!(text.matches(CLEARED).count(), 3);
            assert!(text.contains(&"x".repeat(5_000)), "newest stays whole");
            assert_eq!(trim(&mut messages, 0, limits), 0, "prefix stays stable");
        }
    }

    const SMALL_LIMITS: Limits = Limits {
        trigger: 8_000,
        keep: 6_000,
        min_saving: 1_000,
        reported: None,
    };

    /// Four write calls and their results, in the OpenAI, Anthropic and Gemini shapes.
    fn write_loops(body: &str) -> [Vec<Value>; 3] {
        let args = |i: usize| json!({"path": format!("src/{i}.rs"), "content": body});
        let openai = (0..4)
            .flat_map(|i| {
                [
                    json!({"role": "assistant", "content": null, "tool_calls": [{"id": "call_0", "type": "function",
                        "function": {"name": "write_file", "arguments": args(i).to_string()}}]}),
                    json!({"role": "tool", "tool_call_id": "call_0", "content": big()}),
                ]
            })
            .collect();
        let anthropic = (0..4)
            .flat_map(|i| {
                [
                    json!({"role": "assistant", "content": [{"type": "tool_use", "id": i.to_string(), "name": "write_file", "input": args(i)}]}),
                    json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": i.to_string(), "content": big()}]}),
                ]
            })
            .collect();
        let gemini = (0..4)
            .flat_map(|i| {
                [
                    json!({"role": "model", "parts": [{"functionCall": {"name": "write_file", "args": args(i)}}]}),
                    json!({"role": "user", "parts": [{"functionResponse": {"name": "write_file", "response": {"result": big()}}}]}),
                ]
            })
            .collect();
        [openai, anthropic, gemini]
    }

    #[test]
    fn cleared_results_and_long_arguments_stay_readable_in_the_store() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-trim", "spill");
        crate::spill::set_root(&dir.join("shake"));
        let body = "fn f() {}\n".repeat(600);
        for mut messages in write_loops(&body) {
            assert!(trim(&mut messages, 0, SMALL_LIMITS) >= 6);
            let text = serde_json::to_string(&messages).unwrap();
            let id = crate::spill::id_of(&body);
            assert_eq!(
                text.matches(&format!("read_file shake:{id}")).count(),
                3,
                "{text}"
            );
            assert_eq!(text.matches(CLEARED).count(), 3);
            let whole = crate::spill::id_of(&big());
            assert!(text.contains(&format!("[full output: read_file shake:{whole}]")));
            let stored = crate::spill::resolve(&format!("shake:{id}")).unwrap();
            assert_eq!(std::fs::read_to_string(stored).unwrap(), body);
            // The newest call keeps its arguments, and they are still JSON.
            assert!(
                text.contains("src/3.rs") && text.contains("fn f() {}"),
                "{text}"
            );
            for message in &messages {
                if let Some(arguments) = message["tool_calls"][0]["function"]["arguments"].as_str()
                {
                    let value: Value = serde_json::from_str(arguments).unwrap();
                    assert!(value["path"].as_str().unwrap().starts_with("src/"));
                }
            }
            for result in result_slots(&mut messages).iter().take(3) {
                assert!(result.as_str().unwrap().starts_with(CLEARED));
            }
            let before = serde_json::to_string(&messages).unwrap();
            assert_eq!(
                trim(&mut messages, 0, SMALL_LIMITS),
                0,
                "prefix stays stable"
            );
            assert_eq!(serde_json::to_string(&messages).unwrap(), before);
        }
    }

    #[test]
    fn signed_reasoning_is_neither_counted_nor_touched() {
        let signature = "s".repeat(50_000);
        assert!(chars(&json!({"type": "thinking", "thinking": "t", "signature": signature})) < 100);
        assert!(chars(&json!({"text": "t", "thoughtSignature": signature})) < 100);
        let body = "x".repeat(5_000);
        let [_, mut anthropic, mut gemini] = write_loops(&body);
        for message in &mut anthropic {
            if message["role"] == "assistant" {
                let call = message["content"][0].clone();
                message["content"] =
                    json!([{"type": "thinking", "thinking": "t", "signature": "sig"}, call]);
            }
        }
        for message in &mut gemini {
            if message["role"] == "model" {
                message["parts"][0]["thoughtSignature"] = json!("sig");
            }
        }
        for mut messages in [anthropic, gemini] {
            let calls: Vec<Value> = messages.iter().step_by(2).cloned().collect();
            assert!(trim(&mut messages, 0, SMALL_LIMITS) > 0);
            let after: Vec<Value> = messages.iter().step_by(2).cloned().collect();
            assert_eq!(
                after, calls,
                "calls beside signed reasoning are left as they were"
            );
        }
    }

    /// The long write-heavy loop of the offline measurement: run with `--no-capture` to read it.
    #[test]
    fn a_long_write_loop_shrinks_the_next_request() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-trim", "measure");
        crate::spill::set_root(&dir.join("shake"));
        let (provider, model) = ("lumen-native", "deepseek/deepseek-v4.1-flash-eco");
        let limits = Limits::for_model(provider, model);
        let mut messages = vec![json!({"role": "user", "content": "refactor the parser"})];
        for i in 0..40 {
            let content = format!("fn step_{i}() {{}}\n").repeat(600);
            messages.push(json!({"role": "assistant", "content": null, "tool_calls": [{"id": format!("c{i}"), "type": "function",
                "function": {"name": "write_file", "arguments": json!({"path": format!("src/{i}.rs"), "content": content}).to_string()}}]}));
            messages.push(json!({"role": "tool", "tool_call_id": format!("c{i}"), "content": format!("wrote src/{i}.rs\n{}", "ok\n".repeat(400))}));
        }
        let tokens = |messages: &[Value]| {
            crate::estimate_tokens(provider, model, &serde_json::to_string(messages).unwrap())
        };
        let before = tokens(&messages);
        assert!(trim(&mut messages, 0, limits) > 0);
        let after = tokens(&messages);
        println!("in-loop write loop (40 calls): {before} -> {after} input tokens");
        assert!(after * 2 < before, "{before} -> {after}");
    }

    #[test]
    fn a_round_reads_the_same_from_each_wire_shape_and_long_texts_are_stored() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-trim", "round");
        crate::spill::set_root(&dir.join("shake"));
        let long = "line\n".repeat(RECORD_CHARS);
        let args = json!({"path": "a.rs"});
        let shapes = [
            vec![
                json!({"role": "assistant", "content": "look", "responses_items": [{"type": "reasoning"}],
                    "tool_calls": [
                        {"id": "a", "type": "function", "function": {"name": "read_file", "arguments": args.to_string()}},
                        {"id": "b", "type": "function", "function": {"name": "glob", "arguments": "{}"}}]}),
                json!({"role": "tool", "tool_call_id": "b", "content": "found"}),
                json!({"role": "tool", "tool_call_id": "a", "content": long}),
            ],
            vec![
                json!({"role": "assistant", "content": [{"type": "text", "text": "look"},
                    {"type": "tool_use", "id": "a", "name": "read_file", "input": args},
                    {"type": "tool_use", "id": "b", "name": "glob", "input": {}}]}),
                json!({"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "a", "content": [{"type": "text", "text": long}]},
                    {"type": "tool_result", "tool_use_id": "b", "content": "found"}]}),
            ],
            vec![
                json!({"role": "model", "parts": [{"text": "hm", "thought": true}, {"text": "look"},
                    {"functionCall": {"name": "read_file", "args": args}},
                    {"functionCall": {"name": "glob", "args": {}}}]}),
                json!({"role": "user", "parts": [
                    {"functionResponse": {"name": "read_file", "response": {"result": long}}},
                    {"functionResponse": {"name": "glob", "response": {"result": "found"}}}]}),
            ],
        ];
        for (at, messages) in shapes.iter().enumerate() {
            let round = tool_round(messages).unwrap();
            assert_eq!(round.text, "look", "shape {at}");
            assert_eq!(round.calls[0].arguments, args.to_string());
            assert_eq!(round.calls[1].result, "found");
            let read = &round.calls[0].result;
            assert!(read.len() < long.len());
            assert!(
                read.contains(&format!("shake:{}", crate::spill::id_of(&long))),
                "{at}"
            );
            assert_eq!(round.reasoning.len(), usize::from(at == 0));
        }
        // A call the turn ended before answering still has a result.
        assert_eq!(
            tool_round(&shapes[0][..1]).unwrap().calls[0].result,
            NOT_RUN
        );
        assert!(tool_round(&[json!({"role": "assistant", "content": "done"})]).is_none());
    }

    #[test]
    fn the_reported_count_decides_when_to_trim() {
        let mut messages: Vec<Value> = (0..4)
            .map(|i| json!({"role": "tool", "tool_call_id": i, "content": big()}))
            .collect();
        // Far over by bytes, yet the provider counted few tokens (cached or compact text).
        let counted = SMALL_LIMITS.reported(500, messages.len());
        assert_eq!(trim(&mut messages.clone(), 0, counted), 0);
        // Small by bytes of what was appended, yet the provider counted past the limit.
        let counted = SMALL_LIMITS.reported(3_000, messages.len());
        assert!(trim(&mut messages, 0, counted) > 0);
    }

    #[test]
    fn a_small_transcript_is_left_alone() {
        let mut messages = vec![json!({"role": "tool", "content": big()})];
        assert_eq!(trim(&mut messages, 0, Limits::for_budget(100_000)), 0);
    }

    #[test]
    fn the_third_identical_failure_is_named_and_the_eighth_stops() {
        let mut guard = RepeatGuard::default();
        let outcomes: Vec<Repeat> = (0..8)
            .map(|_| guard.note("read_file", "{}", "no such file", true))
            .collect();
        assert_eq!(outcomes[1], Repeat::No);
        assert!(matches!(outcomes[2], Repeat::Remind(_)));
        assert_eq!(outcomes[7], Repeat::Stop);
        assert_eq!(guard.note("read_file", "{}", "ok", false), Repeat::No);
    }
}
