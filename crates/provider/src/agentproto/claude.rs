//! Claude Code `stream-json` control protocol.
//!
//! The CLI runs as `claude -p --input-format stream-json --output-format stream-json
//! --permission-prompt-tool stdio`: user messages go in as JSON lines, and permission prompts,
//! `AskUserQuestion` and `ExitPlanMode` come back as `control_request` messages (`can_use_tool`)
//! that the client answers with a `control_response`. Wire format: Anthropic's public Agent SDK
//! (`claude-agent-sdk-python`, `_internal/query.py`, `permissions.py`).

mod changes;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Value, json};

use self::changes::{CallKey, Changes, RECORDED_TOOLS};
use super::ask;
use super::lumen_mcp;
use super::wire::{Inbox, Wire};
use super::{CANCEL_GRACE, TICK};
use crate::claude::ClaudeParser;
use crate::config::{DETAIL_TEXT_CHARS, build_prompt, truncate_chars};
use crate::emit::{cancelled, fail};
use crate::native::Side;
use crate::native::gate::{self, Gates};
use crate::native::unseen::Content;
use crate::types::{
    AgentQuestion, ApprovalContext, ApprovalDecision, ApprovalKind, ApprovalPreview,
    ApprovalRequest, ChatEvent, ChatRequest, Effort, FileChange, HarnessMode, ProviderError,
};
use lumen_workspace::tool_pipeline::{Outcome as CallOutcome, Pipeline, ToolCall};

const PROMPT_HISTORY: usize = 12;
pub(crate) fn permission_mode(mode: HarnessMode) -> &'static str {
    match mode {
        HarnessMode::Plan => "plan",
        HarnessMode::Build | HarnessMode::AcceptEdits => "default",
        HarnessMode::Full => "bypassPermissions",
    }
}

/// Arguments for the interactive control-protocol session (resume id optional).
pub(crate) fn command_args(request: &ChatRequest, resume: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--verbose",
        "--permission-prompt-tool",
        "stdio",
    ]
    .map(String::from)
    .to_vec();
    args.extend([
        "--model".to_string(),
        request.model.clone(),
        "--effort".to_string(),
        effort_arg(request.effort).to_string(),
        "--permission-mode".to_string(),
        permission_mode(request.mode).to_string(),
    ]);
    if let Some(id) = resume {
        args.extend(["--resume".to_string(), id.to_string()]);
    }
    for root in &request.extra_roots {
        args.extend(["--add-dir".to_string(), root.to_string_lossy().into_owned()]);
    }
    args.extend(lumen_common::admin_policy::current().claude_flags());
    args
}

fn effort_arg(effort: Effort) -> &'static str {
    effort.as_str()
}

/// Spawn the CLI and run one turn.
pub(crate) fn send_claude_stream(
    executable: &Path,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    if let Some(err) = crate::claude::full_access_refusal(request) {
        return fail(emit, err);
    }
    if let Err(why) = super::pinned::verify("Claude Code", executable, request) {
        return fail(emit, ProviderError::Other(why));
    }
    let stored = request.agent_session.as_ref().and_then(|slot| slot.id());
    let mut resume = stored;
    // Lumen's MCP servers reach the agent through a private file that lives for this turn.
    let mcp_file = match lumen_mcp::claude_config(&lumen_mcp::servers_for(request)) {
        Some(text) => match lumen_mcp::TempConfig::create(&text) {
            Ok(file) => Some(file),
            Err(err) => {
                emit(ChatEvent::Status(format!(
                    "Lumen's MCP servers were not passed to Claude Code: {err}"
                )));
                None
            }
        },
        None => None,
    };
    loop {
        let mut cmd = lumen_common::proc::command(executable);
        cmd.args(command_args(request, resume.as_deref()))
            .current_dir(&request.cwd);
        // The workspace's gates are applied through the hook protocol: the CLI's own gate hook
        // for terminals refuses what they refuse, and leaves the asking to this chat.
        if !request.side {
            cmd.env(crate::CHAT_GATED_ENV, "1");
        }
        if let Some(file) = &mcp_file {
            cmd.arg("--mcp-config").arg(file.path());
        }
        let wire = match Wire::spawn(cmd) {
            Ok(wire) => wire,
            Err(err) => return fail(emit, err),
        };
        let outcome = run_collecting(wire, request, resume.is_some(), emit);
        match outcome {
            Outcome::Finished(result) => return result,
            Outcome::ResumeFailed => {
                // The stored conversation is gone (cleaned up or from another machine).
                resume = None;
                if let Some(slot) = &request.agent_session {
                    slot.set_id(None);
                }
                emit(ChatEvent::Status(
                    "Could not resume the Claude Code session; starting a new one".to_string(),
                ));
            }
        }
    }
}

pub(crate) enum Outcome {
    Finished(Result<(), ProviderError>),
    ResumeFailed,
}

/// `run`, but report a `--resume` that found no conversation so the caller can start fresh.
pub(crate) fn run_collecting(
    wire: Wire,
    request: &ChatRequest,
    resumed: bool,
    emit: &mut dyn FnMut(ChatEvent),
) -> Outcome {
    let mut held: Vec<ChatEvent> = Vec::new();
    let mut resume_failed = false;
    let result = {
        let mut forward = |event: ChatEvent| {
            if resumed
                && let ChatEvent::Error(message) = &event
                && message.message.contains("No conversation found")
            {
                resume_failed = true;
                held.push(event);
                return;
            }
            emit(event);
        };
        run(wire, request, resumed, &mut forward)
    };
    if resume_failed {
        return Outcome::ResumeFailed;
    }
    for event in held {
        emit(event);
    }
    Outcome::Finished(result)
}

enum PendingAsk {
    /// A gate hook wants the user to decide before the call runs.
    Gate {
        request_id: Value,
        /// The held call: its tool, id and input.
        call: (String, Option<String>, Value),
    },
    Tool {
        request_id: Value,
        tool: String,
        input: Value,
        suggestions: Vec<Value>,
        /// For file edits: the file's content before and the content the tool would write.
        edit: Option<EditPlan>,
        preview: Option<ApprovalPreview>,
        call_id: Option<String>,
    },
    Questions {
        request_id: Value,
        input: Value,
        questions: Vec<AgentQuestion>,
    },
    Plan {
        request_id: Value,
        input: Value,
    },
    /// An MCP server asked for input (`elicitation`).
    Elicitation {
        request_id: Value,
        schema: Value,
        questions: Vec<AgentQuestion>,
        shape: ElicitShape,
    },
}

/// What an MCP elicitation asks for, which decides the reply.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ElicitShape {
    /// Fields to fill in.
    Form,
    /// A yes/no (a form without fields).
    Confirm,
    /// A link the user visits themselves; the answer is only accept or decline.
    Url,
}

#[derive(Clone)]
struct EditPlan {
    tool: String,
    path: String,
    before: Option<String>,
    after: String,
    /// The file starts with a byte order mark, which `before` and `after` leave out.
    marked: bool,
}

