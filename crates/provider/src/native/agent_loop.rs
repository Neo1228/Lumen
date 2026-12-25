use super::error::ToolError;
use crate::config::truncate_chars;
use crate::emit::{cancelled, check_cancel, fail, is_cancelled};
use crate::native::approval::{
    asks_first, execute_tool_traced, plan_denial_detail, plan_denied, preview_for_call,
    request_approval, requires_approval,
};
use crate::native::context::{
    Limits, Repeat, RepeatGuard, chars, head_tail, is_context_overflow, trim, trim_after_overflow,
};
use crate::native::defs::{approval_detail, arg_str, tool_definitions_for, tool_summary};
use crate::native::fs_tools::ToolOutcome;
use crate::native::stream;
use crate::native::tool_json::parse_tool_arguments;
use crate::types::{
    ChatEvent, ChatMessage, ChatRequest, HarnessMode, ProviderError, Role, ToolActivity,
};
use crate::wire::{content_text, messages_json, reasoning_text, usage_numbers};
use lumen_common::ToolStatus;
use serde_json::{Value, json};

/// Model round trips (each may run tools) per user message unless `LUMEN_NATIVE_MAX_TURNS` says otherwise.
pub(crate) const DEFAULT_MAX_TURNS: usize = 50;
const MAX_TURNS_LIMIT: usize = 200;
/// Longest prompt a `task` tool call may pass to a subagent.
const TASK_PROMPT_MAX_BYTES: usize = 32 * 1024;
/// Characters of a subagent's report returned to the parent model.
const TASK_RESULT_CHARS: usize = 16_000;

/// Longest tool result kept in the transcript and replayed on later turns.
const TOOL_RESULT_KEEP_CHARS: usize = 2_000;

/// Bound a tool result for the persisted transcript; errors usually sit at the end.
fn bounded_tool_result(text: &str) -> String {
    head_tail(text, TOOL_RESULT_KEEP_CHARS)
}

/// `LUMEN_NATIVE_MAX_TURNS` (1..=200) or the default.
pub(crate) fn max_turns() -> usize {
    parse_max_turns(std::env::var("LUMEN_NATIVE_MAX_TURNS").ok().as_deref())
}

pub(crate) fn parse_max_turns(raw: Option<&str>) -> usize {
    raw.and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|turns| (1..=MAX_TURNS_LIMIT).contains(turns))
        .unwrap_or(DEFAULT_MAX_TURNS)
}

/// Token and cost totals across the turns of one request.
#[derive(Default)]
struct Totals {
    input: u64,
    output: u64,
    cached: u64,
    cost: f64,
}

impl Totals {
    fn add(&mut self, usage: &Value) {
        let numbers = usage_numbers(usage);
        self.input += numbers.input_tokens;
        self.output += numbers.output_tokens;
        self.cached += numbers.cached_input_tokens;
        self.cost += numbers.cost_usd;
    }

    /// Emit the sum, unless the server reported no usage at all.
    fn emit(&self, emit: &mut dyn FnMut(ChatEvent)) {
        if self.input > 0 || self.output > 0 || self.cached > 0 || self.cost > 0.0 {
            emit(ChatEvent::Usage {
                input_tokens: self.input,
                output_tokens: self.output,
                cached_input_tokens: self.cached,
                cost_usd: self.cost,
            });
        }
    }
}

/// One tool call of the model, with its arguments as sent.
struct PendingCall {
    id: String,
    name: String,
    args_string: String,
    args_value: Value,
}

