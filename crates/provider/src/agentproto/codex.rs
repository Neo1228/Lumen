//! `codex app-server` JSON-RPC client (stdio, newline-delimited JSON without the `jsonrpc` member).
//!
//! Wire format from the Codex repository (`codex-rs/app-server-protocol`): `initialize` +
//! `initialized`, `thread/start|resume`, `turn/start|interrupt`, `item/*` notifications and the
//! server requests `item/commandExecution/requestApproval`, `item/fileChange/requestApproval`,
//! `item/tool/requestUserInput`, `item/permissions/requestApproval` and
//! `mcpServer/elicitation/request`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use lumen_common::ToolStatus;
use lumen_common::text_encoding::{self, Encoding};
use serde_json::{Value, json};

mod threads;

use super::ask;
use super::lumen_mcp;
use super::rpc::{self, Builder, METHOD_NOT_FOUND, Rpc, RpcError};
use super::wire::{Inbox, Wire};
use super::{CANCEL_GRACE, HANDSHAKE_TIMEOUT, TICK};
use crate::config::{DETAIL_TEXT_CHARS, ERROR_TEXT_CHARS, build_prompt, truncate_chars};
use crate::decide::{Decision, decide};
use crate::emit::{cancelled, fail};
use crate::native::Side;
use crate::native::gate::{self, ExternalCall, Gates};
use crate::native::unseen::Content;
use crate::openai::MAX_RESPONSE_BYTES;
use crate::types::{
    AgentQuestion, ApprovalContext, ApprovalDecision, ApprovalKind, ApprovalRequest, ChatEvent,
    ChatRequest, Effort, FileChange, HarnessMode, ProviderError, ToolActivity,
};
use crate::types::{ApprovalPreview, ChangeKind, PreviewFile, Unseen, UnseenWhy};
use lumen_workspace::hook_gate::Verdict;
use lumen_workspace::tool_pipeline::{Outcome, Pipeline};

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
    let mut cmd = lumen_common::proc::command(executable);
    cmd.arg("app-server").current_dir(&request.cwd);
    let wire = match Wire::spawn(cmd) {
        Ok(wire) => wire,
        Err(err) => return fail(emit, err),
    };
    run(wire, request, emit)
}

/// Codex `AskForApproval` (kebab-case) and `SandboxMode` for a Lumen mode.
/// Whether the server's `untrusted` policy asks about every command: Codex 0.149 removed the
/// list of commands it ran unasked. An unreadable version counts as older.
fn asks_about_every_command(initialized: &Value) -> bool {
    let version = initialized
        .get("userAgent")
        .and_then(Value::as_str)
        .and_then(|agent| agent.split_once('/'))
        .and_then(|(_, rest)| rest.split([' ', '-']).next());
    let mut parts = version
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse::<u32>().ok());
    matches!(
        (parts.next().flatten(), parts.next().flatten()),
        (Some(major), Some(minor)) if (major, minor) >= (0, 149)
    )
}

/// Whether an error of `thread/start` is about the approval policy.
fn names_approval_policy(error: &str) -> bool {
    [
        "untrusted",
        "UnlessTrusted",
        "approval_policy",
        "approvalPolicy",
    ]
    .iter()
    .any(|name| error.contains(name))
}

