//! Direct Anthropic Messages API provider: streaming SSE, tool use, images, prompt caching
//! (`cache_control`) and extended thinking.

mod request;

pub(crate) use request::request_body;
use request::{history_messages, mark_cache};

use crate::native::{
    Limits, chars, images_to_drop, is_context_overflow, split_image_result, trim_after_overflow,
};
use crate::wire::{
    CONTINUE_PROMPT, CallIds, Stop, call_arguments, closing_text, emit_stop_notice, stop_message,
    stop_of,
};
use lumen_core::session::ToolRound;

use serde_json::{Value, json};

use crate::config::{self, truncate_chars};
use crate::direct::{LoopEnd, LoopUsage, ToolRuntime, function_object};
use crate::emit::{cancelled, check_cancel, fail, is_cancelled};
use crate::http::{Retries, cut_stream, emit_response_headers, exchange, is_success, parse_event};
use crate::model_table::{ClaudeThinking, claude_model, model_error};
use crate::types::{
    ChatEvent, ChatMessage, ChatRequest, Effort, ImageAttachment, ModelSpec, ProviderError, Role,
};

pub(crate) const PROVIDER_ID: &str = "anthropic";
/// Protocol revision sent with every Messages request.
const ANTHROPIC_VERSION: &str = "2023-06-01";
/// Response body budget for a non-streamed fallback answer.
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
/// Most tool calls accepted from one assistant message.
const MAX_TOOL_CALLS: usize = 64;
/// Largest tool input assembled from streamed `input_json_delta` pieces.
const MAX_TOOL_INPUT_BYTES: usize = 1024 * 1024;
/// Largest text/thought accumulated in one turn.
const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Base output budget of a request without thinking.
const DEFAULT_MAX_TOKENS: u32 = 8192;
/// Output tokens left for the answer after the thinking budget.
const ANSWER_TOKENS: u32 = 4096;

pub(crate) fn models() -> Vec<ModelSpec> {
    let keys = config::direct_api_keys(PROVIDER_ID);
    let has_key = !keys.is_empty();
    let note = if has_key {
        String::new()
    } else {
        "ANTHROPIC_API_KEY not found in environment, provider config or ~/.omp/agent/.env"
            .to_string()
    };
    config::direct_api_models(PROVIDER_ID)
        .into_iter()
        .map(|(id, label)| ModelSpec {
            provider: PROVIDER_ID.to_string(),
            provider_label: "Anthropic".to_string(),
            id,
            label,
            efforts: Effort::for_provider(PROVIDER_ID),
            available: has_key,
            note: note.clone(),
            agentic: false,
        })
        .collect()
}

/// Send one request through the Messages API at `base` with `key`.
pub(crate) fn send_anthropic_at(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    check_cancel(request, emit)?;
    match run_loop(agent, base, key, request, emit) {
        Err(ProviderError::Cancelled) => cancelled(emit),
        Err(err) => fail(emit, err),
        Ok(()) => Ok(()),
    }
}

fn run_loop(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let mut used = LoopUsage {
        pricing: Some(crate::model_table::model_info(PROVIDER_ID, &request.model).pricing),
        ..LoopUsage::default()
    };
    let ended = run_turns(agent, base, key, request, &mut used, emit);
    // Every exit reports what was billed, and before the event that ends the turn.
    used.emit(emit);
    ended.map(|end| end.emit(emit))
}

