//! Direct Gemini generateContent provider: streaming SSE, tool/function calling and inline images.

use crate::native::{images_to_drop, split_image_result};
use crate::wire::{call_arguments, closing_text};

use serde_json::{Value, json};

use crate::config::{self, truncate_chars};
use crate::direct::{LoopEnd, LoopUsage, ToolRuntime, function_object};
use crate::emit::{cancelled, check_cancel, fail, is_cancelled};
use crate::http::{Retries, cut_stream, emit_response_headers, exchange, is_success, parse_event};
use crate::types::{
    ChatEvent, ChatMessage, ChatRequest, Effort, ImageAttachment, ModelSpec, ProviderError, Role,
};
use crate::wire::{CONTINUE_PROMPT, Stop, emit_stop_notice, stop_message, stop_of};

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
        let mut parts = parts_for_message(msg, role == "user");
        if !msg.rounds.is_empty() && role == "model" {
            for round in &msg.rounds {
                let mut calls = Vec::with_capacity(round.calls.len() + 1);
                if !round.text.is_empty() {
                    calls.push(json!({"text": round.text}));
                }
                calls.extend(round.calls.iter().map(|call| {
                    json!({"functionCall": {"name": call.name, "args": call_arguments(&call.arguments)}})
                }));
                push_merged(&mut out, "model", calls);
                let results: Vec<Value> = round
                    .calls
                    .iter()
                    .map(|call| {
                        json!({"functionResponse": {
                            "name": call.name, "response": {"result": call.result}}})
                    })
                    .collect();
                push_merged(&mut out, "user", results);
            }
            parts = vec![json!({"text": closing_text(&msg.content)})];
        }
        if parts.is_empty() {
            continue;
        }
        push_merged(&mut out, role, parts);
    }
    out
}

/// Append `parts`, joined to the last entry when it has the same role.
fn push_merged(out: &mut Vec<Value>, role: &str, parts: Vec<Value>) {
    match out.last_mut() {
        Some(last) if last.get("role").and_then(Value::as_str) == Some(role) => {
            if let Some(existing) = last.get_mut("parts").and_then(Value::as_array_mut) {
                existing.extend(parts);
            }
        }
        _ => out.push(json!({"role": role, "parts": parts})),
    }
}

/// The `thinkingConfig` of `effort` for `model`: a token budget for the 2.5 series, a level for
/// Gemini 3 and later. A model this table does not know keeps its own default.
fn thinking_config(model: &str, effort: Effort) -> Value {
    let model = model.to_ascii_lowercase();
    let mut config = json!({"includeThoughts": true});
    if model.starts_with("gemini-2.5") {
        // Documented ranges: Pro 128..=32768, Flash and Flash-Lite up to 24576. No budget of 0:
        // since 2026-12-01 the Developer API routes these names to Gemini 3 models, which do not
        // allow thinking to be turned off.
        let pro = model.contains("-pro");
        let lite = model.contains("flash-lite");
        let budget: i64 = match effort {
            Effort::Minimal if pro => 128,
            // The smallest budget both Flash and Flash-Lite document.
            Effort::Minimal => 512,
            Effort::Low => 1_024,
            // Dynamic: the model's own choice.
            Effort::Medium => -1,
            Effort::High if lite => 12_288,
            Effort::High => 16_384,
            _ if pro => 32_768,
            _ => 24_576,
        };
        config["thinkingBudget"] = json!(budget);
        return config;
    }
    if let Some(level) = thinking_level(&model, effort) {
        config["thinkingLevel"] = json!(level);
    }
    config
}

