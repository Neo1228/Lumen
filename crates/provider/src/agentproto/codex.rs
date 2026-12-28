//! `codex app-server` JSON-RPC client (stdio, newline-delimited JSON without the `jsonrpc` member).
//!
//! Wire format from the Codex repository (`codex-rs/app-server-protocol`): `initialize` +
//! `initialized`, `thread/start|resume`, `turn/start|interrupt`, `item/*` notifications and the
//! server requests `item/commandExecution/requestApproval`, `item/fileChange/requestApproval`,
//! `item/tool/requestUserInput`, `item/permissions/requestApproval` and
//! `mcpServer/elicitation/request`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use lumen_common::ToolStatus;
use serde_json::{Value, json};

mod threads;

use super::ask;
use super::lumen_mcp;
use super::rpc::{self, Builder, METHOD_NOT_FOUND, Rpc, RpcError};
use super::wire::{Inbox, Wire};
use super::{CANCEL_GRACE, HANDSHAKE_TIMEOUT, TICK};
use crate::config::{
    APPROVAL_TEXT_CHARS, DETAIL_TEXT_CHARS, ERROR_TEXT_CHARS, build_prompt, truncate_chars,
};
use crate::emit::{cancelled, fail};
use crate::openai::MAX_RESPONSE_BYTES;
use crate::types::ApprovalPreview;
use crate::types::{
    AgentQuestion, ApprovalContext, ApprovalDecision, ApprovalKind, ApprovalRequest, ChatEvent,
    ChatRequest, Effort, FileChange, HarnessMode, ProviderError, ToolActivity,
};

const PROMPT_HISTORY: usize = 12;
const MAX_TRACKED_ITEMS: usize = 512;
const RESULT_CHARS: usize = 2_000;
/// Largest file snapshotted before a file change (for checkpoints).
const MAX_SNAPSHOT_BYTES: u64 = 512 * 1024;

/// Spawn `codex app-server` and run one turn.
pub(crate) fn send_codex_app_server(
    executable: &Path,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    if let Err(why) = super::pinned::verify("Codex", executable, request) {
        return fail(emit, ProviderError::Other(why));
    }
    let mut cmd = Command::new(executable);
    cmd.arg("app-server").current_dir(&request.cwd);
    let wire = match Wire::spawn(cmd) {
        Ok(wire) => wire,
        Err(err) => return fail(emit, err),
    };
    run(wire, request, emit)
}

/// Codex `AskForApproval` (kebab-case) and `SandboxMode` for a Lumen mode.
pub(crate) fn policy_for(mode: HarnessMode) -> (&'static str, &'static str) {
    match mode {
        HarnessMode::Plan => ("on-request", "read-only"),
        HarnessMode::Build | HarnessMode::AcceptEdits => ("on-request", "workspace-write"),
        HarnessMode::Full => ("never", "danger-full-access"),
    }
}

fn effort_arg(effort: Effort) -> &'static str {
    match effort {
        Effort::Minimal => "minimal",
        Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        Effort::XHigh | Effort::Ultra | Effort::Persistent | Effort::Max => "xhigh",
    }
}

/// One file of a pending file-change item, as Codex described it.
#[derive(Clone, Debug)]
struct ChangeNote {
    path: String,
    /// `add`, `delete` or `update`.
    kind: String,
    diff: String,
}

/// One file of a file-change approval with the content before and after the change.
#[derive(Clone, Debug)]
struct FilePlan {
    full: PathBuf,
    rel: String,
    before: Option<String>,
    after: Option<String>,
}

/// Content to put back once Codex has applied a change the user only partly accepted.
#[derive(Clone, Debug)]
struct Revert {
    full: PathBuf,
    rel: String,
    /// What Codex leaves on disk (the file as the full change makes it).
    applied: Option<String>,
    /// What the file should hold: the accepted hunks only.
    wanted: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct ItemNote {
    changes: Vec<ChangeNote>,
    name: String,
    detail: String,
    /// Files of a file-change item with their content before the change.
    before: Vec<(String, Option<Vec<u8>>)>,
    streamed: bool,
    output: String,
}

enum PendingAsk {
    Command {
        rpc_id: Value,
        detail: String,
    },
    FileChange {
        rpc_id: Value,
        item_id: String,
        detail: String,
        plans: Vec<FilePlan>,
        preview: Option<ApprovalPreview>,
    },
    Questions {
        rpc_id: Value,
        questions: Vec<AgentQuestion>,
    },
    Permissions {
        rpc_id: Value,
        requested: Value,
    },
    Elicitation {
        rpc_id: Value,
        schema: Value,
        questions: Vec<AgentQuestion>,
    },
}

enum CallErr {
    Rpc(RpcError),
    Fatal(ProviderError),
}

impl From<ProviderError> for CallErr {
    fn from(err: ProviderError) -> Self {
        Self::Fatal(err)
    }
}

struct Turn<'a> {
    wire: Wire,
    emit: &'a mut dyn FnMut(ChatEvent),
    request: &'a ChatRequest,
    builder: Builder,
    next_id: u64,
    thread_id: Option<String>,
    turn_id: Option<String>,
    text: String,
    items: HashMap<String, ItemNote>,
    asks: HashMap<u64, PendingAsk>,
    next_token: u64,
    cancel_at: Option<Instant>,
    interrupt_sent: bool,
    finished: Option<Result<(), ProviderError>>,
    usage: (u64, u64, u64),
    saw_usage: bool,
    last_error: Option<String>,
    /// File changes the user accepted in part: put right once Codex has applied them.
    reverts: HashMap<String, Vec<Revert>>,
    /// Subagent threads of this turn.
    threads: threads::Threads,
    /// Set while a subagent's item is handled: the spawning call and the row's id.
    under: Option<(String, String)>,
}

