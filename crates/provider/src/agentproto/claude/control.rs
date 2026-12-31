use super::*;

impl Turn<'_> {
    pub(super) fn on_control_request(&mut self, value: &Value) -> Result<(), ProviderError> {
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
                json!({"behavior": "deny", "message": NO_APPROVER})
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
    pub(super) fn mark_session(&mut self, id: &str) {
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
    pub(super) fn remember_grants(&mut self, suggestions: &[Value]) {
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
    pub(super) fn accept_grants(&self) {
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
            if rules.is_empty() {
                continue;
            }
            let now = lumen_common::guarded::Content::of(path);
            if only_grants(before.as_deref(), now.bytes.as_deref(), &rules) {
                lumen_common::guarded::accept(path, &now);
            }
        }
    }

    /// The pre-tool gates on one call of the CLI: the reason the user has to approve it, or the
    /// denial.
    pub(super) fn screen(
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
    pub(super) fn call_paths(&self, input: &Value) -> (PathBuf, Vec<String>) {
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
    pub(super) fn on_hook(&mut self, request_id: Value, body: &Value) -> Result<(), ProviderError> {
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
    pub(super) fn on_elicitation(
        &mut self,
        request_id: Value,
        body: &Value,
    ) -> Result<(), ProviderError> {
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

    pub(super) fn on_answer(
        &mut self,
        token: u64,
        decision: ApprovalDecision,
    ) -> Result<(), ProviderError> {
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
pub(super) fn settings_text(path: &Path) -> Option<String> {
    decoded(&std::fs::read(path).ok()?)
}

fn decoded(bytes: &[u8]) -> Option<String> {
    let (text, _) = lumen_common::text_encoding::decode(bytes).ok()?;
    Some(text)
}

/// Whether the settings `now` are `before` plus the allow `rules` and nothing else.
pub(super) fn only_grants(before: Option<&str>, now: Option<&[u8]>, rules: &[String]) -> bool {
    let parse = |text: &str| serde_json::from_str::<Value>(text).ok();
    let now = now.and_then(decoded).and_then(|text| parse(&text));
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
pub(super) fn tool_use_id(body: &Value) -> Option<&str> {
    body.get("tool_use_id").and_then(Value::as_str)
}

pub(super) const ACCEPT_LABEL: &str = "Accept";

pub(super) const DECLINE_LABEL: &str = "Decline";

/// A yes/no question for an MCP server's request that has no fields.
pub(super) fn confirm_question(asker: &str, message: &str, hint: &str) -> AgentQuestion {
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
pub(super) fn tool_payload(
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

pub(super) fn tool_detail(tool: &str, input: &Value, description: Option<&str>) -> String {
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
pub(super) fn approval_context(body: &Value) -> ApprovalContext {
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

pub(super) fn tool_label(tool: &str, input: &Value) -> String {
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
