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

use super::ask;
use super::lumen_mcp;
use super::rpc::{self, Builder, METHOD_NOT_FOUND, Rpc, RpcError};
use super::wire::{Inbox, Wire};
use super::{CANCEL_GRACE, HANDSHAKE_TIMEOUT, TICK};
use crate::config::{DETAIL_TEXT_CHARS, ERROR_TEXT_CHARS, build_prompt, truncate_chars};
use crate::emit::{cancelled, fail};
use crate::openai::MAX_RESPONSE_BYTES;
use crate::types::{
    AgentQuestion, ApprovalDecision, ApprovalKind, ApprovalRequest, ChatEvent, ChatRequest, Effort,
    FileChange, HarnessMode, ProviderError, ToolActivity,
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
        HarnessMode::Build => ("on-request", "workspace-write"),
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

#[derive(Clone, Debug, Default)]
struct ItemNote {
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
    },
    FileChange {
        rpc_id: Value,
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
    fn emit(&mut self, event: ChatEvent) {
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
                PendingAsk::Command { rpc_id } | PendingAsk::FileChange { rpc_id } => {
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
            if let Some(config) = lumen_mcp::codex_config(&lumen_mcp::servers_for(self.request)) {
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
            "item/commandExecution/outputDelta" => {
                if let Some(id) = params.get("itemId").and_then(Value::as_str)
                    && let Some(note) = self.items.get_mut(id)
                    && note.output.len() < 64 * 1024
                {
                    note.output.push_str(item_str(params, "delta"));
                }
            }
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
                let last = params.pointer("/tokenUsage/last").unwrap_or(&Value::Null);
                let get = |key: &str| last.get(key).and_then(Value::as_u64).unwrap_or(0);
                self.usage.0 += get("inputTokens");
                self.usage.1 += get("outputTokens");
                self.usage.2 += get("cachedInputTokens");
                self.saw_usage = true;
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
            "collabAgentToolCall" | "subAgentActivity" => {
                note.name = "subagent".to_string();
                note.detail = truncate_chars(item_str(item, "prompt"), DETAIL_TEXT_CHARS);
            }
            "plan" => {
                note.name = "plan".to_string();
                note.detail = "Proposed plan".to_string();
            }
            "agentMessage" => {}
            _ => return,
        }
        let activity = (!note.name.is_empty()).then(|| ToolActivity {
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
                    self.record_file_changes(&note, &changes);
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
            name: note.name,
            detail: note.detail,
            status,
            result: truncate_chars(result.trim(), RESULT_CHARS),
        }));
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
                before,
                after,
                added,
                removed,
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
                self.asks
                    .insert(token, PendingAsk::Command { rpc_id: id.clone() });
                self.wire.ask(
                    token,
                    &hook,
                    ApprovalRequest {
                        tool: "run_command".to_string(),
                        detail: truncate_chars(detail, DETAIL_TEXT_CHARS),
                        preview: None,
                        kind: ApprovalKind::Tool,
                        always_label,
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
                self.asks
                    .insert(token, PendingAsk::FileChange { rpc_id: id.clone() });
                self.wire.ask(
                    token,
                    &hook,
                    ApprovalRequest {
                        tool: "edit".to_string(),
                        detail: truncate_chars(&detail, DETAIL_TEXT_CHARS),
                        preview: None,
                        kind: ApprovalKind::Tool,
                        always_label: Some("Allow changes to these files this session".to_string()),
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
            PendingAsk::Command { rpc_id } | PendingAsk::FileChange { rpc_id } => {
                let word = match decision {
                    ApprovalDecision::ApproveAlways => "acceptForSession",
                    d if d.is_approved() => "accept",
                    _ => "decline",
                };
                self.reply(&rpc_id, json!({"decision": word}))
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