fn thinking_level(model: &str, effort: Effort) -> Option<&'static str> {
    // Lowest and highest level the model accepts.
    let (minimal, xhigh) = if model.starts_with("gemini-helium") {
        (true, true)
    } else if model.starts_with("gemini-4-neon") || model.starts_with("gemini-4-hydrogen") {
        (false, true)
    } else if model.starts_with("gemini-3.6-flash")
        || model.starts_with("gemini-3.5-flash-lite")
        || model.starts_with("gemini-3.1-flash-lite")
        || model.starts_with("gemini-3-flash")
    {
        (true, false)
    } else if model.starts_with("gemini-4-carbon")
        || model.starts_with("gemini-3.8-flash")
        || model.starts_with("gemini-3.1-pro")
    {
        (false, false)
    } else if model.starts_with("gemini-3-pro") {
        // Only `low` and `high`.
        return Some(match effort {
            Effort::Minimal | Effort::Low => "low",
            _ => "high",
        });
    } else {
        return None;
    };
    Some(match effort {
        Effort::Minimal if minimal => "minimal",
        Effort::Minimal | Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        _ if xhigh => "xhigh",
        _ => "high",
    })
}

/// Request body for one generateContent call.
pub(crate) fn request_body(request: &ChatRequest, contents: &[Value], tools: &[Value]) -> Value {
    let mut body = json!({
        "contents": contents,
        "generationConfig": {"thinkingConfig": thinking_config(&request.model, request.effort)},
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
    let prefix = crate::prefix::PrefixWatch::new(request);
    // The input tokens of the last request and the messages it held.
    let mut counted = (0, 0);
    let mut retries = Retries::default();
    // Text of this reply that a cut answer left, and whether its one continue round is used.
    let mut carried = String::new();
    let mut continued = false;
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
        let fixed = tools.iter().map(crate::native::chars).sum::<usize>() + request.system.len();
        runtime.trim(&mut contents, fixed, limits.reported(counted.0, counted.1))?;
        let body = request_body(request, &contents, &tools);
        if let Some(prefix) = &prefix {
            prefix.observe(request, &body["tools"], &contents, emit);
        }
        let mut shown = String::new();
        let outcome = match stream_turn(agent, base, key, &body, request, emit, &mut shown) {
            Err(err)
                if !overflowed
                    && crate::native::is_context_overflow(&err)
                    && crate::native::trim_after_overflow(&mut contents) =>
            {
                overflowed = true;
                counted = (0, 0);
                continue;
            }
            Err(err) if retries.wait(&err, &request.cancel, emit)? => {
                // What was shown stays: the model is asked to go on from there.
                if !shown.is_empty() {
                    carried.push_str(&shown);
                    push_cut_answer(&mut contents, &shown);
                }
                continue;
            }
            other => other?,
        };
        retries = Retries::default();
        counted = (outcome.input_tokens, contents.len());
        used.add(
            outcome.input_tokens,
            outcome.output_tokens,
            outcome.cached_tokens,
        );
        let stop = outcome.stop();
        // The calls of a cut answer may be cut too: none of them runs.
        if stop == Stop::Length && !continued {
            continued = true;
            carried.push_str(&outcome.text);
            last_text.clone_from(&carried);
            push_cut_answer(&mut contents, &outcome.text);
            continue;
        }
        let text = std::mem::take(&mut carried) + &outcome.text;
        if !text.is_empty() {
            last_text = text;
        }
        continued = false;
        let mut outcome = outcome;
        // A reply that was cut or refused is told to the user, and its calls do not run.
        if let Some(message) = stop_message(&stop) {
            emit_stop_notice(emit, message);
            outcome.calls.clear();
            outcome
                .model_parts
                .retain(|part| part.get("functionCall").is_none());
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
            // The wire names calls by position; a transcript row needs an id for the whole turn.
            let row = format!("{turn}.{}", call.id);
            let result = runtime.execute(request, &row, &call.name, &call.args, emit);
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
        if let Some(round) = crate::native::tool_round(&contents[contents.len() - 2..]) {
            emit(ChatEvent::ToolRound(round));
        }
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

/// Send back the text of an answer that was cut, and ask for the rest.
fn push_cut_answer(contents: &mut Vec<Value>, text: &str) {
    if !text.is_empty() {
        contents.push(json!({"role": "model", "parts": [{"text": text}]}));
    }
    contents.push(json!({"role": "user", "parts": [{"text": CONTINUE_PROMPT}]}));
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
    /// The candidate's `finishReason`, or why the prompt was blocked.
    finish_reason: Option<String>,
}

impl TurnOutcome {
    fn stop(&self) -> Stop {
        stop_of(self.finish_reason.as_deref())
    }
}

fn stream_turn(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    body: &Value,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
    shown: &mut String,
) -> Result<TurnOutcome, ProviderError> {
    // Text events are also collected: a retry must not say them again.
    let mut emit = |event: ChatEvent| {
        if let ChatEvent::Delta(piece) = &event {
            shown.push_str(piece);
        }
        emit(event);
    };
    let emit: &mut dyn FnMut(ChatEvent) = &mut emit;
    let url = format!(
        "{}/v1beta/models/{}:streamGenerateContent?alt=sse",
        base.trim_end_matches('/'),
        lumen_common::percent::encode(&request.model, b"")
    );
    let builder = agent
        .post(&url)
        .header("x-goog-api-key", key)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream");
    let mut resp = exchange(builder, body, &request.cancel, MAX_BODY_BYTES, None)?;
    emit_response_headers(&resp.headers, emit);
    if !is_success(resp.status) {
        return Err(crate::model_table::model_error(
            resp.failure(),
            PROVIDER_ID,
            &request.model,
        ));
    }
    let mut outcome = TurnOutcome {
        text: String::new(),
        calls: Vec::new(),
        model_parts: Vec::new(),
        input_tokens: 0,
        output_tokens: 0,
        cached_tokens: 0,
        finish_reason: None,
    };
    if !resp.is_stream {
        let value = parse_event(&resp.text()?)?;
        if let Some(value) = value.as_array() {
            for chunk in value {
                absorb_chunk(chunk, &mut outcome, emit)?;
            }
        } else {
            absorb_chunk(&value, &mut outcome, emit)?;
        }
        return Ok(outcome);
    }
    let mut done = false;
    while let Some(payload) = resp.next()? {
        let payload = payload.trim();
        if payload.is_empty() {
            continue;
        }
        if payload == "[DONE]" {
            done = true;
            continue;
        }
        let value = parse_event(payload)?;
        absorb_chunk(&value, &mut outcome, emit)?;
    }
    if !done && outcome.finish_reason.is_none() {
        return Err(cut_stream("stream ended without a finishReason"));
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
        // Thinking is billed as output but counted apart from the answer.
        let count = |name: &str| usage.get(name).and_then(Value::as_u64).unwrap_or(0);
        let output = count("candidatesTokenCount").saturating_add(count("thoughtsTokenCount"));
        outcome.output_tokens = outcome.output_tokens.max(output);
        if let Some(cached) = usage.get("cachedContentTokenCount").and_then(Value::as_u64) {
            outcome.cached_tokens = outcome.cached_tokens.max(cached);
        }
    }
    if let Some(reason) = value
        .pointer("/candidates/0/finishReason")
        .and_then(Value::as_str)
    {
        outcome.finish_reason = Some(reason.to_string());
    } else if value.pointer("/promptFeedback/blockReason").is_some() {
        outcome.finish_reason = Some("SAFETY".to_string());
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

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap is a failed test")]
mod effort_tests {
    use super::*;

    fn thinking(model: &str, effort: Effort) -> Value {
        let request = ChatRequest {
            model: model.into(),
            effort,
            ..ChatRequest::for_test()
        };
        request_body(&request, &[], &[])["generationConfig"]["thinkingConfig"].clone()
    }

    #[test]
    fn effort_sets_the_budget_or_level_of_the_model_family() {
        assert_eq!(
            thinking("gemini-2.5-pro", Effort::Low)["thinkingBudget"],
            json!(1_024)
        );
        assert_eq!(
            thinking("gemini-2.5-pro", Effort::Minimal)["thinkingBudget"],
            json!(128)
        );
        assert_eq!(
            thinking("gemini-2.5-pro", Effort::Max)["thinkingBudget"],
            json!(32_768)
        );
        assert_eq!(
            thinking("gemini-2.5-flash", Effort::Minimal)["thinkingBudget"],
            json!(512)
        );
        assert_eq!(
            thinking("gemini-2.5-flash", Effort::Max)["thinkingBudget"],
            json!(24_576)
        );
        assert_eq!(
            thinking("gemini-3-pro-preview", Effort::Medium)["thinkingLevel"],
            json!("high")
        );
        assert_eq!(
            thinking("gemini-3.8-flash", Effort::Minimal)["thinkingLevel"],
            json!("low")
        );
        assert_eq!(
            thinking("gemini-helium", Effort::XHigh)["thinkingLevel"],
            json!("xhigh")
        );
        assert_eq!(
            thinking("gemini-4-carbon", Effort::Max)["thinkingLevel"],
            json!("high")
        );
        assert_eq!(
            thinking("something-else", Effort::Low),
            json!({"includeThoughts": true})
        );
    }

    #[test]
    fn thought_tokens_are_part_of_the_output() {
        let mut outcome = TurnOutcome {
            text: String::new(),
            calls: Vec::new(),
            model_parts: Vec::new(),
            input_tokens: 0,
            output_tokens: 0,
            cached_tokens: 0,
            finish_reason: None,
        };
        for output in [3, 10] {
            let chunk = json!({"usageMetadata": {"promptTokenCount": 7,
                "candidatesTokenCount": output, "thoughtsTokenCount": 500}});
            absorb_chunk(&chunk, &mut outcome, &mut |_| {}).unwrap();
        }
        assert_eq!(outcome.output_tokens, 510);
    }
}

#[cfg(test)]
mod replay_tests {
    use super::*;

    #[test]
    fn recorded_rounds_are_sent_back_as_function_calls_and_responses() {
        let said = |role, content: &str, rounds| ChatMessage {
            role,
            content: content.to_string(),
            images: Vec::new(),
            rounds,
        };
        let round = lumen_core::session::ToolRound {
            calls: vec![lumen_core::session::ToolExchange {
                id: String::new(),
                name: "glob".into(),
                arguments: "{}".into(),
                result: "a.rs".into(),
            }],
            ..Default::default()
        };
        let mut request = ChatRequest::for_test();
        request.messages = vec![
            said(Role::User, "one", Vec::new()),
            said(Role::Assistant, "found", vec![round]),
        ];
        let contents = history_contents(&request);
        assert_eq!(contents[1]["parts"][0]["functionCall"]["name"], "glob");
        assert_eq!(
            contents[2]["parts"][0]["functionResponse"]["response"]["result"],
            "a.rs"
        );
        assert_eq!(contents[3]["parts"][0]["text"], "found");
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use lumen_common::testutil::http;

    fn sse(text: &str, finish: Option<&str>) -> String {
        let chunk = json!({"candidates": [{"content": {"parts": [{"text": text}]},
            "finishReason": finish}]});
        let body = format!("data: {chunk}\n\n");
        http::http_reply("200 OK", "text/event-stream", &[], &body)
    }

    fn run(replies: Vec<String>) -> (Vec<ChatEvent>, usize) {
        let (tx, rx) = std::sync::mpsc::channel();
        let base = http::serve_replies(replies, move |_| {
            let _ = tx.send(());
        });
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-gemini", "recovery");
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
        let _ = send_gemini_at(&agent, &base, "k", &request, &mut |e| events.push(e));
        (events, rx.try_iter().count())
    }

    fn done(events: &[ChatEvent], expected: &str) -> bool {
        events
            .iter()
            .any(|event| matches!(event, ChatEvent::Done { text } if text == expected))
    }

    #[test]
    fn a_cut_stream_and_a_length_stop_go_on_and_a_safety_stop_is_shown() {
        let (events, requests) = run(vec![sse("Hel", None), sse("lo", Some("STOP"))]);
        assert!(done(&events, "Hello"), "{events:?}");
        assert_eq!(requests, 2);
        let (events, requests) = run(vec![
            sse("a", Some("MAX_TOKENS")),
            sse("b", Some("MAX_TOKENS")),
        ]);
        assert!(done(&events, "ab"), "{events:?}");
        assert_eq!(requests, 2);
        let (events, requests) = run(vec![sse("no", Some("SAFETY"))]);
        assert_eq!(requests, 1);
        assert!(events.iter().any(|event| matches!(
            event,
            ChatEvent::Status(status) if status.contains("safety filter: SAFETY")
        )));
    }
}