fn run_turns(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    used: &mut LoopUsage,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<LoopEnd, ProviderError> {
    let mut runtime = ToolRuntime::start(request, emit)?;
    let mut messages = history_messages(request);
    let mut last_text = String::new();
    let max_turns = crate::native::max_turns();
    let limits = Limits::for_model(PROVIDER_ID, &request.model);
    let mut overflowed = false;
    let prefix = crate::prefix::PrefixWatch::new(request);
    // The input tokens of the last request and the messages it held.
    let mut counted = (0, 0);
    let mut retries = Retries::default();
    // Text of this reply that a cut answer left, and whether its one continue round is used.
    let mut carried = String::new();
    let mut continued = false;
    // The tool definitions of the last request.
    let mut sent_tools: Option<Vec<Value>> = None;
    for turn in 0..max_turns {
        if is_cancelled(request) {
            return Err(ProviderError::Cancelled);
        }
        if used.over_budget(request, emit) {
            return runtime.unmet_stop().map_or(
                Ok(LoopEnd {
                    status: None,
                    text: last_text,
                }),
                Err,
            );
        }
        let tools = if request.side {
            Vec::new()
        } else {
            runtime.definitions()
        };
        let fixed = tools.iter().map(chars).sum::<usize>() + request.system.len();
        if runtime.trim(&mut messages, fixed, limits.reported(counted.0, counted.1))? > 0 {
            forget_stale_thinking(&mut messages, &request.model);
            mark_cache(&mut messages);
        }
        // Signed thinking is bound to the tool list it was written under.
        if sent_tools.as_ref().is_some_and(|sent| *sent != tools) {
            forget_stale_thinking(&mut messages, &request.model);
        }
        let body = request_body(request, &messages, &tools);
        sent_tools = Some(tools);
        if let Some(prefix) = &prefix {
            prefix.observe(request, &body["tools"], &messages, emit);
        }
        let mut shown = String::new();
        let turn_result = match stream_turn(agent, base, key, &body, request, emit, &mut shown) {
            Err(err)
                if !overflowed
                    && is_context_overflow(&err)
                    && trim_after_overflow(&mut messages) =>
            {
                overflowed = true;
                counted = (0, 0);
                forget_stale_thinking(&mut messages, &request.model);
                mark_cache(&mut messages);
                continue;
            }
            Err(err) if retries.wait(&err, &request.cancel, emit)? => {
                // What was shown stays: the model is asked to go on from there.
                if !shown.is_empty() {
                    carried.push_str(&shown);
                    push_cut_answer(&mut messages, &shown);
                }
                continue;
            }
            other => other?,
        };
        retries = Retries::default();
        let TurnResult {
            text,
            tool_calls,
            stop_reason,
            input_tokens,
            output_tokens,
            cached_tokens,
            cache_write_tokens,
            assistant_content,
        } = turn_result;
        counted = (input_tokens, messages.len());
        used.add(input_tokens, output_tokens, cached_tokens);
        used.cache_write = used.cache_write.saturating_add(cache_write_tokens);
        let stop = stop_of(stop_reason.as_deref());
        // The calls of a cut answer may be cut too: none of them runs.
        if stop == Stop::Length && !continued {
            continued = true;
            carried.push_str(&text);
            last_text.clone_from(&carried);
            push_cut_answer(&mut messages, &text);
            continue;
        }
        let text = std::mem::take(&mut carried) + &text;
        if !text.is_empty() {
            last_text = text;
        }
        continued = false;
        let mut assistant_content = assistant_content;
        let mut tool_calls = tool_calls;
        // A reply that was cut or refused is told to the user, and its calls do not run.
        if let Some(message) = stop_message(&stop) {
            emit_stop_notice(emit, message);
            tool_calls.clear();
            assistant_content.retain(|block| block["type"] != "tool_use");
        }
        // A side request offers no tools: whatever the model asks for is not run.
        if tool_calls.is_empty() || request.side {
            if let Some(feedback) = runtime.stop_check(request, emit)? {
                messages.push(json!({"role": "assistant", "content": assistant_content}));
                messages.push(json!({"role": "user", "content": feedback}));
                mark_cache(&mut messages);
                continue;
            }
            return Ok(LoopEnd {
                status: None,
                text: last_text,
            });
        }
        messages.push(json!({"role": "assistant", "content": assistant_content}));
        let mut results: Vec<Value> = Vec::new();
        for call in tool_calls {
            let result = runtime.execute(request, &call.id, &call.name, &call.input, emit);
            results.push(json!({
                "type": "tool_result",
                "tool_use_id": call.id,
                "content": tool_result_content(&result),
            }));
        }
        messages.push(json!({"role": "user", "content": results}));
        if let Some(round) = crate::native::tool_round(&messages[messages.len() - 2..]) {
            emit(ChatEvent::ToolRound(round));
        }
        if prune_tool_images(&mut messages) {
            forget_stale_thinking(&mut messages, &request.model);
        }
        mark_cache(&mut messages);
        if runtime.stuck {
            return Err(ProviderError::Api(
                "the agent repeated the same failing tool call and was stopped".to_string(),
            ));
        }
        if turn + 1 == max_turns {
            break;
        }
    }
    if let Some(error) = runtime.unmet_stop() {
        return Err(error);
    }
    if last_text.is_empty() {
        Err(ProviderError::Api(format!(
            "agent reached the {max_turns}-turn limit without a final answer"
        )))
    } else {
        Ok(LoopEnd {
            status: Some(format!(
                "Paused after {max_turns} tool turns; send \"continue\" to keep going"
            )),
            text: last_text,
        })
    }
}

/// Send back the text of an answer that was cut, and ask for the rest.
fn push_cut_answer(messages: &mut Vec<Value>, text: &str) {
    if !text.is_empty() {
        messages.push(json!({"role": "assistant", "content": [{"type": "text", "text": text}]}));
    }
    messages.push(json!({"role": "user", "content": [{"type": "text", "text": CONTINUE_PROMPT}]}));
    mark_cache(messages);
}

struct ToolCall {
    id: String,
    name: String,
    input: Value,
}

struct TurnResult {
    text: String,
    tool_calls: Vec<ToolCall>,
    stop_reason: Option<String>,
    input_tokens: u64,
    output_tokens: u64,
    cached_tokens: u64,
    cache_write_tokens: u64,
    assistant_content: Vec<Value>,
}

#[derive(Default)]
struct Block {
    kind: String,
    text: String,
    thinking: String,
    signature: String,
    /// The opaque payload of a `redacted_thinking` block.
    data: String,
    id: String,
    name: String,
    input_json: String,
    input_start: Option<Value>,
}

fn stream_turn(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    body: &Value,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
    shown: &mut String,
) -> Result<TurnResult, ProviderError> {
    let url = format!("{}/v1/messages", base.trim_end_matches('/'));
    let builder = agent
        .post(&url)
        .header("x-api-key", key)
        .header("anthropic-version", ANTHROPIC_VERSION)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream");
    let mut resp = exchange(builder, body, &request.cancel, MAX_BODY_BYTES, None)?;
    emit_response_headers(&resp.headers, emit);
    if !is_success(resp.status) {
        let model = body["model"].as_str().unwrap_or_default();
        return Err(model_error(resp.failure(), PROVIDER_ID, model));
    }
    if !resp.is_stream {
        let value = parse_event(&resp.text()?)?;
        if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
            return Err(stream_fault(error));
        }
        return turn_from_message(&value, emit, shown);
    }
    let mut blocks: Vec<Block> = Vec::new();
    let mut text = String::new();
    let mut input_tokens = 0u64;
    let mut output_tokens = 0u64;
    let mut cached_tokens = 0u64;
    let mut cache_write_tokens = 0u64;
    let mut stop_reason: Option<String> = None;
    let mut saw_message_stop = false;
    while let Some(payload) = resp.next()? {
        let payload = payload.trim();
        if payload.is_empty() {
            continue;
        }
        let value = parse_event(payload)?;
        match value.get("type").and_then(Value::as_str).unwrap_or("") {
            "message_start" => {
                if let Some(usage) = value.pointer("/message/usage") {
                    let (input, cached, output, written) = anthropic_usage(usage);
                    input_tokens = input_tokens.saturating_add(input);
                    cached_tokens = cached_tokens.saturating_add(cached);
                    output_tokens = output_tokens.saturating_add(output);
                    cache_write_tokens = cache_write_tokens.saturating_add(written);
                }
            }
            "content_block_start" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if index >= MAX_TOOL_CALLS {
                    return Err(ProviderError::Parse(format!(
                        "more than {MAX_TOOL_CALLS} content blocks in one message"
                    )));
                }
                if blocks.len() <= index {
                    blocks.resize_with(index + 1, Block::default);
                }
                let block = &value["content_block"];
                let slot = &mut blocks[index];
                slot.kind = block
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                match slot.kind.as_str() {
                    "text" => {
                        if let Some(initial) = block.get("text").and_then(Value::as_str)
                            && !initial.is_empty()
                        {
                            append_text(&mut text, initial)?;
                            slot.text.push_str(initial);
                            emit_piece(emit, initial, shown);
                        }
                    }
                    "thinking" => {
                        if let Some(initial) = block.get("thinking").and_then(Value::as_str)
                            && !initial.is_empty()
                        {
                            slot.thinking.push_str(initial);
                            emit(ChatEvent::Thought(initial.to_string()));
                        }
                    }
                    "redacted_thinking" => {
                        slot.data = block
                            .get("data")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                    }
                    "tool_use" => {
                        slot.id = block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        slot.name = block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        slot.input_start = block.get("input").cloned();
                    }
                    other => {
                        slot.kind = if other.is_empty() {
                            "text".to_string()
                        } else {
                            other.to_string()
                        };
                    }
                }
            }
            "content_block_delta" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if index >= MAX_TOOL_CALLS {
                    return Err(ProviderError::Parse(format!(
                        "more than {MAX_TOOL_CALLS} content blocks in one message"
                    )));
                }
                if blocks.len() <= index {
                    blocks.resize_with(index + 1, Block::default);
                }
                let delta = &value["delta"];
                match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                    "text_delta" => {
                        if let Some(piece) = delta.get("text").and_then(Value::as_str)
                            && !piece.is_empty()
                        {
                            append_text(&mut text, piece)?;
                            blocks[index].text.push_str(piece);
                            emit_piece(emit, piece, shown);
                        }
                    }
                    "thinking_delta" => {
                        if let Some(piece) = delta.get("thinking").and_then(Value::as_str)
                            && !piece.is_empty()
                        {
                            let slot = &mut blocks[index];
                            if slot.thinking.len().saturating_add(piece.len()) > MAX_TEXT_BYTES {
                                return Err(ProviderError::Parse(format!(
                                    "thinking exceeds {MAX_TEXT_BYTES} bytes"
                                )));
                            }
                            slot.thinking.push_str(piece);
                            emit(ChatEvent::Thought(piece.to_string()));
                        }
                    }
                    "signature_delta" => {
                        if let Some(piece) = delta.get("signature").and_then(Value::as_str) {
                            blocks[index].signature.push_str(piece);
                        }
                    }
                    "input_json_delta" => {
                        if let Some(piece) = delta.get("partial_json").and_then(Value::as_str) {
                            let slot = &mut blocks[index];
                            if slot.input_json.len().saturating_add(piece.len())
                                > MAX_TOOL_INPUT_BYTES
                            {
                                return Err(ProviderError::Parse(format!(
                                    "tool input exceeds {MAX_TOOL_INPUT_BYTES} bytes"
                                )));
                            }
                            slot.input_json.push_str(piece);
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(delta) = value.get("delta")
                    && let Some(reason) = delta.get("stop_reason").and_then(Value::as_str)
                {
                    stop_reason = Some(reason.to_string());
                }
                if let Some(usage) = value.get("usage") {
                    if let Some(output) = usage.get("output_tokens").and_then(Value::as_u64) {
                        output_tokens = output_tokens.max(output);
                    }
                    if let Some(input) = usage.get("input_tokens").and_then(Value::as_u64)
                        && input > 0
                    {
                        input_tokens = input_tokens.max(input);
                    }
                }
            }
            "message_stop" => {
                saw_message_stop = true;
                break;
            }
            "error" => return Err(stream_fault(&value["error"])),
            "ping" | "content_block_stop" => {}
            _ => {}
        }
    }
    if !saw_message_stop && stop_reason.is_none() {
        return Err(cut_stream("stream ended without message_stop"));
    }
    let mut tool_calls = Vec::new();
    let mut assistant_content: Vec<Value> = Vec::new();
    for block in blocks {
        match block.kind.as_str() {
            "text" if !block.text.is_empty() => {
                assistant_content.push(json!({"type": "text", "text": block.text}));
            }
            "thinking" => {
                let mut entry = json!({"type": "thinking", "thinking": block.thinking});
                if !block.signature.is_empty() {
                    entry["signature"] = Value::String(block.signature);
                }
                assistant_content.push(entry);
            }
            // The API requires it back, unchanged, in a turn that goes on.
            "redacted_thinking" => {
                assistant_content.push(json!({"type": "redacted_thinking", "data": block.data}));
            }
            // A call of a cut answer is dropped, whatever is left of its input.
            "tool_use" if stop_of(stop_reason.as_deref()) != Stop::Length => {
                let input = if block.input_json.trim().is_empty() {
                    block.input_start.unwrap_or_else(|| json!({}))
                } else {
                    serde_json::from_str::<Value>(&block.input_json).map_err(|err| {
                        ProviderError::Parse(format!("invalid tool input JSON: {err}"))
                    })?
                };
                assistant_content.push(json!({
                    "type": "tool_use",
                    "id": block.id,
                    "name": block.name,
                    "input": input,
                }));
                tool_calls.push(ToolCall {
                    id: block.id,
                    name: block.name,
                    input,
                });
            }
            _ => {}
        }
    }
    Ok(TurnResult {
        text,
        tool_calls,
        stop_reason,
        input_tokens,
        output_tokens,
        cached_tokens,
        cache_write_tokens,
        assistant_content,
    })
}

