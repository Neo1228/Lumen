//! Subagents that report through the parent session: adapters mark a subagent's updates with the
//! call that runs it (`_meta.claudeCode.parentToolUseId`, claude-agent-acp) or report a spawn as
//! a call of its own (`spawnAgent` with `receiverThreadIds`, codex-acp). Child sessions of ACP
//! v1 are in [`super::sessions`], which scopes their updates to the same shape.

use serde_json::Value;

use lumen_common::ToolStatus;

use super::{MAX_TRACKED_TOOLS, RESULT_CHARS, Turn, content_text};
use crate::claude::is_subagent_tool;
use crate::config::truncate_chars;
use crate::types::{ChatEvent, ToolActivity};

/// What one subagent has said in its current message.
#[derive(Default)]
pub(super) struct Said {
    message: String,
    number: usize,
    text: String,
}

/// The call whose subagent sent this update; empty for the main agent.
pub(super) fn parent_of(update: &Value) -> &str {
    update
        .pointer("/_meta/claudeCode/parentToolUseId")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Whether this tool call starts a subagent.
pub(super) fn spawns(update: &Value) -> bool {
    let claude = update
        .pointer("/_meta/claudeCode/toolName")
        .and_then(Value::as_str)
        .is_some_and(is_subagent_tool);
    let codex = update.get("title").and_then(Value::as_str) == Some("spawnAgent")
        && update.pointer("/rawInput/receiverThreadIds").is_some();
    claude || codex
}

/// The task a spawn was given, when the adapter only titles the call with the tool's name.
pub(super) fn task_of(update: &Value) -> Option<&str> {
    update
        .pointer("/rawInput/description")
        .or_else(|| update.pointer("/rawInput/prompt"))
        .and_then(Value::as_str)
        .and_then(|text| text.trim().lines().next())
        .filter(|line| !line.is_empty())
}

impl Turn<'_> {
    /// Handle an update a subagent sent. Returns true when nothing is left for the main reply.
    pub(super) fn subagent_update(&mut self, kind: &str, update: &Value) -> bool {
        let parent = parent_of(update);
        if parent.is_empty() {
            return false;
        }
        match kind {
            "agent_message_chunk" => {
                if let Some(chunk) = update.get("content").and_then(content_text) {
                    let message = update
                        .get("messageId")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    self.subagent_said(parent, message, &chunk);
                }
                true
            }
            // A subagent's thinking and checklist must not replace the main agent's.
            "agent_thought_chunk" | "user_message_chunk" | "plan" | "usage_update" => true,
            _ => false,
        }
    }

    pub(super) fn subagent_said(&mut self, parent: &str, message: &str, chunk: &str) {
        if self.said.len() >= MAX_TRACKED_TOOLS && !self.said.contains_key(parent) {
            return;
        }
        let said = self.said.entry(parent.to_string()).or_default();
        if said.number == 0 || said.message != message {
            said.number += 1;
            said.message = message.to_string();
            said.text.clear();
        }
        if said.text.chars().count() < RESULT_CHARS {
            said.text.push_str(chunk);
        }
        let text = said.text.trim();
        if text.is_empty() {
            return;
        }
        let row = ToolActivity {
            id: format!("{parent}/text{}", said.number),
            parent: parent.to_string(),
            name: crate::SUBAGENT_MESSAGE.to_string(),
            detail: truncate_chars(text.lines().next().unwrap_or_default(), 160),
            status: ToolStatus::Done,
            result: truncate_chars(text, RESULT_CHARS),
        };
        self.emit(ChatEvent::Tool(row));
    }
}
