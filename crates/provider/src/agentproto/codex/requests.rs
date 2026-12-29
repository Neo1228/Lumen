use super::*;

impl Turn<'_> {
    pub(super) fn reply(&mut self, id: &Value, result: Value) -> Result<(), ProviderError> {
        let message = self.builder.result(id, result);
        self.send(&message)
    }

    pub(super) fn token(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }

    /// Ask the pipeline about a call Codex wants to make.
    pub(super) fn admit(&self, call: &ExternalCall, root: &Path) -> Verdict {
        self.pipeline
            .admit(&call.call(&self.request.provider, root))
    }

    /// Full access asks only for the gates' sake: what they let through runs.
    pub(super) fn unattended(&self) -> bool {
        self.screens && self.request.mode == HarnessMode::Full
    }

    /// Say why a gate or the administrator refused a call; the approval reply has no field for it.
    pub(super) fn refused(&mut self, what: &str, detail: &str, reason: &str) {
        self.emit(ChatEvent::Status(truncate_chars(reason, DETAIL_TEXT_CHARS)));
        let note = format!(
            "The {what} ({}) was refused: {reason}",
            truncate_chars(detail, 160)
        );
        self.steer(&note);
    }

    pub(super) fn on_request(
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
    pub(super) fn mcp_approval(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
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

    pub(super) fn on_answer(
        &mut self,
        token: u64,
        decision: &ApprovalDecision,
    ) -> Result<(), ProviderError> {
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
