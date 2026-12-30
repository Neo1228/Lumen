//! Updates of ACP v1 that the client opts into: child sessions (`subagents`), identified plans
//! (`plan`), notices and context compaction (`session.notices`, `session.compaction`).

use std::time::Duration;

use super::*;

/// A child that says it is working is waited for this long after the agent's last message.
const CHILD_QUIET: Duration = Duration::from_secs(600);

/// One child session.
pub(super) struct Child {
    /// Id of the card row the child's work is listed under.
    row: String,
    /// Row of the parent session; empty for a child of the main one.
    parent: String,
    title: String,
    cwd: Option<String>,
    /// The agent's last report says it works or waits for the user.
    running: bool,
    /// The row has no final status yet.
    open: bool,
}

/// One compaction as patched so far.
#[derive(Default)]
pub(super) struct Compaction {
    status: String,
    summary: String,
    error: String,
}

fn text_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn blocks_text(content: &Value) -> String {
    match content {
        Value::Array(blocks) => blocks.iter().filter_map(content_text).collect(),
        block => content_text(block).unwrap_or_default(),
    }
}

/// `call` with its id made unique across sessions, listed under `row`.
fn scope_call(call: &mut Value, session: &str, row: &str) {
    let Some(object) = call.as_object_mut() else {
        return;
    };
    if let Some(id) = object.get("toolCallId").and_then(Value::as_str) {
        let id = format!("{session}/{id}");
        object.insert("toolCallId".to_string(), Value::String(id));
    }
    object.insert(
        "_meta".to_string(),
        json!({"claudeCode": {"parentToolUseId": row}}),
    );
}

