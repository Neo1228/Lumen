use super::*;

impl Turn<'_> {
    pub(super) fn on_request(
        &mut self,
        id: &Value,
        method: &str,
        params: &Value,
    ) -> Result<(), ProviderError> {
        let scoped = self.child_request(method, params);
        let params = scoped.as_ref().unwrap_or(params);
        if self.cancel_at.is_some() {
            match method {
                "session/request_permission" => {
                    return self.reply(id, Ok(json!({"outcome": {"outcome": "cancelled"}})));
                }
                "elicitation/create" | "session/elicitation" => {
                    return self.reply(id, Ok(json!({"action": "cancel"})));
                }
                "fs/write_text_file" | "terminal/create" => {
                    return self.host_error(id, "cancelled by user");
                }
                _ => {}
            }
        }
        match method {
            "session/request_permission" => self.permission(id, params),
            "fs/read_text_file" => self.fs_read(id, params),
            "fs/write_text_file" => self.fs_write(id, params),
            "terminal/create" => self.terminal_create(id, params),
            "terminal/output" | "terminal/wait_for_exit" | "terminal/kill" | "terminal/release" => {
                self.terminal_op(id, method, params)
            }
            "elicitation/create" | "session/elicitation" => self.elicitation(id, params),
            other => self.reply(
                id,
                Err((METHOD_NOT_FOUND, format!("method not supported: {other}"))),
            ),
        }
    }

    pub(super) fn token(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }

    pub(super) fn permission(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let call = params.get("toolCall").cloned().unwrap_or(Value::Null);
        let call_id = call
            .get("toolCallId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        self.asked_calls.insert(call_id.to_string());
        let note = self.tools.get(call_id).cloned();
        let kind = call
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| note.as_ref().map(|n| n.kind.clone()))
            .unwrap_or_else(|| "other".to_string());
        let title = call
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| note.as_ref().map(|n| n.detail.clone()))
            .unwrap_or_default();
        let name = note
            .as_ref()
            .map(|n| n.name.clone())
            .unwrap_or_else(|| tool_name(&kind, call.get("name").and_then(Value::as_str)));
        let raw = call
            .get("rawInput")
            .filter(|input| !input.is_null())
            .cloned()
            .or_else(|| note.as_ref().map(|n| n.input.clone()))
            .unwrap_or_default();
        let mut files = call_files(&call);
        for file in note.iter().flat_map(|n| &n.files) {
            if !files.contains(file) {
                files.push(file.clone());
            }
        }
        // Path rules see nothing of a change that names no file.
        let unnamed = files.is_empty();
        // A call that runs a command is screened as one, whatever the agent names it.
        let name = if (kind == "execute" || call.pointer("/rawInput/command").is_some())
            && lumen_common::admin_policy::current().restricts_tools()
        {
            "run_command".to_string()
        } else {
            name
        };
        let options: Vec<(String, String)> = params
            .get("options")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|option| {
                        Some((
                            option.get("optionId")?.as_str()?.to_string(),
                            option.get("kind")?.as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let always_label = params
            .get("options")
            .and_then(Value::as_array)
            .and_then(|list| {
                list.iter()
                    .find(|o| o.get("kind").and_then(Value::as_str) == Some("allow_always"))
            })
            .and_then(|o| o.get("name").and_then(Value::as_str))
            .map(str::to_string);
        let plan_text = (kind == "switch_mode")
            .then(|| {
                call.pointer("/rawInput/plan")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .flatten();
        let preview = call
            .get("content")
            .and_then(Value::as_array)
            .and_then(|items| self.diff_preview(items));
        // The title may only describe the call; the user approves the command itself.
        let command = call.pointer("/rawInput/command").and_then(Value::as_str);
        let subject = match kind.as_str() {
            "execute" => command.map(|command| command.trim().to_string()),
            "edit" => [
                "/locations/0/path",
                "/content/0/path",
                "/rawInput/path",
                "/rawInput/file_path",
            ]
            .iter()
            .find_map(|at| call.pointer(at).and_then(Value::as_str))
            .and_then(|path| acp_host::resolve_in_root(&self.root_for(path), path).ok())
            .map(|full| full.to_string_lossy().into_owned()),
            _ => None,
        };
        let detail = if let Some(command) = command.filter(|command| !title.contains(command)) {
            // Whole: the card pages a long command, and nothing is allowed unread.
            command.to_string()
        } else if title.is_empty() {
            call.get("rawInput")
                .map(Value::to_string)
                .unwrap_or_default()
        } else {
            title
        };
        let line = raw_command(&raw);
        let gated = gate_name(&kind, line.as_deref(), &name);
        let root = self.gate_root(files.first());
        let external = ExternalCall::new(&root, gated, &files, line.as_deref(), &detail, raw)
            .subagent(note.as_ref().is_some_and(|n| !n.parent.is_empty()));
        let required = match self
            .pipeline
            .admit(&external.call(&self.request.provider, &root))
        {
            Verdict::Allow => None,
            Verdict::Ask(reason) => Some(reason),
            Verdict::Deny(reason) => {
                return self.refuse(id, call_id, &name, &detail, &options, &reason);
            }
        };
        // A person decides what the rules could not check, as for Codex.
        let required = required.or_else(|| {
            (self.gated && unnamed && matches!(kind.as_str(), "edit" | "delete" | "move")).then(
                || {
                    format!(
                        "{} did not say which files this changes, so the gate hooks could not \
                         check them.",
                        self.label
                    )
                },
            )
        });
        let hook = self.request.approval.clone();
        // Full access asks only so that the call is screened.
        let unattended =
            self.screens && self.request.mode == HarnessMode::Full && plan_text.is_none();
        match decide(
            self.request.mode,
            required.is_some(),
            unattended,
            hook.is_some(),
        ) {
            Decision::Ask => {}
            Decision::Run => {
                if hook.is_some() {
                    self.granted.push((kind, subject));
                } else {
                    self.allowed_kinds.insert(kind);
                }
                let choice = pick(&options, &["allow_once", "allow_always"]);
                return self.reply(id, Ok(outcome(choice)));
            }
            Decision::Refuse => {
                if let Some(reason) = required {
                    return self.refuse(id, call_id, &name, &detail, &options, &reason);
                }
                let choice = pick(&options, &["reject_once", "reject_always"]);
                return self.reply(id, Ok(outcome(choice)));
            }
        }
        let Some(hook) = hook else {
            return Ok(());
        };
        let mut context = ApprovalContext::default();
        if let Some(reason) = required {
            context.explicit = true;
            context.reason = Some(reason);
        }
        let request = ApprovalRequest {
            tool: name,
            detail,
            preview,
            kind: match &plan_text {
                Some(markdown) => ApprovalKind::PlanReview {
                    markdown: markdown.clone(),
                },
                None => ApprovalKind::Tool,
            },
            always_label,
            context,
        };
        let token = self.token();
        self.asks.insert(
            token,
            PendingAsk::Permission {
                rpc_id: id.clone(),
                options,
                kind,
                subject,
                plan: plan_text.is_some(),
            },
        );
        self.wire
            .ask(token, &gate::already_screened(&hook), request);
        Ok(())
    }

    /// Refuse a permission request. The protocol has no field for why, so the card says it.
    pub(super) fn refuse(
        &mut self,
        id: &Value,
        call_id: &str,
        name: &str,
        detail: &str,
        options: &[(String, String)],
        reason: &str,
    ) -> Result<(), ProviderError> {
        self.emit(ChatEvent::Tool(ToolActivity {
            id: call_id.to_string(),
            parent: String::new(),
            name: name.to_string(),
            detail: truncate_chars(detail, DETAIL_TEXT_CHARS),
            status: ToolStatus::Denied,
            result: truncate_chars(reason, RESULT_CHARS),
        }));
        let choice = pick(options, &["reject_once", "reject_always"]);
        self.reply(id, Ok(outcome(choice)))
    }

    pub(super) fn diff_preview(&self, items: &[Value]) -> Option<crate::types::ApprovalPreview> {
        let mut parts = Vec::new();
        for item in items {
            if item.get("type").and_then(Value::as_str) != Some("diff") {
                continue;
            }
            let path = item.get("path").and_then(Value::as_str)?;
            let new = item.get("newText").and_then(Value::as_str)?;
            let old = item.get("oldText").and_then(Value::as_str);
            let rel = acp_host::resolve_in_root(&self.root_for(path), path)
                .map_or_else(|_| path.to_string(), |full| self.rel_path(&full));
            parts.push(crate::native::text_diff_preview(&rel, old, Some(new)));
        }
        let files = numbered(parts.iter());
        if files.is_empty() {
            return None;
        }
        // A part that was cut makes the whole preview cut: the card must not take it for all.
        let truncated = parts.iter().any(|part| part.truncated);
        let full = if truncated {
            crate::types::FullDiff::new(move || {
                let whole: Option<Vec<_>> = parts
                    .iter()
                    .map(crate::types::ApprovalPreview::complete)
                    .collect();
                Some(crate::types::ApprovalPreview {
                    files: numbered(whole?.into_iter()),
                    ..Default::default()
                })
            })
        } else {
            Default::default()
        };
        Some(crate::types::ApprovalPreview {
            files,
            truncated,
            full,
        })
    }

    pub(super) fn on_answer(
        &mut self,
        token: u64,
        decision: ApprovalDecision,
    ) -> Result<(), ProviderError> {
        // A card dismissed because the app closes answers nothing: the agent keeps waiting.
        if self.leaving() {
            return Ok(());
        }
        let Some(ask) = self.asks.remove(&token) else {
            return Ok(());
        };
        match ask {
            PendingAsk::Permission {
                rpc_id,
                options,
                kind,
                subject,
                plan,
            } => {
                // The agent must not remember a choice the gates have to see again.
                let decision = match decision {
                    ApprovalDecision::ApproveAlways if self.screens => ApprovalDecision::Approve,
                    other => other,
                };
                let choice = match &decision {
                    ApprovalDecision::ApproveAlways => {
                        pick(&options, &["allow_always", "allow_once"])
                    }
                    // The protocol cannot allow part of a call.
                    ApprovalDecision::ApproveHunks(_) => {
                        pick(&options, &["reject_once", "reject_always"])
                    }
                    d if d.is_approved() => pick(&options, &["allow_once", "allow_always"]),
                    _ => pick(&options, &["reject_once", "reject_always"]),
                };
                if choice.is_some() {
                    match decision {
                        ApprovalDecision::ApproveAlways => {
                            self.allowed_kinds.insert(kind);
                        }
                        ApprovalDecision::Approve => self.granted.push((kind, subject)),
                        _ => {}
                    }
                }
                if plan {
                    self.emit(ChatEvent::Tool(ask::plan_receipt(
                        decision.is_approved(),
                        decision.feedback(),
                    )));
                }
                self.reply(&rpc_id, Ok(outcome(choice)))
            }
            PendingAsk::Elicitation {
                rpc_id,
                schema,
                questions,
            } => {
                if let ApprovalDecision::Answers(answers) = &decision {
                    self.emit(ChatEvent::Tool(ask::receipt(&questions, answers)));
                }
                let result = match &decision {
                    ApprovalDecision::Answers(answers) => json!({
                        "action": "accept",
                        "content": ask::elicitation_content(&schema, &questions, answers),
                    }),
                    ApprovalDecision::DenyWith(_) | ApprovalDecision::Deny => {
                        json!({"action": "decline"})
                    }
                    _ => json!({"action": "cancel"}),
                };
                self.reply(&rpc_id, Ok(result))
            }
            PendingAsk::HostWrite {
                rpc_id,
                path,
                before,
                content,
                preview,
            } => {
                let content = match &decision {
                    ApprovalDecision::ApproveHunks(ids) => crate::native::apply_selected_hunks(
                        before.as_deref().and_then(decoded).as_deref(),
                        &preview,
                        ids,
                        &content,
                    )
                    .ok(),
                    d if d.is_approved() => Some(content),
                    _ => None,
                };
                if let Some(content) = content {
                    if matches!(decision, ApprovalDecision::ApproveAlways) {
                        self.allowed_kinds.insert("edit".to_string());
                    }
                    self.do_write(&rpc_id, &path, before, &content)
                } else {
                    self.reply(
                        &rpc_id,
                        Err((INVALID_PARAMS, "write denied by the user".to_string())),
                    )
                }
            }
            PendingAsk::HostRead {
                rpc_id,
                path,
                line,
                limit,
            } => {
                if decision.is_approved() {
                    self.do_read(&rpc_id, &path, line, limit)
                } else {
                    self.reply(
                        &rpc_id,
                        Err((INVALID_PARAMS, "read denied by the user".to_string())),
                    )
                }
            }
            PendingAsk::HostTerminal { rpc_id, params } => {
                if decision.is_approved() {
                    if matches!(decision, ApprovalDecision::ApproveAlways) {
                        self.allowed_kinds.insert("execute".to_string());
                    }
                    self.do_terminal(&rpc_id, &params)
                } else {
                    self.reply(
                        &rpc_id,
                        Err((INVALID_PARAMS, "command denied by the user".to_string())),
                    )
                }
            }
        }
    }

    pub(super) fn elicitation(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let message = params
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let schema = params
            .get("requestedSchema")
            .cloned()
            .unwrap_or(Value::Null);
        let questions = ask::questions_from_elicitation(message, &schema);
        let mode_ok = params
            .get("mode")
            .and_then(Value::as_str)
            .is_none_or(|m| m == "form");
        let Some(hook) = self.request.approval.clone() else {
            return self.reply(id, Ok(json!({"action": "cancel"})));
        };
        if questions.is_empty() || !mode_ok {
            return self.reply(id, Ok(json!({"action": "decline"})));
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
}
