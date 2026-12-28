//! Claude Code `stream-json` control protocol.
//!
//! The CLI runs as `claude -p --input-format stream-json --output-format stream-json
//! --permission-prompt-tool stdio`: user messages go in as JSON lines, and permission prompts,
//! `AskUserQuestion` and `ExitPlanMode` come back as `control_request` messages (`can_use_tool`)
//! that the client answers with a `control_response`. Wire format: Anthropic's public Agent SDK
//! (`claude-agent-sdk-python`, `_internal/query.py`, `permissions.py`).

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use serde_json::{Value, json};

use super::ask;
use super::lumen_mcp;
use super::wire::{Inbox, Wire};
use super::{CANCEL_GRACE, TICK};
use crate::claude::ClaudeParser;
use crate::config::{APPROVAL_TEXT_CHARS, DETAIL_TEXT_CHARS, build_prompt, truncate_chars};
use crate::emit::{cancelled, fail};
use crate::native::gate::{self, Gates, StopGate};
use crate::types::{
    AgentQuestion, ApprovalContext, ApprovalDecision, ApprovalKind, ApprovalPreview,
    ApprovalRequest, ChatEvent, ChatRequest, Effort, HarnessMode, ProviderError,
};
use lumen_workspace::hook_gate::GateCall;

const PROMPT_HISTORY: usize = 12;
/// Largest file read to build an edit preview.
const MAX_PREVIEW_BYTES: u64 = 512 * 1024;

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
        let mut cmd = Command::new(executable);
        cmd.args(command_args(request, resume.as_deref()))
            .current_dir(&request.cwd);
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
    },
    Tool {
        request_id: Value,
        tool: String,
        input: Value,
        suggestions: Vec<Value>,
        /// For file edits: the file's content before and the content the tool would write.
        edit: Option<EditPlan>,
        preview: Option<ApprovalPreview>,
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
    stop: StopGate,
    /// The CLI called the hooks, so a permission prompt was already screened.
    hooked: bool,
    /// The stop checks ran out of retries; the turn fails with this.
    unmet: Option<ProviderError>,
}

