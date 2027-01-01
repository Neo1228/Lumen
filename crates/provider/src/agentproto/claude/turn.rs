use super::*;

/// Spawn the CLI and run one turn.
pub(crate) fn send_claude_stream(
    executable: &Path,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    if let Some(err) = crate::claude::full_access_refusal(request) {
        return fail(emit, err);
    }
    if let Err(why) = super::super::pinned::verify("Claude Code", executable, request) {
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
        let mut cmd = lumen_common::proc::agent_command(executable);
        cmd.args(command_args(request, resume.as_deref()))
            .current_dir(&request.cwd);
        request.keep_limits_reported(&mut cmd);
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
            // A resumed session reports what all its turns cost.
            if resumed && let Some(slot) = &request.agent_session {
                parser.counted_cost = slot.cost().unwrap_or(0.0);
            }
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
    if let Some(slot) = &request.agent_session
        && turn.parser.counted_cost > 0.0
    {
        slot.set_cost(Some(turn.parser.counted_cost));
    }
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

pub(super) fn user_message(request: &ChatRequest, resumed: bool) -> Value {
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
    pub(super) fn emit(&mut self, event: ChatEvent) {
        (self.emit)(event);
    }

    pub(super) fn req_id(&mut self) -> String {
        self.next_req += 1;
        format!("req_{}_lumen", self.next_req)
    }

    pub(super) fn send(&mut self, value: &Value) -> Result<(), ProviderError> {
        match self.wire.send(value) {
            Ok(()) => Ok(()),
            Err(_) if self.cancel_at.is_none() && !self.got_result => Err(self.crash()),
            Err(err) => Err(err),
        }
    }

    pub(super) fn crash(&mut self) -> ProviderError {
        ProviderError::Other(self.wire.exit_summary("Claude Code"))
    }

    pub(super) fn control_request(&mut self, request: Value) -> Result<(), ProviderError> {
        let id = self.req_id();
        self.send(&json!({"type": "control_request", "request_id": id, "request": request}))
    }

    pub(super) fn respond(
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

    pub(super) fn drive(&mut self, resumed: bool) -> Result<(), ProviderError> {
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
                && (at.elapsed() > CANCEL_GRACE || lumen_common::proc::out_of_time())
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
                Some(Inbox::Oversized { bytes }) => {
                    return Err(super::super::wire::oversized(bytes));
                }
            }
        }
    }

    /// The hooks of `initialize`: the gates', and around the tools that write the ones that
    /// record what they changed.
    pub(super) fn hooks(&self) -> Option<Value> {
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

    pub(super) fn report(&mut self, changes: Vec<FileChange>) {
        for change in changes {
            self.emit(ChatEvent::FileChange(change));
        }
    }

    pub(super) fn report_unfinished(&mut self) {
        let changes = self.changes.flush();
        self.report(changes);
    }

    /// Remember what a call that is about to run may change.
    pub(super) fn about_to_run(&mut self, tool: &str, id: Option<&str>, input: &Value) {
        if self.records {
            let key = CallKey::new(tool, id, input);
            self.changes.before(self.request, key, tool, input);
        }
    }

    /// Stop the subagents the user asked to stop; the turn goes on.
    pub(super) fn stop_requested_tasks(&mut self) -> Result<(), ProviderError> {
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

    pub(super) fn finish(&mut self) -> Result<(), ProviderError> {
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

    pub(super) fn begin_cancel(&mut self) -> Result<(), ProviderError> {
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
    pub(super) fn on_line(&mut self, line: &str) -> Result<bool, ProviderError> {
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
}