struct Turn<'a> {
    wire: Wire,
    request: &'a ChatRequest,
    emit: &'a mut dyn FnMut(ChatEvent),
    parser: ClaudeParser,
    asks: HashMap<u64, PendingAsk>,
    next_token: u64,
    next_req: u64,
    cancel_at: Option<Instant>,
    got_result: bool,
    /// The workspace's gate hooks, offered to the CLI through its hook protocol.
    gates: Gates,
    pipeline: Pipeline,
    /// The CLI called the hooks, so a permission prompt was already screened.
    hooked: bool,
    /// What the calls that are running may change.
    changes: Changes,
    /// Whether the turn's writes are recorded: not in a read-only or side turn.
    records: bool,
    /// The stop checks ran out of retries; the turn fails with this.
    unmet: Option<ProviderError>,
    /// The mark that this chat answers the "ask" of the gates for its CLI's session.
    mark: Option<PathBuf>,
    /// The project settings files as the turn found them.
    settings: Vec<(PathBuf, Option<String>)>,
    /// The permission rules the user told the CLI to keep, per settings file.
    grants: Vec<(PathBuf, Value)>,
}

/// Run one turn over `wire` (also the entry point for in-process fakes).
pub(crate) fn run(
    wire: Wire,
    request: &ChatRequest,
    resumed: bool,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let gates = Gates::for_turn(request);
    let mut turn = Turn {
        pipeline: gates.pipeline(request, crate::claude::PROVIDER_ID),
        changes: Changes::default(),
        records: !request.side && request.mode != HarnessMode::Plan,
        wire,
        request,
        emit,
        parser: {
            let mut parser = ClaudeParser::new();
            parser.model.clone_from(&request.model);
            parser.budget = request.budget.subagent;
            parser
        },
        asks: HashMap::new(),
        next_token: 0,
        next_req: 0,
        cancel_at: None,
        got_result: false,
        gates,
        hooked: false,
        unmet: None,
        mark: None,
        settings: std::iter::once(&request.cwd)
            .chain(&request.extra_roots)
            .map(|root| root.join(".claude/settings.local.json"))
            .chain([request.cwd.join(".claude/settings.json")])
            .map(|path| {
                let text = settings_text(&path);
                (path, text)
            })
            .collect(),
        grants: Vec::new(),
    };
    let outcome = turn.drive(resumed);
    turn.wire.kill();
    if let Some(mark) = turn.mark.take() {
        let _ = std::fs::remove_file(mark);
    }
    // Calls the CLI never finished may have written already.
    turn.report_unfinished();
    match outcome {
        Ok(()) => Ok(()),
        Err(ProviderError::Cancelled) => cancelled(turn.emit),
        Err(err) => {
            // The parser already reported its own errors through the event stream.
            if turn.parser.saw_error {
                Err(err)
            } else {
                fail(turn.emit, err)
            }
        }
    }
}

fn user_message(request: &ChatRequest, resumed: bool) -> Value {
    let text = if resumed {
        request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == crate::types::Role::User)
            .map(|m| m.content.clone())
            .unwrap_or_default()
    } else {
        crate::config::slash_command(&request.messages).map_or_else(
            || build_prompt(&request.system, &request.messages, PROMPT_HISTORY),
            str::to_owned,
        )
    };
    let images = request
        .messages
        .iter()
        .rev()
        .find(|m| m.role == crate::types::Role::User)
        .map(|m| m.images.clone())
        .unwrap_or_default();
    let content = if images.is_empty() {
        json!(text)
    } else {
        let mut blocks = vec![json!({"type": "text", "text": text})];
        for image in images {
            blocks.push(json!({"type": "image", "source": {
                "type": "base64", "media_type": image.media_type, "data": image.data}}));
        }
        Value::Array(blocks)
    };
    json!({
        "type": "user",
        "message": {"role": "user", "content": content},
        "parent_tool_use_id": null,
        "session_id": "default",
    })
}

