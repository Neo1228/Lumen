//! Codex runs a subagent as a thread of its own on the same connection. Its calls and words are
//! listed under the call that spawned it, none of it is part of the main reply, and its turn
//! ending does not end the main turn.

use std::collections::HashMap;

use serde_json::{Value, json};

use lumen_common::ToolStatus;

use super::{MAX_TRACKED_ITEMS, Turn, item_str};
use crate::config::truncate_chars;
use crate::types::{ChatEvent, ProviderError, ToolActivity};

/// Longest task line a subagent's row shows.
const TASK_CHARS: usize = 160;
/// Longest report kept on a subagent's row.
const REPORT_CHARS: usize = 2_000;

/// The subagent threads of one turn.
#[derive(Default)]
pub(super) struct Threads {
    children: HashMap<String, Child>,
    /// Spawn calls that have not named their thread yet, oldest first.
    unclaimed: Vec<String>,
    /// What each spawn call was asked to do.
    tasks: HashMap<String, String>,
}

#[derive(Default)]
struct Child {
    call: String,
    turn: Option<String>,
    report: String,
    capped: bool,
    ended: Option<ToolStatus>,
    said: usize,
}

impl Threads {
    /// The status a spawn call's row shows: it runs as long as one of its threads does.
    fn status_of(&self, call: &str) -> ToolStatus {
        let mut status = ToolStatus::Done;
        let mut found = false;
        for child in self.children.values().filter(|child| child.call == call) {
            found = true;
            match child.ended {
                None => return ToolStatus::Running,
                Some(ToolStatus::Error) => status = ToolStatus::Error,
                Some(_) => {}
            }
        }
        if found { status } else { ToolStatus::Running }
    }

    fn report_of(&self, call: &str) -> String {
        self.children
            .values()
            .find(|child| child.call == call && !child.report.is_empty())
            .map_or_else(String::new, |child| child.report.clone())
    }
}