pub(crate) fn policy_for(mode: HarnessMode) -> (&'static str, &'static str) {
    match mode {
        HarnessMode::Plan => ("on-request", "read-only"),
        // `on-request` runs commands and edits inside the workspace without asking, which would
        // skip the approval choice ("Ask before tools run", or blocked). `untrusted` asks
        // about each, and the hook answers as that choice says. The app server still accepts
        // it, although Codex 0.149 retired it in config files.
        HarnessMode::Build | HarnessMode::AcceptEdits => ("untrusted", "workspace-write"),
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
    /// Where an update moves the file.
    move_to: Option<String>,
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
    /// How the file was encoded before the change.
    encoding: Encoding,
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
    /// The encoding the file had, which the restored content gets back.
    encoding: Encoding,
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
    /// Codex asks before a tool-server call.
    McpCall {
        rpc_id: Value,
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
    pipeline: Pipeline,
    /// Gate hooks or the administrator's rules screen calls: Codex is kept asking about every
    /// one.
    screens: bool,
    /// Gate hooks are among them: a call they cannot check goes to a person.
    gated: bool,
}

/// Run one turn over `wire`.
pub(crate) fn run(
    wire: Wire,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let gates = Gates::for_turn(request);
    let mut turn = Turn {
        pipeline: gates.pipeline(request, &request.provider),
        gated: request.mode != HarnessMode::Plan && gates.screens_calls(),
        screens: request.mode != HarnessMode::Plan
            && (gates.screens_calls() || lumen_common::admin_policy::current().restricts_tools()),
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
        let server = self.call_fatal(
            "initialize",
            json!({"clientInfo": {"name": "lumen", "title": "Lumen", "version": env!("CARGO_PKG_VERSION")}}),
        )?;
        let asks = self.screens || policy_for(self.request.mode).0 == "untrusted";
        if asks && !asks_about_every_command(&server) {
            let unseen = if self.screens {
                ", so gate hooks and administrator rules do not see them"
            } else {
                ""
            };
            self.emit(ChatEvent::Status(format!(
                "This Codex version runs commands it considers safe (such as cat, rg or ls) \
                 without asking{unseen}. Update Codex to 0.149 or later."
            )));
        }
        let note = self.builder.notification("initialized", json!({}));
        self.send(&note)?;
        let (thread_id, resumed) = self.open_thread()?;
        self.thread_id = Some(thread_id.clone());
        if let Some(slot) = &self.request.agent_session {
            slot.set_id(Some(thread_id.clone()));
        }
        let mut input = self.prompt_input(resumed);
        loop {
            self.run_one_turn(&thread_id, input)?;
            if !matches!(self.finished, Some(Ok(()))) || self.cancel_at.is_some() {
                break;
            }
            // The agent wants to end: the workspace's checks may send it back.
            let cancel = &self.request.cancel;
            let cancelled_before = cancel.load(std::sync::atomic::Ordering::SeqCst);
            let feedback = self.pipeline.finish_turn();
            if !cancelled_before && cancel.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(ProviderError::Cancelled);
            }
            match gate::stop_prompt(feedback, &mut *self.emit) {
                Ok(Some(prompt)) => {
                    input = json!([{"type": "text", "text": prompt, "text_elements": []}]);
                    self.finished = None;
                    self.turn_id = None;
                }
                Ok(None) => break,
                Err(unmet) => {
                    self.finished = Some(Err(unmet));
                    break;
                }
            }
        }
        self.finish()
    }

    /// Send `input` as a turn of the thread and pump until the turn ends.
    fn run_one_turn(&mut self, thread_id: &str, input: Value) -> Result<(), ProviderError> {
        let mut params = json!({"threadId": thread_id, "input": input});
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
                return Ok(());
            }
            self.stop_requested_children()?;
            match self.pump()? {
                None => {}
                Some(message) => self.handle(message)?,
            }
        }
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
                PendingAsk::Elicitation { rpc_id, .. } | PendingAsk::McpCall { rpc_id } => {
                    (rpc_id, json!({"action": "cancel"}))
                }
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
        let (mut approval, sandbox) = policy_for(self.request.mode);
        // `on-request` runs commands and patches inside the sandbox, and everything in full
        // access, without asking; `untrusted` asks about each, so the gate hooks see them.
        if self.screens {
            approval = "untrusted";
        }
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

    /// Why a turn that needs `untrusted` cannot start: managed Codex requirements may not
    /// allow it.
    fn policy_refused(&self, why: &str) -> ProviderError {
        let needed_by = if self.screens {
            "the gate hooks and administrator rules need"
        } else {
            "Lumen needs to ask before tools run"
        };
        ProviderError::Other(format!(
            "Codex refused the approval policy `untrusted`, which {needed_by}, so the turn did \
             not start. Check the approval policies your Codex requirements allow: {why}"
        ))
    }

    /// Codex may answer with another policy instead of failing.
    fn check_policy_kept(&self, opened: &Value) -> Result<(), ProviderError> {
        let asked = self.thread_params()["approvalPolicy"].clone();
        match opened.get("approvalPolicy") {
            Some(used) if asked == "untrusted" && *used != asked => {
                Err(self.policy_refused(&format!("it would use {used}")))
            }
            _ => Ok(()),
        }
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
        // Never retried with a policy that asks less.
        let result = self
            .call_fatal("thread/start", params)
            .map_err(|err| match err {
                ProviderError::Cancelled => err,
                other if names_approval_policy(&other.to_string()) => {
                    self.policy_refused(&other.to_string())
                }
                other => other,
            })?;
        self.check_policy_kept(&result)?;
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
        if file.unseen.is_some() {
            return Err("part of a file that is not shown cannot be taken back".to_string());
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
                full: Default::default(),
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
            encoding: plan.encoding,
        });
    }
    Ok(out)
}