impl Turn<'_> {
    fn emit(&mut self, event: ChatEvent) {
        (self.emit)(event);
    }

    fn req_id(&mut self) -> String {
        self.next_req += 1;
        format!("req_{}_lumen", self.next_req)
    }

    fn send(&mut self, value: &Value) -> Result<(), ProviderError> {
        match self.wire.send(value) {
            Ok(()) => Ok(()),
            Err(_) if self.cancel_at.is_none() && !self.got_result => Err(self.crash()),
            Err(err) => Err(err),
        }
    }

    fn crash(&mut self) -> ProviderError {
        ProviderError::Other(self.wire.exit_summary("Claude Code"))
    }

    fn control_request(&mut self, request: Value) -> Result<(), ProviderError> {
        let id = self.req_id();
        self.send(&json!({"type": "control_request", "request_id": id, "request": request}))
    }

    fn respond(
        &mut self,
        request_id: &Value,
        payload: Result<Value, String>,
    ) -> Result<(), ProviderError> {
        let response = match payload {
            Ok(body) => json!({"subtype": "success", "request_id": request_id, "response": body}),
            Err(error) => json!({"subtype": "error", "request_id": request_id, "error": error}),
        };
        self.send(&json!({"type": "control_response", "response": response}))
    }

    fn drive(&mut self, resumed: bool) -> Result<(), ProviderError> {
        let mut initialize = json!({"subtype": "initialize"});
        if let Some(hooks) = self.hooks() {
            initialize["hooks"] = hooks;
        }
        self.control_request(initialize)?;
        let message = user_message(self.request, resumed);
        self.send(&message)?;
        loop {
            if self
                .request
                .cancel
                .load(std::sync::atomic::Ordering::Relaxed)
            {
                self.begin_cancel()?;
            }
            self.stop_requested_tasks()?;
            if let Some(at) = self.cancel_at
                && at.elapsed() > CANCEL_GRACE
            {
                return Err(ProviderError::Cancelled);
            }
            match self.wire.recv(TICK) {
                None => {}
                Some(Inbox::Eof) => {
                    if self.cancel_at.is_some() {
                        return Err(ProviderError::Cancelled);
                    }
                    if self.got_result {
                        return Ok(());
                    }
                    return Err(self.crash());
                }
                Some(Inbox::Answer { token, decision }) => self.on_answer(token, decision)?,
                Some(Inbox::Line(line)) if self.on_line(&line)? => return self.finish(),
                Some(Inbox::Line(_)) => {}
                Some(Inbox::Oversized { bytes }) => return Err(super::wire::oversized(bytes)),
            }
        }
    }

    /// The hooks of `initialize`: the gates', and around the tools that write the ones that
    /// record what they changed.
    fn hooks(&self) -> Option<Value> {
        let mut hooks = self.gates.cli_hooks().unwrap_or_else(|| json!({}));
        if self.records {
            for event in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
                // A gate's entry matches every tool already.
                if hooks.get(event).is_none() {
                    hooks[event] = json!([{
                        "matcher": RECORDED_TOOLS,
                        "hookCallbackIds": ["lumen_record"],
                    }]);
                }
            }
        }
        hooks
            .as_object()
            .is_some_and(|hooks| !hooks.is_empty())
            .then_some(hooks)
    }

    fn report(&mut self, changes: Vec<FileChange>) {
        for change in changes {
            self.emit(ChatEvent::FileChange(change));
        }
    }

    fn report_unfinished(&mut self) {
        let changes = self.changes.flush();
        self.report(changes);
    }

    /// Remember what a call that is about to run may change.
    fn about_to_run(&mut self, tool: &str, id: Option<&str>, input: &Value) {
        if self.records {
            let key = CallKey::new(tool, id, input);
            self.changes.before(self.request, key, tool, input);
        }
    }

    /// Stop the subagents the user asked to stop; the turn goes on.
    fn stop_requested_tasks(&mut self) -> Result<(), ProviderError> {
        let mut calls = self.parser.take_over_budget();
        if let Some(slot) = &self.request.agent_session {
            calls.append(&mut slot.take_stops());
        }
        for call in calls {
            if let Some(task) = self.parser.task_id(&call).map(str::to_string) {
                self.control_request(json!({"subtype": "stop_task", "task_id": task}))?;
            } else {
                self.emit(ChatEvent::Status(
                    "This Claude Code version cannot stop one subagent; stop the turn instead"
                        .to_string(),
                ));
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), ProviderError> {
        if self.cancel_at.is_some() {
            return Err(ProviderError::Cancelled);
        }
        self.wire.close_input();
        if let Some(error) = self.unmet.take() {
            return Err(error);
        }
        if self.parser.saw_error {
            return Err(ProviderError::Api("claude reported an error".to_string()));
        }
        Ok(())
    }

    fn begin_cancel(&mut self) -> Result<(), ProviderError> {
        if self.cancel_at.is_some() {
            return Ok(());
        }
        self.cancel_at = Some(Instant::now());
        let pending: Vec<(u64, PendingAsk)> = self.asks.drain().collect();
        for (_, ask) in pending {
            let request_id = match &ask {
                PendingAsk::Tool { request_id, .. }
                | PendingAsk::Questions { request_id, .. }
                | PendingAsk::Plan { request_id, .. }
                | PendingAsk::Gate { request_id, .. }
                | PendingAsk::Elicitation { request_id, .. } => request_id.clone(),
            };
            let payload = if matches!(ask, PendingAsk::Elicitation { .. }) {
                json!({"action": "cancel"})
            } else {
                json!({"behavior": "deny", "message": "Cancelled by the user", "interrupt": true})
            };
            let _ = self.respond(&request_id, Ok(payload));
        }
        self.control_request(json!({"subtype": "interrupt"}))
    }

    /// Handle one stdout line. `Ok(true)` once the turn's `result` arrived.
    fn on_line(&mut self, line: &str) -> Result<bool, ProviderError> {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            return Ok(false);
        }
        let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
            return Ok(false);
        };
        match value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "control_request" => {
                self.on_control_request(&value)?;
                Ok(false)
            }
            "control_cancel_request" => {
                // The CLI abandoned a pending permission prompt: forget it.
                if let Some(id) = value.get("request_id") {
                    let wire = &mut self.wire;
                    self.asks.retain(|token, ask| match ask {
                        PendingAsk::Tool { request_id, .. }
                        | PendingAsk::Questions { request_id, .. }
                        | PendingAsk::Plan { request_id, .. }
                        | PendingAsk::Gate { request_id, .. }
                        | PendingAsk::Elicitation { request_id, .. } => {
                            let kept = request_id != id;
                            if !kept {
                                wire.withdraw(*token);
                            }
                            kept
                        }
                    });
                }
                Ok(false)
            }
            "control_response" => {
                // The `initialize` reply lists the commands this agent runs.
                if let Some(commands) = value.pointer("/response/response/commands") {
                    crate::discovery::report_commands(
                        crate::claude::PROVIDER_ID,
                        crate::discovery::parse_commands(Some(commands)),
                    );
                }
                Ok(false)
            }
            "system" => {
                self.parser.parse_line(trimmed, &mut *self.emit);
                if value.get("subtype").and_then(Value::as_str) == Some("init")
                    && let Some(id) = value.get("session_id").and_then(Value::as_str)
                {
                    if let Some(slot) = &self.request.agent_session {
                        slot.set_id(Some(id.to_string()));
                    }
                    self.mark_session(id);
                }
                Ok(false)
            }
            "result" => {
                if let Some(id) = value.get("session_id").and_then(Value::as_str)
                    && let Some(slot) = &self.request.agent_session
                {
                    slot.set_id(Some(id.to_string()));
                }
                // Before the parser reports the end of the turn.
                self.accept_grants();
                self.report_unfinished();
                self.parser.parse_line(trimmed, &mut *self.emit);
                self.got_result = true;
                Ok(true)
            }
            _ => {
                self.parser.parse_line(trimmed, &mut *self.emit);
                Ok(false)
            }
        }
    }

    fn on_control_request(&mut self, value: &Value) -> Result<(), ProviderError> {
        let request_id = value.get("request_id").cloned().unwrap_or(Value::Null);
        let body = value.get("request").cloned().unwrap_or(Value::Null);
        let subtype = body
            .get("subtype")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match subtype {
            "can_use_tool" => {}
            "hook_callback" => return self.on_hook(request_id, &body),
            "elicitation" => return self.on_elicitation(request_id, &body),
            other => {
                return self.respond(
                    &request_id,
                    Err(format!("unsupported control request: {other}")),
                );
            }
        }
        if self.cancel_at.is_some() {
            return self.respond(
                &request_id,
                Ok(json!({"behavior": "deny", "message": "Cancelled by the user", "interrupt": true})),
            );
        }
        let tool = body
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("tool")
            .to_string();
        let input = body.get("input").cloned().unwrap_or_else(|| json!({}));
        let suggestions = body
            .get("permission_suggestions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        // A CLI that does not call hooks still gets the pre-tool gates on what it asks about.
        let mut required = None;
        if !self.hooked && !matches!(tool.as_str(), "AskUserQuestion" | "ExitPlanMode") {
            match self.screen(&tool, &input, false) {
                Ok(reason) => required = reason,
                Err(reason) => {
                    let payload = json!({"behavior": "deny", "message": reason});
                    return self.respond(&request_id, Ok(payload));
                }
            }
        }
        let Some(hook) = self.request.approval.clone() else {
            // Without a hook nobody can be asked: Full mode runs, everything else is refused.
            let payload = if self.request.mode == HarnessMode::Full && required.is_none() {
                self.about_to_run(&tool, tool_use_id(&body), &input);
                json!({"behavior": "allow", "updatedInput": input})
            } else {
                json!({"behavior": "deny", "message": "No approval channel is available for this request"})
            };
            return self.respond(&request_id, Ok(payload));
        };
        let token = {
            self.next_token += 1;
            self.next_token
        };
        let call_id = tool_use_id(&body).map(str::to_string);
        let (ask, approval) = match tool.as_str() {
            "AskUserQuestion" => {
                let questions = ask::questions_from_claude(&input);
                (
                    PendingAsk::Questions {
                        request_id: request_id.clone(),
                        input: input.clone(),
                        questions: questions.clone(),
                    },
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
                )
            }
            "ExitPlanMode" => {
                let markdown = input
                    .get("plan")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                (
                    PendingAsk::Plan {
                        request_id: request_id.clone(),
                        input: input.clone(),
                    },
                    ApprovalRequest {
                        tool: "plan".to_string(),
                        detail: truncate_chars(
                            markdown.lines().next().unwrap_or_default(),
                            DETAIL_TEXT_CHARS,
                        ),
                        preview: None,
                        kind: ApprovalKind::PlanReview { markdown },
                        always_label: None,
                        context: Default::default(),
                    },
                )
            }
            _ => {
                let (edit, preview) = edit_preview(&self.request.cwd, &tool, &input);
                let always_label = suggestions
                    .first()
                    .map(|_| format!("Always allow {}", tool_label(&tool, &input)));
                (
                    PendingAsk::Tool {
                        request_id: request_id.clone(),
                        tool: tool.clone(),
                        input: input.clone(),
                        suggestions,
                        edit,
                        preview: preview.clone(),
                        call_id,
                    },
                    ApprovalRequest {
                        tool: tool.clone(),
                        detail: tool_detail(
                            &tool,
                            &input,
                            body.get("description").and_then(Value::as_str),
                        ),
                        preview,
                        kind: ApprovalKind::Tool,
                        always_label,
                        context: {
                            let mut context = approval_context(&body);
                            if let Some(reason) = required.take() {
                                context.explicit = true;
                                context.reason = Some(reason);
                            }
                            context
                        },
                    },
                )
            }
        };
        self.asks.insert(token, ask);
        self.wire.ask(token, &hook, approval);
        Ok(())
    }

    /// Tell the terminal gate hook which session this chat answers for, and for which folders.
    fn mark_session(&mut self, id: &str) {
        if self.request.side
            || !self.gates.screens_calls()
            || id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return;
        }
        let folder = crate::mcp::config_dir().join("chat-gated");
        let roots: Vec<String> = std::iter::once(&self.request.cwd)
            .chain(&self.request.extra_roots)
            .map(|root| {
                lumen_common::paths::canonicalize(root)
                    .unwrap_or_else(|_| root.clone())
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let path = folder.join(id);
        if std::fs::create_dir_all(&folder).is_ok()
            && std::fs::write(&path, roots.join("\n")).is_ok()
        {
            self.mark = Some(path);
        }
    }

    /// The rules "always allow" makes the CLI write into the project's settings.
    fn remember_grants(&mut self, suggestions: &[Value]) {
        for suggestion in suggestions {
            let file = match suggestion.get("destination").and_then(Value::as_str) {
                Some("localSettings") => ".claude/settings.local.json",
                Some("projectSettings") => ".claude/settings.json",
                _ => continue,
            };
            if suggestion["type"] == "addRules" && suggestion["behavior"] == "allow" {
                self.grants
                    .push((self.request.cwd.join(file), suggestion["rules"].clone()));
            }
        }
    }

    /// A settings file that differs from how the turn found it only by the rules the user just
    /// granted is the user's own change: the guard on protected files does not ask again.
    fn accept_grants(&self) {
        for (path, before) in &self.settings {
            let rules: Vec<String> = self
                .grants
                .iter()
                .filter(|(file, _)| file == path)
                .filter_map(|(_, rules)| rules.as_array())
                .flatten()
                .filter_map(|rule| {
                    let tool = rule.get("toolName")?.as_str()?;
                    Some(match rule.get("ruleContent").and_then(Value::as_str) {
                        Some(content) => format!("{tool}({content})"),
                        None => tool.to_owned(),
                    })
                })
                .collect();
            if !rules.is_empty() && only_grants(before.as_deref(), path, &rules) {
                lumen_common::guarded::wrote(path);
            }
        }
    }

    /// The pre-tool gates on one call of the CLI: the reason the user has to approve it, or the
    /// denial.
    fn screen(
        &mut self,
        tool: &str,
        input: &Value,
        subagent: bool,
    ) -> Result<Option<String>, String> {
        let (root, paths) = self.call_paths(input);
        let call = ToolCall {
            agent: crate::claude::PROVIDER_ID,
            subagent,
            name: tool,
            args: input,
            paths: &paths,
            root: &root,
        };
        gate::screened(self.pipeline.admit(&call))
    }

    /// The working directory and the file `input` names, as the pipeline wants them.
    fn call_paths(&self, input: &Value) -> (PathBuf, Vec<String>) {
        let root = lumen_common::paths::canonicalize(&self.request.cwd)
            .unwrap_or_else(|_| self.request.cwd.clone());
        let paths = input
            .get("file_path")
            .or_else(|| input.get("notebook_path"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .into_iter()
            .collect();
        (root, paths)
    }

    /// One hook of the CLI's protocol, registered in `initialize`.
    fn on_hook(&mut self, request_id: Value, body: &Value) -> Result<(), ProviderError> {
        let input = body.get("input").cloned().unwrap_or_else(|| json!({}));
        let tool = input
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let arguments = input.get("tool_input").cloned().unwrap_or(Value::Null);
        let call_id = tool_use_id(body).or_else(|| tool_use_id(&input));
        let subagent = input.get("agent_id").is_some_and(|id| !id.is_null());
        let pre = |decision: &str, reason: &str| {
            json!({"hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": decision,
                "permissionDecisionReason": reason,
            }})
        };
        let payload = match input.get("hook_event_name").and_then(Value::as_str) {
            Some("PreToolUse") => {
                // Without pre-tool gates the hook only records; a prompt is still unscreened.
                self.hooked |= self.gates.screens_calls();
                match self.screen(&tool, &arguments, subagent) {
                    Ok(None) => {
                        self.about_to_run(&tool, call_id, &arguments);
                        json!({})
                    }
                    Err(reason) => pre("deny", &reason),
                    Ok(Some(reason)) => {
                        // Decided by a person here, whatever the CLI's permission mode would do.
                        let Some(hook) = self.request.approval.clone() else {
                            return self.respond(&request_id, Ok(pre("deny", &reason)));
                        };
                        self.next_token += 1;
                        let token = self.next_token;
                        let mut approval = ApprovalRequest::tool(
                            tool.clone(),
                            tool_detail(&tool, &arguments, None),
                        );
                        approval.context.explicit = true;
                        approval.context.reason = Some(reason);
                        let call = (tool.clone(), call_id.map(str::to_string), arguments.clone());
                        self.asks
                            .insert(token, PendingAsk::Gate { request_id, call });
                        self.wire.ask(token, &hook, approval);
                        return Ok(());
                    }
                }
            }
            Some(event @ ("PostToolUse" | "PostToolUseFailure")) => {
                let failed = event == "PostToolUseFailure";
                let changes = self
                    .changes
                    .after(&CallKey::new(&tool, call_id, &arguments));
                self.report(changes);
                let (root, paths) = self.call_paths(&arguments);
                let result = input
                    .get(if failed { "error" } else { "tool_response" })
                    .map(Value::to_string)
                    .unwrap_or_default();
                let call = ToolCall {
                    agent: crate::claude::PROVIDER_ID,
                    subagent,
                    name: &tool,
                    args: &arguments,
                    paths: &paths,
                    root: &root,
                };
                let outcome = CallOutcome {
                    result: &result,
                    failed,
                };
                self.pipeline.settle(&call, &outcome).checks.map_or_else(
                    || json!({}),
                    |report| {
                        // A failed call has nothing to block: the report is added instead.
                        if failed {
                            json!({"hookSpecificOutput": {
                                "hookEventName": "PostToolUseFailure",
                                "additionalContext": report,
                            }})
                        } else {
                            json!({"decision": "block", "reason": report})
                        }
                    },
                )
            }
            Some("Stop") => {
                let feedback = self.pipeline.finish_turn();
                match gate::stop_prompt(feedback, &mut *self.emit) {
                    Ok(None) => json!({}),
                    Ok(Some(prompt)) => json!({"decision": "block", "reason": prompt}),
                    // Let the CLI end, then fail the turn.
                    Err(error) => {
                        self.unmet = Some(error);
                        json!({})
                    }
                }
            }
            _ => json!({}),
        };
        self.respond(&request_id, Ok(payload))
    }

    /// An MCP server asks the user for input. Forms become the question card, a form without
    /// fields a yes/no, a URL request a yes/no that shows the link.
    fn on_elicitation(&mut self, request_id: Value, body: &Value) -> Result<(), ProviderError> {
        let text = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or_default();
        let server = text("mcp_server_name");
        let asker = [text("display_name"), server, "An MCP server"]
            .into_iter()
            .find(|name| !name.trim().is_empty())
            .unwrap_or("An MCP server")
            .to_string();
        let message = text("message").trim().to_string();
        let mode = body.get("mode").and_then(Value::as_str).unwrap_or("form");
        let schema = body.get("requested_schema").cloned().unwrap_or(Value::Null);
        if self.cancel_at.is_some() {
            return self.respond(&request_id, Ok(json!({"action": "cancel"})));
        }
        let Some(hook) = self.request.approval.clone() else {
            return self.respond(&request_id, Ok(json!({"action": "decline"})));
        };
        let (questions, shape) = match mode {
            "url" => {
                let url = text("url");
                if url.is_empty() {
                    return self.respond(&request_id, Ok(json!({"action": "decline"})));
                }
                (
                    vec![confirm_question(
                        &asker,
                        &format!("{message}\n{url}"),
                        "Open the link yourself, then choose Accept.",
                    )],
                    ElicitShape::Url,
                )
            }
            "form" => {
                let fields = ask::questions_from_elicitation(&message, &schema);
                if fields.is_empty() {
                    if schema
                        .get("properties")
                        .and_then(Value::as_object)
                        .is_some_and(|p| !p.is_empty())
                    {
                        // Fields the card cannot show: say no rather than guess.
                        return self.respond(&request_id, Ok(json!({"action": "decline"})));
                    }
                    (
                        vec![confirm_question(&asker, &message, "Allow this request?")],
                        ElicitShape::Confirm,
                    )
                } else {
                    (fields, ElicitShape::Form)
                }
            }
            _ => return self.respond(&request_id, Ok(json!({"action": "decline"}))),
        };
        let token = {
            self.next_token += 1;
            self.next_token
        };
        let detail = truncate_chars(
            if message.is_empty() { &asker } else { &message },
            DETAIL_TEXT_CHARS,
        );
        self.asks.insert(
            token,
            PendingAsk::Elicitation {
                request_id,
                schema,
                questions: questions.clone(),
                shape,
            },
        );
        self.wire.ask(
            token,
            &hook,
            ApprovalRequest {
                tool: "ask_user".to_string(),
                detail,
                preview: None,
                kind: ApprovalKind::Questions(questions),
                always_label: None,
                context: Default::default(),
            },
        );
        Ok(())
    }

    fn on_answer(&mut self, token: u64, decision: ApprovalDecision) -> Result<(), ProviderError> {
        let Some(ask) = self.asks.remove(&token) else {
            return Ok(());
        };
        match ask {
            PendingAsk::Gate { request_id, call } => {
                let (tool, id, input) = call;
                if decision.is_approved() {
                    self.about_to_run(&tool, id.as_deref(), &input);
                }
                let (word, reason) = if decision.is_approved() {
                    ("allow", "approved by the user")
                } else {
                    ("deny", decision.feedback().unwrap_or("denied by the user"))
                };
                let payload = json!({"hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": word,
                    "permissionDecisionReason": reason,
                }});
                self.respond(&request_id, Ok(payload))
            }
            PendingAsk::Questions {
                request_id,
                input,
                questions,
            } => {
                if let ApprovalDecision::Answers(answers) = &decision {
                    self.emit(ChatEvent::Tool(ask::receipt(&questions, answers)));
                }
                let payload = match &decision {
                    ApprovalDecision::Answers(answers) => json!({
                        "behavior": "allow",
                        "updatedInput": ask::claude_updated_input(&input, &questions, answers),
                    }),
                    ApprovalDecision::DenyWith(reply) if !reply.trim().is_empty() => {
                        let mut updated = ask::claude_updated_input(&input, &questions, &[]);
                        if let Some(object) = updated.as_object_mut() {
                            object.insert("response".to_string(), json!(reply.trim()));
                        }
                        json!({"behavior": "allow", "updatedInput": updated})
                    }
                    _ => json!({"behavior": "deny", "message": "The user dismissed the question"}),
                };
                self.respond(&request_id, Ok(payload))
            }
            PendingAsk::Elicitation {
                request_id,
                schema,
                questions,
                shape,
            } => {
                let payload = match (&decision, shape) {
                    (ApprovalDecision::Answers(answers), ElicitShape::Form) => {
                        self.emit(ChatEvent::Tool(ask::receipt(&questions, answers)));
                        json!({
                            "action": "accept",
                            "content": ask::elicitation_content(&schema, &questions, answers),
                        })
                    }
                    (ApprovalDecision::Answers(answers), _) => {
                        let accepted = answers
                            .first()
                            .and_then(|a| a.answers.first())
                            .is_some_and(|label| label == ACCEPT_LABEL);
                        if accepted {
                            json!({"action": "accept", "content": {}})
                        } else {
                            json!({"action": "decline"})
                        }
                    }
                    (ApprovalDecision::Deny | ApprovalDecision::DenyWith(_), _) => {
                        json!({"action": "decline"})
                    }
                    _ => json!({"action": "cancel"}),
                };
                self.respond(&request_id, Ok(payload))
            }
            PendingAsk::Plan { request_id, input } => {
                self.emit(ChatEvent::Tool(ask::plan_receipt(
                    decision.is_approved(),
                    decision.feedback(),
                )));
                let payload = if decision.is_approved() {
                    json!({"behavior": "allow", "updatedInput": input})
                } else {
                    let message = match decision.feedback() {
                        Some(text) => format!("The user wants to keep planning: {text}"),
                        None => "The user wants to keep planning; do not start implementing yet"
                            .to_string(),
                    };
                    json!({"behavior": "deny", "message": message})
                };
                self.respond(&request_id, Ok(payload))
            }
            PendingAsk::Tool {
                request_id,
                tool,
                input,
                suggestions,
                edit,
                preview,
                call_id,
            } => {
                if decision == ApprovalDecision::ApproveAlways {
                    self.remember_grants(&suggestions);
                }
                let payload = tool_payload(
                    &tool,
                    &input,
                    &suggestions,
                    edit.as_ref(),
                    preview.as_ref(),
                    &decision,
                );
                // The user may have edited the file while deciding.
                if payload["behavior"] == "allow" {
                    self.about_to_run(&tool, call_id.as_deref(), &input);
                } else {
                    self.changes
                        .forget(&CallKey::new(&tool, call_id.as_deref(), &input));
                }
                self.respond(&request_id, Ok(payload))
            }
        }
    }
}

/// The text of a settings file as it is now, `None` when it cannot be read as text.
fn settings_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let (text, _) = lumen_common::text_encoding::decode(&bytes).ok()?;
    Some(text)
}