impl Turn<'_> {
    /// The thread a notification belongs to, when it is a subagent's.
    pub(super) fn child_thread(&self, params: &Value) -> Option<String> {
        let thread = params.get("threadId").and_then(Value::as_str)?;
        let main = self.thread_id.as_deref()?;
        (thread != main).then(|| thread.to_string())
    }

    fn spawn_row(&mut self, call: &str, status: ToolStatus) {
        let detail = self.threads.tasks.get(call).cloned().unwrap_or_default();
        let result = self.threads.report_of(call);
        self.emit(ChatEvent::Tool(ToolActivity {
            id: call.to_string(),
            parent: String::new(),
            name: "Agent".to_string(),
            detail,
            status,
            result,
        }));
    }

    fn register(&mut self, thread: &str, call: &str) {
        if self.threads.children.len() >= MAX_TRACKED_ITEMS
            || self.threads.children.contains_key(thread)
        {
            return;
        }
        self.threads.unclaimed.retain(|id| id != call);
        self.threads.children.insert(
            thread.to_string(),
            Child {
                call: call.to_string(),
                ..Child::default()
            },
        );
    }

    /// The call a thread's rows go under; an unknown thread takes the oldest unclaimed spawn.
    fn call_of(&mut self, thread: &str) -> Option<String> {
        if let Some(child) = self.threads.children.get(thread) {
            return Some(child.call.clone());
        }
        let call = if self.threads.unclaimed.is_empty() {
            format!("thread:{thread}")
        } else {
            self.threads.unclaimed.remove(0)
        };
        self.register(thread, &call);
        if !self.threads.tasks.contains_key(&call) {
            self.spawn_row(&call, ToolStatus::Running);
        }
        self.threads
            .children
            .get(thread)
            .map(|child| child.call.clone())
    }

    /// Collaboration items of the main thread. Returns true when the item was one.
    pub(super) fn collab_item(&mut self, item: &Value, completed: bool) -> bool {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            return false;
        };
        match item_str(item, "type") {
            "subAgentActivity" => {
                let thread = item_str(item, "agentThreadId");
                if thread.is_empty() {
                    return true;
                }
                let kind = item_str(item, "kind");
                if !self.threads.children.contains_key(thread) {
                    self.register(thread, id);
                    self.threads
                        .tasks
                        .insert(id.to_string(), item_str(item, "agentPath").to_string());
                }
                let Some(call) = self.threads.children.get_mut(thread).map(|child| {
                    match kind {
                        "completed" => child.ended = Some(ToolStatus::Done),
                        "interrupted" => child.ended = Some(ToolStatus::Error),
                        _ => child.ended = None,
                    }
                    child.call.clone()
                }) else {
                    return true;
                };
                let status = self.threads.status_of(&call);
                self.spawn_row(&call, status);
                true
            }
            "collabAgentToolCall" if item_str(item, "tool") == "spawnAgent" => {
                let task = item_str(item, "prompt").trim().lines().next().unwrap_or("");
                if !task.is_empty() || !self.threads.tasks.contains_key(id) {
                    self.threads
                        .tasks
                        .insert(id.to_string(), truncate_chars(task, TASK_CHARS));
                }
                for thread in item
                    .get("receiverThreadIds")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    self.register(thread, id);
                }
                let failed = matches!(item_str(item, "status"), "failed");
                let claimed = self.threads.children.values().any(|c| c.call == id);
                if !claimed && !completed && !self.threads.unclaimed.iter().any(|c| c == id) {
                    self.threads.unclaimed.push(id.to_string());
                }
                let status = if failed {
                    self.threads.unclaimed.retain(|c| c != id);
                    ToolStatus::Error
                } else {
                    self.threads.status_of(id)
                };
                self.spawn_row(id, status);
                true
            }
            "collabAgentToolCall" => {
                // Waiting on, messaging or closing a subagent is a step of the main agent.
                let prompt = item_str(item, "prompt");
                let tool = item_str(item, "tool");
                let status = match item_str(item, "status") {
                    "failed" => ToolStatus::Error,
                    _ if completed => ToolStatus::Done,
                    _ => ToolStatus::Running,
                };
                self.emit(ChatEvent::Tool(ToolActivity {
                    id: id.to_string(),
                    parent: String::new(),
                    name: "subagent".to_string(),
                    detail: truncate_chars(
                        if prompt.is_empty() { tool } else { prompt },
                        TASK_CHARS,
                    ),
                    status,
                    result: String::new(),
                }));
                true
            }
            _ => false,
        }
    }

    /// A thread Codex announces with a parent is a subagent of this turn.
    pub(super) fn thread_started(&mut self, params: &Value) {
        let parent = params
            .pointer("/thread/parentThreadId")
            .and_then(Value::as_str);
        let id = params.pointer("/thread/id").and_then(Value::as_str);
        if let (Some(parent), Some(id)) = (parent, id)
            && self.thread_id.as_deref() == Some(parent)
        {
            let _ = self.call_of(id);
        }
    }

    pub(super) fn on_child_notification(
        &mut self,
        thread: &str,
        method: &str,
        params: &Value,
    ) -> Result<(), ProviderError> {
        let Some(call) = self.call_of(thread) else {
            return Ok(());
        };
        match method {
            "item/started" | "item/completed" => {
                let Some(item) = params.get("item") else {
                    return Ok(());
                };
                let completed = method == "item/completed";
                match item_str(item, "type") {
                    "agentMessage" => {
                        if completed {
                            self.child_said(thread, &call, item_str(item, "text"));
                        }
                    }
                    "plan" | "subAgentActivity" => {}
                    // A subagent's own subagent is listed under the same call.
                    "collabAgentToolCall" => {
                        for receiver in item
                            .get("receiverThreadIds")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                        {
                            self.register(receiver, &call);
                        }
                    }
                    _ => {
                        let row = format!("{thread}/{}", item_str(item, "id"));
                        self.under = Some((call, row));
                        if completed {
                            self.item_completed(item);
                        } else {
                            self.item_started(item);
                        }
                        self.under = None;
                    }
                }
            }
            "item/commandExecution/outputDelta" => self.on_output_delta(params),
            "turn/started" => {
                let turn = params.pointer("/turn/id").and_then(Value::as_str);
                if let Some(child) = self.threads.children.get_mut(thread) {
                    child.turn = turn.map(str::to_string);
                    child.ended = None;
                }
            }
            "turn/completed" => {
                let status = match params.pointer("/turn/status").and_then(Value::as_str) {
                    Some("completed") | None => ToolStatus::Done,
                    Some(_) => ToolStatus::Error,
                };
                if let Some(child) = self.threads.children.get_mut(thread) {
                    child.ended = Some(status);
                    child.turn = None;
                }
                let status = self.threads.status_of(&call);
                self.spawn_row(&call, status);
            }
            "thread/tokenUsage/updated" => self.child_usage(thread, &call, params)?,
            "error" => {
                if let Some(message) = params.pointer("/error/message").and_then(Value::as_str) {
                    self.child_said(thread, &call, message);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn child_said(&mut self, thread: &str, call: &str, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let Some(child) = self.threads.children.get_mut(thread) else {
            return;
        };
        if child.said >= MAX_TRACKED_ITEMS {
            return;
        }
        child.said += 1;
        child.report = truncate_chars(text, REPORT_CHARS);
        let row = ToolActivity {
            id: format!("{thread}/text{}", child.said),
            parent: call.to_string(),
            name: crate::SUBAGENT_MESSAGE.to_string(),
            detail: truncate_chars(text.lines().next().unwrap_or_default(), TASK_CHARS),
            status: ToolStatus::Done,
            result: child.report.clone(),
        };
        self.emit(ChatEvent::Tool(row));
    }

    /// Count a subagent's tokens into the turn's usage, and stop it at its cap.
    fn child_usage(
        &mut self,
        thread: &str,
        call: &str,
        params: &Value,
    ) -> Result<(), ProviderError> {
        self.count_usage(params);
        let cap = self.request.budget.subagent;
        let total = |key: &str| {
            params
                .pointer(&format!("/tokenUsage/total/{key}"))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let spent = total("inputTokens").saturating_add(total("outputTokens"));
        let turn = params.get("turnId").and_then(Value::as_str);
        let Some(child) = self.threads.children.get_mut(thread) else {
            return Ok(());
        };
        if child.turn.is_none() {
            child.turn = turn.map(str::to_string);
        }
        if cap == 0 || spent < cap || child.capped {
            return Ok(());
        }
        child.capped = true;
        self.emit(ChatEvent::Tool(ToolActivity {
            id: format!("{call}/budget"),
            parent: call.to_string(),
            name: crate::SUBAGENT_BUDGET.to_string(),
            detail: cap.to_string(),
            status: ToolStatus::Done,
            result: String::new(),
        }));
        self.interrupt_child(thread)
    }

    fn interrupt_child(&mut self, thread: &str) -> Result<(), ProviderError> {
        let Some(turn) = self
            .threads
            .children
            .get(thread)
            .and_then(|child| child.turn.clone())
        else {
            return Ok(());
        };
        let id = self.id();
        let message = self.builder.request(
            id,
            "turn/interrupt",
            json!({"threadId": thread, "turnId": turn}),
        );
        self.send(&message)
    }

    /// Stop the subagents the user asked to stop; the turn goes on.
    pub(super) fn stop_requested_children(&mut self) -> Result<(), ProviderError> {
        let Some(slot) = &self.request.agent_session else {
            return Ok(());
        };
        for call in slot.take_stops() {
            let threads: Vec<String> = self
                .threads
                .children
                .iter()
                .filter(|(_, child)| child.call == call && child.ended.is_none())
                .map(|(thread, _)| thread.clone())
                .collect();
            if threads.is_empty() {
                self.emit(ChatEvent::Status(
                    "That Codex subagent is no longer running".to_string(),
                ));
            }
            for thread in threads {
                self.interrupt_child(&thread)?;
            }
        }
        Ok(())
    }

    /// Rows of subagents still running when the turn ends close with it.
    pub(super) fn close_children(&mut self) {
        let mut open: Vec<String> = Vec::new();
        for child in self.threads.children.values_mut() {
            if child.ended.is_none() {
                child.ended = Some(ToolStatus::Done);
                if !open.contains(&child.call) {
                    open.push(child.call.clone());
                }
            }
        }
        open.sort();
        for call in open {
            let status = self.threads.status_of(&call);
            self.spawn_row(&call, status);
        }
    }
}
