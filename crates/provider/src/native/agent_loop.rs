mod calls;
mod mcp;
mod steps;
mod totals;
use calls::{StepContext, collect_calls, parse_args, row_id, run_call, run_reads_together};
pub(crate) use mcp::start_mcp;
use steps::run_steps;
use totals::{ChatBody, Totals};

use super::error::ToolError;

use crate::config::truncate_chars;

use crate::emit::{cancelled, check_cancel, fail, is_cancelled};

use crate::model_table::{ModelPricing, model_info};

use crate::native::approval::{
    asks_first, edited_files, execute_tool_traced, plan_denial_detail, plan_denied,
    post_edit_errors, preview_for_call, request_approval, requires_approval,
};

use crate::native::context::{
    Limits, Repeat, RepeatGuard, chars, head_tail, is_context_overflow, trim_after_overflow,
};

use crate::native::defs::{approval_detail, tool_definitions_for, tool_summary};

use crate::native::fs_tools::ToolOutcome;

use crate::native::gate::{self, Gates};

use crate::native::roots::{absolute_changes, absolute_preview, label_output, root_for_call};

use crate::native::stream;

use crate::native::subagents::{Sibling, TaskCall, Transport, run_batch};

use crate::native::tool_json::parse_tool_arguments;

use crate::openai_compat::cost_with_cache_write;

use crate::prefix::PrefixWatch;

use crate::registry::{
    FailureKind, classify_error, delay_before_retry, retry_base_ms, retry_jitter,
};

use crate::types::{ChatEvent, ChatRequest, HarnessMode, ProviderError, Role, ToolActivity};

use crate::wire::{content_text, messages_json, reasoning_text, usage_numbers};

use lumen_common::ToolStatus;

use lumen_workspace::tool_pipeline::{Outcome, Pipeline, ToolCall};

use serde::Serialize;

use serde_json::{Value, json};

/// Model round trips (each may run tools) per user message unless `LUMEN_NATIVE_MAX_TURNS` says otherwise.
pub(crate) const DEFAULT_MAX_TURNS: usize = 50;

const MAX_TURNS_LIMIT: usize = 200;

/// Requests one subagent makes for one model turn before a transient failure ends it.
const SUBAGENT_ATTEMPTS: u32 = 4;

/// Longest tool result kept in the transcript and replayed on later turns.
const TOOL_RESULT_KEEP_CHARS: usize = 2_000;

/// Bound a tool result for the persisted transcript; errors usually sit at the end.
pub(super) fn bounded_tool_result(text: &str) -> String {
    head_tail(text, TOOL_RESULT_KEEP_CHARS)
}

/// `LUMEN_NATIVE_MAX_TURNS` (1..=200) or the default.
pub(crate) fn max_turns() -> usize {
    parse_max_turns(
        lumen_common::proc::login_env::var("LUMEN_NATIVE_MAX_TURNS")
            .ok()
            .as_deref(),
    )
}

pub(crate) fn parse_max_turns(raw: Option<&str>) -> usize {
    raw.and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|turns| (1..=MAX_TURNS_LIMIT).contains(turns))
        .unwrap_or(DEFAULT_MAX_TURNS)
}

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

/// One tool call of the model, with its arguments as sent.
struct PendingCall {
    id: String,
    name: String,
    args_string: String,
    args_value: Value,
}

/// Screenshots the model keeps after a cut; older ones only cost upload and context.
pub(crate) const KEEP_TOOL_IMAGES: usize = 2;

/// Screenshots that accumulate before the next cut. Dropping one on every turn would change the
/// request prefix every time and miss the provider's prompt cache; cutting in batches keeps the
/// prefix stable for several turns.
const PRUNE_AT_IMAGES: usize = 5;

/// How many of the oldest of `total` screenshots to drop now.
pub(crate) fn images_to_drop(total: usize) -> usize {
    if total >= PRUNE_AT_IMAGES {
        total - KEEP_TOOL_IMAGES
    } else {
        0
    }
}

/// Start of the user message that carries the screenshots of one round of tool calls.
const SCREENSHOT_NOTE: &str = "Screenshots returned by the tool calls above, in order.";

