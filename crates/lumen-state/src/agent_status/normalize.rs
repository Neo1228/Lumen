//! Hook payload normalisers: each agent CLI's event names and JSON fields become one
//! [`HookUpdate`] for the status store. Claude Code and Gemini have dedicated mappings; the
//! remaining JSON-hook agents share the keyword table so a new hook source only needs a name.

use serde_json::Value;

use super::model::{AgentOutcome, AgentStatusState, HookUpdate, StatusPayload, SubagentRow};

const PROMPT_MAX_CHARS: usize = 4_000;
const TOOL_INPUT_MAX_CHARS: usize = 200;

fn text_field(body: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        let Some(value) = body.get(*key) else {
            continue;
        };
        let text = match value {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            Value::Bool(flag) => Some(flag.to_string()),
            _ => None,
        };
        if let Some(text) = text
            && !text.trim().is_empty()
        {
            return Some(text);
        }
    }
    None
}

fn bool_field(body: &Value, key: &str) -> bool {
    body.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

/// One-line preview of a tool's input: the command, path or query when obvious, else the
/// compact JSON.
fn tool_input_preview(body: &Value) -> Option<String> {
    let input = body.get("tool_input").or_else(|| body.get("toolInput"))?;
    if let Some(text) = input.as_str() {
        return Some(truncate(text.trim(), TOOL_INPUT_MAX_CHARS));
    }
    let object = input.as_object()?;
    for key in [
        "command",
        "file_path",
        "path",
        "pattern",
        "query",
        "url",
        "prompt",
    ] {
        if let Some(Value::String(text)) = object.get(key)
            && !text.trim().is_empty()
        {
            return Some(truncate(text.trim(), TOOL_INPUT_MAX_CHARS));
        }
    }
    Some(truncate(&input.to_string(), TOOL_INPUT_MAX_CHARS))
}

fn base_payload(body: &Value, agent_type: &str) -> StatusPayload {
    StatusPayload {
        agent_type: Some(agent_type.to_owned()),
        prompt: text_field(body, &["prompt", "user_prompt", "message"])
            .map(|text| truncate(&text, PROMPT_MAX_CHARS)),
        tool_name: text_field(body, &["tool_name", "toolName", "tool"]),
        tool_input: tool_input_preview(body),
        last_assistant_message: text_field(
            body,
            &[
                "last_assistant_message",
                "lastAssistantMessage",
                "response",
                "assistant_message",
            ],
        ),
        model: text_field(body, &["model", "model_id"]),
        provider_session: text_field(
            body,
            &["session_id", "sessionId", "conversation_id", "thread_id"],
        ),
        transcript_path: text_field(body, &["transcript_path", "transcriptPath"]),
        workspace: text_field(
            body,
            &["cwd", "workspace", "working_directory", "workspace_path"],
        ),
        ..StatusPayload::default()
    }
}

fn subagent_id(body: &Value) -> Option<String> {
    text_field(
        body,
        &["agent_id", "agentId", "teammate_name", "teammateName"],
    )
}

fn is_question_tool(tool_name: Option<&str>) -> bool {
    tool_name.is_some_and(|name| {
        matches!(
            name,
            "AskUserQuestion" | "ask_user_question" | "askUser" | "request_user_input"
        )
    })
}

fn subagent_update(body: &Value, state: AgentStatusState, now: u64) -> Option<SubagentRow> {
    let id = subagent_id(body)?;
    Some(SubagentRow {
        id,
        agent_type: text_field(body, &["agent_type", "agentType"]),
        state,
        tool_name: text_field(body, &["tool_name", "toolName", "tool"]),
        updated_at: now,
    })
}

fn claude_event(body: &Value, event_name: &str, now: u64) -> Option<HookUpdate> {
    let mut payload = base_payload(body, "claude");
    let agent_type = payload
        .agent_type
        .clone()
        .unwrap_or_else(|| "claude".to_owned());
    let mut opens_turn = false;
    let mut turn_boundary = false;

    match event_name {
        "UserPromptSubmit" => {
            payload.state = Some(AgentStatusState::Working);
            payload.outcome = None;
            payload.interrupted = false;
            payload.session_boundary = false;
            opens_turn = true;
        }
        "SessionStart" => {
            payload.state = Some(AgentStatusState::Done);
            payload.session_boundary = true;
            payload.outcome = None;
            if payload.prompt.is_none() {
                payload.prompt = None;
            }
        }
        "SessionEnd" => {
            let reason = text_field(body, &["reason"]).unwrap_or_default();
            payload.state = Some(AgentStatusState::Done);
            payload.session_boundary = true;
            payload.outcome = match reason.as_str() {
                "prompt_input_exit" | "logout" | "bypass_permissions_disabled" => {
                    Some(AgentOutcome::Cancellation)
                }
                "clear" | "resume" => Some(AgentOutcome::Superseded),
                _ => None,
            };
        }
        "Stop" | "StopFailure" => {
            payload.state = Some(AgentStatusState::Done);
            turn_boundary = true;
            payload.session_boundary = false;
            let interrupted = bool_field(body, "is_interrupt");
            payload.interrupted = interrupted;
            if event_name == "StopFailure" {
                payload.outcome = Some(AgentOutcome::Failure);
                payload.error = text_field(body, &["error", "error_message"]);
                if payload.error.is_some() && payload.last_assistant_message.is_none() {
                    payload.last_assistant_message = text_field(body, &["error"]);
                }
            } else if interrupted {
                payload.outcome = Some(AgentOutcome::Cancellation);
            }
        }
        "PreToolUse" => {
            if is_question_tool(payload.tool_name.as_deref()) {
                payload.state = Some(AgentStatusState::Waiting);
            } else {
                payload.state = Some(AgentStatusState::Working);
            }
        }
        "PermissionRequest" => {
            payload.state = Some(AgentStatusState::Waiting);
        }
        "PostToolUse" | "PostToolUseFailure" | "PostToolBatch" => {
            payload.state = Some(AgentStatusState::Working);
        }
        "Elicitation" => {
            payload.state = Some(AgentStatusState::Waiting);
        }
        "ElicitationResult" => {
            // Answered by the store: restore the state displaced by the elicitation.
            payload.state = None;
        }
        "PostCompact" => {
            let trigger = text_field(body, &["trigger"]).unwrap_or_default();
            if trigger == "manual" {
                payload.state = Some(AgentStatusState::Done);
                payload.session_boundary = false;
                payload.outcome = Some(AgentOutcome::Success);
            } else {
                return None;
            }
        }
        "PreCompact" => return None,
        "SubagentStart" | "TeammateIdle" | "SubagentStop" => {
            let state = if event_name == "SubagentStart" {
                AgentStatusState::Working
            } else {
                AgentStatusState::Done
            };
            let child = subagent_update(body, state, now)?;
            let _ = agent_type;
            return Some(HookUpdate {
                source: "claude".to_owned(),
                event_name: event_name.to_owned(),
                pane_key: String::new(),
                payload: StatusPayload {
                    state: None,
                    agent_type: Some("claude".to_owned()),
                    provider_session: payload.provider_session,
                    model: payload.model,
                    subagents: vec![child],
                    session_boundary: event_name == "SubagentStop",
                    ..StatusPayload::default()
                },
                opens_turn: false,
                turn_boundary: false,
            });
        }
        _ => return None,
    }
    Some(HookUpdate {
        source: "claude".to_owned(),
        event_name: event_name.to_owned(),
        pane_key: String::new(),
        payload,
        opens_turn,
        turn_boundary,
    })
}

fn gemini_event(body: &Value, event_name: &str) -> Option<HookUpdate> {
    let mut payload = base_payload(body, "gemini");
    let mut opens_turn = false;
    let mut turn_boundary = false;
    match event_name {
        "BeforeAgent" => {
            payload.state = Some(AgentStatusState::Working);
            opens_turn = true;
        }
        "AfterAgent" => {
            payload.state = Some(AgentStatusState::Done);
            turn_boundary = true;
            payload.outcome = if text_field(body, &["error"]).is_some() {
                payload.error = text_field(body, &["error"]);
                Some(AgentOutcome::Failure)
            } else {
                Some(AgentOutcome::Success)
            };
        }
        "BeforeTool" => {
            payload.state = Some(AgentStatusState::Working);
        }
        "AfterTool" => {
            payload.state = Some(AgentStatusState::Working);
        }
        "Notification" => {
            let notification = text_field(body, &["notification_type", "type"]).unwrap_or_default();
            if notification.contains("permission")
                || notification.contains("ToolPermission")
                || notification.contains("Question")
            {
                payload.state = Some(AgentStatusState::Waiting);
            } else {
                return None;
            }
        }
        "SessionStart" => {
            payload.state = Some(AgentStatusState::Done);
            payload.session_boundary = true;
        }
        "SessionEnd" => {
            payload.state = Some(AgentStatusState::Done);
            payload.session_boundary = true;
        }
        _ => return None,
    }
    Some(HookUpdate {
        source: "gemini".to_owned(),
        event_name: event_name.to_owned(),
        pane_key: String::new(),
        payload,
        opens_turn,
        turn_boundary,
    })
}

/// Keyword normaliser for agents whose hooks emit Claude-shaped or camelCase lifecycle events.
fn generic_event(source: &str, body: &Value, event_name: &str) -> Option<HookUpdate> {
    let mut payload = base_payload(body, source);
    let lower = event_name.to_ascii_lowercase();
    let mut opens_turn = false;
    let mut turn_boundary = false;
    let has_error = text_field(body, &["error", "error_message"]).is_some();
    let state = if lower.contains("permission")
        || lower.contains("askuser")
        || lower.contains("question")
    {
        payload.state = Some(AgentStatusState::Waiting);
        Some(AgentStatusState::Waiting)
    } else if lower.contains("sessionstart")
        || lower.contains("session_start")
        || lower == "start"
        || lower.contains("sessionend")
        || lower.contains("session_end")
        || lower == "end"
    {
        payload.state = Some(AgentStatusState::Done);
        payload.session_boundary = true;
        Some(AgentStatusState::Done)
    } else if lower.contains("stop")
        || lower.contains("afteragent")
        || lower.contains("after_agent")
        || lower.contains("agent_end")
        || lower.contains("agent_stop")
        || lower.contains("afteragentresponse")
        || lower.contains("turn_end")
        || lower.contains("complete")
    {
        payload.state = Some(AgentStatusState::Done);
        turn_boundary = true;
        payload.outcome = Some(if has_error {
            payload.error = text_field(body, &["error", "error_message"]);
            AgentOutcome::Failure
        } else {
            AgentOutcome::Success
        });
        Some(AgentStatusState::Done)
    } else if lower.contains("prompt")
        || lower.contains("beforeagent")
        || lower.contains("before_agent")
        || lower.contains("agent_start")
        || lower.contains("submit")
        || lower.contains("start")
        || lower.contains("request")
    {
        payload.state = Some(AgentStatusState::Working);
        opens_turn =
            lower.contains("prompt") || lower.contains("beforeagent") || lower.contains("submit");
        Some(AgentStatusState::Working)
    } else if lower.contains("tool") || lower.contains("pre_") || lower.contains("post_") {
        payload.state = Some(AgentStatusState::Working);
        Some(AgentStatusState::Working)
    } else if lower == "notification" {
        let kind = text_field(body, &["notification_type", "type"]).unwrap_or_default();
        if kind.contains("permission") || kind.contains("question") {
            payload.state = Some(AgentStatusState::Waiting);
            Some(AgentStatusState::Waiting)
        } else {
            return None;
        }
    } else {
        None
    };
    state?;
    Some(HookUpdate {
        source: source.to_owned(),
        event_name: event_name.to_owned(),
        pane_key: String::new(),
        payload,
        opens_turn,
        turn_boundary,
    })
}

/// Normalise one hook event body. `event_name` falls back to the body's own event fields.
pub fn normalize_hook(source: &str, body: &Value, pane_key: &str, now: u64) -> Option<HookUpdate> {
    let event_name = text_field(
        body,
        &[
            "hook_event_name",
            "hookEventName",
            "event_name",
            "eventName",
            "event",
            "type",
        ],
    )?;
    let mut update = match source {
        "claude" | "openclaude" | "qoder" | "qoder-cn" | "qwen-code" | "codebuddy" => {
            let mut update = claude_event(body, &event_name, now)?;
            update.source = source.to_owned();
            if let Some(payload) = update.payload.agent_type.as_mut() {
                *payload = source.to_owned();
            }
            update
        }
        "gemini" => gemini_event(body, &event_name)?,
        "cursor" => generic_event("cursor", body, &event_name)?,
        "codex" => generic_event("codex", body, &event_name)?,
        other => generic_event(other, body, &event_name)?,
    };
    update.pane_key = pane_key.to_owned();
    if update.pane_key.is_empty() {
        update.pane_key =
            text_field(body, &["pane_key", "paneKey", "lumen_pane_key"]).unwrap_or_default();
    }
    if update.pane_key.is_empty() {
        return None;
    }
    Some(update)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_prompt_tool_stop_sequence() {
        let submit = normalize_hook(
            "claude",
            &json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": "s1",
                "prompt": "fix the tests",
                "model": "claude-sonnet"
            }),
            "pane:1",
            1_000,
        )
        .expect("submit");
        assert!(submit.opens_turn);
        let payload = submit.payload;
        assert_eq!(payload.state, Some(AgentStatusState::Working));
        assert_eq!(payload.prompt.as_deref(), Some("fix the tests"));
        assert_eq!(payload.provider_session.as_deref(), Some("s1"));

        let tool = normalize_hook(
            "claude",
            &json!({
                "hook_event_name": "PreToolUse",
                "tool_name": "Bash",
                "tool_input": {"command": "cargo test"}
            }),
            "pane:1",
            1_001,
        )
        .expect("tool");
        assert_eq!(tool.payload.tool_name.as_deref(), Some("Bash"));
        assert_eq!(tool.payload.tool_input.as_deref(), Some("cargo test"));

        let ask = normalize_hook(
            "claude",
            &json!({
                "hook_event_name": "PreToolUse",
                "tool_name": "AskUserQuestion"
            }),
            "pane:1",
            1_002,
        )
        .expect("ask");
        assert_eq!(ask.payload.state, Some(AgentStatusState::Waiting));

        let stop = normalize_hook(
            "claude",
            &json!({"hook_event_name": "Stop", "last_assistant_message": "Done."}),
            "pane:1",
            1_003,
        )
        .expect("stop");
        assert!(stop.turn_boundary);
        assert_eq!(stop.payload.state, Some(AgentStatusState::Done));
        assert_eq!(stop.payload.outcome, None);
    }

    #[test]
    fn claude_stop_failure_and_interrupt() {
        let failed = normalize_hook(
            "claude",
            &json!({"hook_event_name": "StopFailure", "error": "rate_limit"}),
            "pane:1",
            2_000,
        )
        .expect("failed");
        assert_eq!(failed.payload.outcome, Some(AgentOutcome::Failure));
        let cancelled = normalize_hook(
            "claude",
            &json!({"hook_event_name": "Stop", "is_interrupt": true}),
            "pane:1",
            2_001,
        )
        .expect("cancelled");
        assert_eq!(cancelled.payload.outcome, Some(AgentOutcome::Cancellation));
        assert!(cancelled.payload.interrupted);
    }

    #[test]
    fn claude_subagent_events_update_the_roster_only() {
        let start = normalize_hook(
            "claude",
            &json!({"hook_event_name": "SubagentStart", "agent_id": "a1", "agent_type": "Explore"}),
            "pane:1",
            3_000,
        )
        .expect("start");
        assert!(start.payload.state.is_none());
        assert_eq!(start.payload.subagents.len(), 1);
        assert_eq!(start.payload.subagents[0].state, AgentStatusState::Working);
    }

    #[test]
    fn gemini_and_cursor_events() {
        let before = normalize_hook(
            "gemini",
            &json!({"hook_event_name": "BeforeAgent", "prompt": "hi"}),
            "pane:2",
            4_000,
        )
        .expect("before");
        assert!(before.opens_turn);
        assert_eq!(before.payload.state, Some(AgentStatusState::Working));
        let after = normalize_hook(
            "gemini",
            &json!({"hook_event_name": "AfterAgent", "error": "boom"}),
            "pane:2",
            4_001,
        )
        .expect("after");
        assert_eq!(after.payload.outcome, Some(AgentOutcome::Failure));
        let cursor = normalize_hook(
            "cursor",
            &json!({"hook_event_name": "afterAgentResponse", "text": "done"}),
            "pane:3",
            4_002,
        )
        .expect("cursor");
        assert_eq!(cursor.payload.state, Some(AgentStatusState::Done));
    }

    #[test]
    fn unknown_event_or_missing_pane_is_rejected() {
        assert!(
            normalize_hook(
                "claude",
                &json!({"hook_event_name": "SomethingNew"}),
                "pane:1",
                5_000
            )
            .is_none()
        );
        assert!(normalize_hook("claude", &json!({"hook_event_name": "Stop"}), "", 5_000).is_none());
    }
}