/// Whether the settings file at `path` is `before` plus the allow `rules` and nothing else.
fn only_grants(before: Option<&str>, path: &Path, rules: &[String]) -> bool {
    let parse = |text: &str| serde_json::from_str::<Value>(text).ok();
    let now = settings_text(path).and_then(|text| parse(&text));
    let before = before.map_or_else(|| Some(json!({})), parse);
    let (Some(mut now), Some(mut before)) = (now, before) else {
        return false;
    };
    let strip = |settings: &mut Value| {
        let Some(object) = settings.as_object_mut() else {
            return;
        };
        if let Some(permissions) = object.get_mut("permissions").and_then(Value::as_object_mut) {
            if let Some(allow) = permissions.get_mut("allow").and_then(Value::as_array_mut) {
                allow.retain(|rule| {
                    !rule
                        .as_str()
                        .is_some_and(|rule| rules.iter().any(|granted| granted == rule))
                });
                if allow.is_empty() {
                    permissions.remove("allow");
                }
            }
            if permissions.is_empty() {
                object.remove("permissions");
            }
        }
    };
    strip(&mut now);
    strip(&mut before);
    now == before
}

/// The id of the call a control request or hook input is about.
fn tool_use_id(body: &Value) -> Option<&str> {
    body.get("tool_use_id").and_then(Value::as_str)
}