/// Run one turn over `wire`.
pub(crate) fn run(
    wire: Wire,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let mut turn = Turn {
        wire,
        emit,
        request,
        builder: Builder { versioned: false },
        next_id: 0,
        thread_id: None,
        turn_id: None,
        text: String::new(),
        items: HashMap::new(),
        asks: HashMap::new(),
        next_token: 0,
        cancel_at: None,
        interrupt_sent: false,
        finished: None,
        usage: (0, 0, 0),
        saw_usage: false,
        last_error: None,
        reverts: HashMap::new(),
        threads: threads::Threads::default(),
        under: None,
    };
    let outcome = turn.drive();
    turn.wire.kill();
    match outcome {
        Ok(()) => Ok(()),
        Err(ProviderError::Cancelled) => cancelled(turn.emit),
        Err(err) => fail(turn.emit, err),
    }
}

impl Turn<'_> {
    fn emit(&mut self, mut event: ChatEvent) {
        if let Some((call, row)) = &self.under
            && let ChatEvent::Tool(tool) = &mut event
        {
            tool.parent.clone_from(call);
            tool.id.clone_from(row);
        }
        (self.emit)(event);
    }

    fn drive(&mut self) -> Result<(), ProviderError> {
        self.call_fatal(
            "initialize",
            json!({"clientInfo": {"name": "lumen", "title": "Lumen", "version": env!("CARGO_PKG_VERSION")}}),
        )?;
        let note = self.builder.notification("initialized", json!({}));
        self.send(&note)?;
        let (thread_id, resumed) = self.open_thread()?;
        self.thread_id = Some(thread_id.clone());
        if let Some(slot) = &self.request.agent_session {
            slot.set_id(Some(thread_id.clone()));
        }
        let prompt = self.prompt_input(resumed);
        let mut params = json!({"threadId": thread_id, "input": prompt});
        if let Some(object) = params.as_object_mut() {
            object.insert("effort".to_string(), json!(effort_arg(self.request.effort)));
            let model = self.request.model.trim();
            if !model.is_empty() && model != "default" {
                object.insert("model".to_string(), json!(model));
            }
        }
        let started = self.call_fatal("turn/start", params)?;
        if let Some(id) = started.pointer("/turn/id").and_then(Value::as_str) {
            self.turn_id = Some(id.to_string());
        }
        // The turn runs until `turn/completed`; everything arrives as notifications.
        loop {
            if self.finished.is_some() {
                break;
            }
            self.stop_requested_children()?;
            match self.pump()? {
                None => {}
                Some(message) => self.handle(message)?,
            }
        }
        self.finish()
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn send(&mut self, message: &Value) -> Result<(), ProviderError> {
        match self.wire.send(message) {
            Ok(()) => Ok(()),
            Err(_) if self.cancel_at.is_none() => Err(self.crash()),
            Err(err) => Err(err),
        }
    }

    fn crash(&mut self) -> ProviderError {
        ProviderError::Other(self.wire.exit_summary("Codex"))
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, CallErr> {
        let id = self.id();
        let message = self.builder.request(id, method, params);
        self.send(&message)?;
        let started = Instant::now();
        loop {
            if self.thread_id.is_none() && started.elapsed() > HANDSHAKE_TIMEOUT {
                return Err(CallErr::Fatal(ProviderError::Other(format!(
                    "Codex did not answer {method} within {}s",
                    HANDSHAKE_TIMEOUT.as_secs()
                ))));
            }
            match self.pump()? {
                None => {}
                Some(Rpc::Response { id: got, result }) if got == json!(id) => {
                    return result.map_err(CallErr::Rpc);
                }
                Some(other) => self.handle(other)?,
            }
        }
    }

    fn call_fatal(&mut self, method: &str, params: Value) -> Result<Value, ProviderError> {
        match self.call(method, params) {
            Ok(value) => Ok(value),
            Err(CallErr::Rpc(err)) => Err(ProviderError::Api(format!(
                "Codex rejected {method}: {}",
                truncate_chars(&err.message, ERROR_TEXT_CHARS)
            ))),
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }

    fn pump(&mut self) -> Result<Option<Rpc>, ProviderError> {
        if self
            .request
            .cancel
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.begin_cancel()?;
        }
        if let Some(at) = self.cancel_at {
            if at.elapsed() > CANCEL_GRACE {
                return Err(ProviderError::Cancelled);
            }
            // The turn id may arrive after the cancel click (turn/start still in flight).
            self.send_interrupt()?;
        }
        match self.wire.recv(TICK) {
            None => Ok(None),
            Some(Inbox::Eof) => {
                if self.cancel_at.is_some() {
                    return Err(ProviderError::Cancelled);
                }
                Err(self.crash())
            }
            Some(Inbox::Answer { token, decision }) => {
                self.on_answer(token, &decision)?;
                Ok(None)
            }
            Some(Inbox::Line(line)) => Ok(rpc::parse(&line)),
            Some(Inbox::Oversized { bytes }) => Err(super::wire::oversized(bytes)),
        }
    }

    fn begin_cancel(&mut self) -> Result<(), ProviderError> {
        if self.cancel_at.is_some() {
            return Ok(());
        }
        if self.thread_id.is_none() {
            return Err(ProviderError::Cancelled);
        }
        self.cancel_at = Some(Instant::now());
        let pending: Vec<(u64, PendingAsk)> = self.asks.drain().collect();
        for (_, ask) in pending {
            let (rpc_id, reply) = match ask {
                PendingAsk::Command { rpc_id, .. } | PendingAsk::FileChange { rpc_id, .. } => {
                    (rpc_id, json!({"decision": "cancel"}))
                }
                PendingAsk::Questions { rpc_id, .. } => (rpc_id, json!({"answers": {}})),
                PendingAsk::Permissions { rpc_id, .. } => (rpc_id, json!({"permissions": {}})),
                PendingAsk::Elicitation { rpc_id, .. } => (rpc_id, json!({"action": "cancel"})),
            };
            let message = self.builder.result(&rpc_id, reply);
            let _ = self.send(&message);
        }
        self.send_interrupt()
    }

    fn send_interrupt(&mut self) -> Result<(), ProviderError> {
        if self.interrupt_sent {
            return Ok(());
        }
        let (Some(thread), Some(turn)) = (self.thread_id.clone(), self.turn_id.clone()) else {
            return Ok(());
        };
        self.interrupt_sent = true;
        let id = self.id();
        let message = self.builder.request(
            id,
            "turn/interrupt",
            json!({"threadId": thread, "turnId": turn}),
        );
        self.send(&message)
    }

    fn thread_params(&self) -> Value {
        let (approval, sandbox) = policy_for(self.request.mode);
        let mut params = json!({
            "cwd": self.request.cwd.to_string_lossy(),
            "approvalPolicy": approval,
            "sandbox": sandbox,
        });
        if let Some(object) = params.as_object_mut() {
            let model = self.request.model.trim();
            if !model.is_empty() && model != "default" {
                object.insert("model".to_string(), json!(model));
            }
            // Lumen's MCP servers, next to the ones in the user's own Codex config.
            let mut config = lumen_mcp::codex_config(&lumen_mcp::servers_for(self.request));
            if !self.request.extra_roots.is_empty() {
                // The workspace-write sandbox covers the working directory; add the task's
                // other repositories.
                let roots: Vec<Value> = self
                    .request
                    .extra_roots
                    .iter()
                    .map(|root| json!(root.to_string_lossy()))
                    .collect();
                if let Some(map) = config.get_or_insert_with(|| json!({})).as_object_mut() {
                    map.insert(
                        "sandbox_workspace_write.writable_roots".to_string(),
                        Value::Array(roots),
                    );
                }
            }
            if let Some(config) = config {
                object.insert("config".to_string(), config);
            }
        }
        params
    }

    fn open_thread(&mut self) -> Result<(String, bool), ProviderError> {
        let stored = self
            .request
            .agent_session
            .as_ref()
            .and_then(|slot| slot.id());
        if let Some(id) = stored {
            let mut params = self.thread_params();
            if let Some(object) = params.as_object_mut() {
                object.insert("threadId".to_string(), json!(id));
            }
            match self.call("thread/resume", params) {
                Ok(result) => {
                    let thread = result
                        .pointer("/thread/id")
                        .and_then(Value::as_str)
                        .unwrap_or(&id)
                        .to_string();
                    return Ok((thread, true));
                }
                Err(CallErr::Fatal(err)) => return Err(err),
                Err(CallErr::Rpc(err)) => {
                    self.emit(ChatEvent::Status(format!(
                        "Could not resume the Codex thread ({}); starting a new one",
                        truncate_chars(&err.message, 120)
                    )));
                }
            }
        }
        let mut params = self.thread_params();
        if let Some(object) = params.as_object_mut() {
            let system = self.request.system.trim();
            if !system.is_empty() {
                object.insert("developerInstructions".to_string(), json!(system));
            }
        }
        let result = self.call_fatal("thread/start", params)?;
        let id = result
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| ProviderError::Other("Codex returned no thread id".to_string()))?;
        Ok((id.to_string(), false))
    }

    fn prompt_input(&self, resumed: bool) -> Value {
        let last_user = self
            .request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == crate::types::Role::User);
        let text = if resumed {
            last_user.map(|m| m.content.clone()).unwrap_or_default()
        } else {
            build_prompt("", &self.request.messages, PROMPT_HISTORY)
        };
        let mut input = vec![json!({"type": "text", "text": text, "text_elements": []})];
        if let Some(message) = last_user {
            for image in &message.images {
                input.push(json!({
                    "type": "image",
                    "url": format!("data:{};base64,{}", image.media_type, image.data),
                }));
            }
        }
        Value::Array(input)
    }

    fn finish(&mut self) -> Result<(), ProviderError> {
        self.close_children();
        if self.saw_usage {
            let (input, output, cached) = self.usage;
            self.emit(ChatEvent::Usage {
                input_tokens: input,
                output_tokens: output,
                cached_input_tokens: cached,
                cost_usd: 0.0,
            });
        }
        match self.finished.take() {
            Some(Ok(())) => {
                let text = std::mem::take(&mut self.text);
                self.emit(ChatEvent::Done { text });
                Ok(())
            }
            Some(Err(err)) => Err(err),
            None => Err(ProviderError::Other(
                "Codex turn ended without a status".to_string(),
            )),
        }
    }

    fn handle(&mut self, message: Rpc) -> Result<(), ProviderError> {
        match message {
            Rpc::Notification { method, params } => {
                if let Some(thread) = self.child_thread(&params) {
                    return self.on_child_notification(&thread, &method, &params);
                }
                self.on_notification(&method, &params);
                Ok(())
            }
            Rpc::Request { id, method, params } => {
                self.on_request(&id, &method, &params)?;
                Ok(())
            }
            Rpc::Response { .. } => Ok(()),
        }
    }
}