impl Turn<'_> {
    /// The announced child session a message belongs to.
    pub(super) fn child_of(&self, params: &Value) -> Option<String> {
        let session = params.get("sessionId").and_then(Value::as_str)?;
        self.children
            .contains_key(session)
            .then(|| session.to_string())
    }

    /// `subagent_update` on session `outer`: announce a child or patch it.
    pub(super) fn child_update(&mut self, outer: Option<&Value>, update: &Value) {
        let Some(session) = update.get("sessionId").and_then(Value::as_str) else {
            return;
        };
        let known = self.children.contains_key(session);
        if Some(session) == self.session_id.as_deref()
            || (!known && self.children.len() >= MAX_TRACKED_TOOLS)
        {
            return;
        }
        let parent = outer
            .and_then(Value::as_str)
            .and_then(|id| self.children.get(id))
            .map(|child| child.row.clone())
            .unwrap_or_default();
        let child = self
            .children
            .entry(session.to_string())
            .or_insert_with(|| Child {
                row: format!("session/{session}"),
                parent,
                title: String::new(),
                cwd: None,
                running: false,
                open: true,
            });
        for key in ["title", "description"] {
            if let Some(text) = update.get(key).and_then(Value::as_str)
                && (key == "title" || child.title.is_empty())
            {
                child.title = truncate_chars(text, 160);
            }
        }
        if let Some(cwd) = update.get("cwd") {
            child.cwd = cwd.as_str().map(str::to_string);
        }
        let mut status = if child.open {
            ToolStatus::Running
        } else {
            ToolStatus::Done
        };
        let mut result = String::new();
        if let Some(state) = update.get("state") {
            let name = state.get("state").and_then(Value::as_str);
            child.running = matches!(name, Some("running" | "requires_action"));
            match name {
                Some("running" | "requires_action") => {
                    child.open = true;
                    status = ToolStatus::Running;
                }
                Some("idle") => {
                    child.open = false;
                    let stop = state.get("stopReason").and_then(Value::as_str);
                    status = match stop {
                        Some("error" | "cancelled" | "refusal") => ToolStatus::Error,
                        _ => ToolStatus::Done,
                    };
                    result = state
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .or(stop)
                        .unwrap_or_default()
                        .to_string();
                }
                _ => {
                    child.open = false;
                    status = ToolStatus::Done;
                    result = "Activity unknown".to_string();
                }
            }
        }
        let row = ToolActivity {
            id: child.row.clone(),
            parent: child.parent.clone(),
            name: "Agent".to_string(),
            detail: if child.title.is_empty() {
                "Subagent".to_string()
            } else {
                child.title.clone()
            },
            status,
            result: truncate_chars(&result, RESULT_CHARS),
        };
        if !self.replaying {
            self.emit(ChatEvent::Tool(row));
        }
    }

    /// An update a child session sent: what the shared handling should see of it, if anything. A
    /// child's plan, mode, commands and usage must not replace the main agent's.
    pub(super) fn child_session_update(
        &mut self,
        session: &str,
        kind: &str,
        update: &Value,
    ) -> Option<Value> {
        let row = self.children.get(session)?.row.clone();
        match kind {
            "tool_call" | "tool_call_update" | "agent_message_chunk" => {
                let mut update = update.clone();
                scope_call(&mut update, session, &row);
                Some(update)
            }
            "notice" => Some(update.clone()),
            "session_message" | "session_message_chunk" => {
                if let Some(content) = update.get("content") {
                    let text = blocks_text(content);
                    let message = text_of(update, "messageId");
                    if kind == "session_message" {
                        // The whole message again: it replaces what was streamed.
                        self.said.remove(&row);
                    }
                    if !text.is_empty() {
                        self.subagent_said(&row, &message, &text);
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// A message the main session received from a child, listed under the child.
    pub(super) fn child_report(&mut self, kind: &str, update: &Value) {
        let message = text_of(update, "messageId");
        if let Some(sender) = update.get("senderSessionId").and_then(Value::as_str)
            && let Some(child) = self.children.get(sender)
            && self.reports.len() < MAX_TRACKED_TOOLS
        {
            self.reports.insert(message.clone(), child.row.clone());
        }
        let Some(row) = self.reports.get(&message).cloned() else {
            return;
        };
        let Some(content) = update.get("content") else {
            return;
        };
        if kind == "session_message" {
            self.said.remove(&row);
        }
        let text = blocks_text(content);
        if !text.is_empty() {
            self.subagent_said(&row, &message, &text);
        }
    }

    /// A request for a child, naming its call as its updates do and its directory.
    pub(super) fn child_request(&self, method: &str, params: &Value) -> Option<Value> {
        let session = self.child_of(params)?;
        let child = self.children.get(&session)?;
        let mut params = params.clone();
        if method == "session/request_permission"
            && let Some(call) = params.get_mut("toolCall")
        {
            scope_call(call, &session, &child.row);
        }
        if method == "terminal/create"
            && params.get("cwd").is_none_or(Value::is_null)
            && let Some(cwd) = &child.cwd
            && let Some(object) = params.as_object_mut()
        {
            object.insert("cwd".to_string(), Value::String(cwd.clone()));
        }
        Some(params)
    }

    /// A child may outlive the parent's answer. Ending the turn ends the agent, so wait while
    /// one reports work.
    pub(super) fn await_children(&mut self) -> Result<(), ProviderError> {
        let mut heard = Instant::now();
        while self.cancel_at.is_none()
            && self.children.values().any(|child| child.running)
            && heard.elapsed() < CHILD_QUIET
        {
            if let Some(message) = self.pump()? {
                heard = Instant::now();
                match self.handle(message) {
                    Ok(()) => {}
                    Err(CallErr::Fatal(err)) => return Err(err),
                    Err(CallErr::Rpc(err)) => {
                        return Err(ProviderError::Api(truncate_chars(
                            &err.message,
                            ERROR_TEXT_CHARS,
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    /// The turn is over: no row of a child stays running.
    pub(super) fn settle_children(&mut self) {
        let rows: Vec<ToolActivity> = self
            .children
            .values_mut()
            .filter(|child| child.open)
            .map(|child| {
                // One still reporting work has not been seen to finish.
                let result = if child.running {
                    "Activity unknown"
                } else {
                    ""
                };
                child.open = false;
                child.running = false;
                ToolActivity {
                    id: child.row.clone(),
                    parent: child.parent.clone(),
                    name: "Agent".to_string(),
                    detail: child.title.clone(),
                    status: ToolStatus::Done,
                    result: result.to_string(),
                }
            })
            .collect();
        for row in rows {
            self.emit(ChatEvent::Tool(row));
        }
    }

    pub(super) fn notice(&mut self, update: &Value) {
        let title = text_of(update, "title");
        if title.is_empty() {
            return;
        }
        let description = text_of(update, "description");
        let text = if description.is_empty() {
            title
        } else {
            format!("{title}: {description}")
        };
        self.emit(ChatEvent::Status(truncate_chars(&text, 320)));
    }

    pub(super) fn plan_update(&mut self, update: &Value) {
        let Some(plan) = update.get("plan") else {
            return;
        };
        let Some(id) = plan.get("planId").and_then(Value::as_str) else {
            return;
        };
        let id = format!("plan/{id}");
        match plan.get("type").and_then(Value::as_str) {
            Some("items") => {
                if let Some(entries) = plan.get("entries").and_then(Value::as_array) {
                    self.checklist(id, entries);
                }
            }
            Some("markdown") => {
                self.plan_row(id, ToolStatus::Done, &text_of(plan, "content"));
            }
            _ => {}
        }
    }

    pub(super) fn plan_removed(&mut self, update: &Value) {
        if let Some(id) = update.get("planId").and_then(Value::as_str) {
            let id = format!("plan/{id}");
            self.plan_row(id, ToolStatus::Done, "Plan removed");
        }
    }

    pub(super) fn compaction(&mut self, update: &Value) {
        self.patch_compaction(update, |compaction| {
            compaction.status = text_of(update, "status");
            // Omitted keeps the value, `null` clears it.
            if let Some(summary) = update.get("summary") {
                compaction.summary = truncate_chars(&blocks_text(summary), RESULT_CHARS);
            }
            if update.get("error").is_some() {
                compaction.error = text_of(update, "error");
            }
        });
    }

    pub(super) fn compaction_chunk(&mut self, update: &Value) {
        self.patch_compaction(update, |compaction| {
            if compaction.summary.len() < RESULT_CHARS
                && let Some(content) = update.get("content")
            {
                compaction.summary.push_str(&blocks_text(content));
            }
        });
    }

    fn patch_compaction(&mut self, update: &Value, patch: impl FnOnce(&mut Compaction)) {
        let Some(id) = update.get("compactionId").and_then(Value::as_str) else {
            return;
        };
        if self.compactions.len() >= MAX_TRACKED_TOOLS && !self.compactions.contains_key(id) {
            return;
        }
        let compaction = self.compactions.entry(id.to_string()).or_default();
        patch(compaction);
        let status = match compaction.status.as_str() {
            "completed" => ToolStatus::Done,
            "failed" | "cancelled" => ToolStatus::Error,
            _ => ToolStatus::Running,
        };
        let result = [&compaction.error, &compaction.summary, &compaction.status]
            .into_iter()
            .find(|text| !text.is_empty())
            .map(|text| truncate_chars(text, RESULT_CHARS))
            .unwrap_or_default();
        self.emit(ChatEvent::Tool(ToolActivity {
            id: format!("compaction/{id}"),
            parent: String::new(),
            name: "compaction".to_string(),
            detail: "Context compaction".to_string(),
            status,
            result,
        }));
    }
}