fn turn_from_message(
    value: &Value,
    emit: &mut dyn FnMut(ChatEvent),
    shown: &mut String,
) -> Result<TurnResult, ProviderError> {
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    let mut assistant_content = Vec::new();
    let mut thought_emitted = false;
    for block in value
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match block.get("type").and_then(Value::as_str).unwrap_or("") {
            "text" => {
                if let Some(piece) = block.get("text").and_then(Value::as_str)
                    && !piece.is_empty()
                {
                    append_text(&mut text, piece)?;
                    emit_piece(emit, piece, shown);
                }
                assistant_content.push(block.clone());
            }
            "thinking" => {
                if let Some(thought) = block.get("thinking").and_then(Value::as_str)
                    && !thought.is_empty()
                {
                    if thought_emitted {
                        emit(ChatEvent::Thought("\n".to_string()));
                    }
                    thought_emitted = true;
                    emit(ChatEvent::Thought(thought.to_string()));
                }
                assistant_content.push(block.clone());
            }
            "redacted_thinking" => assistant_content.push(block.clone()),
            "tool_use" => {
                let id = block
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let name = block
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                assistant_content.push(block.clone());
                tool_calls.push(ToolCall { id, name, input });
            }
            _ => {}
        }
    }
    let usage = value.get("usage").cloned().unwrap_or(Value::Null);
    let (input_tokens, cached_tokens, output_tokens, cache_write_tokens) = anthropic_usage(&usage);
    Ok(TurnResult {
        text,
        tool_calls,
        stop_reason: value
            .get("stop_reason")
            .and_then(Value::as_str)
            .map(str::to_string),
        input_tokens,
        output_tokens,
        cached_tokens,
        cache_write_tokens,
        assistant_content,
    })
}