/// The reverts that leave only the hunks in `ids` applied. A file with every hunk selected needs
/// none. An error means the selection cannot be honoured, so the whole change must be declined.
fn partial_reverts(
    plans: &[FilePlan],
    preview: Option<&ApprovalPreview>,
    ids: &[String],
) -> Result<Vec<Revert>, String> {
    let preview = preview.ok_or("the change has no preview")?;
    // A cut preview hides hunks the user never saw.
    if preview.truncated || preview.files.len() != plans.len() {
        return Err("the preview was cut short".to_string());
    }
    let mut out = Vec::new();
    for (plan, file) in plans.iter().zip(&preview.files) {
        if file.hunks.is_empty() || file.hunks.iter().all(|h| ids.contains(&h.id)) {
            continue;
        }
        let selected: Vec<String> = file
            .hunks
            .iter()
            .filter(|h| ids.contains(&h.id))
            .map(|h| h.id.clone())
            .collect();
        let wanted = if selected.is_empty() {
            plan.before.clone()
        } else {
            let single = ApprovalPreview {
                files: vec![file.clone()],
                truncated: preview.truncated,
            };
            Some(crate::native::apply_selected_hunks(
                plan.before.as_deref(),
                &single,
                &selected,
                plan.after.as_deref().unwrap_or(""),
            )?)
        };
        out.push(Revert {
            full: plan.full.clone(),
            rel: plan.rel.clone(),
            applied: plan.after.clone(),
            wanted,
        });
    }
    Ok(out)
}