/// Start the MCP servers from the workspace config plus the host's extra servers.
pub(crate) fn start_mcp(
    root: &std::path::Path,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> crate::mcp::McpManager {
    // Plan mode refuses every MCP tool, so spawning a server there would only run code for nothing.
    if request.mode == HarnessMode::Plan {
        return crate::mcp::McpManager::none();
    }
    let mut mcp_config = crate::mcp::McpConfig::load(root);
    for extra in &request.mcp_servers {
        if !mcp_config
            .servers
            .iter()
            .any(|existing| existing.name == extra.name)
        {
            mcp_config.servers.push(extra.clone());
        }
    }
    let mcp = crate::mcp::McpManager::start_with_config(root, mcp_config);
    if let Some(status) = mcp.status_summary() {
        emit(ChatEvent::Status(status));
    }
    mcp
}

/// The calls of one model message: the sanitized `tool_calls` to echo back in the transcript, and
/// the calls to run. A missing call id becomes `call_<turn>_<index>`.
fn collect_calls(tool_calls: &[Value], turn: usize) -> (Vec<Value>, Vec<PendingCall>) {
    let mut sanitized_calls: Vec<Value> = Vec::with_capacity(tool_calls.len());
    let mut pending: Vec<PendingCall> = Vec::new();
    for (index, call) in tool_calls.iter().enumerate() {
        let mut id = call
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            id = format!("call_{turn}_{index}");
        }
        let name = call
            .pointer("/function/name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let args_value = call
            .pointer("/function/arguments")
            .cloned()
            .unwrap_or_else(|| Value::String("{}".to_string()));
        let args_string = match &args_value {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        sanitized_calls.push(json!({
            "id": id,
            "type": "function",
            "function": {"name": name, "arguments": args_string}
        }));
        pending.push(PendingCall {
            id,
            name,
            args_string,
            args_value,
        });
    }
    (sanitized_calls, pending)
}

/// The arguments as a JSON object, or the message to hand back to the model.
fn parse_args(call: &PendingCall) -> Result<Value, ToolError> {
    match &call.args_value {
        Value::String(s) => parse_tool_arguments(s),
        Value::Object(_) => Ok(call.args_value.clone()),
        _ => Err(ToolError::Message(
            "arguments must be a JSON object".to_string(),
        )),
    }
}

/// Per-request context a tool call needs (the subagent tool re-enters the loop with it).
struct StepContext<'a> {
    agent: &'a ureq::Agent,
    base: &'a str,
    key: &'a str,
    request: &'a ChatRequest,
    root: &'a std::path::Path,
    depth: usize,
}

fn task_role(raw: &str) -> Option<(&'static str, bool)> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "scout" => Some((
            "You are Scout, a read-only codebase research subagent. Inspect files and report concise, concrete findings with file paths. Do not edit files or run mutating commands.",
            true,
        )),
        "reviewer" => Some((
            "You are Reviewer, a read-only review subagent. Find bugs, regressions, risky assumptions, and missing tests. Return prioritized findings with file paths and minimal fixes.",
            true,
        )),
        "worker" => Some((
            "You are Worker, a focused implementation subagent. Make minimal workspace changes, verify them when possible, and report exact files changed, commands run, and remaining risks.",
            false,
        )),
        "tester" => Some((
            "You are Tester, a verification subagent. Run targeted checks and tests, capture evidence, and report failures or gaps clearly. Avoid unrelated edits.",
            false,
        )),
        _ => None,
    }
}