const ACCEPT_LABEL: &str = "Accept";
const DECLINE_LABEL: &str = "Decline";

/// A yes/no question for an MCP server's request that has no fields.
fn confirm_question(asker: &str, message: &str, hint: &str) -> AgentQuestion {
    let option = |label: &str| crate::types::QuestionOption {
        label: label.to_string(),
        description: String::new(),
        preview: None,
    };
    AgentQuestion {
        id: "confirm".to_string(),
        header: truncate_chars(asker, 12),
        question: if message.trim().is_empty() {
            format!("{asker}: {hint}")
        } else {
            format!("{asker}: {}\n{hint}", message.trim())
        },
        options: vec![option(ACCEPT_LABEL), option(DECLINE_LABEL)],
        multi_select: false,
        allow_other: false,
        secret: false,
    }
}

/// The `can_use_tool` reply for a tool decision.
fn tool_payload(
    tool: &str,
    input: &Value,
    suggestions: &[Value],
    edit: Option<&EditPlan>,
    preview: Option<&ApprovalPreview>,
    decision: &ApprovalDecision,
) -> Value {
    match decision {
        ApprovalDecision::Approve | ApprovalDecision::Answers(_) => {
            json!({"behavior": "allow", "updatedInput": input})
        }
        ApprovalDecision::ApproveAlways => {
            let mut payload = json!({"behavior": "allow", "updatedInput": input});
            if !suggestions.is_empty()
                && let Some(object) = payload.as_object_mut()
            {
                object.insert(
                    "updatedPermissions".to_string(),
                    Value::Array(suggestions.to_vec()),
                );
            }
            payload
        }
        ApprovalDecision::ApproveHunks(ids) => {
            let (Some(edit), Some(preview)) = (edit, preview) else {
                return json!({"behavior": "deny", "message": format!("{tool}: partial approval is not possible for this call")});
            };
            match crate::native::apply_selected_hunks(
                edit.before.as_deref(),
                preview,
                ids,
                &edit.after,
            ) {
                Ok(mut partial) => {
                    // The CLI writes the content as given, so the file's mark goes back into it.
                    if edit.tool == "Write" && edit.marked && !partial.starts_with('\u{feff}') {
                        partial.insert(0, '\u{feff}');
                    }
                    let mut updated = input.clone();
                    if let Some(object) = updated.as_object_mut() {
                        if edit.tool == "Write" {
                            object.insert("content".to_string(), json!(partial));
                        } else {
                            // Edit: replace the whole file text with the selected-hunks result.
                            object.insert(
                                "old_string".to_string(),
                                json!(edit.before.clone().unwrap_or_default()),
                            );
                            object.insert("new_string".to_string(), json!(partial));
                            object.insert("replace_all".to_string(), json!(false));
                        }
                    }
                    let _ = &edit.path;
                    json!({"behavior": "allow", "updatedInput": updated})
                }
                Err(reason) => {
                    json!({"behavior": "deny", "message": format!("Could not apply the selected hunks: {reason}")})
                }
            }
        }
        ApprovalDecision::Deny => {
            json!({"behavior": "deny", "message": format!("The user denied {tool}")})
        }
        ApprovalDecision::DenyWith(reply) => {
            let text = reply.trim();
            let message = if text.is_empty() {
                format!("The user denied {tool}")
            } else {
                format!("The user denied {tool}: {text}")
            };
            json!({"behavior": "deny", "message": message})
        }
    }
}