/// Chat completions only allows text in `tool` messages, so move the images of the messages
/// from `start` into one `user` message after them, then drop old images in batches.
fn lift_tool_images(messages: &mut Vec<Value>, start: usize) {
    let mut images: Vec<Value> = Vec::new();
    for message in messages.iter_mut().skip(start) {
        let content = &mut message["content"];
        let Value::Array(parts) = content else {
            continue;
        };
        let (mut found, text): (Vec<Value>, Vec<Value>) = std::mem::take(parts)
            .into_iter()
            .partition(|part| part["type"] == "image_url");
        images.append(&mut found);
        *content = text
            .into_iter()
            .next()
            .map_or_else(|| json!(""), |mut part| part["text"].take());
    }
    if images.is_empty() {
        return;
    }
    images.insert(0, json!({"type": "text", "text": SCREENSHOT_NOTE}));
    messages.push(json!({"role": "user", "content": images}));
    let mut shots: Vec<&mut Value> = messages
        .iter_mut()
        .filter(|message| {
            message["role"] == "user" && message["content"][0]["text"] == SCREENSHOT_NOTE
        })
        .filter_map(|message| message["content"].as_array_mut())
        .flat_map(|parts| parts.iter_mut())
        .filter(|part| part["type"] == "image_url")
        .collect();
    let drop = images_to_drop(shots.len());
    for part in shots.iter_mut().take(drop) {
        **part = json!({"type": "text", "text": "[older screenshot removed]"});
    }
}

/// Stable per conversation: the folder and the first thing the user asked.
fn cache_key(root: &std::path::Path, request: &ChatRequest) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    root.hash(&mut hasher);
    request
        .messages
        .iter()
        .find(|message| message.role == Role::User)
        .map(|message| &message.content)
        .hash(&mut hasher);
    format!("lumen-{:016x}", hasher.finish())
}

pub(crate) fn send_native(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    send_native_depth(agent, base, key, request, emit, 0, None)
}