/// Run a `task` tool call: a nested, non-streaming agent loop whose final report becomes the tool
/// result. The subagent inherits cancellation and approval policy. Its token usage is forwarded as
/// normal usage events, so the UI and cost ledger account for it.
fn run_task(
    args: &Value,
    ctx: &StepContext<'_>,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<String, String> {
    let Some(role_raw) = arg_str(args, "role") else {
        return Err("task requires a role (scout, reviewer, worker, or tester)".to_string());
    };
    let Some((role_prompt, read_only)) = task_role(role_raw) else {
        return Err(format!(
            "unknown task role '{role_raw}': use scout, reviewer, worker, or tester"
        ));
    };
    let Some(prompt) = arg_str(args, "prompt").filter(|prompt| !prompt.trim().is_empty()) else {
        return Err("task requires a non-empty prompt".to_string());
    };
    if prompt.len() > TASK_PROMPT_MAX_BYTES {
        return Err(format!("task prompt exceeds {TASK_PROMPT_MAX_BYTES} bytes"));
    }
    let mode = if read_only {
        HarnessMode::Plan
    } else {
        ctx.request.mode
    };
    let mut sub = ctx.request.clone();
    sub.mode = mode;
    sub.mcp_servers = Vec::new();
    sub.budget = crate::TokenBudget {
        own: ctx.request.budget.subagent,
        subagent: 0,
    };
    sub.system = if ctx.request.system.trim().is_empty() {
        format!("{role_prompt} Working directory: {}", ctx.root.display())
    } else {
        format!("{role_prompt}\n\n{}", ctx.request.system)
    };
    sub.messages = vec![ChatMessage {
        role: Role::User,
        content: prompt.to_string(),
        images: Vec::new(),
    }];
    let mut sub_text = String::new();
    let mut sub_error: Option<String> = None;
    let mut usages: Vec<(u64, u64, u64, f64)> = Vec::new();
    let mut capped: Option<ToolActivity> = None;
    let result = {
        let mut forwarded = Vec::new();
        let mut collect = |event: ChatEvent| match event {
            ChatEvent::Done { text } => sub_text = text,
            ChatEvent::Error(message) => {
                if sub_error.is_none() {
                    sub_error = Some(message);
                }
            }
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => usages.push((input_tokens, output_tokens, cached_input_tokens, cost_usd)),
            ChatEvent::FileChange(change) => forwarded.push(change),
            ChatEvent::Tool(row) if row.name == crate::SUBAGENT_BUDGET => {
                capped = Some(row);
            }
            _ => {}
        };
        let result = send_native_depth(
            ctx.agent,
            ctx.base,
            ctx.key,
            &sub,
            &mut collect,
            ctx.depth + 1,
        );
        for change in forwarded {
            emit(ChatEvent::FileChange(change));
        }
        result
    };
    for (input_tokens, output_tokens, cached_input_tokens, cost_usd) in usages {
        emit(ChatEvent::Usage {
            input_tokens,
            output_tokens,
            cached_input_tokens,
            cost_usd,
        });
    }
    let stopped = capped.is_some();
    if let Some(row) = capped {
        emit(ChatEvent::Tool(row));
    }
    if let Err(err) = result {
        return Err(format!("subagent failed: {err}"));
    }
    if let Some(error) = sub_error {
        return Err(format!("subagent failed: {error}"));
    }
    if sub_text.trim().is_empty() {
        return Err(if stopped {
            "subagent reached its token budget before it wrote a report".to_string()
        } else {
            "subagent returned an empty report".to_string()
        });
    }
    let report = truncate_chars(&sub_text, TASK_RESULT_CHARS);
    Ok(if stopped {
        format!("{report}\n[stopped at the token budget; the work may be unfinished]")
    } else {
        report
    })
}

/// Tools that only read, need no approval and do not depend on each other.
const PARALLEL_TOOLS: [&str; 6] = [
    "read_file",
    "list_dir",
    "glob",
    "search_files",
    "file_hash",
    "web_fetch",
];
/// Threads used for one batch of read-only calls.
const PARALLEL_LIMIT: usize = 8;

type Traced = (ToolOutcome, Vec<crate::types::FileChange>);

/// When every call of a model message only reads, run them side by side. The results come back
/// in call order; an empty vector means the calls run one after another as usual.
fn run_reads_together(
    pending: &[PendingCall],
    ctx: &StepContext<'_>,
    emit: &mut dyn FnMut(ChatEvent),
) -> Vec<Option<Traced>> {
    if pending.len() < 2
        || !pending
            .iter()
            .all(|call| PARALLEL_TOOLS.contains(&call.name.as_str()))
    {
        return Vec::new();
    }
    let parsed: Vec<Option<Value>> = pending.iter().map(|call| parse_args(call).ok()).collect();
    if let (Some(first), Some(Some(args))) = (pending.first(), parsed.first()) {
        emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: first.name.clone(),
            detail: tool_summary(&first.name, args),
            status: ToolStatus::Running,
            result: String::new(),
        }));
    } else {
        return Vec::new();
    }
    let (root, request) = (ctx.root, ctx.request);
    let mut results = Vec::with_capacity(pending.len());
    for (calls, args) in pending
        .chunks(PARALLEL_LIMIT)
        .zip(parsed.chunks(PARALLEL_LIMIT))
    {
        std::thread::scope(|threads| {
            let handles: Vec<_> = calls
                .iter()
                .zip(args)
                .map(|(call, args)| {
                    args.as_ref().map(|args| {
                        threads.spawn(move || {
                            super::cancel::scope(&request.cancel, || {
                                execute_tool_traced(root, request.mode, &call.name, args, None)
                            })
                        })
                    })
                })
                .collect();
            // A call whose arguments did not parse, or whose thread died, runs in order instead.
            results.extend(
                handles
                    .into_iter()
                    .map(|handle| handle.and_then(|handle| handle.join().ok())),
            );
        });
    }
    results
}

