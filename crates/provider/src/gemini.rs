//! Direct Gemini generateContent provider: streaming SSE, tool/function calling and inline images.

use crate::native::{images_to_drop, split_image_result};
use std::io::BufReader;

use serde_json::{Value, json};

use crate::config::{self, truncate_chars};
use crate::direct::{LoopEnd, LoopUsage, ToolRuntime, function_object};
use crate::emit::{cancelled, check_cancel, fail, is_cancelled};
use crate::http::{emit_response_headers, is_success, read_body_text, status_error};
use crate::sse::SseReader;
use crate::types::{
    ChatEvent, ChatMessage, ChatRequest, Effort, ImageAttachment, ModelSpec, ProviderError, Role,
};

pub(crate) const PROVIDER_ID: &str = "gemini";
/// Response body budget for a non-streamed fallback answer.
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
/// Most function calls accepted from one model turn.
const MAX_CALLS: usize = 64;
/// Largest text or argument payload accepted in one turn.
const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;

pub(crate) fn models() -> Vec<ModelSpec> {
    let keys = config::direct_api_keys(PROVIDER_ID);
    let has_key = !keys.is_empty();
    let note = if has_key {
        String::new()
    } else {
        "GEMINI_API_KEY not found in environment, provider config or ~/.omp/agent/.env".to_string()
    };
    config::direct_api_models(PROVIDER_ID)
        .into_iter()
        .map(|(id, label)| ModelSpec {
            provider: PROVIDER_ID.to_string(),
            provider_label: "Gemini".to_string(),
            id,
            label,
            efforts: Effort::for_provider(PROVIDER_ID),
            available: has_key,
            note: note.clone(),
            agentic: false,
        })
        .collect()
}

fn system_text(request: &ChatRequest) -> String {
    let mut out = request.system.trim().to_string();
    for msg in &request.messages {
        if msg.role == Role::System {
            let text = msg.content.trim();
            if !text.is_empty() {
                if !out.is_empty() {
                    out.push_str("\n\n");
                }
                out.push_str(text);
            }
        }
    }
    out
}

fn parts_for_message(msg: &ChatMessage, allow_images: bool) -> Vec<Value> {
    let mut parts: Vec<Value> = Vec::new();
    if !msg.content.is_empty() {
        parts.push(json!({"text": msg.content}));
    }
    if allow_images {
        for image in &msg.images {
            parts.push(inline_data(image));
        }
    }
    parts
}

fn inline_data(image: &ImageAttachment) -> Value {
    json!({
        "inlineData": {
            "mimeType": image.media_type,
            "data": image.data,
        }
    })
}

/// Normalized `contents` array for the initial request.
fn history_contents(request: &ChatRequest) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut seen_user = false;
    for msg in &request.messages {
        let role = match msg.role {
            Role::User => "user",
            Role::Assistant => "model",
            Role::System => continue,
        };
        if role == "model" && !seen_user {
            continue;
        }
        if role == "user" {
            seen_user = true;
        }
        let parts = parts_for_message(msg, role == "user");
        if parts.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.get("role").and_then(Value::as_str) == Some(role) => {
                if let Some(existing) = last.get_mut("parts").and_then(Value::as_array_mut) {
                    existing.extend(parts);
                }
            }
            _ => out.push(json!({"role": role, "parts": parts})),
        }
    }
    out
}

/// Request body for one generateContent call.
pub(crate) fn request_body(request: &ChatRequest, contents: &[Value], tools: &[Value]) -> Value {
    let mut body = json!({
        "contents": contents,
        "generationConfig": {"thinkingConfig": {"includeThoughts": true}},
    });
    let system = system_text(request);
    if !system.is_empty() {
        body["systemInstruction"] = json!({"parts": [{"text": system}]});
    }
    let declarations: Vec<Value> = tools
        .iter()
        .filter_map(|def| function_object(def))
        .filter_map(|function| {
            let name = function.get("name").and_then(Value::as_str)?;
            let description = function
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("");
            let parameters = function
                .get("parameters")
                .cloned()
                .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
            Some(json!({
                "name": name,
                "description": description,
                "parameters": parameters,
            }))
        })
        .collect();
    if !declarations.is_empty() {
        body["tools"] = json!([{"functionDeclarations": declarations}]);
    }
    body
}

