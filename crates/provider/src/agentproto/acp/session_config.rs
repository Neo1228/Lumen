use super::*;

impl Turn<'_> {
    pub(super) fn open_session(
        &mut self,
        caps: &AgentCaps,
    ) -> Result<(String, bool), ProviderError> {
        let cwd = self.request.cwd.to_string_lossy().into_owned();
        let servers = mcp_servers(self.request);
        let stored = self
            .request
            .agent_session
            .as_ref()
            .and_then(|slot| slot.id());
        if let Some(id) = stored
            && (caps.resume || caps.load_session)
        {
            let method = if caps.resume {
                "session/resume"
            } else {
                "session/load"
            };
            self.replaying = method == "session/load";
            let attempt = self.call(
                method,
                self.with_roots(
                    caps,
                    json!({"sessionId": id, "cwd": cwd, "mcpServers": servers}),
                ),
            );
            self.replaying = false;
            match attempt {
                Ok(result) => {
                    self.config = result["configOptions"].clone();
                    if self.screens {
                        self.session_info = result;
                    }
                    return Ok((id, true));
                }
                Err(CallErr::Fatal(err)) => return Err(err),
                Err(CallErr::Rpc(err)) => {
                    let note = format!(
                        "Could not resume the {} session ({}); starting a new one",
                        self.label,
                        lumen_common::visible::foreign_line(&err.message, 120)
                    );
                    self.emit(ChatEvent::Status(note));
                }
            }
        }
        if !self.request.extra_roots.is_empty() && !caps.additional_directories {
            let note = format!(
                "{} does not accept extra folders: it may ask before using the task's other repositories",
                self.label
            );
            self.emit(ChatEvent::Status(note));
        }
        let params = self.with_roots(caps, json!({"cwd": cwd, "mcpServers": servers}));
        let result = match self.call("session/new", params.clone()) {
            Ok(result) => result,
            Err(CallErr::Rpc(err)) if err.code == rpc::AUTH_REQUIRED => {
                let Some(method) = self.quirks.auth.pick(&caps.auth_methods, self.env_set) else {
                    return Err(ProviderError::Api(format!(
                        "{} needs you to sign in: {}",
                        self.label,
                        lumen_common::visible::foreign_line(&err.message, 200)
                    )));
                };
                self.call_fatal("authenticate", json!({"methodId": method}))?;
                self.call_fatal("session/new", params)?
            }
            Err(CallErr::Rpc(err)) => {
                return Err(ProviderError::Api(format!(
                    "{} rejected session/new: {}",
                    self.label,
                    lumen_common::visible::foreign_line(&err.message, ERROR_TEXT_CHARS)
                )));
            }
            Err(CallErr::Fatal(err)) => return Err(err),
        };
        let id = result
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| ProviderError::Other(format!("{} returned no sessionId", self.label)))?
            .to_string();
        report_session_models(&self.request.provider, &result);
        self.config = result["configOptions"].clone();
        self.session_info = result;
        Ok((id, false))
    }
}

/// ACP `mcpServers` entries for the servers the host configured (stdio and HTTP).
pub(super) fn mcp_servers(request: &ChatRequest) -> Vec<Value> {
    super::super::lumen_mcp::servers_for(request)
        .iter()
        .map(|server| match &server.url {
            Some(url) => json!({
                "type": "http",
                "name": server.name,
                "url": url,
                "headers": server.headers.iter()
                    .map(|(name, value)| json!({"name": name, "value": value}))
                    .collect::<Vec<_>>(),
            }),
            None => json!({
                "name": server.name,
                "command": server.command,
                "args": server.args,
                "env": server.env.iter()
                    .map(|(name, value)| json!({"name": name, "value": value}))
                    .collect::<Vec<_>>(),
            }),
        })
        .collect()
}