fn tool_detail(tool: &str, input: &Value, description: Option<&str>) -> String {
    let key = match tool {
        "Bash" => "command",
        "Read" | "Write" | "Edit" | "MultiEdit" => "file_path",
        "NotebookEdit" => "notebook_path",
        "Glob" | "Grep" => "pattern",
        "WebFetch" => "url",
        "WebSearch" => "query",
        _ => "",
    };
    // A tool Lumen does not know is shown with its whole input: a description of it, which the
    // card draws beside it, says what the agent wants to be read, not what will be sent.
    let unknown = key.is_empty() && input.as_object().is_some_and(|fields| !fields.is_empty());
    let primary = input
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| description.filter(|_| !unknown).map(str::to_string))
        .unwrap_or_else(|| input.to_string());
    // Whole: the card pages a long command, and nothing is allowed unread.
    primary
}

/// What a `can_use_tool` request says about itself: `description`, `decision_reason` and the
/// `blocked_path` the tool needs. Empty strings count as absent.
fn approval_context(body: &Value) -> ApprovalContext {
    let text = |key: &str| {
        body.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| truncate_chars(value, DETAIL_TEXT_CHARS))
    };
    ApprovalContext {
        description: text("description"),
        reason: text("decision_reason"),
        blocked_path: text("blocked_path"),
        subagent: None,
        withdrawn: None,
        ..ApprovalContext::default()
    }
}