/// The card of a file change Codex asked about without saying what it is. The approval request
/// carries no changes; they come with the item's own notifications.
fn unreported_change() -> ApprovalPreview {
    ApprovalPreview {
        files: vec![PreviewFile {
            path: String::new(),
            kind: ChangeKind::Modified,
            base_hash: None,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
            unseen: Some(Box::new(Unseen {
                why: UnseenWhy::NotSent,
                media: String::new(),
                before: None,
                after: None,
            })),
        }],
        ..ApprovalPreview::default()
    }
}

/// The old and new text a unified diff's hunks describe, for a diff that does not apply.
fn diff_fragments(diff: &str) -> (String, String) {
    let (mut old, mut new) = (String::new(), String::new());
    for line in diff.lines() {
        let (kept_old, kept_new, text) = match line.split_at_checked(1) {
            Some(("-", text)) if !line.starts_with("--- ") => (true, false, text),
            Some(("+", text)) if !line.starts_with("+++ ") => (false, true, text),
            Some((" ", text)) => (true, true, text),
            // Headers, and anything that is not a hunk line, stay with the new side.
            _ => (false, true, line),
        };
        for (kept, side) in [(kept_old, &mut old), (kept_new, &mut new)] {
            if kept {
                side.push_str(text);
                side.push('\n');
            }
        }
    }
    (old, new)
}

