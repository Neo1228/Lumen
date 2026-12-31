use super::*;

/// Run one turn over `wire`.
#[cfg(test)]
pub(crate) fn run(
    wire: Wire,
    label: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    run_with(wire, label, Quirks::NONE, &|_| false, request, emit)
}

/// Run one turn with the agent's quirks and a lookup of the environment its launch sees.
pub(crate) fn run_with(
    wire: Wire,
    label: &str,
    quirks: Quirks,
    env_set: &dyn Fn(&str) -> bool,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    run_turn(wire, label, quirks, env_set, request, emit, None)
}

/// [`run_with`], or with `history` the rest of a turn an earlier run of the app started.
pub(super) fn run_turn(
    wire: Wire,
    label: &str,
    quirks: Quirks,
    env_set: &dyn Fn(&str) -> bool,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
    history: Option<hosted_turn::History>,
) -> Result<(), ProviderError> {
    let gates = Gates::for_turn(request);
    let mut turn = Turn {
        pipeline: gates.pipeline(request, &request.provider),
        screens: keeps_asking(&gates, request.mode),
        gated: request.mode != HarnessMode::Plan && gates.screens_calls(),
        history: false,
        commands: HashMap::new(),
        wire,
        label: label.to_string(),
        quirks,
        env_set,
        emit,
        builder: Builder { versioned: true },
        next_id: 0,
        request,
        session_id: None,
        text: String::new(),
        tools: HashMap::new(),
        said: HashMap::new(),
        asks: HashMap::new(),
        asked_calls: HashSet::new(),
        next_token: 0,
        terminals: Terminals::default(),
        waiters: Vec::new(),
        allowed_kinds: HashSet::new(),
        granted: Vec::new(),
        written: HashSet::new(),
        cancel_at: None,
        replaying: false,
        spent: None,
        cost: None,
        resumed: false,
        priced: false,
        children: HashMap::new(),
        reports: HashMap::new(),
        compactions: HashMap::new(),
        session_info: Value::Null,
        config: Value::Null,
        left: false,
    };
    let outcome = match history {
        Some(history) => turn.resume_history(history),
        None => turn.drive(),
    };
    turn.terminals.kill_all();
    // A connection that broke while the app was closing is not the agent's failure.
    if turn.left || (outcome.is_err() && turn.leaving()) {
        turn.wire.leave();
        return Ok(());
    }
    if let Some(slot) = &request.agent_session {
        slot.set_held(false);
    }
    turn.wire.kill();
    match outcome {
        Ok(()) => Ok(()),
        Err(ProviderError::Cancelled) => cancelled(turn.emit),
        Err(err) => fail(turn.emit, err),
    }
}

/// The models `session/new` lists, for the model picker.
pub(super) fn report_session_models(provider: &str, session: &Value) {
    let models = session
        .pointer("/models/availableModels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|model| {
            let id = model.get("modelId").and_then(Value::as_str)?;
            let label = model.get("name").and_then(Value::as_str).unwrap_or(id);
            crate::discovery::is_model_id(id).then(|| crate::discovery::CliModel {
                id: id.to_string(),
                label: truncate_chars(label, 80),
                efforts: Vec::new(),
            })
        })
        .collect();
    crate::discovery::report_models(provider, models);
    if let Some(options) = session.get("configOptions") {
        let offered = config_options::offered(options);
        crate::discovery::report_models(provider, offered.models);
        crate::discovery::report_speed(provider, offered.speed);
    }
}