/// Run one call (or refuse it) and append the tool message the model reads next.
fn run_call(
    call: PendingCall,
    ctx: &StepContext<'_>,
    mcp: &mut crate::mcp::McpManager,
    messages: &mut Vec<Value>,
    emit: &mut dyn FnMut(ChatEvent),
    prefetched: Option<Traced>,
    announced: bool,
) -> bool {
    let PendingCall { id, name, .. } = &call;
    let request = ctx.request;
    let args = match parse_args(&call) {
        Ok(args) => args,
        Err(detail) => {
            let detail = detail.to_string();
            emit(ChatEvent::Tool(ToolActivity {
                id: String::new(),
                parent: String::new(),
                name: name.clone(),
                detail: truncate_chars(&call.args_string, 160),
                status: ToolStatus::Error,
                result: bounded_tool_result(&detail),
            }));
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
            return true;
        }
    };
    let summary = tool_summary(name, &args);
    if plan_denied(request.mode, name) {
        let detail = plan_denial_detail(name);
        emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: name.clone(),
            detail: summary,
            status: ToolStatus::Denied,
            result: bounded_tool_result(&detail),
        }));
        messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
        return true;
    }
    let preview =
        if asks_first(request.mode) && requires_approval(name) && request.approval.is_some() {
            match preview_for_call(ctx.root, request.mode, name, &args) {
                Ok(preview) => preview,
                Err(message) => {
                    emit(ChatEvent::Tool(ToolActivity {
                        id: String::new(),
                        parent: String::new(),
                        name: name.clone(),
                        detail: summary,
                        status: ToolStatus::Error,
                        result: bounded_tool_result(&message),
                    }));
                    messages.push(json!({"role": "tool", "tool_call_id": id, "content": message}));
                    return true;
                }
            }
        } else {
            None
        };
    let selection = match request_approval(
        request.mode,
        name,
        approval_detail(name, &args),
        preview,
        request.approval.as_ref(),
    ) {
        Ok(selection) => selection,
        Err(detail) => {
            let detail = detail.to_string();
            emit(ChatEvent::Tool(ToolActivity {
                id: String::new(),
                parent: String::new(),
                name: name.clone(),
                detail: summary,
                status: ToolStatus::Denied,
                result: bounded_tool_result(&detail),
            }));
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
            return true;
        }
    };
    if !announced {
        emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: name.clone(),
            detail: summary.clone(),
            status: ToolStatus::Running,
            result: String::new(),
        }));
    }
    let (result, status) = if name == "task" && ctx.depth == 0 {
        match run_task(&args, ctx, emit) {
            Ok(text) => (text, ToolStatus::Done),
            Err(text) => (text, ToolStatus::Error),
        }
    } else if crate::mcp::is_mcp_tool_name(name) {
        match super::cancel::scope(&request.cancel, || mcp.call_tool(name, &args)) {
            Ok(text) => (text, ToolStatus::Done),
            Err(err) => (err.to_string(), ToolStatus::Error),
        }
    } else {
        let (outcome, changes) = prefetched.unwrap_or_else(|| {
            super::cancel::scope(&request.cancel, || {
                execute_tool_traced(ctx.root, request.mode, name, &args, selection.as_deref())
            })
        });
        for change in changes {
            emit(ChatEvent::FileChange(change));
        }
        match outcome {
            ToolOutcome::Done(text) => (text, ToolStatus::Done),
            ToolOutcome::Denied(text) => (text, ToolStatus::Denied),
            ToolOutcome::Error(text) => (text, ToolStatus::Error),
        }
    };
    let (shown_result, image) = super::agent_tools::split_image_result(&result);
    emit(ChatEvent::Tool(ToolActivity {
        id: String::new(),
        parent: String::new(),
        name: name.clone(),
        detail: summary,
        status,
        result: bounded_tool_result(shown_result),
    }));
    let tool_content = match image {
        Some((mime, data)) => json!([
            {"type": "text", "text": shown_result},
            {"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{data}")}}
        ]),
        None => json!(result),
    };
    messages.push(json!({"role": "tool", "tool_call_id": id, "content": tool_content}));
    status == ToolStatus::Error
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
        let Some(parts) = message["content"].as_array() else {
            continue;
        };
        let (mut found, text): (Vec<Value>, Vec<Value>) = parts
            .iter()
            .cloned()
            .partition(|part| part["type"] == "image_url");
        images.append(&mut found);
        message["content"] = text
            .first()
            .map_or_else(|| json!(""), |part| part["text"].clone());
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
    send_native_depth(agent, base, key, request, emit, 0)
}

