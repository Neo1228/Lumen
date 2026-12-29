use super::error::ToolError;
use crate::config::truncate_chars;
use crate::emit::{cancelled, check_cancel, fail, is_cancelled};
use crate::model_table::{ModelPricing, model_info};
use crate::native::approval::{
    asks_first, execute_tool_traced, plan_denial_detail, plan_denied, preview_for_call,
    request_approval, requires_approval,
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

/// Token and cost totals across the turns of one request.
#[derive(Default)]
struct Totals {
    input: u64,
    output: u64,
    cached: u64,
    cost: f64,
    /// Report every response as it arrives (a subagent, which may be stopped before it ends)
    /// instead of one sum at the end.
    live: bool,
    /// Table price of the model, used when a response wrote the prompt cache and the server
    /// reported no cost of its own.
    pricing: ModelPricing,
}

impl Totals {
    fn add(&mut self, usage: &Value, emit: &mut dyn FnMut(ChatEvent)) {
        let numbers = usage_numbers(usage);
        let written = usage
            .pointer("/prompt_tokens_details/cache_write_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if written > 0 {
            emit(ChatEvent::CacheWrite { tokens: written });
        }
        // Every step is priced the same way: the server's own cost, else the table price with
        // the write rate. Pricing only the steps that wrote the cache would leave the others at
        // zero while the nonzero total stops the registry from pricing them.
        let cost = if numbers.cost_usd > 0.0 || written > 0 || !self.pricing.is_priced() {
            cost_with_cache_write(self.pricing, &numbers, usage)
        } else {
            self.pricing.cost_usd(
                numbers.input_tokens,
                numbers.cached_input_tokens,
                numbers.output_tokens,
            )
        };
        self.input += numbers.input_tokens;
        self.output += numbers.output_tokens;
        self.cached += numbers.cached_input_tokens;
        self.cost += cost;
        if self.live {
            emit(ChatEvent::Usage {
                input_tokens: numbers.input_tokens,
                output_tokens: numbers.output_tokens,
                cached_input_tokens: numbers.cached_input_tokens,
                cost_usd: cost,
            });
        }
    }

    /// Emit the sum, unless the server reported no usage at all.
    fn emit(&self, emit: &mut dyn FnMut(ChatEvent)) {
        if !self.live && (self.input > 0 || self.output > 0 || self.cached > 0 || self.cost > 0.0) {
            emit(ChatEvent::Usage {
                input_tokens: self.input,
                output_tokens: self.output,
                cached_input_tokens: self.cached,
                cost_usd: self.cost,
            });
        }
    }
}

/// A chat completions request that borrows the transcript: screenshots make it large.
#[derive(Serialize)]
struct ChatBody<'a> {
    model: &'a str,
    messages: &'a [Value],
    stream: bool,
    stream_options: StreamOptions,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt_cache_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'static str>,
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

/// Start the MCP servers from the workspace config plus the host's extra servers.
pub(crate) fn start_mcp(
    root: &std::path::Path,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> crate::mcp::McpManager {
    // Plan mode refuses every MCP tool, so spawning a server there would only run code for nothing.
    if request.mode == HarnessMode::Plan || super::routing::current().isolated {
        return crate::mcp::McpManager::none();
    }
    let mut mcp_config = crate::mcp::McpConfig::load_in(&crate::mcp::config_dir(), root);
    for extra in &request.mcp_servers {
        if !mcp_config
            .servers
            .iter()
            .any(|existing| existing.name == extra.name)
        {
            mcp_config.servers.push(extra.clone());
        }
    }
    let mut mcp = crate::mcp::McpManager::start_with_config(root, mcp_config);
    mcp.resume(cache_key(root, request));
    mcp.set_asker(request.approval.clone());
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

/// Per-request context a tool call needs.
struct StepContext<'a> {
    request: &'a ChatRequest,
    root: &'a std::path::Path,
    depth: usize,
    /// Set in a subagent: how it shares the workspace and the provider with its siblings.
    sibling: Option<&'a Sibling>,
    /// The turn's gates, which its subagents keep.
    gates: &'a std::sync::Arc<Gates>,
    /// The tool pipeline of this request: gates, protected files, masking and stop checks.
    pipeline: Pipeline,
}

impl StepContext<'_> {
    /// A call as the pipeline sees it. `patched` are the files a patch writes
    /// ([`gate::patched_files`]); other tools name their file in their arguments.
    fn tool_call<'c>(
        &self,
        name: &'c str,
        args: &'c Value,
        patched: &'c [String],
        root: &'c std::path::Path,
    ) -> ToolCall<'c> {
        ToolCall {
            agent: gate::BUILTIN_AGENT,
            subagent: self.sibling.is_some(),
            name,
            args,
            paths: patched,
            root,
        }
    }
}