impl Turn<'_> {
    pub(super) fn emit(&mut self, event: ChatEvent) {
        (self.emit)(event);
    }

    pub(super) fn drive(&mut self) -> Result<(), ProviderError> {
        let init = self
            .call_fatal("initialize", client_capabilities())
            .map_err(|err| self.annotate(err))?;
        let caps = parse_caps(&init);
        self.require_sign_in(&caps)?;
        let (session_id, resumed) = self.open_session(&caps)?;
        self.resumed = resumed;
        self.session_id = Some(session_id.clone());
        if let Some(slot) = &self.request.agent_session {
            slot.set_id(Some(session_id.clone()));
        }
        self.apply_mode_and_model(&session_id)?;
        let prompt = self.build_prompt_blocks(&caps, resumed);
        let id = self.ask_agent(
            "session/prompt",
            json!({"sessionId": session_id, "prompt": prompt}),
        )?;
        // From here the agent works on its own: the host keeps it if the app closes.
        if self.wire.is_hosted()
            && let Some(slot) = &self.request.agent_session
        {
            self.wire.pin();
            slot.set_held(true);
        }
        let response = self.response(id, "session/prompt");
        self.prompted(response)
    }

    /// End the turn with the agent's answer to the prompt, or send the agent back while a check
    /// of the workspace does not pass.
    pub(super) fn prompted(
        &mut self,
        mut response: Result<Value, CallErr>,
    ) -> Result<(), ProviderError> {
        loop {
            let answer = match response {
                Ok(answer) => answer,
                Err(CallErr::Rpc(err)) => {
                    return Err(ProviderError::Api(truncate_chars(
                        &err.message,
                        ERROR_TEXT_CHARS,
                    )));
                }
                Err(CallErr::Fatal(err)) => return Err(err),
            };
            if let Some(tokens) = usage::measured(&answer).and_then(|tokens| {
                match (self.quirks.cumulative_usage, self.session_id.as_deref()) {
                    (true, Some(session)) => usage::since_last(session, tokens, self.resumed),
                    _ => Some(tokens),
                }
            }) {
                self.spent = Some(self.spent.unwrap_or_default().add(tokens));
            }
            let stop = answer
                .get("stopReason")
                .and_then(Value::as_str)
                .unwrap_or("end_turn")
                .to_string();
            if stop != "end_turn" || self.cancel_at.is_some() || self.leaving() {
                return self.finish(&stop);
            }
            self.await_children()?;
            let cancel = &self.request.cancel;
            let cancelled_before = cancel.load(std::sync::atomic::Ordering::SeqCst);
            let feedback = self.pipeline.finish_turn();
            if !cancelled_before && cancel.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(ProviderError::Cancelled);
            }
            let prompt = match gate::stop_prompt(feedback, &mut *self.emit) {
                Ok(Some(prompt)) => prompt,
                Ok(None) => return self.finish(&stop),
                Err(unmet) => {
                    self.report_usage();
                    return Err(unmet);
                }
            };
            let Some(session) = self.session_id.clone() else {
                return self.finish(&stop);
            };
            let id = self.ask_agent(
                "session/prompt",
                json!({"sessionId": session, "prompt": [{"type": "text", "text": prompt}]}),
            )?;
            response = self.response(id, "session/prompt");
        }
    }
}

