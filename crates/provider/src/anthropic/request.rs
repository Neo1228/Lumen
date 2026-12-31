//! Building the Messages API request body: thinking, history replay, images and cache marks.

use super::*;

/// Extended-thinking budget for an effort level (0 disables thinking).
pub(super) fn thinking_budget(effort: Effort) -> u32 {
    match effort {
        Effort::Minimal | Effort::Low => 0,
        Effort::Medium => 2048,
        Effort::High => 4096,
        Effort::XHigh | Effort::Ultra | Effort::Persistent | Effort::Max => 8192,
    }
}

/// The `output_config.effort` value of `effort` for a model that takes one.
pub(super) fn api_effort(thinking: ClaudeThinking, effort: Effort) -> &'static str {
    match effort {
        Effort::Minimal | Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        _ => match (thinking, effort) {
            (ClaudeThinking::Adaptive, Effort::Max) => "max",
            (ClaudeThinking::Adaptive, _) => "xhigh",
            (ClaudeThinking::AdaptiveNoXhigh, Effort::Max) => "max",
            _ => "high",
        },
    }
}

/// Set `thinking`, `output_config` and `max_tokens` in the shape `request.model` accepts. A model
/// the table does not know gets neither thinking nor effort: every model takes that.
pub(super) fn set_thinking(body: &mut Value, request: &ChatRequest) {
    let mut max_tokens = DEFAULT_MAX_TOKENS;
    if let Some(model) = claude_model(&request.model) {
        let budget = thinking_budget(request.effort);
        match model.thinking {
            ClaudeThinking::Adaptive | ClaudeThinking::AdaptiveNoXhigh => {
                // Current models think without being asked, so leave the answer room.
                max_tokens = match request.effort {
                    Effort::Minimal | Effort::Low | Effort::Medium => 16_000,
                    Effort::High => 32_000,
                    _ => 64_000,
                };
                if budget > 0 {
                    // Newer models omit the thought text unless it is asked for.
                    body["thinking"] = json!({"type": "adaptive", "display": "summarized"});
                }
            }
            ClaudeThinking::BudgetAndEffort | ClaudeThinking::Budget => {
                if budget > 0 {
                    max_tokens = budget + ANSWER_TOKENS;
                    body["thinking"] = json!({"type": "enabled", "budget_tokens": budget});
                }
            }
        }
        if model.thinking != ClaudeThinking::Budget {
            body["output_config"] = json!({"effort": api_effort(model.thinking, request.effort)});
        }
    }
    body["max_tokens"] = json!(max_tokens);
}

/// Body of one Messages request. `messages` already carries the wire history/tool turns.
pub(crate) fn request_body(request: &ChatRequest, messages: &[Value], tools: &[Value]) -> Value {
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "stream": true,
    });
    set_thinking(&mut body, request);
    let system_text = normalize_system(&request.system, &request.messages);
    if !system_text.is_empty() {
        body["system"] = json!([{
            "type": "text",
            "text": system_text,
            "cache_control": {"type": "ephemeral"}
        }]);
    }
    if !tools.is_empty() {
        let mut converted: Vec<Value> = tools
            .iter()
            .filter_map(|def| function_object(def))
            .filter_map(|function| {
                let name = function.get("name").and_then(Value::as_str)?;
                let description = function
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let schema = function
                    .get("parameters")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
                Some(json!({
                    "name": name,
                    "description": description,
                    "input_schema": schema,
                }))
            })
            .collect();
        if let Some(last) = converted.last_mut() {
            last["cache_control"] = json!({"type": "ephemeral"});
        }
        body["tools"] = Value::Array(converted);
        body["tool_choice"] = json!({"type": "auto"});
    }
    body
}