pub(crate) fn send_gemini_at(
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
    let mut used = LoopUsage::default();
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
    let mut contents = history_contents(request);
    let mut last_text = String::new();
    let max_turns = crate::native::max_turns();
    let limits = crate::native::Limits::for_model(PROVIDER_ID, &request.model);
    let mut overflowed = false;
    for turn in 0..max_turns {
        if is_cancelled(request) {
            return Err(ProviderError::Cancelled);
        }
        let tools = if request.side {
            Vec::new()
        } else {
            runtime.definitions()
        };
        let fixed = tools.iter().map(crate::native::chars).sum::<usize>() + request.system.len();
        runtime.trim(&mut contents, fixed, limits)?;
        let body = request_body(request, &contents, &tools);
        let outcome = match stream_turn(agent, base, key, &body, request, emit) {
            Err(err)
                if !overflowed
                    && crate::native::is_context_overflow(&err)
                    && crate::native::trim_after_overflow(&mut contents) =>
            {
                overflowed = true;
                continue;
            }
            other => other?,
        };
        used.add(
            outcome.input_tokens,
            outcome.output_tokens,
            outcome.cached_tokens,
        );
        if !outcome.text.is_empty() {
            last_text = outcome.text;
        }
        // A side request offers no tools: whatever the model asks for is not run.
        if outcome.calls.is_empty() || request.side {
            if let Some(feedback) = runtime.stop_check(request, emit)? {
                contents.push(json!({"role": "model", "parts": outcome.model_parts}));
                contents.push(json!({"role": "user", "parts": [{"text": feedback}]}));
                continue;
            }
            return Ok(LoopEnd {
                status: None,
                text: last_text,
            });
        }
        contents.push(json!({"role": "model", "parts": outcome.model_parts}));
        let mut response_parts: Vec<Value> = Vec::new();
        let mut images: Vec<Value> = Vec::new();
        for call in outcome.calls {
            let result = runtime.execute(request, &call.id, &call.name, &call.args, emit);
            let (text, image) = split_image_result(&result);
            response_parts.push(json!({
                "functionResponse": {
                    "name": call.name,
                    "response": {"result": truncate_chars(text, 200_000)},
                }
            }));
            if let Some((mime, data)) = image {
                images.push(json!({"inlineData": {"mimeType": mime, "data": data}}));
            }
        }
        response_parts.extend(images);
        contents.push(json!({"role": "user", "parts": response_parts}));
        prune_tool_images(&mut contents);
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

struct FunctionCall {
    id: String,
    name: String,
    args: Value,
}

struct TurnOutcome {
    text: String,
    calls: Vec<FunctionCall>,
    model_parts: Vec<Value>,
    input_tokens: u64,
    output_tokens: u64,
    cached_tokens: u64,
}

fn stream_turn(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    body: &Value,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<TurnOutcome, ProviderError> {
    let url = format!(
        "{}/v1beta/models/{}:streamGenerateContent?alt=sse",
        base.trim_end_matches('/'),
        percent_encode_path(&request.model)
    );
    let mut resp = crate::native::send_with_retry(&request.cancel, body, || {
        agent
            .post(&url)
            .header("x-goog-api-key", key)
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream")
    })?;
    emit_response_headers(resp.headers(), emit);
    let status = resp.status().as_u16();
    if !is_success(status) {
        return Err(status_error(&mut resp, status));
    }
    let is_stream = resp
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("text/event-stream"));
    if !is_stream {
        let text = read_body_text(&mut resp, MAX_BODY_BYTES)?;
        let value: Value = serde_json::from_str(&text).map_err(ProviderError::Json)?;
        let mut outcome = TurnOutcome {
            text: String::new(),
            calls: Vec::new(),
            model_parts: Vec::new(),
            input_tokens: 0,
            output_tokens: 0,
            cached_tokens: 0,
        };
        if let Some(value) = value.as_array() {
            for chunk in value {
                absorb_chunk(chunk, &mut outcome, emit)?;
            }
        } else {
            absorb_chunk(&value, &mut outcome, emit)?;
        }
        return Ok(outcome);
    }
    let mut outcome = TurnOutcome {
        text: String::new(),
        calls: Vec::new(),
        model_parts: Vec::new(),
        input_tokens: 0,
        output_tokens: 0,
        cached_tokens: 0,
    };
    let mut events = SseReader::new(BufReader::new(resp.body_mut().as_reader()));
    while let Some(payload) = events.next_payload()? {
        if is_cancelled(request) {
            return Err(ProviderError::Cancelled);
        }
        let payload = payload.trim();
        if payload.is_empty() || payload == "[DONE]" {
            continue;
        }
        let value: Value = serde_json::from_str(payload).map_err(ProviderError::Json)?;
        absorb_chunk(&value, &mut outcome, emit)?;
    }
    if is_cancelled(request) {
        return Err(ProviderError::Cancelled);
    }
    Ok(outcome)
}

fn absorb_chunk(
    value: &Value,
    outcome: &mut TurnOutcome,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
        return Err(ProviderError::Stream {
            message: crate::wire::error_text_from_value(error),
            status: error
                .get("code")
                .and_then(Value::as_u64)
                .and_then(|code| u16::try_from(code).ok()),
        });
    }
    if let Some(usage) = value.get("usageMetadata") {
        if let Some(input) = usage.get("promptTokenCount").and_then(Value::as_u64) {
            outcome.input_tokens = outcome.input_tokens.max(input);
        }
        if let Some(output) = usage.get("candidatesTokenCount").and_then(Value::as_u64) {
            outcome.output_tokens = outcome.output_tokens.max(output);
        }
        if let Some(cached) = usage.get("cachedContentTokenCount").and_then(Value::as_u64) {
            outcome.cached_tokens = outcome.cached_tokens.max(cached);
        }
    }
    let Some(parts) = value
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
    else {
        return Ok(());
    };
    for part in parts {
        if let Some(text) = part.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            if outcome.text.len().saturating_add(text.len()) > MAX_TEXT_BYTES {
                return Err(ProviderError::Parse(format!(
                    "response exceeds {MAX_TEXT_BYTES} bytes"
                )));
            }
            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                emit(ChatEvent::Thought(text.to_string()));
            } else {
                outcome.text.push_str(text);
                emit(ChatEvent::Delta(text.to_string()));
                let mut clean = json!({"text": text});
                if let Some(signature) = part.get("thoughtSignature") {
                    clean["thoughtSignature"] = signature.clone();
                }
                outcome.model_parts.push(clean);
            }
            continue;
        }
        if let Some(call) = part.get("functionCall") {
            if outcome.calls.len() >= MAX_CALLS {
                return Err(ProviderError::Parse(format!(
                    "more than {MAX_CALLS} tool calls in one message"
                )));
            }
            let name = call
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
            let index = outcome.calls.len();
            if args.to_string().len() > MAX_TEXT_BYTES {
                return Err(ProviderError::Parse(format!(
                    "tool arguments exceed {MAX_TEXT_BYTES} bytes"
                )));
            }
            outcome.calls.push(FunctionCall {
                id: format!("call_{index}"),
                name,
                args,
            });
            outcome.model_parts.push(part.clone());
        }
    }
    Ok(())
}

fn percent_encode_path(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
/// Drop old tool screenshots in batches, so the cached request prefix stays stable (user
/// attachments stay).
fn prune_tool_images(contents: &mut [Value]) {
    let mut images: Vec<&mut Value> = contents
        .iter_mut()
        .filter_map(|content| content["parts"].as_array_mut())
        .filter(|parts| {
            parts
                .iter()
                .any(|part| part.get("functionResponse").is_some())
        })
        .flat_map(|parts| parts.iter_mut())
        .filter(|part| part.get("inlineData").is_some())
        .collect();
    let drop = images_to_drop(images.len());
    for part in images.iter_mut().take(drop) {
        **part = json!({"text": "[older screenshot removed]"});
    }
}