impl Turn<'_> {
    pub(super) fn apply_mode_and_model(&mut self, session_id: &str) -> Result<(), ProviderError> {
        if self.request.mode == HarnessMode::Plan && !self.request.side {
            self.enter_plan_mode(session_id)?;
        }
        if self.screens {
            self.keep_asking_mode(session_id)?;
        }
        let wanted = match self.request.mode {
            // A side request has no tools; the mode is only a hint then.
            HarnessMode::Plan if self.request.side => self.mode_named(&["plan"]),
            HarnessMode::Full if !self.screens => self.mode_named(&["bypass", "yolo", "full"]),
            _ => None,
        };
        if let Some(mode) = wanted
            && self.current_mode() != Some(mode.as_str())
        {
            self.soft_call(
                "session/set_mode",
                json!({"sessionId": session_id, "modeId": mode}),
            )?;
        }
        if self.request.mode != HarnessMode::Plan {
            self.leave_plan_option(session_id)?;
        }
        self.apply_permission_config(session_id)?;
        let model = self.request.model.trim();
        if !model.is_empty() && model != "default" && !self.apply_model_option(session_id, model)? {
            let current = self
                .session_info
                .pointer("/models/currentModelId")
                .and_then(Value::as_str);
            let known = self
                .session_info
                .pointer("/models/availableModels")
                .and_then(Value::as_array)
                .is_some_and(|models| {
                    models
                        .iter()
                        .any(|m| m.get("modelId").and_then(Value::as_str) == Some(model))
                });
            if known && current != Some(model) {
                self.soft_call(
                    "session/set_model",
                    json!({"sessionId": session_id, "modelId": model}),
                )?;
            }
        }
        self.apply_speed_option(session_id)?;
        Ok(())
    }

    fn current_mode(&self) -> Option<&str> {
        self.session_info
            .pointer("/modes/currentModeId")
            .and_then(Value::as_str)
    }

    /// The first session mode of the agent whose id holds one of `needles`.
    fn mode_named(&self, needles: &[&str]) -> Option<String> {
        self.session_info
            .pointer("/modes/availableModes")?
            .as_array()?
            .iter()
            .filter_map(|mode| mode.get("id")?.as_str())
            .find(|id| {
                let lower = id.to_ascii_lowercase();
                needles.iter().any(|needle| lower.contains(needle))
            })
            .map(str::to_owned)
    }

    /// Put the agent into its plan mode, a session mode or a session option. An agent without
    /// one decides by itself what it asks about, so nothing would keep it from changing files:
    /// the turn does not start, and neither does one whose agent refuses the mode.
    fn enter_plan_mode(&mut self, session_id: &str) -> Result<(), ProviderError> {
        let option = self
            .session_info
            .get("configOptions")
            .and_then(acp_quirks::mode_option)
            .and_then(|(id, values, current)| {
                let plan = values
                    .into_iter()
                    .find(|value| value.to_ascii_lowercase().contains("plan"))?;
                Some((id, plan, current))
            });
        let entered = if let Some(mode) = self.mode_named(&["plan"]) {
            self.current_mode() == Some(mode.as_str())
                || self.took(
                    "session/set_mode",
                    json!({"sessionId": session_id, "modeId": mode}),
                )?
        } else if let Some((id, plan, current)) = option {
            current.as_deref() == Some(plan.as_str())
                || self.took(
                    "session/set_config_option",
                    json!({"sessionId": session_id, "configId": id, "value": plan}),
                )?
        } else {
            false
        };
        if entered {
            Ok(())
        } else {
            Err(ProviderError::NoPlanMode(self.label.clone()))
        }
    }

    /// Take an agent whose plan mode is a session option out of it again, to the first value that
    /// neither plans nor stops asking.
    fn leave_plan_option(&mut self, session_id: &str) -> Result<(), ProviderError> {
        let Some((id, values, Some(current))) = self
            .session_info
            .get("configOptions")
            .and_then(acp_quirks::mode_option)
        else {
            return Ok(());
        };
        let holds = |value: &str, words: &[&str]| {
            let lower = value.to_ascii_lowercase();
            words.iter().any(|word| lower.contains(word))
        };
        if !holds(&current, &["plan"]) {
            return Ok(());
        }
        let free = ["plan", "bypass", "yolo", "full", "auto", "high"];
        let Some(value) = values.into_iter().find(|value| !holds(value, &free)) else {
            return Ok(());
        };
        self.took(
            "session/set_config_option",
            json!({"sessionId": session_id, "configId": id, "value": value}),
        )
        .map(drop)
    }

    /// Whether the agent accepted `method`.
    fn took(&mut self, method: &str, params: Value) -> Result<bool, ProviderError> {
        match self.call(method, params) {
            Ok(_) => Ok(true),
            Err(CallErr::Rpc(_)) => Ok(false),
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }

    /// The agent changed its own mode: take it back to one that asks.
    pub(super) fn hold_asking_mode(&mut self, mode: &str) {
        if !self.screens {
            return;
        }
        let mut session = self.session_info.clone();
        if let Some(current) = session.pointer_mut("/modes/currentModeId") {
            *current = json!(mode);
        }
        let Some(wanted) = asking_mode(&session) else {
            return;
        };
        let (Some(session_id), Some(wanted)) = (self.session_id.clone(), wanted) else {
            self.emit(ChatEvent::Status(format!(
                "{} is in a mode that does not ask: its own calls cannot be screened",
                self.label
            )));
            return;
        };
        if let Err(err) = self.ask_agent(
            "session/set_mode",
            json!({"sessionId": session_id, "modeId": wanted}),
        ) {
            self.emit(ChatEvent::Status(format!(
                "Could not return {} to a mode that asks: {err}",
                self.label
            )));
        }
    }

    /// Leave a mode that approves calls by itself, so the gate hooks see them.
    pub(super) fn keep_asking_mode(&mut self, session_id: &str) -> Result<(), ProviderError> {
        let Some(wanted) = asking_mode(&self.session_info) else {
            return Ok(());
        };
        let switched = match &wanted {
            Some(mode) => match self.call(
                "session/set_mode",
                json!({"sessionId": session_id, "modeId": mode}),
            ) {
                Ok(_) => true,
                Err(CallErr::Rpc(_)) => false,
                Err(CallErr::Fatal(err)) => return Err(err),
            },
            None => false,
        };
        if !switched {
            let note = format!(
                "{} stays in a mode that does not ask: its own calls cannot be screened",
                self.label
            );
            self.emit(ChatEvent::Status(note));
        }
        Ok(())
    }

    /// Agents that keep their permission level in a session option (`category: mode`): set it
    /// from the turn's mode and read the reply back, since a refused write leaves the agent on
    /// its own default.
    pub(super) fn apply_permission_config(
        &mut self,
        session_id: &str,
    ) -> Result<(), ProviderError> {
        let Some(config) = self.quirks.permission else {
            return Ok(());
        };
        let wanted = match self.request.mode {
            HarnessMode::Plan => return Ok(()),
            HarnessMode::Build | HarnessMode::AcceptEdits => Some(config.ask),
            HarnessMode::Full if self.screens => Some(config.ask),
            HarnessMode::Full => config.full,
        };
        let Some(wanted) = wanted else {
            return Ok(());
        };
        let Some(options) = self.session_info.get("configOptions") else {
            return Ok(());
        };
        let Some((id, values, current)) = acp_quirks::mode_option(options) else {
            return Ok(());
        };
        if current.as_deref() == Some(wanted) {
            return Ok(());
        }
        if !values.iter().any(|value| value == wanted) {
            let note = format!(
                "{} does not offer the {wanted} permission level",
                self.label
            );
            self.emit(ChatEvent::Status(note));
            return Ok(());
        }
        match self.call(
            "session/set_config_option",
            json!({"sessionId": session_id, "configId": id, "value": wanted}),
        ) {
            Ok(reply) => {
                let confirmed =
                    acp_quirks::mode_option(reply.get("configOptions").unwrap_or(&Value::Null))
                        .and_then(|(_, _, current)| current);
                if confirmed.as_deref() != Some(wanted) {
                    let note = format!(
                        "{} did not confirm the {wanted} permission level",
                        self.label
                    );
                    self.emit(ChatEvent::Status(note));
                }
                Ok(())
            }
            Err(CallErr::Rpc(err)) => {
                let note = format!(
                    "{} refused the {wanted} permission level: {}",
                    self.label,
                    lumen_common::visible::foreign_line(&err.message, 120)
                );
                self.emit(ChatEvent::Status(note));
                Ok(())
            }
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }

    /// A call whose JSON-RPC error is ignored (optional tuning).
    pub(super) fn soft_call(&mut self, method: &str, params: Value) -> Result<(), ProviderError> {
        match self.call(method, params) {
            Ok(_) | Err(CallErr::Rpc(_)) => Ok(()),
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }

    pub(super) fn build_prompt_blocks(&self, caps: &AgentCaps, resumed: bool) -> Vec<Value> {
        let text = if resumed {
            self.request
                .messages
                .iter()
                .rev()
                .find(|m| m.role == crate::types::Role::User)
                .map(|m| m.content.clone())
                .unwrap_or_default()
        } else {
            crate::config::slash_command(&self.request.messages).map_or_else(
                || build_prompt(&self.request.system, &self.request.messages, PROMPT_HISTORY),
                str::to_owned,
            )
        };
        let mut blocks = vec![json!({"type": "text", "text": text})];
        if caps.image
            && let Some(last) = self
                .request
                .messages
                .iter()
                .rev()
                .find(|m| m.role == crate::types::Role::User)
        {
            for image in &last.images {
                blocks.push(json!({
                    "type": "image",
                    "data": image.data,
                    "mimeType": image.media_type,
                }));
            }
        }
        blocks
    }

    /// What this turn cost: the session's cumulative cost minus what earlier turns already
    /// accounted for. A fresh session starts from zero. A resumed one whose earlier cost was
    /// never recorded charges nothing this turn rather than the whole session again.
    pub(super) fn turn_cost(&mut self) -> f64 {
        let Some(total) = self.cost else {
            return 0.0;
        };
        let slot = self.request.agent_session.as_ref();
        let base = if self.resumed {
            slot.and_then(|slot| slot.cost())
        } else {
            Some(0.0)
        };
        if let Some(slot) = slot {
            slot.set_cost(Some(total));
        }
        base.map_or(0.0, |base| (total - base).max(0.0))
    }
}