/// System prompt text and request messages for the first turn.
pub(super) fn history_messages(request: &ChatRequest) -> Vec<Value> {
    let mut system = normalize_system(&request.system, &request.messages);
    let mut out: Vec<Value> = Vec::new();
    let mut seen_user = false;
    let mut ids = CallIds::default();
    let mut pending: Option<(String, Vec<Value>)> = None;
    let flush = |out: &mut Vec<Value>, pending: &mut Option<(String, Vec<Value>)>| {
        if let Some((role, blocks)) = pending.take() {
            out.push(json!({"role": role, "content": blocks}));
        }
    };
    for msg in &request.messages {
        if msg.role == Role::System {
            let text = msg.content.trim();
            if !text.is_empty() {
                if !system.is_empty() {
                    system.push_str("\n\n");
                }
                system.push_str(text);
            }
            continue;
        }
        if msg.role == Role::Assistant && !seen_user {
            continue;
        }
        if msg.role == Role::User {
            seen_user = true;
        }
        let role = match msg.role {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::System => continue,
        };
        let mut blocks = content_blocks(msg, role == "user");
        if !msg.rounds.is_empty() && role == "assistant" {
            for round in &msg.rounds {
                let (calls, results) = round_blocks(round, &mut ids);
                match pending.take() {
                    Some((pending_role, mut earlier)) if pending_role == "assistant" => {
                        earlier.extend(calls);
                        out.push(json!({"role": "assistant", "content": earlier}));
                    }
                    other => {
                        pending = other;
                        flush(&mut out, &mut pending);
                        out.push(json!({"role": "assistant", "content": calls}));
                    }
                }
                out.push(json!({"role": "user", "content": results}));
            }
            blocks = vec![json!({"type": "text", "text": closing_text(&msg.content)})];
        }
        if blocks.is_empty() {
            continue;
        }
        match pending.take() {
            Some((pending_role, mut pending_blocks)) if pending_role == role => {
                pending_blocks.extend(blocks);
                pending = Some((pending_role, pending_blocks));
            }
            Some((pending_role, pending_blocks)) => {
                out.push(json!({"role": pending_role, "content": pending_blocks}));
                pending = Some((role.to_string(), blocks));
            }
            None => pending = Some((role.to_string(), blocks)),
        }
    }
    flush(&mut out, &mut pending);
    if out
        .first()
        .is_some_and(|first| first.get("role").and_then(Value::as_str) == Some("assistant"))
    {
        out.remove(0);
    }
    mark_cache(&mut out);
    out
}

/// The `tool_use` blocks of a replayed round, and the results that answer them.
pub(super) fn round_blocks(round: &ToolRound, ids: &mut CallIds) -> (Vec<Value>, Vec<Value>) {
    let mut calls = Vec::with_capacity(round.calls.len() + 1);
    let mut results = Vec::with_capacity(round.calls.len());
    if !round.text.is_empty() {
        calls.push(json!({"type": "text", "text": round.text}));
    }
    for call in &round.calls {
        // The API takes only these characters in an id; other providers' ids may hold more.
        let id: String = ids
            .next(&call.id)
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        calls.push(json!({"type": "tool_use", "id": id, "name": call.name,
            "input": call_arguments(&call.arguments)}));
        results.push(json!({"type": "tool_result", "tool_use_id": id, "content": call.result}));
    }
    (calls, results)
}

/// Keep the message cache breakpoints on the last block of the newest user message and of the
/// one before it. With the system and tool marks that is the four the API allows, and the older
/// mark lets the next request find what the previous one cached.
pub(super) fn mark_cache(messages: &mut [Value]) {
    for message in messages.iter_mut() {
        if let Some(blocks) = message["content"].as_array_mut() {
            for block in blocks.iter_mut().filter_map(Value::as_object_mut) {
                block.remove("cache_control");
            }
        }
    }
    for message in messages
        .iter_mut()
        .rev()
        .filter(|message| message["role"] == "user")
        .take(2)
    {
        if let Some(block) = message["content"].as_array_mut().and_then(|b| b.last_mut()) {
            block["cache_control"] = json!({"type": "ephemeral"});
        }
    }
}

pub(super) fn normalize_system(system: &str, messages: &[ChatMessage]) -> String {
    let mut out = system.trim().to_string();
    for msg in messages {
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

/// Content blocks for one history message: text plus image blocks for user turns.
pub(super) fn content_blocks(msg: &ChatMessage, allow_images: bool) -> Vec<Value> {
    let mut blocks: Vec<Value> = Vec::new();
    if !msg.content.is_empty() {
        blocks.push(json!({"type": "text", "text": msg.content}));
    }
    if allow_images {
        for image in &msg.images {
            blocks.push(image_block(image));
        }
    }
    blocks
}

pub(super) fn image_block(image: &ImageAttachment) -> Value {
    json!({
        "type": "image",
        "source": {
            "type": "base64",
            "media_type": image.media_type,
            "data": image.data,
        }
    })
}