/// Run one turn over `wire` (also the entry point for in-process fakes).
pub(crate) fn run(
    wire: Wire,
    request: &ChatRequest,
    resumed: bool,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let mut turn = Turn {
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
        gates: if request.side {
            Gates::default()
        } else {
            Gates::load(&request.cwd, &request.extra_roots)
        },
        stop: StopGate::default(),
        hooked: false,
        unmet: None,
    };
    let outcome = turn.drive(resumed);
    turn.wire.kill();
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
        if let Some(hooks) = self.gates.cli_hooks() {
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
                | PendingAsk::Gate { request_id }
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
                        | PendingAsk::Gate { request_id }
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
                    && let Some(slot) = &self.request.agent_session
                {
                    slot.set_id(Some(id.to_string()));
                }
                Ok(false)
            }
            "result" => {
                if let Some(id) = value.get("session_id").and_then(Value::as_str)
                    && let Some(slot) = &self.request.agent_session
                {
                    slot.set_id(Some(id.to_string()));
                }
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

    /// The pre-tool gates on one call of the CLI: the reason the user has to approve it, or the
    /// denial.
    fn screen(
        &mut self,
        tool: &str,
        input: &Value,
        subagent: bool,
    ) -> Result<Option<String>, String> {
        let root = lumen_common::paths::canonicalize(&self.request.cwd)
            .unwrap_or_else(|_| self.request.cwd.clone());
        let call = GateCall {
            tool,
            arguments: input,
            agent: crate::claude::PROVIDER_ID,
            subagent,
        };
        gate::screened(self.gates.before(call, &root, &self.request.cancel))
    }

    /// One hook of the CLI's protocol, registered in `initialize`.
    fn on_hook(&mut self, request_id: Value, body: &Value) -> Result<(), ProviderError> {
        self.hooked = true;
        let input = body.get("input").cloned().unwrap_or_else(|| json!({}));
        let tool = input
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let arguments = input.get("tool_input").cloned().unwrap_or(Value::Null);
        let subagent = input.get("agent_id").is_some_and(|id| !id.is_null());
        let pre = |decision: &str, reason: &str| {
            json!({"hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": decision,
                "permissionDecisionReason": reason,
            }})
        };
        let payload = match input.get("hook_event_name").and_then(Value::as_str) {
            Some("PreToolUse") => match self.screen(&tool, &arguments, subagent) {
                Ok(None) => json!({}),
                Err(reason) => pre("deny", &reason),
                Ok(Some(reason)) => {
                    // Decided by a person here, whatever the CLI's permission mode would do.
                    let Some(hook) = self.request.approval.clone() else {
                        return self.respond(&request_id, Ok(pre("deny", &reason)));
                    };
                    self.next_token += 1;
                    let token = self.next_token;
                    let mut approval =
                        ApprovalRequest::tool(tool.clone(), tool_detail(&tool, &arguments, None));
                    approval.context.explicit = true;
                    approval.context.reason = Some(reason);
                    self.asks.insert(token, PendingAsk::Gate { request_id });
                    self.wire.ask(token, &hook, approval);
                    return Ok(());
                }
            },
            Some("PostToolUse") => {
                let root = lumen_common::paths::canonicalize(&self.request.cwd)
                    .unwrap_or_else(|_| self.request.cwd.clone());
                let result = input
                    .get("tool_response")
                    .map(Value::to_string)
                    .unwrap_or_default();
                let call = GateCall {
                    tool: &tool,
                    arguments: &arguments,
                    agent: crate::claude::PROVIDER_ID,
                    subagent,
                };
                self.gates
                    .after(call, &result, false, &root, &self.request.cancel)
                    .map_or_else(
                        || json!({}),
                        |report| json!({"decision": "block", "reason": report}),
                    )
            }
            Some("Stop") => {
                match self.stop.check(
                    &self.gates,
                    self.request,
                    false,
                    &crate::native::Vault::default(),
                    &mut *self.emit,
                ) {
                    Ok(None) => json!({}),
                    Ok(Some(feedback)) => json!({"decision": "block", "reason": feedback}),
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
            PendingAsk::Gate { request_id } => {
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
            } => {
                let payload = tool_payload(
                    &tool,
                    &input,
                    &suggestions,
                    edit.as_ref(),
                    preview.as_ref(),
                    &decision,
                );
                self.respond(&request_id, Ok(payload))
            }
        }
    }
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
                Ok(partial) => {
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
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => "file_path",
        "Glob" | "Grep" => "pattern",
        "WebFetch" => "url",
        "WebSearch" => "query",
        _ => "",
    };
    let primary = input
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| description.map(str::to_string))
        .unwrap_or_else(|| input.to_string());
    truncate_chars(&primary, APPROVAL_TEXT_CHARS)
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

/// For `Write` and `Edit`, read the file and compute the diff the user is asked to approve.
fn edit_preview(
    cwd: &Path,
    tool: &str,
    input: &Value,
) -> (Option<EditPlan>, Option<ApprovalPreview>) {
    if tool != "Write" && tool != "Edit" {
        return (None, None);
    }
    let Some(path) = input.get("file_path").and_then(Value::as_str) else {
        return (None, None);
    };
    let full = if Path::new(path).is_absolute() {
        Path::new(path).to_path_buf()
    } else {
        cwd.join(path)
    };
    let before = match std::fs::metadata(&full) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_PREVIEW_BYTES => {
            std::fs::read_to_string(&full).ok()
        }
        Ok(_) => return (None, None),
        Err(_) => None,
    };
    let after = if tool == "Write" {
        input
            .get("content")
            .and_then(Value::as_str)
            .map(str::to_string)
    } else {
        let (Some(old), Some(new)) = (
            input.get("old_string").and_then(Value::as_str),
            input.get("new_string").and_then(Value::as_str),
        ) else {
            return (None, None);
        };
        let Some(base) = before.as_deref() else {
            return (None, None);
        };
        if old.is_empty() || !base.contains(old) {
            return (None, None);
        }
        if input
            .get("replace_all")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            Some(base.replace(old, new))
        } else {
            Some(base.replacen(old, new, 1))
        }
    };
    let Some(after) = after else {
        return (None, None);
    };
    let display = full
        .strip_prefix(cwd)
        .unwrap_or(&full)
        .to_string_lossy()
        .replace('\\', "/");
    let preview = crate::native::text_diff_preview(&display, before.as_deref(), Some(&after));
    let plan = EditPlan {
        tool: tool.to_string(),
        path: display,
        before,
        after,
    };
    (Some(plan), Some(preview))
}