#[allow(
    clippy::too_many_arguments,
    reason = "transport, request, subagent context and the sink are all explicit"
)]
pub(super) fn send_native_depth(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
    depth: usize,
    // A subagent gets its link to the batch and the gates the turn started with.
    child: Option<(&Sibling, &std::sync::Arc<Gates>)>,
) -> Result<(), ProviderError> {
    let sibling = child.map(|(sibling, _)| sibling);
    if request.cwd.as_os_str().is_empty() {
        return fail(
            emit,
            ProviderError::Other("working directory is empty".to_string()),
        );
    }
    let root = match lumen_common::paths::canonicalize(&request.cwd) {
        Ok(p) => p,
        Err(err) => {
            return fail(
                emit,
                ProviderError::Io {
                    context: "could not resolve working directory",
                    source: err,
                },
            );
        }
    };
    check_cancel(request, emit)?;
    let gates = match child {
        Some((_, gates)) => std::sync::Arc::clone(gates),
        None if request.side || super::routing::current().isolated => std::sync::Arc::default(),
        None => std::sync::Arc::new(Gates::load(&root, &request.extra_roots)),
    };

    let mut totals = Totals {
        live: sibling.is_some(),
        pricing: model_info(&request.provider, &request.model).pricing,
        ..Totals::default()
    };
    // One vault per turn, shared with its subagents and overwritten when the turn ends.
    let vault = if depth == 0 {
        super::user_input::Vault::default()
    } else {
        super::user_input::current()
    };
    let ended = super::user_input::scope(&vault, || {
        run_steps(
            agent,
            base,
            key,
            request,
            &root,
            depth,
            sibling,
            &gates,
            &mut totals,
            emit,
        )
    });
    // Every exit reports what was billed, and before the event that ends the turn.
    totals.emit(emit);
    match ended {
        Ok(text) => {
            emit(ChatEvent::Done { text });
            Ok(())
        }
        Err(ProviderError::Cancelled) => cancelled(emit),
        Err(err) => fail(emit, err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_response_that_wrote_the_prompt_cache_is_priced_with_the_write_rate() {
        let mut totals = Totals {
            live: true,
            pricing: ModelPricing::new(2.0, 0.2, 12.0).with_cache_write(2.5),
            ..Totals::default()
        };
        let mut events = Vec::new();
        let written = json!({
            "prompt_tokens": 1_000_000,
            "completion_tokens": 0,
            "prompt_tokens_details": {"cached_tokens": 0, "cache_write_tokens": 1_000_000}
        });
        totals.add(&written, &mut |event| events.push(event));
        // A million input tokens at 2.0 plus the write premium of 0.5 per million.
        assert!((totals.cost - 2.5).abs() < 1e-9, "cost {}", totals.cost);
        assert!(matches!(
            events.first(),
            Some(ChatEvent::CacheWrite { tokens: 1_000_000 })
        ));
        assert!(
            matches!(events.get(1), Some(ChatEvent::Usage { cost_usd, .. }) if (cost_usd - 2.5).abs() < 1e-9)
        );

        // Without a cache write a priced model is billed at the table rate: 1,000 input tokens
        // at 2.0 and 10 output tokens at 12.0 per million.
        let mut plain = Totals {
            pricing: ModelPricing::new(2.0, 0.2, 12.0).with_cache_write(2.5),
            ..Totals::default()
        };
        let mut none = Vec::new();
        plain.add(
            &json!({"prompt_tokens": 1_000, "completion_tokens": 10}),
            &mut |event| none.push(event),
        );
        assert!((plain.cost - 0.00212).abs() < 1e-12, "cost {}", plain.cost);
        assert!(
            none.is_empty(),
            "a non-live total emits nothing per response"
        );

        // An unpriced model still leaves pricing to the registry.
        let mut unpriced = Totals::default();
        unpriced.add(
            &json!({"prompt_tokens": 1_000, "completion_tokens": 10}),
            &mut |event| none.push(event),
        );
        assert_eq!(unpriced.cost, 0.0);
    }

    #[test]
    fn a_total_prices_the_steps_that_wrote_nothing() {
        // Step one writes the prompt cache, step two reads it back. The server reports no cost,
        // so the loop must price both steps, not only the one that wrote the cache: a nonzero
        // total stops the registry from pricing the rest itself.
        let pricing = ModelPricing::new(2.0, 0.2, 12.0).with_cache_write(2.5);
        let mut totals = Totals {
            pricing,
            ..Totals::default()
        };
        let mut sink = |_: ChatEvent| {};
        totals.add(
            &json!({
                "prompt_tokens": 1_000_000,
                "completion_tokens": 0,
                "prompt_tokens_details": {"cached_tokens": 0, "cache_write_tokens": 1_000_000}
            }),
            &mut sink,
        );
        totals.add(
            &json!({
                "prompt_tokens": 1_000_000,
                "completion_tokens": 100_000,
                "prompt_tokens_details": {"cached_tokens": 1_000_000}
            }),
            &mut sink,
        );
        // 2.5 for the write step; 0.2 cached input plus 1.2 output for the read step.
        let expected = 2.5 + 0.2 + 1.2;
        assert!(
            (totals.cost - expected).abs() < 1e-9,
            "cost {}",
            totals.cost
        );
    }

    #[test]
    fn tool_screenshots_move_to_a_user_message_and_old_ones_are_dropped() {
        let shot = || {
            json!({"role": "tool", "content": [
                {"type": "text", "text": "shot"},
                {"type": "image_url", "image_url": {"url": "data:"}}
            ]})
        };
        let mut messages = Vec::new();
        for _ in 0..5 {
            let start = messages.len();
            messages.push(shot());
            lift_tool_images(&mut messages, start);
        }
        let kinds: Vec<&str> = messages
            .iter()
            .filter(|message| message["role"] == "user")
            .filter_map(|message| message["content"][1]["type"].as_str())
            .collect();
        // Nothing is cut until the fifth image, then only the newest two stay.
        assert_eq!(kinds, ["text", "text", "text", "image_url", "image_url"]);
        assert!(
            messages
                .iter()
                .filter(|message| message["role"] == "tool")
                .all(|message| message["content"] == "shot")
        );
    }
}