/// Tools that only read, need no approval and do not depend on each other.
const PARALLEL_TOOLS: [&str; 7] = [
    "read_file",
    "list_dir",
    "glob",
    "search_files",
    "symbol_map",
    "file_hash",
    "web_fetch",
];
/// Threads used for one batch of read-only calls.
const PARALLEL_LIMIT: usize = 8;

type Traced = (ToolOutcome, Vec<crate::types::FileChange>);

/// Whether a call shows the model the content of the file it names.
fn reads_one_file(name: &str) -> bool {
    matches!(name, "read_file" | "file_hash")
}

/// When every call of a model message only reads, run them side by side. The results come back
/// in call order; an empty vector means the calls run one after another as usual.
fn run_reads_together(
    pending: &[PendingCall],
    ctx: &StepContext<'_>,
    turn: usize,
    emit: &mut dyn FnMut(ChatEvent),
) -> Vec<Option<Traced>> {
    // Gate hooks see each call before it runs, so screened turns take them one by one.
    if pending.len() < 2
        || ctx.gates.screens_calls()
        || !pending
            .iter()
            .all(|call| PARALLEL_TOOLS.contains(&call.name.as_str()))
    {
        return Vec::new();
    }
    let parsed: Vec<Option<Value>> = pending.iter().map(|call| parse_args(call).ok()).collect();
    if let Some(sibling) = ctx.sibling {
        for (call, args) in pending.iter().zip(&parsed) {
            if let Some(args) = args.as_ref().filter(|_| reads_one_file(&call.name)) {
                sibling.note_read(ctx.root, args);
            }
        }
    }
    if let (Some(first), Some(Some(args))) = (pending.first(), parsed.first()) {
        emit(ChatEvent::Tool(ToolActivity {
            id: row_id(ctx, turn, 0, &first.name),
            parent: String::new(),
            name: first.name.clone(),
            detail: tool_summary(&first.name, args),
            status: ToolStatus::Running,
            result: String::new(),
        }));
    } else {
        return Vec::new();
    }
    let (primary, request) = (ctx.root, ctx.request);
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
                        threads.spawn(lumen_common::admin_policy::carried(move || {
                            super::cancel::scope(&request.cancel, || {
                                let root =
                                    root_for_call(primary, &request.extra_roots, &call.name, args)
                                        .unwrap_or(primary);
                                let (outcome, changes) =
                                    execute_tool_traced(root, request.mode, &call.name, args, None);
                                (labelled(primary, root, &call.name, outcome), changes)
                            })
                        }))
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

/// A finished listing or search in another repository says which folder its paths belong to.
fn labelled(
    primary: &std::path::Path,
    root: &std::path::Path,
    name: &str,
    outcome: ToolOutcome,
) -> ToolOutcome {
    match outcome {
        ToolOutcome::Done(text) => ToolOutcome::Done(label_output(primary, root, name, text)),
        other => other,
    }
}

/// The id of a call's row. A subagent's rows need one, to stay apart from its siblings' and from
/// its own repeats; so does a `task` row, which they are listed under. Other rows are matched by
/// name and arguments.
fn row_id(ctx: &StepContext<'_>, turn: usize, index: usize, name: &str) -> String {
    if ctx.sibling.is_some() {
        format!("{turn}.{index}")
    } else if name == "task" {
        format!("task-{turn}.{index}")
    } else {
        String::new()
    }
}

/// Run one call (or refuse it) and append the tool message the model reads next.
#[allow(
    clippy::too_many_arguments,
    reason = "the call, its context, the loop's transcript and sink are all explicit"
)]
fn run_call(
    call: PendingCall,
    ctx: &StepContext<'_>,
    row_id: &str,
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
                id: row_id.to_owned(),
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
    if plan_denied(request.mode, name, &args) {
        let detail = plan_denial_detail(name);
        emit(ChatEvent::Tool(ToolActivity {
            id: row_id.to_owned(),
            parent: String::new(),
            name: name.clone(),
            detail: summary,
            status: ToolStatus::Denied,
            result: bounded_tool_result(&detail),
        }));
        messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
        return true;
    }
    if let Some(detail) = Pipeline::forbidden(name, &args) {
        emit(ChatEvent::Tool(ToolActivity {
            id: row_id.to_owned(),
            parent: String::new(),
            name: name.clone(),
            detail: summary,
            status: ToolStatus::Denied,
            result: bounded_tool_result(&detail),
        }));
        messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
        return true;
    }
    // The folder this call works in: the working directory or another chosen repository.
    let root = match root_for_call(ctx.root, &request.extra_roots, name, &args) {
        Ok(root) => root,
        Err(detail) => {
            let detail = detail.to_string();
            emit(ChatEvent::Tool(ToolActivity {
                id: row_id.to_owned(),
                parent: String::new(),
                name: name.clone(),
                detail: summary,
                status: ToolStatus::Error,
                result: bounded_tool_result(&detail),
            }));
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
            return true;
        }
    };
    let patched = gate::patched_files(ctx.gates, root, name, &args);
    let tool = ctx.tool_call(name, &args, &patched, root);
    let required = match gate::screened(ctx.pipeline.admit(&tool)) {
        Ok(required) => required,
        Err(detail) => {
            emit(ChatEvent::Tool(ToolActivity {
                id: row_id.to_owned(),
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
    // What changes the workspace, the desktop or the browser; siblings take turns at these.
    let changes_something = requires_approval(name, &args) || name == "todo";
    let sibling = ctx.sibling.filter(|_| changes_something);
    // Do not ask the user about a write that would be refused anyway.
    if let Some(message) = sibling.and_then(|sibling| sibling.conflict(root, name, &args)) {
        emit(ChatEvent::Tool(ToolActivity {
            id: row_id.to_owned(),
            parent: String::new(),
            name: name.clone(),
            detail: summary,
            status: ToolStatus::Error,
            result: bounded_tool_result(&message),
        }));
        messages.push(json!({"role": "tool", "tool_call_id": id, "content": message}));
        return true;
    }
    let preview =
        if asks_first(request.mode) && requires_approval(name, &args) && request.approval.is_some()
        {
            // A required approval shows the same diff.
            match preview_for_call(root, request.mode, name, &args) {
                Ok(preview) => absolute_preview(ctx.root, root, preview).map(|mut preview| {
                    super::user_input::current().scrub_preview(&mut preview);
                    preview
                }),
                Err(message) => {
                    emit(ChatEvent::Tool(ToolActivity {
                        id: row_id.to_owned(),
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
        &args,
        approval_detail(name, &args),
        preview,
        request.approval.as_ref(),
        required,
    ) {
        Ok(selection) => selection,
        Err(detail) => {
            let detail = detail.to_string();
            emit(ChatEvent::Tool(ToolActivity {
                id: row_id.to_owned(),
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
            id: row_id.to_owned(),
            parent: String::new(),
            name: name.clone(),
            detail: summary.clone(),
            status: ToolStatus::Running,
            result: String::new(),
        }));
    }
    let mut undone = None;
    let (mut result, mut status) = if crate::mcp::runs_on_mcp(name) {
        // Siblings take turns here too: one must not watch the files while another writes them.
        let turn = sibling.map(Sibling::take_turn);
        if matches!(turn, Some(None)) {
            ("stopped before the tool ran".to_string(), ToolStatus::Error)
        } else {
            let watched = ctx.pipeline.watch(&tool);
            let answer = match super::cancel::scope(&request.cancel, || {
                mcp.call_tool_reporting(name, &args, &mut |line| emit(ChatEvent::Status(line)))
            }) {
                Ok(text) => (text, ToolStatus::Done),
                Err(err) => (err.to_string(), ToolStatus::Error),
            };
            undone = watched.settle(&[]);
            answer
        }
    } else if super::user_input::is_user_input(name) {
        super::user_input::run(name, &args, request)
    } else {
        if let Some(sibling) = ctx.sibling
            && reads_one_file(name)
            && prefetched.is_none()
        {
            sibling.note_read(root, &args);
        }
        let turn = sibling.map(Sibling::take_turn);
        // A sibling may have changed the file while this call waited for approval or its turn.
        let refusal = match &turn {
            Some(None) => Some("stopped before the tool ran".to_string()),
            _ => sibling.and_then(|sibling| sibling.conflict(root, name, &args)),
        };
        if let Some(message) = refusal {
            (message, ToolStatus::Error)
        } else {
            let watched = ctx.pipeline.watch(&tool);
            let (outcome, mut changes) = prefetched.unwrap_or_else(|| {
                super::cancel::scope(&request.cancel, || {
                    let (outcome, changes) =
                        execute_tool_traced(root, request.mode, name, &args, selection.as_deref());
                    (labelled(ctx.root, root, name, outcome), changes)
                })
            });
            let changed: Vec<String> = changes.iter().map(|change| change.path.clone()).collect();
            undone = watched.settle(&changed);
            if let Some(reverted) = &undone {
                changes.retain(|change| {
                    !reverted
                        .paths
                        .iter()
                        .any(|path| path.ends_with(&change.path))
                });
            }
            if let Some(sibling) = sibling
                && (matches!(outcome, ToolOutcome::Done(_)) || !changes.is_empty())
            {
                sibling.note_changes(root, name, &args, &changes);
            }
            absolute_changes(ctx.root, root, &mut changes);
            super::user_input::current().scrub_changes(&mut changes);
            // Sent while the turn is held, so changes are recorded in the order they happened.
            for change in changes {
                emit(ChatEvent::FileChange(change));
            }
            match outcome {
                ToolOutcome::Done(text) => (text, ToolStatus::Done),
                ToolOutcome::Denied(text) => (text, ToolStatus::Denied),
                ToolOutcome::Error(text) => (text, ToolStatus::Error),
            }
        }
    };
    // Everything hooks, the model, the transcript and the logs get from here on.
    let vault = super::user_input::current();
    result = vault.scrub(result);
    if let Some(reverted) = undone {
        result.push_str(&reverted.note);
        status = ToolStatus::Error;
    }
    let (shown, image) = super::agent_tools::split_image_result(&result);
    let mut shown_result = shown.to_owned();
    let outcome = Outcome {
        result: shown,
        failed: status == ToolStatus::Error,
    };
    if status != ToolStatus::Denied
        && let Some(report) = ctx.pipeline.settle(&tool, &outcome).checks
    {
        shown_result = format!("{shown_result}\n{report}");
    }
    emit(ChatEvent::Tool(ToolActivity {
        id: row_id.to_owned(),
        parent: String::new(),
        name: name.clone(),
        detail: summary,
        status,
        result: bounded_tool_result(&shown_result),
    }));
    let tool_content = match image {
        Some((mime, data)) => json!([
            {"type": "text", "text": shown_result},
            {"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{data}")}}
        ]),
        None => json!(shown_result),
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

/// The model steps of one request, up to the final answer's text.
#[allow(
    clippy::too_many_arguments,
    reason = "transport, request, subagent context and the two sinks are all explicit"
)]
fn run_steps(
    agent: &ureq::Agent,
    base: &str,
    key: &str,
    request: &ChatRequest,
    root: &std::path::Path,
    depth: usize,
    sibling: Option<&Sibling>,
    gates: &std::sync::Arc<Gates>,
    totals: &mut Totals,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<String, ProviderError> {
    // Subagents use the built-in tools only: they must not spawn a second copy of every MCP server.
    let mut mcp = if depth == 0 && !request.side {
        start_mcp(root, request, emit)
    } else {
        crate::mcp::McpManager::none()
    };
    let vault = super::user_input::current();
    let mut ctx = StepContext {
        request,
        root,
        depth,
        sibling,
        gates,
        pipeline: gate::builtin_pipeline(gates, request, sibling.is_some(), &vault),
    };
    let mut messages: Vec<Value> = messages_json(&request.system, &request.messages);
    let mut last_content = String::new();
    let mut streamed_text = false;
    let scope = crate::native::ToolScope::detect(root, request);
    let limits = Limits::for_model("lumen-native", &request.model);
    let mut repeats = RepeatGuard::default();
    let mut overflowed = false;
    // A subagent has its own prompt and cache; only the conversation's requests are compared.
    let prefix = sibling
        .is_none()
        .then(|| PrefixWatch::new(request))
        .flatten();

    let max_turns = max_turns();
    for turn in 0..max_turns {
        if sibling.is_some_and(Sibling::stopped) || is_cancelled(request) {
            return Err(ProviderError::Cancelled);
        }
        let cap = request.budget.own;
        if cap > 0 && totals.input.saturating_add(totals.output) >= cap {
            emit(ChatEvent::Tool(ToolActivity {
                id: String::new(),
                parent: String::new(),
                name: crate::SUBAGENT_BUDGET.to_string(),
                detail: cap.to_string(),
                status: ToolStatus::Done,
                result: String::new(),
            }));
            return gate::unmet_stop(&ctx.pipeline).map_or(Ok(last_content), Err);
        }
        let tools = if request.side {
            Value::Array(Vec::new())
        } else {
            tool_definitions_for(&mcp.tool_definitions(), depth == 0, scope)
        };
        repeats.trim(&mut messages, chars(&tools), limits)?;
        let body = ChatBody {
            model: &request.model,
            messages: &messages,
            stream: true,
            stream_options: StreamOptions {
                include_usage: true,
            },
            tool_choice: (!request.side).then_some("auto"),
            tools: (!request.side).then_some(tools),
            // One routing key per conversation keeps its requests on the same cache.
            prompt_cache_key: base
                .contains("api.openai.com")
                .then(|| cache_key(root, request)),
            reasoning_effort: crate::openai_compat::reasoning_effort(request),
        };
        if let Some(prefix) = &prefix {
            let tools = body.tools.as_ref().unwrap_or(&Value::Null);
            prefix.observe(request, tools, body.messages, emit);
        }
        // Tokens reach the UI as they arrive. Text of an earlier tool turn is already in the transcript:
        // the first piece of this turn starts a new paragraph.
        let mut turn_text = String::new();
        let mut attempt = 0;
        let outcome = loop {
            if sibling.is_some_and(|sibling| !sibling.wait_to_send()) {
                return Err(ProviderError::Cancelled);
            }
            let mut first_piece = true;
            let streamed_before = streamed_text;
            let mut headers = None;
            let result = {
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
                stream::post_chat_stream(
                    agent,
                    base,
                    key,
                    &body,
                    &request.cancel,
                    &mut headers,
                    &mut on_text,
                    &mut |thought| (sink.borrow_mut())(ChatEvent::Thought(thought.to_string())),
                )
            };
            if let Some(headers) = headers {
                emit(ChatEvent::ResponseHeaders(headers));
            }
            // A subagent sits out a rate limit or a server fault itself: there is no key rotation
            // behind it, and its siblings must not lose their work to one refused request.
            if let (Some(sibling), Err(err)) = (sibling, &result)
                && turn_text.is_empty()
                && attempt + 1 < SUBAGENT_ATTEMPTS
                && classify_error(err) == FailureKind::Transient
            {
                sibling.back_off(delay_before_retry(
                    attempt,
                    retry_base_ms(),
                    err.retry_after(),
                    retry_jitter(),
                ));
                attempt += 1;
                continue;
            }
            break result;
        };
        let (response, streamed) = match outcome {
            Ok(pair) => pair,
            Err(err)
                if !overflowed
                    && is_context_overflow(&err)
                    && trim_after_overflow(&mut messages) =>
            {
                overflowed = true;
                continue;
            }
            Err(err) => return Err(err),
        };
        if streamed && !turn_text.is_empty() {
            streamed_text = true;
        }
        if let Some(usage) = response.get("usage").filter(|u| !u.is_null()) {
            totals.add(usage, emit);
        }
        let Some(message) = response.pointer("/choices/0/message") else {
            let detail = truncate_chars(&response.to_string(), 400);
            return Err(ProviderError::Parse(format!(
                "response missing choices[0].message: {detail}"
            )));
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
        // A side request offers no tools: whatever the model asks for is not run.
        if tool_calls.is_empty() || request.side {
            // Siblings take turns: a check must not run over another subagent's half-done edit.
            let turn_held = sibling.map(Sibling::take_turn);
            let feedback = gate::finish_turn(&mut ctx.pipeline, request, emit)?;
            drop(turn_held);
            let Some(feedback) = feedback else {
                return Ok(content);
            };
            messages.push(json!({"role": "assistant", "content": content}));
            messages.push(json!({"role": "user", "content": feedback}));
            continue;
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
        let mut ready = run_reads_together(&pending, &ctx, turn, emit);
        let mut stuck = false;
        let mut calls = pending.into_iter().enumerate().peekable();
        while let Some((index, call)) = calls.next() {
            if is_cancelled(request) {
                break;
            }
            // Neighbouring `task` calls run their subagents side by side.
            if call.name == "task" && ctx.depth == 0 {
                let mut batch = vec![(index, call)];
                while let Some(next) = calls.next_if(|(_, call)| call.name == "task") {
                    batch.push(next);
                }
                let tasks = batch
                    .iter()
                    .map(|(index, call)| TaskCall {
                        row_id: row_id(&ctx, turn, *index, &call.name),
                        args: parse_args(call)
                            .map_err(|err| err.to_string())
                            .and_then(|args| screen_task(&ctx, args)),
                    })
                    .collect();
                let transport = Transport {
                    agent: agent.clone(),
                    base: base.to_owned(),
                    key: key.to_owned(),
                };
                let results = run_batch(tasks, request, root, &transport, ctx.gates, emit);
                for ((_, call), result) in batch.into_iter().zip(results) {
                    messages.push(
                        json!({"role": "tool", "tool_call_id": call.id, "content": result.text}),
                    );
                    stuck |= note_repeat(
                        &mut repeats,
                        &mut messages,
                        &call.name,
                        &call.args_string,
                        result.failed,
                    );
                }
                continue;
            }
            let prefetched = ready.get_mut(index).and_then(Option::take);
            // The first of a parallel batch was already announced.
            let announced = index == 0 && prefetched.is_some();
            let (name, args) = (call.name.clone(), call.args_string.clone());
            let id = row_id(&ctx, turn, index, &name);
            let failed = run_call(
                call,
                &ctx,
                &id,
                &mut mcp,
                &mut messages,
                emit,
                prefetched,
                announced,
            );
            stuck |= note_repeat(&mut repeats, &mut messages, &name, &args, failed);
        }
        if stuck {
            return Err(ProviderError::Api(
                "the agent repeated the same failing tool call and was stopped".to_string(),
            ));
        }
        lift_tool_images(&mut messages, before);
    }

    // Running out of turns must not pass for finishing while a check still fails.
    if let Some(error) = gate::unmet_stop(&ctx.pipeline) {
        return Err(error);
    }
    if last_content.is_empty() {
        Err(ProviderError::Api(format!(
            "agent reached the {max_turns}-turn limit without a final answer; send \"continue\" to let it keep going (LUMEN_NATIVE_MAX_TURNS raises the limit)"
        )))
    } else {
        emit(ChatEvent::Status(format!(
            "Paused after {max_turns} tool turns; send \"continue\" to keep going"
        )));
        Ok(last_content)
    }
}

/// Gate a `task` call: the delegation itself may be denied or need the user.
fn screen_task(ctx: &StepContext<'_>, args: Value) -> Result<Value, String> {
    let request = ctx.request;
    // Only the main agent delegates, so this is its call.
    let required =
        gate::screened(
            ctx.pipeline
                .admit(&ctx.tool_call("task", &args, &[], ctx.root)),
        )?;
    if required.is_some() {
        let detail = approval_detail("task", &args);
        request_approval(
            request.mode,
            "task",
            &args,
            detail,
            None,
            request.approval.as_ref(),
            required,
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(args)
}

/// Count the call just answered by the last message; true when the turn must stop.
fn note_repeat(
    repeats: &mut RepeatGuard,
    messages: &mut [Value],
    name: &str,
    args: &str,
    failed: bool,
) -> bool {
    let Some(message) = messages.last_mut() else {
        return false;
    };
    let result = message["content"].as_str().unwrap_or_default().to_owned();
    match repeats.note(name, args, &result, failed) {
        Repeat::No => false,
        Repeat::Remind(note) => {
            message["content"] = json!(result + &note);
            false
        }
        Repeat::Stop => true,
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