fn send_native_depth(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
    depth: usize,
) -> Result<(), ProviderError> {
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

    // Subagents use the built-in tools only: they must not spawn a second copy of every MCP server.
    let mut mcp = if depth == 0 && !request.side {
        start_mcp(&root, request, emit)
    } else {
        crate::mcp::McpManager::none()
    };
    let ctx = StepContext {
        agent,
        base,
        key,
        request,
        root: &root,
        depth,
    };
    let mut messages: Vec<Value> = messages_json(&request.system, &request.messages);
    let mut totals = Totals::default();
    let mut last_content = String::new();
    let mut streamed_text = false;
    let scope = crate::native::ToolScope::detect(&root, request);
    let limits = Limits::for_model("lumen-native", &request.model);
    let mut repeats = RepeatGuard::default();
    let mut overflowed = false;

    let max_turns = max_turns();
    for turn in 0..max_turns {
        if is_cancelled(request) {
            return cancelled(emit);
        }
        let cap = request.budget.own;
        if cap > 0 && totals.input.saturating_add(totals.output) >= cap {
            totals.emit(emit);
            emit(ChatEvent::Tool(ToolActivity {
                id: String::new(),
                parent: String::new(),
                name: crate::SUBAGENT_BUDGET.to_string(),
                detail: cap.to_string(),
                status: ToolStatus::Done,
                result: String::new(),
            }));
            emit(ChatEvent::Done { text: last_content });
            return Ok(());
        }
        let tools = if request.side {
            Value::Array(Vec::new())
        } else {
            tool_definitions_for(&mcp.tool_definitions(), depth == 0, scope)
        };
        trim(&mut messages, chars(&tools), limits);
        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "stream": true,
            "stream_options": {"include_usage": true},
        });
        if !request.side {
            body["tools"] = tools;
            body["tool_choice"] = json!("auto");
        }
        if base.contains("api.openai.com") {
            // One routing key per conversation keeps its requests on the same cache.
            body["prompt_cache_key"] = json!(cache_key(&root, request));
        }
        if let Some(effort) = crate::openai_compat::reasoning_effort(request) {
            body["reasoning_effort"] = json!(effort);
        }
        // Tokens reach the UI as they arrive. Text of an earlier tool turn is already in the transcript:
        // the first piece of this turn starts a new paragraph.
        let mut first_piece = true;
        let mut turn_text = String::new();
        let (response, streamed) = {
            let streamed_before = streamed_text;
            // Both stream callbacks emit, so the sink is shared between them.
            let sink = std::cell::RefCell::new(&mut *emit);
            let mut on_text = |piece: &str| {
                let shown = if first_piece && streamed_before {
                    format!("\n\n{piece}")
                } else {
                    piece.to_string()
                };
                first_piece = false;
                turn_text.push_str(piece);
                (sink.borrow_mut())(ChatEvent::Delta(shown));
            };
            let mut headers = None;
            let result = stream::post_chat_stream(
                agent,
                base,
                key,
                &body,
                &request.cancel,
                &mut headers,
                &mut on_text,
                &mut |thought| (sink.borrow_mut())(ChatEvent::Thought(thought.to_string())),
            );
            if let Some(headers) = headers {
                emit(ChatEvent::ResponseHeaders(headers));
            }
            match result {
                Ok(pair) => pair,
                Err(ProviderError::Cancelled) => return cancelled(emit),
                Err(err)
                    if !overflowed
                        && is_context_overflow(&err)
                        && trim_after_overflow(&mut messages) =>
                {
                    overflowed = true;
                    continue;
                }
                Err(err) => return fail(emit, err),
            }
        };
        if streamed && !turn_text.is_empty() {
            streamed_text = true;
        }
        if let Some(usage) = response.get("usage").filter(|u| !u.is_null()) {
            totals.add(usage);
        }
        let Some(message) = response.pointer("/choices/0/message") else {
            let detail = truncate_chars(&response.to_string(), 400);
            return fail(
                emit,
                ProviderError::Parse(format!("response missing choices[0].message: {detail}")),
            );
        };
        if !streamed && let Some(thought) = reasoning_text(message) {
            emit(ChatEvent::Thought(thought.to_string()));
        }
        let content = content_text(message.get("content"));
        if !content.is_empty() && streamed {
            last_content = content.clone();
        } else if !content.is_empty() {
            last_content = content.clone();
            // Text of an earlier tool turn is already in the transcript: start a new paragraph.
            let delta = if streamed_text {
                format!("\n\n{content}")
            } else {
                content.clone()
            };
            streamed_text = true;
            emit(ChatEvent::Delta(delta));
        }

        let tool_calls: Vec<Value> = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if tool_calls.is_empty() {
            totals.emit(emit);
            emit(ChatEvent::Done { text: content });
            return Ok(());
        }

        let (sanitized_calls, pending) = collect_calls(&tool_calls, turn);
        let assistant_content = if content.is_empty() {
            Value::Null
        } else {
            Value::String(content)
        };
        messages.push(json!({
            "role": "assistant",
            "content": assistant_content,
            "tool_calls": sanitized_calls,
        }));
        let before = messages.len();
        let mut ready = run_reads_together(&pending, &ctx, emit);
        let mut stuck = false;
        for (index, call) in pending.into_iter().enumerate() {
            let prefetched = ready.get_mut(index).and_then(Option::take);
            // The first of a parallel batch was already announced.
            let announced = index == 0 && prefetched.is_some();
            let (name, args) = (call.name.clone(), call.args_string.clone());
            let failed = run_call(
                call,
                &ctx,
                &mut mcp,
                &mut messages,
                emit,
                prefetched,
                announced,
            );
            if let Some(message) = messages.last_mut() {
                let result = message["content"].as_str().unwrap_or_default().to_owned();
                match repeats.note(&name, &args, &result, failed) {
                    Repeat::No => {}
                    Repeat::Remind(note) => message["content"] = json!(result + &note),
                    Repeat::Stop => stuck = true,
                }
            }
        }
        if stuck {
            totals.emit(emit);
            return fail(
                emit,
                ProviderError::Api(
                    "the agent repeated the same failing tool call and was stopped".to_string(),
                ),
            );
        }
        lift_tool_images(&mut messages, before);
    }

    totals.emit(emit);
    if last_content.is_empty() {
        fail(
            emit,
            ProviderError::Api(format!(
                "agent reached the {max_turns}-turn limit without a final answer; send \"continue\" to let it keep going (LUMEN_NATIVE_MAX_TURNS raises the limit)"
            )),
        )
    } else {
        emit(ChatEvent::Status(format!(
            "Paused after {max_turns} tool turns; send \"continue\" to keep going"
        )));
        emit(ChatEvent::Done { text: last_content });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
