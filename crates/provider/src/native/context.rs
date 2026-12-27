//! Keeping the request of a tool loop small: head-and-tail bounding, clearing of old tool
//! results, overflow detection and repeated-failure detection. Shared by the native loop and the
//! direct API adapters, whose transcripts differ only in where a tool result sits.

use serde_json::{Value, json};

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
}

impl Limits {
    pub(crate) fn for_budget(input_tokens: usize) -> Self {
        let trigger = input_tokens.saturating_mul(CHARS_PER_TOKEN) / 100 * TRIGGER_PERCENT;
        Self {
            trigger,
            keep: KEEP_CHARS.min(trigger / 2),
            min_saving: MIN_SAVING_CHARS.min(trigger / 5),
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
        }
    }
}

/// Approximate size of a request part; inline images count as a fixed amount.
pub(crate) fn chars(value: &Value) -> usize {
    match value {
        Value::String(text) if text.starts_with("data:") => IMAGE_CHARS,
        Value::String(text) => text.len(),
        Value::Array(items) => items.iter().map(chars).sum(),
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| {
                key.len()
                    + if key == "data" && value.is_string() {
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

/// Replace old tool results with a stub, in one batch, once the request passes the limit.
/// `fixed` is the size of what is not in `messages` (system prompt and tool definitions).
/// Returns how many results were cleared.
pub(crate) fn trim(messages: &mut [Value], fixed: usize, limits: Limits) -> usize {
    let size = fixed + messages.iter().map(chars).sum::<usize>();
    if size <= limits.trigger {
        return 0;
    }
    let mut slots = result_slots(messages);
    let mut recent = 0usize;
    let mut cut = slots.len();
    // The newest result always stays.
    for (index, slot) in slots.iter().enumerate().rev() {
        recent += slot.as_str().map_or(0, str::len);
        if recent > limits.keep && index + 1 < slots.len() {
            break;
        }
        cut = index;
    }
    let clearable = |text: &str| text.len() > SMALL_RESULT_CHARS && !text.starts_with(CLEARED);
    let saving: usize = slots[..cut]
        .iter()
        .filter_map(|slot| slot.as_str())
        .filter(|text| clearable(text))
        .map(|text| text.len() - CLEARED.len() - CLEARED_HINT_CHARS)
        .sum();
    if saving < limits.min_saving {
        return 0;
    }
    let mut cleared = 0;
    for slot in slots.iter_mut().take(cut) {
        let Some(text) = slot.as_str().filter(|text| clearable(text)) else {
            continue;
        };
        let hint: String = text
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(CLEARED_HINT_CHARS)
            .collect();
        **slot = json!(format!("{CLEARED}\n{hint}"));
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