impl Turn<'_> {
    /// Add the agent's stderr tail to a crash error.
    pub(super) fn annotate(&mut self, err: ProviderError) -> ProviderError {
        err
    }

    pub(super) fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Write to the agent; a broken pipe means the agent died, so report why.
    pub(super) fn send(&mut self, message: &Value) -> Result<(), ProviderError> {
        match self.wire.send(message) {
            Ok(()) => Ok(()),
            Err(_) if self.cancel_at.is_none() => Err(self.crash()),
            Err(err) => Err(err),
        }
    }

    pub(super) fn crash(&mut self) -> ProviderError {
        let label = self.label.clone();
        ProviderError::Other(self.wire.exit_summary(&label))
    }

    /// Whether the app is closing on a turn the host keeps.
    pub(super) fn leaving(&self) -> bool {
        self.wire.is_hosted()
            && self
                .request
                .agent_session
                .as_ref()
                .is_some_and(|slot| slot.held() && slot.leaving())
    }

    /// Send a request and pump until its response arrives.
    pub(super) fn call(&mut self, method: &str, params: Value) -> Result<Value, CallErr> {
        let id = self.ask_agent(method, params)?;
        self.response(id, method)
    }

    /// Send a request, returning its id.
    pub(super) fn ask_agent(&mut self, method: &str, params: Value) -> Result<u64, ProviderError> {
        let id = self.id();
        let message = self.builder.request(id, method, params);
        self.send(&message)?;
        Ok(id)
    }

    /// Pump until request `id` is answered.
    pub(super) fn response(&mut self, id: u64, method: &str) -> Result<Value, CallErr> {
        let started = Instant::now();
        let handshake = self.session_id.is_none();
        loop {
            if handshake && started.elapsed() > HANDSHAKE_TIMEOUT {
                return Err(CallErr::Fatal(ProviderError::Other(format!(
                    "{} did not answer {method} within {}s",
                    self.label,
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

    /// `call` where a JSON-RPC error is a hard failure.
    pub(super) fn call_fatal(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Value, ProviderError> {
        match self.call(method, params) {
            Ok(value) => Ok(value),
            Err(CallErr::Rpc(err)) => Err(ProviderError::Api(format!(
                "{} rejected {method}: {}",
                self.label,
                truncate_chars(&err.message, ERROR_TEXT_CHARS)
            ))),
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }

    /// Wait one tick for traffic. Handles cancellation, terminal waiters and user answers.
    pub(super) fn pump(&mut self) -> Result<Option<Rpc>, ProviderError> {
        // Read before `leaving`: the app marks that it leaves before it cancels.
        let cancel = self
            .request
            .cancel
            .load(std::sync::atomic::Ordering::SeqCst);
        if self.leaving() {
            self.left = true;
            return Err(ProviderError::Cancelled);
        }
        if cancel {
            self.begin_cancel()?;
        }
        if let Some(at) = self.cancel_at
            && at.elapsed() > CANCEL_GRACE
        {
            return Err(ProviderError::Cancelled);
        }
        self.poll_waiters()?;
        match self.wire.recv(TICK) {
            None => Ok(None),
            Some(Inbox::Eof) => {
                if self.cancel_at.is_some() {
                    return Err(ProviderError::Cancelled);
                }
                Err(self.crash())
            }
            Some(Inbox::Answer { token, decision }) => {
                self.on_answer(token, decision)?;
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
        let Some(session) = self.session_id.clone() else {
            return Err(ProviderError::Cancelled);
        };
        self.cancel_at = Some(Instant::now());
        let note = self
            .builder
            .notification("session/cancel", json!({"sessionId": session}));
        let _ = self.wire.send(&note);
        let tokens: Vec<u64> = self.asks.keys().copied().collect();
        for token in tokens {
            if let Some(ask) = self.asks.remove(&token) {
                let reply = match &ask {
                    PendingAsk::Permission { rpc_id, .. } => {
                        Some((rpc_id.clone(), json!({"outcome": {"outcome": "cancelled"}})))
                    }
                    PendingAsk::Elicitation { rpc_id, .. } => {
                        Some((rpc_id.clone(), json!({"action": "cancel"})))
                    }
                    PendingAsk::HostWrite { rpc_id, .. }
                    | PendingAsk::HostRead { rpc_id, .. }
                    | PendingAsk::HostTerminal { rpc_id, .. } => {
                        let message =
                            self.builder
                                .error(rpc_id, INVALID_PARAMS, "cancelled by user");
                        let _ = self.wire.send(&message);
                        None
                    }
                };
                if let Some((rpc_id, result)) = reply {
                    let message = self.builder.result(&rpc_id, result);
                    let _ = self.wire.send(&message);
                }
            }
        }
        Ok(())
    }

    /// The session parameters, naming the other repositories of a task to an agent that takes them.
    pub(super) fn with_roots(&self, caps: &AgentCaps, mut params: Value) -> Value {
        if caps.additional_directories
            && !self.request.extra_roots.is_empty()
            && let Some(object) = params.as_object_mut()
        {
            let roots: Vec<Value> = self
                .request
                .extra_roots
                .iter()
                .map(|root| json!(root.to_string_lossy()))
                .collect();
            object.insert("additionalDirectories".to_string(), Value::Array(roots));
        }
        params
    }

    /// The session folder that holds `path`: the working directory or a task repository.
    pub(super) fn root_for(&self, path: &str) -> PathBuf {
        acp_host::root_for(&self.request.cwd, &self.request.extra_roots, path).to_path_buf()
    }
}

impl Turn<'_> {
    pub(super) fn finish(&mut self, stop: &str) -> Result<(), ProviderError> {
        // Closing right now: the next run reads the answer from the host.
        if self.leaving() {
            self.left = true;
            return Err(ProviderError::Cancelled);
        }
        if let Some(slot) = &self.request.agent_session {
            slot.set_held(false);
        }
        self.settle_children();
        self.report_usage();
        match stop {
            "cancelled" => Err(ProviderError::Cancelled),
            "refusal" => Err(ProviderError::Api(format!(
                "{} refused to continue this request",
                self.label
            ))),
            other => {
                if other == "max_tokens" || other == "max_turn_requests" {
                    let note = if other == "max_tokens" {
                        "The agent stopped: output token limit reached"
                    } else {
                        "The agent stopped: turn request limit reached"
                    };
                    self.emit(ChatEvent::Status(note.to_string()));
                }
                let text = std::mem::take(&mut self.text);
                self.emit(ChatEvent::Done { text });
                Ok(())
            }
        }
    }

    /// Tokens come from the prompt's answer alone: the context size of `usage_update` is not
    /// what a turn used. A turn with neither tokens nor a cost was not measured.
    pub(super) fn report_usage(&mut self) {
        let spent = self.spent.take();
        if spent.is_none() && !self.priced {
            return;
        }
        let tokens = spent.unwrap_or_default();
        let cost = self.turn_cost();
        self.emit(ChatEvent::Usage {
            input_tokens: tokens.input,
            output_tokens: tokens.output,
            cached_input_tokens: tokens.cached,
            cost_usd: cost,
        });
    }

    pub(super) fn poll_waiters(&mut self) -> Result<(), ProviderError> {
        if self.waiters.is_empty() {
            return Ok(());
        }
        let waiting = std::mem::take(&mut self.waiters);
        for (rpc_id, terminal) in waiting {
            match self.terminals.exit_of(&terminal) {
                Ok(Some(exit)) => {
                    self.settle_terminal(&terminal, exit.code);
                    let message = self.builder.result(
                        &rpc_id,
                        json!({"exitCode": exit.code, "signal": exit.signal}),
                    );
                    self.send(&message)?;
                }
                Ok(None) => self.waiters.push((rpc_id, terminal)),
                Err(reason) => {
                    let message = self.builder.error(&rpc_id, INVALID_PARAMS, &reason);
                    self.send(&message)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn reply(
        &mut self,
        id: &Value,
        result: Result<Value, (i64, String)>,
    ) -> Result<(), ProviderError> {
        let message = match result {
            Ok(value) => self.builder.result(id, value),
            Err((code, text)) => self.builder.error(id, code, &text),
        };
        self.send(&message)
    }

    pub(super) fn handle(&mut self, message: Rpc) -> Result<(), CallErr> {
        match message {
            Rpc::Notification { method, params } => {
                if method == "session/update" {
                    self.on_update(&params);
                }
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