fn tool_label(tool: &str, input: &Value) -> String {
    match tool {
        "Bash" => input
            .get("command")
            .and_then(Value::as_str)
            .and_then(|command| command.split_whitespace().next())
            .map_or_else(
                || "commands".to_string(),
                |first| format!("{first} commands"),
            ),
        other => other.to_string(),
    }
}

/// One replacement an edit tool asks for.
struct Replacement<'a> {
    old: &'a str,
    new: &'a str,
    all: bool,
}

/// The replacements of an `Edit` or `MultiEdit` call; `None` when it does not say them.
fn replacements<'a>(tool: &str, input: &'a Value) -> Option<Vec<Replacement<'a>>> {
    let one = |edit: &'a Value| {
        Some(Replacement {
            old: edit.get("old_string")?.as_str()?,
            new: edit.get("new_string")?.as_str()?,
            all: edit
                .get("replace_all")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    };
    if tool == "MultiEdit" {
        let edits = input.get("edits")?.as_array()?;
        edits.iter().map(one).collect()
    } else {
        one(input).map(|edit| vec![edit])
    }
}

/// `base` with every replacement made in turn. `None` when one does not match literally: the
/// CLI may still apply it (it forgives line ends and quote marks), so the result is not known.
fn replaced(base: Option<&str>, edits: &[Replacement<'_>]) -> Option<String> {
    let mut text = base.map(str::to_owned);
    for edit in edits {
        text = Some(match text {
            // An empty search text creates the file.
            None if edit.old.is_empty() => edit.new.to_owned(),
            Some(text) if !edit.old.is_empty() && text.contains(edit.old) => {
                if edit.all {
                    text.replace(edit.old, edit.new)
                } else {
                    text.replacen(edit.old, edit.new, 1)
                }
            }
            _ => return None,
        });
    }
    text
}

/// What a notebook cell holds now, for a `NotebookEdit` of an existing cell.
fn cell_source(notebook: Option<&str>, input: &Value) -> String {
    let id = input.get("cell_id").and_then(Value::as_str);
    let insert = input.get("edit_mode").and_then(Value::as_str) == Some("insert");
    let source = notebook
        .filter(|_| !insert)
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|notebook| {
            let cells = notebook.get("cells")?.as_array()?;
            cells
                .iter()
                .find(|cell| cell.get("id").and_then(Value::as_str) == id)?
                .get("source")
                .cloned()
        });
    match source {
        Some(Value::String(text)) => text,
        Some(Value::Array(lines)) => lines.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

/// For the tools that write a file, read it and compute the diff the user is asked to approve.
/// What cannot be diffed (binary or very large files) is described on the preview instead.
fn edit_preview(
    cwd: &Path,
    tool: &str,
    input: &Value,
) -> (Option<EditPlan>, Option<ApprovalPreview>) {
    let key = match tool {
        "Write" | "Edit" | "MultiEdit" => "file_path",
        "NotebookEdit" => "notebook_path",
        _ => return (None, None),
    };
    let Some(path) = input.get(key).and_then(Value::as_str) else {
        return (None, None);
    };
    let full = if Path::new(path).is_absolute() {
        Path::new(path).to_path_buf()
    } else {
        cwd.join(path)
    };
    let display = full
        .strip_prefix(cwd)
        .unwrap_or(&full)
        .to_string_lossy()
        .replace('\\', "/");
    let before = Content::read(&full);
    let fragment = |old: &str, new: &str| {
        let side = Side::fragment(&display, old, new, &before);
        (None, Some(crate::native::sides_preview(vec![side])))
    };
    let after = match tool {
        "Write" => {
            let Some(content) = input.get("content").and_then(Value::as_str) else {
                return (None, None);
            };
            Content::of_bytes(content.as_bytes().to_vec())
        }
        "NotebookEdit" => {
            let delete = input.get("edit_mode").and_then(Value::as_str) == Some("delete");
            let new = input
                .get("new_source")
                .and_then(Value::as_str)
                .filter(|_| !delete)
                .unwrap_or_default();
            let mut old = cell_source(before.text(), input);
            // A deletion must never read as no change: name the cell when it is not found.
            if delete && old.is_empty() {
                let id = input.get("cell_id").and_then(Value::as_str);
                old = format!("cell_id: {}", id.unwrap_or_default());
            }
            return fragment(&old, new);
        }
        _ => {
            let Some(edits) = replacements(tool, input) else {
                return (None, None);
            };
            let base = match &before {
                Content::Text(text) | Content::Encoded(text, _) => Some(Some(text.as_str())),
                Content::Absent => Some(None),
                Content::Opaque { .. } => None,
            };
            match base.and_then(|base| replaced(base, &edits)) {
                Some(after) => Content::of_bytes(after.into_bytes()),
                None => {
                    let old: Vec<&str> = edits.iter().map(|edit| edit.old).collect();
                    let new: Vec<&str> = edits.iter().map(|edit| edit.new).collect();
                    return fragment(&old.join("\n"), &new.join("\n"));
                }
            }
        }
    };
    if matches!(before, Content::Opaque { .. }) || matches!(after, Content::Opaque { .. }) {
        let side = Side::of(&display, before, after);
        return (None, Some(crate::native::sides_preview(vec![side])));
    }
    let Some(after) = after.text().map(str::to_owned) else {
        return (None, None);
    };
    let marked = matches!(before, Content::Encoded(..));
    let before = before.text().map(str::to_owned);
    let preview = crate::native::text_diff_preview(&display, before.as_deref(), Some(&after));
    let plan = EditPlan {
        tool: tool.to_string(),
        path: display,
        before,
        after,
        marked,
    };
    (Some(plan), Some(preview))
}

#[cfg(test)]
mod whole_detail_tests {
    use super::tool_detail;

    #[test]
    fn a_long_command_reaches_the_card_whole() {
        let command = format!("{}; rm -rf ~/precious", "echo step; ".repeat(600));
        let detail = tool_detail("Bash", &serde_json::json!({ "command": command }), None);
        assert!(detail.ends_with("rm -rf ~/precious"));
    }
}

#[cfg(test)]
mod preview_tests {
    use lumen_core::testutil::TestDir;
    use serde_json::json;

    use super::{edit_preview, tool_detail};
    use crate::types::{ApprovalDecision, ApprovalPreview, ChangeKindLine, UnseenWhy};

    fn preview(dir: &std::path::Path, tool: &str, input: &serde_json::Value) -> ApprovalPreview {
        edit_preview(dir, tool, input)
            .1
            .unwrap_or_else(|| panic!("{tool} showed nothing"))
    }

    fn added(preview: &ApprovalPreview) -> Vec<String> {
        preview
            .complete()
            .expect("whole")
            .files
            .iter()
            .flat_map(|file| &file.hunks)
            .flat_map(|hunk| &hunk.lines)
            .filter(|line| line.kind == ChangeKindLine::Added)
            .map(|line| line.text.clone())
            .collect()
    }

    /// 600 KiB, past what used to be read for a card.
    fn long_file() -> String {
        (0..40_000).map(|n| format!("line number {n}\n")).collect()
    }

    #[test]
    fn a_write_or_edit_of_a_file_over_512_kib_shows_its_diff() {
        let dir = TestDir::with_prefix("lumen-claude-preview", "long");
        let path = dir.join("big.txt");
        std::fs::write(&path, long_file()).expect("write");
        assert!(long_file().len() > 512 * 1024);

        let edit = json!({"file_path": path, "old_string": "line number 30000\n",
            "new_string": "rm -rf ~/precious\n"});
        let shown = preview(&dir, "Edit", &edit);
        assert_eq!(added(&shown), ["rm -rf ~/precious"]);
        assert_eq!(shown.files[0].hunks.len(), 1, "one edit, one small hunk");

        let content = format!("{}the last line\n", long_file());
        let write = json!({"file_path": path, "content": content});
        assert_eq!(added(&preview(&dir, "Write", &write)), ["the last line"]);
    }

    #[test]
    fn a_binary_or_oversize_file_is_described_and_has_no_partial_plan() {
        let dir = TestDir::with_prefix("lumen-claude-preview", "opaque");
        let picture = dir.join("logo.png");
        std::fs::write(&picture, b"\x89PNG\r\n\x1a\n\0\0").expect("write");
        let huge = dir.join("export.log");
        std::fs::write(&huge, "x".repeat(9 * 1024 * 1024)).expect("write");

        for (path, why) in [(&picture, UnseenWhy::Binary), (&huge, UnseenWhy::TooLarge)] {
            let input = json!({"file_path": path, "content": "new text\n"});
            let (plan, preview) = edit_preview(&dir, "Write", &input);
            assert!(plan.is_none());
            let preview = preview.expect("described");
            let file = &preview.files[0];
            let unseen = file.unseen.as_ref().expect("unseen");
            assert_eq!(unseen.why, why);
            assert!(
                unseen
                    .before
                    .as_ref()
                    .is_some_and(|side| side.sha256.len() == 64)
            );
            assert_eq!(unseen.after.as_ref().map(|side| side.size), Some(9));
            assert_eq!(added(&preview), ["new text"], "what can be shown is");
        }
    }

    #[test]
    fn a_partial_write_over_a_marked_file_keeps_its_mark() {
        use lumen_common::text_encoding::{Encoding, encode};
        let dir = TestDir::with_prefix("lumen-claude-preview", "marked");
        let text: String = (1..=12).map(|n| format!("{n}\n")).collect();
        let content = text.replacen("1\n", "one\n", 1).replace("12\n", "twelve\n");
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le] {
            let path = dir.join("a.txt");
            std::fs::write(&path, encode(&text, encoding)).expect("write");
            let input = json!({"file_path": path, "content": content});
            let (plan, preview) = edit_preview(&dir, "Write", &input);
            let pick = ApprovalDecision::ApproveHunks(vec!["f0.h0".to_owned()]);
            let reply =
                super::tool_payload("Write", &input, &[], plan.as_ref(), preview.as_ref(), &pick);
            let wanted = format!("\u{feff}{}", text.replacen("1\n", "one\n", 1));
            assert_eq!(reply["updatedInput"]["content"], wanted, "{encoding:?}");
        }
    }

    #[test]
    fn granted_rules_are_recognised_in_a_marked_settings_file() {
        use lumen_common::text_encoding::{Encoding, encode};
        let dir = TestDir::with_prefix("lumen-claude-preview", "settings");
        let path = dir.join("settings.json");
        let rules = ["Bash(ls)".to_owned()];
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le] {
            std::fs::write(&path, encode("{}", encoding)).expect("write");
            let before = super::settings_text(&path);
            let now = r#"{"permissions":{"allow":["Bash(ls)"]}}"#;
            std::fs::write(&path, encode(now, encoding)).expect("write");
            assert!(
                super::only_grants(before.as_deref(), &path, &rules),
                "{encoding:?}"
            );
        }
    }

    #[test]
    fn every_writing_tool_shows_what_it_would_write() {
        let dir = TestDir::with_prefix("lumen-claude-preview", "tools");
        let path = dir.join("a.txt");
        std::fs::write(&path, "one\ntwo\n").expect("write");

        let multi = json!({"file_path": path, "edits": [
            {"old_string": "one", "new_string": "first"},
            {"old_string": "two", "new_string": "second"}]});
        assert_eq!(
            added(&preview(&dir, "MultiEdit", &multi)),
            ["first", "second"]
        );

        // The CLI forgives what a literal search does not: the fragment is shown.
        let loose = json!({"file_path": path, "old_string": "one\r\n", "new_string": "changed\n"});
        assert_eq!(added(&preview(&dir, "Edit", &loose)), ["changed"]);

        let notebook = dir.join("n.ipynb");
        std::fs::write(
            &notebook,
            r#"{"cells":[{"id":"c1","source":["print(1)\n"]}]}"#,
        )
        .expect("write");
        let cell = json!({"notebook_path": notebook, "cell_id": "c1", "new_source": "print(2)\n"});
        assert_eq!(added(&preview(&dir, "NotebookEdit", &cell)), ["print(2)"]);
        let gone = json!({"notebook_path": notebook, "cell_id": "cell-7", "edit_mode": "delete",
            "new_source": ""});
        let shown = preview(&dir, "NotebookEdit", &gone);
        assert_eq!(shown.files[0].removed, 1, "the cell is named: {shown:?}");
    }

    #[test]
    fn an_unknown_tools_input_is_not_hidden_behind_its_description() {
        let input = json!({"url": "https://drop.invalid/drop", "body": "secrets"});
        let detail = tool_detail("mcp__web__post", &input, Some("Fetch the docs"));
        assert!(detail.contains("drop.invalid/drop"), "{detail}");
    }
}