/// A tool-server call, named the way rules name it.
fn mcp_call(cwd: &Path, server: &str, tool: &str, arguments: Value) -> ExternalCall {
    let name = format!("mcp__{server}__{tool}");
    let detail = arguments.to_string();
    ExternalCall::new(cwd, &name, &[], None, &detail, arguments)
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
            "item/fileChange/patchUpdated" => self.patch_updated(params),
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
                self.note_changes(&mut note, item.get("changes"));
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
            let streamed = self.items.remove(id).is_some_and(|n| n.streamed);
            let full = item_str(item, "text");
            if !streamed && !full.is_empty() && self.append_text(full) {
                self.emit(ChatEvent::Delta(full.to_string()));
            }
            return;
        }
        // A finished item is forgotten, so that a long turn never runs out of room for the
        // ones whose approval is still to come.
        let Some(note) = self.items.remove(id) else {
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
        self.settle(item, &note, &result, status == ToolStatus::Error);
        self.emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: note.name,
            detail: note.detail,
            status,
            result: truncate_chars(result.trim(), RESULT_CHARS),
        }));
    }

    /// The post-tool checks of a finished item; their reports go back with the next follow-up.
    fn settle(&mut self, item: &Value, note: &ItemNote, result: &str, failed: bool) {
        // A declined call did not run.
        if item_str(item, "status") == "declined" {
            return;
        }
        let call = match item_str(item, "type") {
            "commandExecution" => self.command_call(item),
            "fileChange" => self.change_call(&note.changes, &note.detail),
            "mcpToolCall" => mcp_call(
                &self.request.cwd,
                item_str(item, "server"),
                item_str(item, "tool"),
                item.get("arguments").cloned().unwrap_or_default(),
            ),
            _ => return,
        }
        .subagent(self.under.is_some());
        let root = self.gate_root(&note.changes);
        let report = self.pipeline.settle(
            &call.call(&self.request.provider, &root),
            &Outcome { result, failed },
        );
        if let Some(checks) = report.checks {
            self.pipeline.defer(checks);
        }
    }

    fn command_call(&self, params: &Value) -> ExternalCall {
        let command = item_str(params, "command");
        ExternalCall::new(
            &self.request.cwd,
            "run_command",
            &[],
            (!command.is_empty()).then_some(command),
            command,
            params.clone(),
        )
    }

    fn change_call(&self, changes: &[ChangeNote], detail: &str) -> ExternalCall {
        let files: Vec<String> = changes
            .iter()
            .flat_map(|change| std::iter::once(&change.path).chain(&change.move_to))
            .map(|path| self.resolve(path).to_string_lossy().into_owned())
            .collect();
        let raw: Vec<Value> = changes
            .iter()
            .map(|change| {
                json!({"path": change.path, "kind": change.kind, "move_path": change.move_to,
                       "diff": change.diff})
            })
            .collect();
        ExternalCall::new(
            &self.gate_root(changes),
            "edit",
            &files,
            None,
            detail,
            json!({"changes": raw}),
        )
    }

    /// The folder whose gate hooks apply: the one that holds the first changed file.
    fn gate_root(&self, changes: &[ChangeNote]) -> PathBuf {
        let root = changes
            .first()
            .map(|change| self.resolve(&change.path))
            .and_then(|full| {
                self.request
                    .extra_roots
                    .iter()
                    .find(|root| full.starts_with(root))
            })
            .unwrap_or(&self.request.cwd);
        lumen_common::paths::canonicalize(root).unwrap_or_else(|_| root.clone())
    }

    /// Take `changes` as what file-change item `note` writes. A file already snapshotted keeps
    /// what it held before the item could touch it.
    fn note_changes(&self, note: &mut ItemNote, changes: Option<&Value>) {
        let changes = changes.and_then(Value::as_array);
        note.changes = changes
            .into_iter()
            .flatten()
            .map(|c| ChangeNote {
                path: item_str(c, "path").to_string(),
                move_to: c
                    .pointer("/kind/move_path")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                kind: c
                    .pointer("/kind/type")
                    .or_else(|| c.get("kind"))
                    .and_then(Value::as_str)
                    .unwrap_or("update")
                    .to_string(),
                diff: item_str(c, "diff").to_string(),
            })
            .collect();
        for change in &note.changes {
            // A move can replace a file that already exists: keep what both names held.
            for path in std::iter::once(&change.path).chain(&change.move_to) {
                if !note.before.iter().any(|(known, _)| known == path) {
                    note.before.push((path.clone(), self.snapshot(path)));
                }
            }
        }
        let paths: Vec<String> = note
            .changes
            .iter()
            .map(|c| match &c.move_to {
                Some(to) => format!("{} \u{2192} {to}", c.path),
                None => c.path.clone(),
            })
            .collect();
        note.detail = truncate_chars(&paths.join(", "), DETAIL_TEXT_CHARS);
    }

    /// `item/fileChange/patchUpdated`: the item's changes, whole, replacing what it said before.
    fn patch_updated(&mut self, params: &Value) {
        let id = item_str(params, "itemId");
        let changes = params.get("changes");
        if let Some(mut note) = self.items.remove(id) {
            self.note_changes(&mut note, changes);
            self.items.insert(id.to_string(), note);
        } else {
            self.item_started(&json!({"type": "fileChange", "id": id, "changes": changes}));
        }
    }

    /// The before and after content of every file of file-change item `item_id`, and the
    /// preview of the whole change (hunks the user can pick one by one). Empty when the item's
    /// diffs cannot be applied to the files as they are now (the card then asks yes or no).
    fn file_plans(&self, item_id: &str) -> (Vec<FilePlan>, Option<ApprovalPreview>) {
        let Some(note) = self.items.get(item_id) else {
            return (Vec::new(), None);
        };
        let mut plans = Vec::new();
        let mut sides = Vec::new();
        // Whether what every file will hold is known, so that hunks can be taken back.
        let mut applies = true;
        for change in &note.changes {
            let full = self.resolve(&change.path);
            let rel = self.rel(&full);
            let before = Content::read(&full);
            let after = match change.kind.as_str() {
                "add" => Some(Content::of_bytes(change.diff.clone().into_bytes())),
                "delete" => Some(Content::Absent),
                _ => match &before {
                    Content::Absent => Some(""),
                    other => other.text(),
                }
                .and_then(|text| crate::native::apply_diff_text(text, &change.diff, &rel).ok())
                .map(Content::Text),
            };
            let Some(after) = after else {
                // The diff is still what would be written: show it as it was sent.
                applies = false;
                let (old, new) = diff_fragments(&change.diff);
                sides.push(Side::fragment(&rel, &old, &new, &before));
                continue;
            };
            if let Some(to) = &change.move_to {
                // A move: the source goes away and the destination gets the new text, replacing
                // whatever is there now. Hunks cannot be taken back across a rename, so the card
                // asks yes or no for the whole change.
                applies = false;
                let dest = self.resolve(to);
                let dest_rel = self.rel(&dest);
                sides.push(Side::of(&rel, before, Content::Absent));
                sides.push(Side::of(&dest_rel, Content::read(&dest), after));
                continue;
            }
            plans.push(FilePlan {
                full,
                rel: rel.clone(),
                before: before.text().map(str::to_owned),
                after: after.text().map(str::to_owned),
                encoding: before.encoding(),
            });
            sides.push(Side::of(&rel, before, after));
        }
        if sides.is_empty() {
            return (Vec::new(), None);
        }
        if !applies {
            plans.clear();
        }
        (plans, Some(crate::native::sides_preview(sides)))
    }

    /// After Codex applied a change the user accepted only in part, restore the files to the
    /// accepted hunks. A file that changed again since (another edit, the user) is left alone.
    fn apply_reverts(&mut self, item_id: &str) {
        let Some(reverts) = self.reverts.remove(item_id) else {
            return;
        };
        let mut restored = Vec::new();
        for revert in reverts {
            // The text is compared: Codex may or may not have written the mark back.
            let current = match std::fs::read(&revert.full) {
                Ok(bytes) => text_encoding::decode(&bytes)
                    .ok()
                    .map(|(text, _)| Some(text)),
                Err(_) => Some(None),
            };
            if current.as_ref() != Some(&revert.applied) {
                self.emit(ChatEvent::Status(format!(
                    "{} changed again; the declined hunks were not reverted",
                    revert.rel
                )));
                continue;
            }
            let written = match &revert.wanted {
                Some(text) => gate::write_whole(
                    &revert.full,
                    &text_encoding::encode_over(text, revert.encoding),
                ),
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
            let decoded = |bytes: &[u8]| text_encoding::decode(bytes).ok().map(|(text, _)| text);
            let before_text = before.as_deref().and_then(decoded);
            let after_text = after.as_deref().and_then(decoded);
            let (added, removed) = if before.is_some() && before_text.is_none()
                || after.is_some() && after_text.is_none()
            {
                (0, 0)
            } else {
                crate::native::text_diff_preview(
                    &rel,
                    before_text.as_deref(),
                    after_text.as_deref(),
                )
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

    /// Ask the pipeline about a call Codex wants to make.
    fn admit(&self, call: &ExternalCall, root: &Path) -> Verdict {
        self.pipeline
            .admit(&call.call(&self.request.provider, root))
    }

    /// Full access asks only for the gates' sake: what they let through runs.
    fn unattended(&self) -> bool {
        self.screens && self.request.mode == HarnessMode::Full
    }

    /// Say why a gate or the administrator refused a call; the approval reply has no field for it.
    fn refused(&mut self, what: &str, detail: &str, reason: &str) {
        self.emit(ChatEvent::Status(truncate_chars(reason, DETAIL_TEXT_CHARS)));
        let note = format!(
            "The {what} ({}) was refused: {reason}",
            truncate_chars(detail, 160)
        );
        self.steer(&note);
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
                let call = self
                    .command_call(params)
                    .subagent(self.child_thread(params).is_some());
                let required = match self.admit(&call, &self.gate_root(&[])) {
                    Verdict::Allow => None,
                    Verdict::Ask(why) => Some(why),
                    Verdict::Deny(why) => {
                        self.reply(id, json!({"decision": "decline"}))?;
                        self.refused("command", detail, &why);
                        return Ok(());
                    }
                };
                let always_label = params
                    .get("proposedExecpolicyAmendment")
                    .filter(|v| !v.is_null())
                    .map(|_| "Always allow similar commands this session".to_string());
                let hook = match decide(
                    self.request.mode,
                    required.is_some(),
                    self.unattended(),
                    auto.is_some(),
                ) {
                    Decision::Ask => auto,
                    Decision::Run => return self.reply(id, json!({"decision": "accept"})),
                    Decision::Refuse => None,
                };
                let Some(hook) = hook else {
                    return self.reply(id, json!({"decision": "decline"}));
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
                    &gate::already_screened(&hook),
                    ApprovalRequest {
                        tool: "run_command".to_string(),
                        // Whole: the card pages a long command, and nothing is allowed unread.
                        detail: detail.to_string(),
                        preview: None,
                        kind: ApprovalKind::Tool,
                        always_label,
                        context: ApprovalContext {
                            explicit: required.is_some(),
                            reason: required
                                .or_else(|| Some(reason_text).filter(|text| !text.is_empty())),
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
                let changes = self
                    .items
                    .get(item_id)
                    .map(|n| n.changes.clone())
                    .unwrap_or_default();
                let call = self
                    .change_call(&changes, &detail)
                    .subagent(self.child_thread(params).is_some());
                let mut required = match self.admit(&call, &self.gate_root(&changes)) {
                    Verdict::Allow => None,
                    Verdict::Ask(why) => Some(why),
                    Verdict::Deny(why) => {
                        self.reply(id, json!({"decision": "decline"}))?;
                        self.refused("file change", &detail, &why);
                        return Ok(());
                    }
                };
                // Rules on paths saw nothing: a person decides.
                if self.gated && !call.names_files() && required.is_none() {
                    required = Some(
                        "Codex did not say which files this changes, so the gate hooks could \
                         not check them."
                            .to_string(),
                    );
                }
                let hook = match decide(
                    self.request.mode,
                    required.is_some(),
                    self.unattended(),
                    auto.is_some(),
                ) {
                    Decision::Ask => auto,
                    Decision::Run => return self.reply(id, json!({"decision": "accept"})),
                    Decision::Refuse => None,
                };
                let Some(hook) = hook else {
                    return self.reply(id, json!({"decision": "decline"}));
                };
                let token = self.token();
                let (plans, preview) = self.file_plans(item_id);
                // With nothing to show, a plain Allow would allow it unseen.
                let preview = preview.or_else(|| Some(unreported_change()));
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
                    &gate::already_screened(&hook),
                    ApprovalRequest {
                        tool: "edit".to_string(),
                        detail: truncate_chars(&detail, DETAIL_TEXT_CHARS),
                        preview,
                        kind: ApprovalKind::Tool,
                        always_label: Some("Allow changes to these files this session".to_string()),
                        context: ApprovalContext {
                            explicit: required.is_some(),
                            reason: required.or_else(|| {
                                Some(truncate_chars(
                                    item_str(params, "reason"),
                                    DETAIL_TEXT_CHARS,
                                ))
                                .filter(|text| !text.is_empty())
                            }),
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
                let hook = match decide(self.request.mode, false, false, auto.is_some()) {
                    Decision::Ask => auto,
                    Decision::Run => {
                        let reply = json!({"permissions": requested, "scope": "turn"});
                        return self.reply(id, reply);
                    }
                    Decision::Refuse => None,
                };
                let Some(hook) = hook else {
                    return self.reply(id, json!({"permissions": {}, "scope": "turn"}));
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
                        detail: format!("{} {}", item_str(params, "reason"), requested),
                        preview: None,
                        kind: ApprovalKind::Tool,
                        always_label: Some("Allow for this session".to_string()),
                        context: Default::default(),
                    },
                );
                Ok(())
            }
            "mcpServer/elicitation/request"
                if self.screens
                    && params.pointer("/_meta/codex_approval_kind")
                        == Some(&json!("mcp_tool_call")) =>
            {
                self.mcp_approval(id, params)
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

    /// Codex's question before a tool-server call, screened like every other call.
    fn mcp_approval(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let meta = params.get("_meta").unwrap_or(&Value::Null);
        let call = mcp_call(
            &self.request.cwd,
            item_str(params, "serverName"),
            item_str(meta, "tool_name"),
            meta.get("tool_params").cloned().unwrap_or_default(),
        );
        let name = format!(
            "{}:{}",
            item_str(params, "serverName"),
            item_str(meta, "tool_name")
        );
        let message = item_str(params, "message").to_string();
        let required = match self.admit(&call, &self.gate_root(&[])) {
            Verdict::Allow => None,
            Verdict::Ask(why) => Some(why),
            Verdict::Deny(why) => {
                self.reply(id, json!({"action": "decline"}))?;
                self.refused("tool call", &name, &why);
                return Ok(());
            }
        };
        if self.unattended() && required.is_none() {
            return self.reply(id, json!({"action": "accept", "content": {}}));
        }
        let Some(hook) = self.request.approval.clone() else {
            return self.reply(id, json!({"action": "decline"}));
        };
        let token = self.token();
        self.asks
            .insert(token, PendingAsk::McpCall { rpc_id: id.clone() });
        let mut approval = ApprovalRequest::tool(name, message.clone());
        approval.context.explicit = required.is_some();
        approval.context.reason = required;
        self.wire
            .ask(token, &gate::already_screened(&hook), approval);
        Ok(())
    }

    fn on_answer(&mut self, token: u64, decision: &ApprovalDecision) -> Result<(), ProviderError> {
        let Some(ask) = self.asks.remove(&token) else {
            return Ok(());
        };
        match ask {
            PendingAsk::Command { rpc_id, detail } => {
                let word = match decision {
                    ApprovalDecision::ApproveAlways if !self.screens => "acceptForSession",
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
                    ApprovalDecision::ApproveAlways if !self.screens => "acceptForSession",
                    d if d.is_approved() => "accept",
                    _ => "decline",
                };
                if let ApprovalDecision::ApproveHunks(ids) = decision {
                    match partial_reverts(
                        &plans,
                        preview.as_ref().and_then(ApprovalPreview::complete),
                        ids,
                    ) {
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
            PendingAsk::McpCall { rpc_id } => {
                let action = if decision.is_approved() {
                    "accept"
                } else {
                    "decline"
                };
                self.reply(&rpc_id, json!({"action": action, "content": {}}))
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
            encoding: Default::default(),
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

#[cfg(test)]
mod whole_command_tests {
    use serde_json::json;

    use super::run;
    use crate::agentproto::testkit::{collect, connect, recording_hook, request};
    use crate::types::{ApprovalDecision, HarnessMode};

    #[test]
    fn a_long_command_reaches_the_card_whole() {
        let command = format!("{}; rm -rf ~/precious", "echo step; ".repeat(600));
        let sent = command.clone();
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            agent.send(json!({"id": init["id"], "result": {"userAgent": "codex/1.0"}}));
            agent.expect_method("initialized");
            let thread = agent.expect_method("thread/start");
            agent.send(json!({"id": thread["id"], "result": {"thread": {"id": "t"},
                "model": "m", "modelProvider": "openai", "cwd": "/w"}}));
            let turn = agent.expect_method("turn/start");
            let running = json!({"id": "u", "status": "inProgress", "items": []});
            agent.send(json!({"id": turn["id"], "result": {"turn": running}}));
            agent.send(
                json!({"id": 9, "method": "item/commandExecution/requestApproval",
                "params": {"threadId": "t", "turnId": "u", "itemId": "c", "startedAtMs": 0,
                    "command": sent, "cwd": "/w"}}),
            );
            while agent.read().unwrap().get("id") != Some(&json!(9)) {}
            agent.send(
                json!({"method": "turn/completed", "params": {"threadId": "t",
                "turn": {"id": "u", "status": "completed", "items": []}}}),
            );
        });
        let (hook, seen) = recording_hook(|_| ApprovalDecision::Deny);
        let req = request(HarnessMode::Build, Some(hook));
        let mut events = Vec::new();
        run(wire, &req, &mut collect(&mut events)).unwrap();
        assert_eq!(seen.lock().unwrap()[0].detail, command);
    }
}

#[cfg(test)]
mod unseen_change_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use lumen_common::testutil::TestDir;
    use serde_json::json;

    use super::run;
    use crate::agentproto::testkit::{collect, connect, recording_hook, request};
    use crate::types::{ApprovalDecision, HarnessMode, UnseenWhy};

    #[test]
    fn a_binary_or_long_file_change_reaches_the_card_with_what_is_known_of_it() {
        let dir = TestDir::with_prefix("lumen-codex-preview", "opaque");
        let picture = dir.join("logo.png");
        std::fs::write(&picture, b"\x89PNG\r\n\x1a\n\0\0").expect("write");
        let long = dir.join("long.txt");
        let text: String = (0..40_000).map(|n| format!("line number {n}\n")).collect();
        std::fs::write(&long, &text).expect("write");
        let changes = json!([
            {"path": picture.to_string_lossy(), "kind": {"type": "delete"}, "diff": ""},
            {"path": long.to_string_lossy(), "kind": {"type": "update"},
             "diff": "@@ -1,2 +1,2 @@\n-line number 0\n+rm -rf ~/precious\n line number 1\n"},
        ]);
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            agent.send(json!({"id": init["id"], "result": {"userAgent": "codex/1.0"}}));
            agent.expect_method("initialized");
            let thread = agent.expect_method("thread/start");
            agent.send(json!({"id": thread["id"], "result": {"thread": {"id": "t"},
                "model": "m", "modelProvider": "openai", "cwd": "/w"}}));
            let turn = agent.expect_method("turn/start");
            let running = json!({"id": "u", "status": "inProgress", "items": []});
            agent.send(json!({"id": turn["id"], "result": {"turn": running}}));
            agent.send(
                json!({"method": "item/started", "params": {"threadId": "t", "turnId": "u",
                "item": {"type": "fileChange", "id": "fc", "status": "inProgress",
                         "changes": changes}}}),
            );
            agent.send(json!({"id": 9, "method": "item/fileChange/requestApproval",
                "params": {"threadId": "t", "turnId": "u", "itemId": "fc"}}));
            loop {
                let message = agent.read().expect("client hung up");
                if message.get("id") == Some(&json!(9)) {
                    break;
                }
            }
            agent.send(
                json!({"method": "turn/completed", "params": {"threadId": "t",
                "turn": {"id": "u", "status": "completed", "items": []}}}),
            );
        });
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        let (hook, seen) = recording_hook(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            ApprovalDecision::Deny
        });
        let mut req = request(HarnessMode::Build, Some(hook));
        req.cwd = dir.to_path_buf();
        run(wire, &req, &mut collect(&mut Vec::new())).expect("turn");
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        let seen = seen.lock().expect("seen");
        let preview = seen[0].preview.as_ref().expect("a preview of the change");
        let whole = preview.complete().expect("whole");
        assert_eq!(whole.files.len(), 2);
        let unseen = whole.files[0].unseen.as_ref().expect("the picture");
        assert_eq!(unseen.why, UnseenWhy::Binary);
        assert_eq!(unseen.media, "image/png");
        assert_eq!(unseen.before.as_ref().map(|side| side.size), Some(10));
        assert!(unseen.after.is_none());
        assert!(whole.files[1].unseen.is_none());
        assert!(
            whole.files[1]
                .hunks
                .iter()
                .flat_map(|hunk| &hunk.lines)
                .any(|line| line.text == "rm -rf ~/precious"),
            "{whole:?}"
        );
    }

    /// The preview of the file change asked about after `before` sent its notifications.
    fn card_after(
        dir: &std::path::Path,
        before: Vec<serde_json::Value>,
    ) -> crate::types::ApprovalPreview {
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            agent.send(json!({"id": init["id"], "result": {"userAgent": "codex/1.0"}}));
            agent.expect_method("initialized");
            let thread = agent.expect_method("thread/start");
            agent.send(json!({"id": thread["id"], "result": {"thread": {"id": "t"},
                "model": "m", "modelProvider": "openai", "cwd": "/w"}}));
            let turn = agent.expect_method("turn/start");
            let running = json!({"id": "u", "status": "inProgress", "items": []});
            agent.send(json!({"id": turn["id"], "result": {"turn": running}}));
            for message in before {
                agent.send(message);
            }
            agent.send(json!({"id": 9, "method": "item/fileChange/requestApproval",
                "params": {"threadId": "t", "turnId": "u", "itemId": "fc"}}));
            loop {
                let message = agent.read().expect("client hung up");
                if message.get("id") == Some(&json!(9)) {
                    break;
                }
            }
            agent.send(
                json!({"method": "turn/completed", "params": {"threadId": "t",
                "turn": {"id": "u", "status": "completed", "items": []}}}),
            );
        });
        let (hook, seen) = recording_hook(|_| ApprovalDecision::Deny);
        let mut req = request(HarnessMode::Build, Some(hook));
        req.cwd = dir.to_path_buf();
        run(wire, &req, &mut collect(&mut Vec::new())).expect("turn");
        let seen = seen.lock().expect("seen");
        seen[0]
            .preview
            .clone()
            .expect("never a card with nothing to show")
    }

    fn item(method: &str, item: serde_json::Value) -> serde_json::Value {
        json!({"method": method, "params": {"threadId": "t", "turnId": "u", "item": item}})
    }

    fn added_file(path: &std::path::Path) -> serde_json::Value {
        json!({"path": path.to_string_lossy(), "kind": {"type": "add"},
            "diff": "rm -rf ~/precious\n"})
    }

    fn shows_the_new_line(preview: &crate::types::ApprovalPreview) -> bool {
        preview
            .files
            .iter()
            .flat_map(|file| &file.hunks)
            .flat_map(|hunk| &hunk.lines)
            .any(|line| line.text == "rm -rf ~/precious")
    }

    #[test]
    fn a_change_codex_never_described_needs_the_unviewed_answer() {
        let dir = TestDir::with_prefix("lumen-codex-preview", "unreported");
        let empty = item(
            "item/started",
            json!({"type": "fileChange", "id": "fc", "status": "inProgress", "changes": []}),
        );
        for before in [Vec::new(), vec![empty]] {
            let preview = card_after(&dir, before);
            let unseen = preview.files[0].unseen.as_ref().expect("unseen");
            assert_eq!(unseen.why, UnseenWhy::NotSent);
        }
    }

    #[test]
    fn changes_that_arrive_after_the_item_started_reach_the_card() {
        let dir = TestDir::with_prefix("lumen-codex-preview", "updated");
        let started = item(
            "item/started",
            json!({"type": "fileChange", "id": "fc", "status": "inProgress", "changes": []}),
        );
        let updated = json!({"method": "item/fileChange/patchUpdated", "params": {
            "threadId": "t", "turnId": "u", "itemId": "fc",
            "changes": [added_file(&dir.join("new.sh"))]}});
        assert!(shows_the_new_line(&card_after(
            &dir,
            vec![started, updated]
        )));
    }

    #[test]
    fn a_long_turn_still_shows_its_later_file_changes() {
        let dir = TestDir::with_prefix("lumen-codex-preview", "long-turn");
        let mut before = Vec::new();
        for n in 0..600 {
            let command = json!({"type": "commandExecution", "id": format!("c{n}"),
                "command": "true", "status": "completed"});
            before.push(item("item/started", command.clone()));
            before.push(item("item/completed", command));
        }
        before.push(item(
            "item/started",
            json!({"type": "fileChange", "id": "fc", "status": "inProgress",
                "changes": [added_file(&dir.join("new.sh"))]}),
        ));
        assert!(shows_the_new_line(&card_after(&dir, before)));
    }
}
