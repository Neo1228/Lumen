use super::*;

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
    pub(super) fn emit(&mut self, mut event: ChatEvent) {
        if let Some((call, row)) = &self.under
            && let ChatEvent::Tool(tool) = &mut event
        {
            tool.parent.clone_from(call);
            tool.id.clone_from(row);
        }
        (self.emit)(event);
    }

    pub(super) fn drive(&mut self) -> Result<(), ProviderError> {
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
    pub(super) fn run_one_turn(
        &mut self,
        thread_id: &str,
        input: Value,
    ) -> Result<(), ProviderError> {
        let mut params = json!({"threadId": thread_id, "input": input});
        if let Some(object) = params.as_object_mut() {
            object.insert("effort".to_string(), json!(self.request.effort.as_str()));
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

    pub(super) fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub(super) fn send(&mut self, message: &Value) -> Result<(), ProviderError> {
        match self.wire.send(message) {
            Ok(()) => Ok(()),
            Err(_) if self.cancel_at.is_none() => Err(self.crash()),
            Err(err) => Err(err),
        }
    }

    pub(super) fn crash(&mut self) -> ProviderError {
        ProviderError::Other(self.wire.exit_summary("Codex"))
    }

    pub(super) fn call(&mut self, method: &str, params: Value) -> Result<Value, CallErr> {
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

    pub(super) fn call_fatal(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Value, ProviderError> {
        match self.call(method, params) {
            Ok(value) => Ok(value),
            Err(CallErr::Rpc(err)) => Err(ProviderError::Api(format!(
                "Codex rejected {method}: {}",
                truncate_chars(&err.message, ERROR_TEXT_CHARS)
            ))),
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }

    pub(super) fn pump(&mut self) -> Result<Option<Rpc>, ProviderError> {
        if self
            .request
            .cancel
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.begin_cancel()?;
        }
        if let Some(at) = self.cancel_at {
            if at.elapsed() > CANCEL_GRACE || lumen_common::proc::out_of_time() {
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
            Some(Inbox::Oversized { bytes }) => Err(super::super::wire::oversized(bytes)),
        }
    }

    pub(super) fn begin_cancel(&mut self) -> Result<(), ProviderError> {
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

    pub(super) fn send_interrupt(&mut self) -> Result<(), ProviderError> {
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

    pub(super) fn thread_params(&self) -> Value {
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
    pub(super) fn policy_refused(&self, why: &str) -> ProviderError {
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
    pub(super) fn check_policy_kept(&self, opened: &Value) -> Result<(), ProviderError> {
        let asked = self.thread_params()["approvalPolicy"].clone();
        match opened.get("approvalPolicy") {
            Some(used) if asked == "untrusted" && *used != asked => {
                Err(self.policy_refused(&format!("it would use {used}")))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn open_thread(&mut self) -> Result<(String, bool), ProviderError> {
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

    pub(super) fn prompt_input(&self, resumed: bool) -> Value {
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

    pub(super) fn finish(&mut self) -> Result<(), ProviderError> {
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

    pub(super) fn handle(&mut self, message: Rpc) -> Result<(), ProviderError> {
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