/// `(input_tokens including cache traffic, cache_read tokens, output_tokens, cache_write
/// tokens)`.
fn anthropic_usage(usage: &Value) -> (u64, u64, u64, u64) {
    let direct = usage
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let created = usage
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let read = usage
        .get("cache_read_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output = usage
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    (
        direct.saturating_add(created).saturating_add(read),
        read,
        output,
        created,
    )
}

fn append_text(text: &mut String, piece: &str) -> Result<(), ProviderError> {
    if text.len().saturating_add(piece.len()) > MAX_TEXT_BYTES {
        return Err(ProviderError::Parse(format!(
            "response exceeds {MAX_TEXT_BYTES} bytes"
        )));
    }
    text.push_str(piece);
    Ok(())
}

fn emit_piece(emit: &mut dyn FnMut(ChatEvent), piece: &str, shown: &mut String) {
    shown.push_str(piece);
    emit(ChatEvent::Delta(piece.to_string()));
}

/// An `error` object of the API, with the status its type stands for, so a passing one is retried.
fn stream_fault(error: &Value) -> ProviderError {
    ProviderError::Stream {
        message: crate::wire::error_text_from_value(error),
        status: match error["type"].as_str() {
            Some("overloaded_error") => Some(529),
            Some("api_error") => Some(500),
            Some("rate_limit_error") => Some(429),
            _ => None,
        },
    }
}

/// A tool result as content blocks, with its screenshot as an image block.
fn tool_result_content(result: &str) -> Value {
    let (text, image) = split_image_result(result);
    let text = truncate_chars(text, 200_000);
    match image {
        Some((mime, data)) => json!([
            {"type": "text", "text": text},
            {"type": "image", "source": {"type": "base64", "media_type": mime, "data": data}}
        ]),
        None => Value::String(text),
    }
}

/// After earlier content was rewritten: drop the signed reasoning of the turn. Models with
/// preserved thinking bind each thinking block to everything before it and refuse a request where
/// that changed; leaving all of the blocks out is accepted. The other models have no such check
/// and keep their reasoning. A model the table does not know is taken to check.
fn forget_stale_thinking(messages: &mut [Value], model: &str) {
    if claude_model(model).is_some_and(|model| !model.preserved_thinking) {
        return;
    }
    for blocks in messages
        .iter_mut()
        .filter(|message| message["role"] == "assistant")
        .filter_map(|message| message["content"].as_array_mut())
    {
        blocks.retain(|block| block["type"] != "thinking" && block["type"] != "redacted_thinking");
    }
}

/// Drop old tool screenshots in batches, so the cached request prefix stays stable. True when
/// any went.
fn prune_tool_images(messages: &mut [Value]) -> bool {
    let mut images: Vec<&mut Value> = messages
        .iter_mut()
        .filter_map(|message| message["content"].as_array_mut())
        .flat_map(|blocks| blocks.iter_mut())
        .filter(|block| block["type"] == "tool_result")
        .filter_map(|block| block["content"].as_array_mut())
        .flat_map(|parts| parts.iter_mut())
        .filter(|part| part["type"] == "image")
        .collect();
    let drop = images_to_drop(images.len());
    for part in images.iter_mut().take(drop) {
        **part = json!({"type": "text", "text": "[older screenshot removed]"});
    }
    drop > 0
}

#[cfg(test)]
mod cache_mark_tests {
    use super::*;

    #[test]
    fn recorded_rounds_are_sent_back_as_calls_and_results() {
        let exchange = |id: &str| lumen_core::session::ToolExchange {
            id: id.to_string(),
            name: "read_file".into(),
            arguments: r#"{"path":"a.rs"}"#.into(),
            result: "body".into(),
        };
        let said = |role, content: &str, rounds| ChatMessage {
            role,
            content: content.to_string(),
            images: Vec::new(),
            rounds,
        };
        // Ids are unique across the request and hold only the characters the API takes.
        let round = ToolRound {
            text: "look".into(),
            reasoning: Vec::new(),
            calls: vec![exchange("f.read:0"), exchange("f.read:0")],
            rows: 0,
        };
        let mut request = ChatRequest::for_test();
        request.messages = vec![
            said(Role::User, "one", Vec::new()),
            said(Role::Assistant, "", vec![round]),
            said(Role::User, "two", Vec::new()),
        ];
        let messages = history_messages(&request);
        let ids: Vec<&str> = messages[1]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|block| block["id"].as_str())
            .collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
        assert!(ids.iter().all(|id| !id.contains(['.', ':'])), "{ids:?}");
        assert_eq!(messages[1]["content"][1]["input"]["path"], "a.rs");
        assert_eq!(messages[2]["content"][1]["tool_use_id"], ids[1]);
        // A turn that ended on its calls still closes before the next prompt.
        assert_eq!(messages.len(), 5);
        assert_eq!(messages[3]["role"], "assistant");
    }

    #[test]
    fn the_marks_follow_the_newest_two_user_messages() {
        let user =
            |text: &str| json!({"role": "user", "content": [{"type": "text", "text": text}]});
        let reply = json!({"role": "assistant", "content": [{"type": "text", "text": "a"}]});
        let mut messages = vec![user("1"), reply.clone()];
        for turn in ["2", "3", "4"] {
            messages.push(user(turn));
            mark_cache(&mut messages);
            messages.push(reply.clone());
        }
        let marked: Vec<&str> = messages
            .iter()
            .filter(|message| !message["content"][0]["cache_control"].is_null())
            .filter_map(|message| message["content"][0]["text"].as_str())
            .collect();
        assert_eq!(marked, ["3", "4"]);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap is a failed test")]
mod reply_tests {
    use super::*;

    fn redacted() -> Value {
        json!({"type": "redacted_thinking", "data": "opaque=="})
    }

    fn call() -> Value {
        json!({"type": "tool_use", "id": "t1", "name": "list_dir", "input": {}})
    }

    #[test]
    fn redacted_thinking_goes_back_verbatim_and_cache_writes_are_counted() {
        let reply = json!({
            "content": [redacted(), call()],
            "usage": {"input_tokens": 10, "cache_creation_input_tokens": 200,
                "cache_read_input_tokens": 30, "output_tokens": 4},
        });
        let turn = turn_from_message(&reply, &mut |_| {}, &mut String::new()).unwrap();
        assert_eq!(turn.assistant_content, [redacted(), call()]);
        assert_eq!(
            (
                turn.input_tokens,
                turn.cached_tokens,
                turn.cache_write_tokens
            ),
            (240, 30, 200)
        );
    }

    #[test]
    fn the_direct_loop_works_in_extra_roots_keeps_call_ids_and_stops_at_its_budget() {
        let dir =
            lumen_common::testutil::TestDir::with_prefix("lumen-anthropic", "roots").canonical();
        let (primary, other) = (dir.join("primary"), dir.join("other"));
        std::fs::create_dir_all(&primary).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let long = format!(
            "first line\n{}last line\n",
            "a middle line of the log, long enough\n".repeat(200)
        );
        std::fs::write(other.join("long.log"), &long).unwrap();
        let tool = |index: u64, id: &str, name: &str, input: Value| {
            json!({"type": "content_block_start", "index": index, "content_block":
                {"type": "tool_use", "id": id, "name": name, "input": input}})
        };
        let events = [
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 500, "output_tokens": 1}}}),
            tool(
                0,
                "w1",
                "write_file",
                json!({"path": other.join("made.txt"), "content": "x"}),
            ),
            tool(
                1,
                "r1",
                "read_file",
                json!({"path": other.join("long.log")}),
            ),
            json!({"type": "message_stop"}),
        ];
        let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        let reply =
            lumen_common::testutil::http::http_reply("200 OK", "text/event-stream", &[], &body);
        let base = lumen_common::testutil::http::serve_replies(vec![reply], |_| {});
        let mut request = ChatRequest {
            provider: PROVIDER_ID.into(),
            model: "claude-sonnet-4-5".into(),
            mode: crate::HarnessMode::Full,
            cwd: primary,
            extra_roots: vec![other.clone()],
            messages: vec![ChatMessage {
                role: Role::User,
                content: "go".into(),
                images: Vec::new(),
                rounds: Vec::new(),
            }],
            ..ChatRequest::for_test()
        };
        request.budget.own = 100;
        let agent = crate::http::new_agent(|config| {
            config.timeout_global(Some(std::time::Duration::from_secs(10)))
        });
        let mut seen = Vec::new();
        send_anthropic_at(&agent, &base, "sk-test", &request, &mut |e| seen.push(e)).unwrap();
        assert_eq!(
            std::fs::read_to_string(other.join("made.txt")).unwrap(),
            "x"
        );
        let rows: Vec<&crate::ToolActivity> = seen
            .iter()
            .filter_map(|event| match event {
                ChatEvent::Tool(tool) => Some(tool),
                _ => None,
            })
            .collect();
        assert!(
            seen.iter()
                .any(|event| matches!(event, ChatEvent::FileChange(change)
                if std::path::Path::new(&change.path) == other.join("made.txt"))),
            "{seen:?}"
        );
        let read = rows
            .iter()
            .find(|row| row.id == "r1" && !row.result.is_empty())
            .unwrap();
        assert!(read.result.starts_with("first line"), "{}", read.result);
        assert!(
            read.result.trim_end().ends_with("last line"),
            "{}",
            read.result
        );
        assert!(rows.iter().any(|row| row.id == "w1"));
        assert!(rows.iter().any(|row| row.name == crate::SUBAGENT_BUDGET));
    }

    /// The body one request puts on the wire, and its request head.
    fn recorded(model: &str, effort: Effort) -> (String, Value) {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-anthropic", "shape");
        let body = format!("data: {}\n\n", json!({"type": "message_stop"}));
        let reply =
            lumen_common::testutil::http::http_reply("200 OK", "text/event-stream", &[], &body);
        let (tx, rx) = std::sync::mpsc::channel();
        let base = lumen_common::testutil::http::serve_replies(vec![reply], move |request| {
            let (head, body) = lumen_common::testutil::http::split_http_request(&request);
            let _ = tx.send((head, serde_json::from_slice(body).unwrap_or(Value::Null)));
        });
        // A side request offers no tools, so the body holds only what the model decides.
        let request = ChatRequest {
            provider: PROVIDER_ID.into(),
            model: model.into(),
            effort,
            cwd: dir.to_path_buf(),
            side: true,
            messages: vec![ChatMessage {
                role: Role::User,
                content: "hi".into(),
                images: Vec::new(),
                rounds: Vec::new(),
            }],
            ..ChatRequest::for_test()
        };
        let agent = crate::http::new_agent(|config| {
            config.timeout_global(Some(std::time::Duration::from_secs(10)))
        });
        send_anthropic_at(&agent, &base, "sk-test", &request, &mut |_| {}).unwrap();
        rx.recv().unwrap()
    }

    /// One recorded body per model family, against what that family's documentation accepts.
    #[test]
    fn each_model_family_is_sent_the_request_shape_it_accepts() {
        let messages = json!([{"role": "user", "content":
            [{"type": "text", "text": "hi", "cache_control": {"type": "ephemeral"}}]}]);
        let adaptive = json!({"type": "adaptive", "display": "summarized"});
        let budget = |tokens: u32| json!({"type": "enabled", "budget_tokens": tokens});
        // (model, effort, max_tokens, thinking, effort sent); `null` is a field left out.
        let families = [
            // Always adaptive: 5.x.
            (
                "claude-sonnet-5-6",
                Effort::Medium,
                16_000,
                adaptive.clone(),
                json!("medium"),
            ),
            (
                "claude-fable-5-2",
                Effort::Low,
                16_000,
                Value::Null,
                json!("low"),
            ),
            (
                "claude-haiku-5-5",
                Effort::Max,
                64_000,
                adaptive.clone(),
                json!("max"),
            ),
            // Adaptive on request, budget refused: 4.7 and 4.8.
            (
                "claude-opus-4-8",
                Effort::XHigh,
                64_000,
                adaptive.clone(),
                json!("xhigh"),
            ),
            // 4.6: adaptive, no `xhigh`.
            (
                "claude-opus-4-6",
                Effort::XHigh,
                64_000,
                adaptive.clone(),
                json!("high"),
            ),
            (
                "claude-sonnet-4-6",
                Effort::Max,
                64_000,
                adaptive,
                json!("max"),
            ),
            // Budget only, with effort up to `high`: Opus 4.5.
            (
                "claude-opus-4-5-20251101",
                Effort::Max,
                12_288,
                budget(8192),
                json!("high"),
            ),
            // Budget only, no effort: Haiku 4.5.
            (
                "claude-haiku-4-5",
                Effort::Medium,
                6144,
                budget(2048),
                Value::Null,
            ),
            (
                "claude-haiku-4-5",
                Effort::Low,
                8192,
                Value::Null,
                Value::Null,
            ),
            // Unknown: neither, which every model accepts.
            (
                "claude-next-9",
                Effort::High,
                8192,
                Value::Null,
                Value::Null,
            ),
        ];
        for (model, effort, max_tokens, thinking, level) in families {
            let mut expected = json!({
                "model": model,
                "messages": messages,
                "stream": true,
                "max_tokens": max_tokens,
            });
            if !thinking.is_null() {
                expected["thinking"] = thinking;
            }
            if !level.is_null() {
                expected["output_config"] = json!({"effort": level});
            }
            let (head, body) = recorded(model, effort);
            assert_eq!(body, expected, "{model} at {}", effort.as_str());
            // None of these fields is behind a beta header.
            assert!(
                !head.to_ascii_lowercase().contains("anthropic-beta"),
                "{head}"
            );
        }
    }

    #[test]
    fn rewritten_history_drops_signed_reasoning_where_the_model_checks_it() {
        let turn = json!({"role": "assistant", "content": [
            {"type": "thinking", "thinking": "", "signature": "s"}, redacted(), call()]});
        let mut messages = vec![turn.clone()];
        forget_stale_thinking(&mut messages, "claude-sonnet-4-6");
        assert_eq!(messages, std::slice::from_ref(&turn));
        forget_stale_thinking(&mut messages, "claude-sonnet-5-6");
        assert_eq!(messages[0]["content"], json!([call()]));
    }

    #[test]
    fn a_streamed_redacted_block_is_replayed_and_the_write_premium_priced() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-anthropic", "redacted");
        let sse = |events: &[Value]| {
            let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
            lumen_common::testutil::http::http_reply("200 OK", "text/event-stream", &[], &body)
        };
        let first = sse(&[
            json!({"type": "message_start", "message": {"usage":
                {"input_tokens": 0, "cache_creation_input_tokens": 1_000_000, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": redacted()}),
            json!({"type": "content_block_start", "index": 1, "content_block": call()}),
            json!({"type": "message_stop"}),
        ]);
        let second = sse(&[
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": "ok"}}),
            json!({"type": "message_stop"}),
        ]);
        let (tx, rx) = std::sync::mpsc::channel();
        let base =
            lumen_common::testutil::http::serve_replies(vec![first, second], move |request| {
                let (_, body) = lumen_common::testutil::http::split_http_request(&request);
                let _ = tx.send(serde_json::from_slice::<Value>(body).unwrap_or(Value::Null));
            });
        let request = ChatRequest {
            provider: PROVIDER_ID.into(),
            model: "claude-sonnet-4-5".into(),
            cwd: dir.to_path_buf(),
            messages: vec![ChatMessage {
                role: Role::User,
                content: "list".into(),
                images: Vec::new(),
                rounds: Vec::new(),
            }],
            ..ChatRequest::for_test()
        };
        let agent = crate::http::new_agent(|config| {
            config.timeout_global(Some(std::time::Duration::from_secs(10)))
        });
        let mut events = Vec::new();
        send_anthropic_at(&agent, &base, "sk-test", &request, &mut |e| events.push(e)).unwrap();
        let _ = rx.recv().unwrap();
        let second = rx.recv().unwrap();
        assert_eq!(second["messages"][1]["content"][0], redacted());
        let cost = events
            .iter()
            .find_map(|event| match event {
                ChatEvent::Usage { cost_usd, .. } => Some(*cost_usd),
                _ => None,
            })
            .unwrap();
        // 1M written at 3.75 and one output token.
        assert!((cost - 3.75).abs() < 1e-3, "{cost}");
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use lumen_common::testutil::http;

    fn sse(text: &str, stop: Option<&str>) -> String {
        let mut events = vec![json!({"type": "content_block_start", "index": 0,
            "content_block": {"type": "text", "text": text}})];
        if let Some(stop) = stop {
            events.push(json!({"type": "message_delta", "delta": {"stop_reason": stop}}));
        }
        let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        http::http_reply("200 OK", "text/event-stream", &[], &body)
    }

    fn run(replies: Vec<String>) -> (Vec<ChatEvent>, usize) {
        let (tx, rx) = std::sync::mpsc::channel();
        let base = http::serve_replies(replies, move |_| {
            let _ = tx.send(());
        });
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-anthropic", "recovery");
        let request = ChatRequest {
            provider: PROVIDER_ID.into(),
            cwd: dir.to_path_buf(),
            side: true,
            ..ChatRequest::for_test()
        };
        let agent = crate::http::new_agent(|config| {
            config.timeout_global(Some(std::time::Duration::from_secs(20)))
        });
        let mut events = Vec::new();
        let _ = send_anthropic_at(&agent, &base, "k", &request, &mut |e| events.push(e));
        (events, rx.try_iter().count())
    }

    fn done(events: &[ChatEvent], expected: &str) -> bool {
        events
            .iter()
            .any(|event| matches!(event, ChatEvent::Done { text } if text == expected))
    }

    #[test]
    fn a_cut_stream_and_a_length_stop_go_on_and_an_endless_cut_is_an_error() {
        let (events, requests) = run(vec![sse("Hel", None), sse("lo", Some("end_turn"))]);
        assert!(done(&events, "Hello"), "{events:?}");
        assert_eq!(requests, 2);
        let (events, requests) = run(vec![
            sse("a", Some("max_tokens")),
            sse("b", Some("max_tokens")),
        ]);
        assert!(done(&events, "ab"), "{events:?}");
        assert_eq!(requests, 2);
        let (events, requests) = run((0..4).map(|_| sse("x", None)).collect());
        assert_eq!(requests, 4);
        assert!(
            matches!(events.last(), Some(ChatEvent::Error(_))),
            "{events:?}"
        );
    }
}