fn item_str<'a>(item: &'a Value, key: &str) -> &'a str {
    item.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn mcp_text(result: &Value) -> String {
    let mut out = String::new();
    if let Some(parts) = result.get("content").and_then(Value::as_array) {
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                out.push_str(text);
                out.push('\n');
            }
        }
    }
    out.trim_end().to_string()
}

impl Turn<'_> {
    fn append_text(&mut self, text: &str) -> bool {
        if self.text.len().saturating_add(text.len()) > MAX_RESPONSE_BYTES {
            return false;
        }
        self.text.push_str(text);
        true
    }

    fn on_output_delta(&mut self, params: &Value) {
        if let Some(id) = params.get("itemId").and_then(Value::as_str)
            && let Some(note) = self.items.get_mut(id)
            && note.output.len() < 64 * 1024
        {
            note.output.push_str(item_str(params, "delta"));
        }
    }

    fn count_usage(&mut self, params: &Value) {
        let last = params.pointer("/tokenUsage/last").unwrap_or(&Value::Null);
        let get = |key: &str| last.get(key).and_then(Value::as_u64).unwrap_or(0);
        self.usage.0 += get("inputTokens");
        self.usage.1 += get("outputTokens");
        self.usage.2 += get("cachedInputTokens");
        self.saw_usage = true;
    }

    fn on_notification(&mut self, method: &str, params: &Value) {
        match method {
            "item/agentMessage/delta" => {
                let delta = item_str(params, "delta");
                if delta.is_empty() {
                    return;
                }
                if let Some(id) = params.get("itemId").and_then(Value::as_str)
                    && let Some(note) = self.items.get_mut(id)
                {
                    note.streamed = true;
                }
                if self.append_text(delta) {
                    self.emit(ChatEvent::Delta(delta.to_string()));
                }
            }
            "item/reasoning/textDelta" | "item/reasoning/summaryTextDelta" => {
                let delta = item_str(params, "delta");
                if !delta.is_empty() {
                    self.emit(ChatEvent::Thought(delta.to_string()));
                }
            }
            "item/commandExecution/outputDelta" => self.on_output_delta(params),
            "thread/started" => self.thread_started(params),
            "item/started" => {
                if let Some(item) = params.get("item") {
                    self.item_started(item);
                }
            }
            "item/completed" => {
                if let Some(item) = params.get("item") {
                    self.item_completed(item);
                }
            }
            "turn/started" => {
                if self.turn_id.is_none()
                    && let Some(id) = params.pointer("/turn/id").and_then(Value::as_str)
                {
                    self.turn_id = Some(id.to_string());
                }
            }
            "turn/plan/updated" => self.plan_updated(params),
            "thread/tokenUsage/updated" => {
                self.count_usage(params);
                if let Some(window) = params
                    .pointer("/tokenUsage/modelContextWindow")
                    .and_then(Value::as_u64)
                {
                    crate::discovery::report_context_window(
                        crate::codex::PROVIDER_ID,
                        &self.request.model,
                        window,
                    );
                }
            }
            "error" => {
                let will_retry = params
                    .get("willRetry")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let message = params
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("Codex reported an error");
                if will_retry {
                    self.emit(ChatEvent::Status(format!(
                        "Codex is retrying: {}",
                        truncate_chars(message, 160)
                    )));
                } else {
                    self.last_error = Some(truncate_chars(message, ERROR_TEXT_CHARS));
                }
            }
            "turn/completed" => self.turn_completed(params),
            _ => {}
        }
    }

    fn turn_completed(&mut self, params: &Value) {
        let status = params
            .pointer("/turn/status")
            .and_then(Value::as_str)
            .unwrap_or("completed");
        self.finished = Some(match status {
            "completed" => Ok(()),
            "interrupted" => Err(ProviderError::Cancelled),
            _ => {
                let message = params
                    .pointer("/turn/error/message")
                    .and_then(Value::as_str)
                    .map(|m| truncate_chars(m, ERROR_TEXT_CHARS))
                    .or_else(|| self.last_error.clone())
                    .unwrap_or_else(|| "Codex turn failed".to_string());
                Err(ProviderError::Api(message))
            }
        });
    }

    fn plan_updated(&mut self, params: &Value) {
        let Some(steps) = params.get("plan").and_then(Value::as_array) else {
            return;
        };
        let mut lines = Vec::new();
        let mut done = 0usize;
        for step in steps {
            let mark = match item_str(step, "status") {
                "completed" => {
                    done += 1;
                    "[x]"
                }
                "inProgress" => "[~]",
                _ => "[ ]",
            };
            lines.push(format!("{mark} {}", item_str(step, "step")));
        }
        self.emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: "plan".to_string(),
            detail: "Agent plan".to_string(),
            status: if !steps.is_empty() && done == steps.len() {
                ToolStatus::Done
            } else {
                ToolStatus::Running
            },
            result: truncate_chars(&lines.join("\n"), RESULT_CHARS),
        }));
    }

    fn resolve(&self, path: &str) -> PathBuf {
        let candidate = Path::new(path);
        if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.request.cwd.join(candidate)
        }
    }

    fn rel(&self, full: &Path) -> String {
        full.strip_prefix(&self.request.cwd)
            .unwrap_or(full)
            .to_string_lossy()
            .replace('\\', "/")
    }

    fn snapshot(&self, path: &str) -> Option<Vec<u8>> {
        let full = self.resolve(path);
        let meta = std::fs::metadata(&full).ok()?;
        (meta.is_file() && meta.len() <= MAX_SNAPSHOT_BYTES)
            .then(|| std::fs::read(&full).ok())
            .flatten()
    }

    fn item_started(&mut self, item: &Value) {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            return;
        };
        if self.items.len() >= MAX_TRACKED_ITEMS {
            return;
        }
        if self.collab_item(item, false) {
            return;
        }
        let kind = item_str(item, "type");
        let mut note = ItemNote::default();
        match kind {
            "commandExecution" => {
                note.name = "run_command".to_string();
                note.detail = truncate_chars(item_str(item, "command"), DETAIL_TEXT_CHARS);
            }
            "fileChange" => {
                note.name = "edit".to_string();
                let changes = item
                    .get("changes")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                note.changes = changes
                    .iter()
                    .map(|c| ChangeNote {
                        path: item_str(c, "path").to_string(),
                        kind: c
                            .pointer("/kind/type")
                            .or_else(|| c.get("kind"))
                            .and_then(Value::as_str)
                            .unwrap_or("update")
                            .to_string(),
                        diff: item_str(c, "diff").to_string(),
                    })
                    .collect();
                let paths: Vec<String> = changes
                    .iter()
                    .map(|c| item_str(c, "path").to_string())
                    .collect();
                note.before = paths
                    .iter()
                    .map(|p| (p.clone(), self.snapshot(p)))
                    .collect();
                note.detail = truncate_chars(&paths.join(", "), DETAIL_TEXT_CHARS);
            }
            "mcpToolCall" => {
                note.name = format!("{}:{}", item_str(item, "server"), item_str(item, "tool"));
                note.detail = truncate_chars(
                    &item
                        .get("arguments")
                        .map(Value::to_string)
                        .unwrap_or_default(),
                    DETAIL_TEXT_CHARS,
                );
            }
            "dynamicToolCall" => {
                note.name = item_str(item, "tool").to_string();
                note.detail = truncate_chars(
                    &item
                        .get("arguments")
                        .map(Value::to_string)
                        .unwrap_or_default(),
                    DETAIL_TEXT_CHARS,
                );
            }
            "webSearch" => {
                note.name = "web_search".to_string();
                note.detail = truncate_chars(item_str(item, "query"), DETAIL_TEXT_CHARS);
            }
            "plan" => {
                note.name = "plan".to_string();
                note.detail = "Proposed plan".to_string();
            }
            "agentMessage" => {}
            _ => return,
        }
        let activity = (!note.name.is_empty()).then(|| ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: note.name.clone(),
            detail: note.detail.clone(),
            status: ToolStatus::Running,
            result: String::new(),
        });
        self.items.insert(id.to_string(), note);
        if let Some(activity) = activity {
            self.emit(ChatEvent::Tool(activity));
        }
    }

    fn item_completed(&mut self, item: &Value) {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            return;
        };
        if self.collab_item(item, true) {
            return;
        }
        let kind = item_str(item, "type");
        if kind == "agentMessage" {
            let streamed = self.items.get(id).is_some_and(|n| n.streamed);
            let full = item_str(item, "text");
            if !streamed && !full.is_empty() && self.append_text(full) {
                self.emit(ChatEvent::Delta(full.to_string()));
            }
            return;
        }
        let Some(note) = self.items.get(id).cloned() else {
            return;
        };
        let raw_status = item_str(item, "status");
        let status = match raw_status {
            "failed" | "declined" | "error" => ToolStatus::Error,
            _ => ToolStatus::Done,
        };
        let mut result = String::new();
        match kind {
            "commandExecution" => {
                result = item
                    .get("aggregatedOutput")
                    .and_then(Value::as_str)
                    .map_or_else(|| note.output.clone(), str::to_string);
                if let Some(code) = item.get("exitCode").and_then(Value::as_i64)
                    && code != 0
                {
                    result.push_str(&format!("\n(exit code {code})"));
                }
            }
            "fileChange" => {
                let changes = item
                    .get("changes")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                for change in &changes {
                    result.push_str(item_str(change, "path"));
                    result.push('\n');
                }
                if status == ToolStatus::Done {
                    self.apply_reverts(id);
                    self.record_file_changes(&note, &changes);
                } else {
                    self.reverts.remove(id);
                }
            }
            "mcpToolCall" => {
                result = item
                    .get("result")
                    .filter(|r| !r.is_null())
                    .map(mcp_text)
                    .or_else(|| {
                        item.pointer("/error/message")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .unwrap_or_default();
            }
            "plan" => result = item_str(item, "text").to_string(),
            _ => {}
        }
        self.emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: note.name,
            detail: note.detail,
            status,
            result: truncate_chars(result.trim(), RESULT_CHARS),
        }));
    }

    /// The before and after content of every file of file-change item `item_id`, and the
    /// preview of the whole change (hunks the user can pick one by one). Empty when the item's
    /// diffs cannot be applied to the files as they are now (the card then asks yes or no).
    fn file_plans(&self, item_id: &str) -> (Vec<FilePlan>, Option<ApprovalPreview>) {
        let Some(note) = self.items.get(item_id) else {
            return (Vec::new(), None);
        };
        let mut plans = Vec::new();
        for change in &note.changes {
            let full = self.resolve(&change.path);
            let rel = self.rel(&full);
            let before = self
                .snapshot(&change.path)
                .and_then(|bytes| String::from_utf8(bytes).ok());
            let exists = full.is_file();
            if exists && before.is_none() {
                // Binary or too large to preview.
                return (Vec::new(), None);
            }
            let after = match change.kind.as_str() {
                "add" => Some(change.diff.clone()),
                "delete" => None,
                _ => match crate::native::apply_diff_text(
                    before.as_deref().unwrap_or(""),
                    &change.diff,
                    &rel,
                ) {
                    Ok(text) => Some(text),
                    Err(_) => return (Vec::new(), None),
                },
            };
            plans.push(FilePlan {
                full,
                rel,
                before,
                after,
            });
        }
        if plans.is_empty() {
            return (plans, None);
        }
        let files: Vec<(String, Option<String>, Option<String>)> = plans
            .iter()
            .map(|plan| (plan.rel.clone(), plan.before.clone(), plan.after.clone()))
            .collect();
        let preview = crate::native::multi_file_preview(&files);
        (plans, Some(preview))
    }

    /// After Codex applied a change the user accepted only in part, restore the files to the
    /// accepted hunks. A file that changed again since (another edit, the user) is left alone.
    fn apply_reverts(&mut self, item_id: &str) {
        let Some(reverts) = self.reverts.remove(item_id) else {
            return;
        };
        let mut restored = Vec::new();
        for revert in reverts {
            let current = std::fs::read_to_string(&revert.full).ok();
            if current != revert.applied {
                self.emit(ChatEvent::Status(format!(
                    "{} changed again; the declined hunks were not reverted",
                    revert.rel
                )));
                continue;
            }
            let written = match &revert.wanted {
                Some(text) => std::fs::write(&revert.full, text),
                None => std::fs::remove_file(&revert.full),
            };
            match written {
                Ok(()) => restored.push(revert.rel),
                Err(err) => self.emit(ChatEvent::Status(format!(
                    "Could not revert the declined hunks of {}: {err}",
                    revert.rel
                ))),
            }
        }
        if restored.is_empty() {
            return;
        }
        self.emit(ChatEvent::Status(format!(
            "Reverted the declined hunks in {}",
            restored.join(", ")
        )));
        let note = format!(
            "The user accepted only some of your edits to {}. The hunks they declined were reverted, so re-read the file before editing it again.",
            restored.join(", ")
        );
        self.steer(&note);
    }

    /// Tell the agent why the user said no, as a steering message into the running turn
    /// (Codex's approval reply has no text field of its own).
    fn say_why_declined(
        &mut self,
        decision: &ApprovalDecision,
        what: &str,
        detail: &str,
    ) -> Result<(), ProviderError> {
        let ApprovalDecision::DenyWith(reason) = decision else {
            return Ok(());
        };
        let reason = reason.trim();
        if reason.is_empty() {
            return Ok(());
        }
        let note = format!(
            "The user declined the {what} ({}) and said: {reason}",
            truncate_chars(detail, 160)
        );
        self.steer(&note);
        Ok(())
    }

    /// `turn/steer`: add a message to the running turn. Fire and forget; a refusal changes nothing.
    fn steer(&mut self, text: &str) {
        let (Some(thread), Some(turn)) = (self.thread_id.clone(), self.turn_id.clone()) else {
            return;
        };
        let id = self.id();
        let message = self.builder.request(
            id,
            "turn/steer",
            json!({
                "threadId": thread,
                "expectedTurnId": turn,
                "input": [{"type": "text", "text": text, "text_elements": []}],
            }),
        );
        let _ = self.send(&message);
    }

    fn record_file_changes(&mut self, note: &ItemNote, changes: &[Value]) {
        for change in changes {
            let path = item_str(change, "path");
            let full = self.resolve(path);
            let before = note
                .before
                .iter()
                .find(|(p, _)| p == path)
                .and_then(|(_, bytes)| bytes.clone());
            let after = self.snapshot(path);
            if before == after {
                continue;
            }
            let rel = self.rel(&full);
            let before_text = before.as_deref().and_then(|b| std::str::from_utf8(b).ok());
            let after_text = after.as_deref().and_then(|b| std::str::from_utf8(b).ok());
            let (added, removed) = if before.is_some() && before_text.is_none()
                || after.is_some() && after_text.is_none()
            {
                (0, 0)
            } else {
                crate::native::text_diff_preview(&rel, before_text, after_text)
                    .files
                    .first()
                    .map_or((0, 0), |file| (file.added, file.removed))
            };
            self.emit(ChatEvent::FileChange(FileChange {
                path: rel,
                before: before.into(),
                after: after.into(),
                added,
                removed,
                executable: false,
            }));
        }
    }
}

impl Turn<'_> {
    fn reply(&mut self, id: &Value, result: Value) -> Result<(), ProviderError> {
        let message = self.builder.result(id, result);
        self.send(&message)
    }

    fn token(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }

    fn on_request(
        &mut self,
        id: &Value,
        method: &str,
        params: &Value,
    ) -> Result<(), ProviderError> {
        if self.cancel_at.is_some() {
            let reply = match method {
                "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                    json!({"decision": "cancel"})
                }
                "item/tool/requestUserInput" => json!({"answers": {}}),
                "item/permissions/requestApproval" => json!({"permissions": {}, "scope": "turn"}),
                "mcpServer/elicitation/request" => json!({"action": "cancel"}),
                other => {
                    let message = self.builder.error(
                        id,
                        METHOD_NOT_FOUND,
                        &format!("method not supported: {other}"),
                    );
                    return self.send(&message);
                }
            };
            return self.reply(id, reply);
        }
        let auto = self.request.approval.clone();
        match method {
            "item/commandExecution/requestApproval" => {
                let command = item_str(params, "command");
                let reason = item_str(params, "reason");
                let reason_text = if command.is_empty() {
                    String::new()
                } else {
                    truncate_chars(reason, DETAIL_TEXT_CHARS)
                };
                let detail = if command.is_empty() { reason } else { command };
                let always_label = params
                    .get("proposedExecpolicyAmendment")
                    .filter(|v| !v.is_null())
                    .map(|_| "Always allow similar commands this session".to_string());
                let Some(hook) = auto else {
                    let decision = if self.request.mode == HarnessMode::Plan {
                        "decline"
                    } else {
                        "accept"
                    };
                    return self.reply(id, json!({"decision": decision}));
                };
                let token = self.token();
                self.asks.insert(
                    token,
                    PendingAsk::Command {
                        rpc_id: id.clone(),
                        detail: truncate_chars(detail, DETAIL_TEXT_CHARS),
                    },
                );
                self.wire.ask(
                    token,
                    &hook,
                    ApprovalRequest {
                        tool: "run_command".to_string(),
                        detail: truncate_chars(detail, APPROVAL_TEXT_CHARS),
                        preview: None,
                        kind: ApprovalKind::Tool,
                        always_label,
                        context: ApprovalContext {
                            reason: Some(reason_text).filter(|text| !text.is_empty()),
                            ..ApprovalContext::default()
                        },
                    },
                );
                Ok(())
            }
            "item/fileChange/requestApproval" => {
                let item_id = item_str(params, "itemId");
                let detail = self
                    .items
                    .get(item_id)
                    .map(|n| n.detail.clone())
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| item_str(params, "reason").to_string());
                let Some(hook) = auto else {
                    let decision = if self.request.mode == HarnessMode::Plan {
                        "decline"
                    } else {
                        "accept"
                    };
                    return self.reply(id, json!({"decision": decision}));
                };
                let token = self.token();
                let (plans, preview) = self.file_plans(item_id);
                self.asks.insert(
                    token,
                    PendingAsk::FileChange {
                        rpc_id: id.clone(),
                        item_id: item_id.to_string(),
                        detail: truncate_chars(&detail, DETAIL_TEXT_CHARS),
                        plans,
                        preview: preview.clone(),
                    },
                );
                self.wire.ask(
                    token,
                    &hook,
                    ApprovalRequest {
                        tool: "edit".to_string(),
                        detail: truncate_chars(&detail, DETAIL_TEXT_CHARS),
                        preview,
                        kind: ApprovalKind::Tool,
                        always_label: Some("Allow changes to these files this session".to_string()),
                        context: ApprovalContext {
                            reason: Some(truncate_chars(
                                item_str(params, "reason"),
                                DETAIL_TEXT_CHARS,
                            ))
                            .filter(|text| !text.is_empty()),
                            blocked_path: Some(item_str(params, "grantRoot").to_string())
                                .filter(|text| !text.is_empty()),
                            ..ApprovalContext::default()
                        },
                    },
                );
                Ok(())
            }
            "item/tool/requestUserInput" => {
                let questions = ask::questions_from_codex(params);
                let Some(hook) = auto else {
                    return self.reply(id, json!({"answers": {}}));
                };
                let token = self.token();
                self.asks.insert(
                    token,
                    PendingAsk::Questions {
                        rpc_id: id.clone(),
                        questions: questions.clone(),
                    },
                );
                self.wire.ask(
                    token,
                    &hook,
                    ApprovalRequest {
                        tool: "ask_user".to_string(),
                        detail: questions
                            .first()
                            .map(|q| truncate_chars(&q.question, DETAIL_TEXT_CHARS))
                            .unwrap_or_default(),
                        preview: None,
                        kind: ApprovalKind::Questions(questions),
                        always_label: None,
                        context: Default::default(),
                    },
                );
                Ok(())
            }
            "item/permissions/requestApproval" => {
                let requested = params
                    .get("permissions")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let Some(hook) = auto else {
                    let granted = if self.request.mode == HarnessMode::Plan {
                        json!({})
                    } else {
                        requested
                    };
                    return self.reply(id, json!({"permissions": granted, "scope": "turn"}));
                };
                let token = self.token();
                self.asks.insert(
                    token,
                    PendingAsk::Permissions {
                        rpc_id: id.clone(),
                        requested: requested.clone(),
                    },
                );
                self.wire.ask(
                    token,
                    &hook,
                    ApprovalRequest {
                        tool: "permissions".to_string(),
                        detail: truncate_chars(
                            &format!("{} {}", item_str(params, "reason"), requested),
                            DETAIL_TEXT_CHARS,
                        ),
                        preview: None,
                        kind: ApprovalKind::Tool,
                        always_label: Some("Allow for this session".to_string()),
                        context: Default::default(),
                    },
                );
                Ok(())
            }
            "mcpServer/elicitation/request" => {
                let message = item_str(params, "message");
                let schema = params
                    .get("requestedSchema")
                    .cloned()
                    .unwrap_or(Value::Null);
                let questions = ask::questions_from_elicitation(message, &schema);
                let form = params
                    .get("mode")
                    .and_then(Value::as_str)
                    .is_none_or(|m| m == "form");
                let Some(hook) = auto else {
                    return self.reply(id, json!({"action": "cancel"}));
                };
                if questions.is_empty() || !form {
                    return self.reply(id, json!({"action": "decline"}));
                }
                let token = self.token();
                self.asks.insert(
                    token,
                    PendingAsk::Elicitation {
                        rpc_id: id.clone(),
                        schema,
                        questions: questions.clone(),
                    },
                );
                self.wire.ask(
                    token,
                    &hook,
                    ApprovalRequest {
                        tool: "ask_user".to_string(),
                        detail: truncate_chars(message, DETAIL_TEXT_CHARS),
                        preview: None,
                        kind: ApprovalKind::Questions(questions),
                        always_label: None,
                        context: Default::default(),
                    },
                );
                Ok(())
            }
            other => {
                let message = self.builder.error(
                    id,
                    METHOD_NOT_FOUND,
                    &format!("method not supported: {other}"),
                );
                self.send(&message)
            }
        }
    }

    fn on_answer(&mut self, token: u64, decision: &ApprovalDecision) -> Result<(), ProviderError> {
        let Some(ask) = self.asks.remove(&token) else {
            return Ok(());
        };
        match ask {
            PendingAsk::Command { rpc_id, detail } => {
                let word = match decision {
                    ApprovalDecision::ApproveAlways => "acceptForSession",
                    d if d.is_approved() => "accept",
                    _ => "decline",
                };
                self.reply(&rpc_id, json!({"decision": word}))?;
                self.say_why_declined(decision, "command", &detail)
            }
            PendingAsk::FileChange {
                rpc_id,
                item_id,
                detail,
                plans,
                preview,
            } => {
                let mut word = match decision {
                    ApprovalDecision::ApproveAlways => "acceptForSession",
                    d if d.is_approved() => "accept",
                    _ => "decline",
                };
                if let ApprovalDecision::ApproveHunks(ids) = decision {
                    match partial_reverts(&plans, preview.as_ref(), ids) {
                        Ok(reverts) if !reverts.is_empty() => {
                            self.reverts.insert(item_id, reverts);
                        }
                        Ok(_) => {}
                        Err(reason) => {
                            word = "decline";
                            self.emit(ChatEvent::Status(format!(
                                "Declined the whole file change: {reason}, so single hunks cannot be applied"
                            )));
                        }
                    }
                }
                self.reply(&rpc_id, json!({"decision": word}))?;
                self.say_why_declined(decision, "file change", &detail)
            }
            PendingAsk::Questions { rpc_id, questions } => {
                if let ApprovalDecision::Answers(answers) = decision {
                    self.emit(ChatEvent::Tool(ask::receipt(&questions, answers)));
                }
                let result = match decision {
                    ApprovalDecision::Answers(answers) => ask::codex_response(answers),
                    _ => json!({"answers": {}}),
                };
                self.reply(&rpc_id, result)
            }
            PendingAsk::Permissions { rpc_id, requested } => {
                let result = if decision.is_approved() {
                    let scope = if matches!(decision, ApprovalDecision::ApproveAlways) {
                        "session"
                    } else {
                        "turn"
                    };
                    json!({"permissions": requested, "scope": scope})
                } else {
                    json!({"permissions": {}, "scope": "turn"})
                };
                self.reply(&rpc_id, result)
            }
            PendingAsk::Elicitation {
                rpc_id,
                schema,
                questions,
            } => {
                if let ApprovalDecision::Answers(answers) = decision {
                    self.emit(ChatEvent::Tool(ask::receipt(&questions, answers)));
                }
                let result = match decision {
                    ApprovalDecision::Answers(answers) => json!({
                        "action": "accept",
                        "content": ask::elicitation_content(&schema, &questions, answers),
                    }),
                    ApprovalDecision::Deny | ApprovalDecision::DenyWith(_) => {
                        json!({"action": "decline"})
                    }
                    _ => json!({"action": "cancel"}),
                };
                self.reply(&rpc_id, result)
            }
        }
    }
}

#[cfg(test)]
mod partial_tests {
    use super::*;

    #[test]
    fn a_cut_preview_declines_instead_of_applying_every_hunk() {
        let lines = |tag: &str| {
            (0..5_000)
                .map(|n| format!("{tag}{n}\n"))
                .collect::<String>()
        };
        let plans = [FilePlan {
            full: "big.txt".into(),
            rel: "big.txt".to_string(),
            before: Some(lines("a")),
            after: Some(lines("b")),
        }];
        let preview = crate::native::multi_file_preview(&[(
            "big.txt".to_string(),
            plans[0].before.clone(),
            plans[0].after.clone(),
        )]);
        assert!(preview.truncated);
        let pick = vec![preview.files[0].hunks[0].id.clone()];
        assert!(partial_reverts(&plans, Some(&preview), &pick).is_err());
        assert!(partial_reverts(&plans, None, &pick).is_err());
    }
}
