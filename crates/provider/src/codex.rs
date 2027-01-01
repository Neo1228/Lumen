use std::path::{Path, PathBuf};

use lumen_common::ToolStatus;
use serde_json::Value;

use crate::config::{
    DETAIL_TEXT_CHARS, STDERR_TEXT_BYTES, build_prompt, truncate_bytes, truncate_chars,
};
use crate::decide::{Decision, decide};
use crate::emit::{cancelled, check_cancel, fail, unapprovable};
use crate::openai::MAX_RESPONSE_BYTES;
use crate::process::StreamingChild;
use crate::types::{
    ChatEvent, ChatRequest, Effort, HarnessMode, ModelSpec, ProviderError, ToolActivity,
};
use crate::wire::usage_numbers;

pub(crate) const PROVIDER_ID: &str = "codex-cli";
const PROMPT_HISTORY: usize = 12;

/// The account's models as `model/list` reported them at the last catalog refresh, else the
/// built-in pair.
pub(crate) fn models(
    executable: &Option<PathBuf>,
    reported: &[crate::discovery::CliModel],
) -> Vec<ModelSpec> {
    let available = executable.is_some();
    let note = if available {
        String::new()
    } else {
        "codex executable not found on PATH".to_string()
    };
    let fallback = [
        ("gpt-6.3-astra", "GPT-6.3 Astra"),
        ("gpt-6-luna", "GPT-6 Luna"),
    ]
    .map(|(id, label)| crate::discovery::CliModel {
        id: id.to_string(),
        label: label.to_string(),
        efforts: Vec::new(),
    });
    let list = if reported.is_empty() {
        fallback.as_slice()
    } else {
        reported
    };
    list.iter()
        .map(|model| ModelSpec {
            provider: PROVIDER_ID.to_string(),
            provider_label: "Codex CLI".to_string(),
            id: model.id.clone(),
            label: model.label.clone(),
            efforts: if model.efforts.is_empty() {
                Effort::for_provider(PROVIDER_ID)
            } else {
                model.efforts.clone()
            },
            available,
            note: note.clone(),
            agentic: true,
        })
        .collect()
}

pub(crate) fn sandbox_for_mode(mode: HarnessMode) -> &'static str {
    match mode {
        HarnessMode::Plan => "read-only",
        HarnessMode::Build | HarnessMode::AcceptEdits => "workspace-write",
        HarnessMode::Full => "danger-full-access",
    }
}

pub(crate) fn command_args(request: &ChatRequest) -> Vec<String> {
    vec![
        "exec".to_string(),
        "--json".to_string(),
        "--skip-git-repo-check".to_string(),
        "-m".to_string(),
        request.model.clone(),
        "-c".to_string(),
        format!("model_reasoning_effort=\"{}\"", request.effort.as_str()),
        "-C".to_string(),
        request.cwd.to_string_lossy().to_string(),
        "--sandbox".to_string(),
        sandbox_for_mode(request.mode).to_string(),
        "-".to_string(),
    ]
}

fn text_from_value(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => {
            let mut out = String::new();
            for part in parts {
                if let Some(text) = part.as_str() {
                    out.push_str(text);
                } else if let Some(text) = part.get("text").and_then(Value::as_str) {
                    out.push_str(text);
                }
            }
            out
        }
        _ => String::new(),
    }
}

fn command_text(item: &Value) -> String {
    match item.get("command") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .map(|p| match p {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn command_status(raw: &str) -> ToolStatus {
    match raw {
        "completed" | "done" | "success" => ToolStatus::Done,
        "failed" | "error" | "declined" | "cancelled" => ToolStatus::Error,
        _ => ToolStatus::Running,
    }
}

fn error_message(value: &Value) -> Option<String> {
    if let Some(err) = value.get("error") {
        if let Some(msg) = err.get("message").and_then(Value::as_str) {
            return Some(msg.to_string());
        }
        if let Some(msg) = err.as_str() {
            return Some(msg.to_string());
        }
    }
    v_message(value)
}

fn v_message(value: &Value) -> Option<String> {
    value
        .get("message")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

pub(crate) struct CodexParser {
    pub text: String,
    pub saw_error: bool,
    last_error: Option<String>,
}

impl CodexParser {
    pub(crate) fn new() -> Self {
        Self {
            text: String::new(),
            saw_error: false,
            last_error: None,
        }
    }

    fn report_error(&mut self, message: String, emit: &mut dyn FnMut(ChatEvent)) {
        self.saw_error = true;
        if self.last_error.as_deref() == Some(message.as_str()) {
            return;
        }
        self.last_error = Some(message.clone());
        emit(ChatEvent::Error(message.into()));
    }

    pub(crate) fn parse_line(&mut self, line: &str, emit: &mut dyn FnMut(ChatEvent)) {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
            return;
        };
        let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "item.completed" | "item.started" | "item.updated" => {
                let Some(item) = value.get("item") else {
                    return;
                };
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                match item_type {
                    "reasoning" => {
                        if kind == "item.completed" {
                            let text = item
                                .get("text")
                                .or_else(|| item.get("summary"))
                                .map(|v| text_from_value(Some(v)))
                                .unwrap_or_default();
                            if !text.is_empty() {
                                emit(ChatEvent::Thought(text));
                            }
                        }
                    }
                    "agent_message" | "assistant_message" | "message" => {
                        if kind == "item.completed" {
                            let text = item
                                .get("text")
                                .map(|v| text_from_value(Some(v)))
                                .unwrap_or_default();
                            if !text.is_empty() {
                                // Messages of separate items (before and after a tool run) are separate
                                // paragraphs, not one run-on sentence.
                                let text = if self.text.is_empty() {
                                    text
                                } else {
                                    format!("\n\n{text}")
                                };
                                if self.text.len().saturating_add(text.len()) > MAX_RESPONSE_BYTES {
                                    self.report_error(
                                        format!(
                                            "codex response exceeds {MAX_RESPONSE_BYTES} bytes"
                                        ),
                                        emit,
                                    );
                                } else {
                                    self.text.push_str(&text);
                                    emit(ChatEvent::Delta(text));
                                }
                            }
                        }
                    }
                    "command_execution" => {
                        let command = command_text(item);
                        let raw_status = item.get("status").and_then(Value::as_str).unwrap_or("");
                        let status = if kind == "item.started" && raw_status.is_empty() {
                            ToolStatus::Running
                        } else {
                            command_status(raw_status)
                        };
                        emit(ChatEvent::Tool(ToolActivity {
                            id: String::new(),
                            parent: String::new(),
                            name: "shell".to_string(),
                            detail: truncate_chars(&command, DETAIL_TEXT_CHARS),
                            status,
                            result: String::new(),
                        }));
                    }
                    "file_change" => {
                        let changes: Vec<String> = item
                            .get("changes")
                            .and_then(Value::as_array)
                            .map(|list| {
                                list.iter()
                                    .map(|change| {
                                        let path = change
                                            .get("path")
                                            .and_then(Value::as_str)
                                            .unwrap_or("?");
                                        let kind = change
                                            .get("kind")
                                            .and_then(Value::as_str)
                                            .unwrap_or("update");
                                        format!("{kind} {path}")
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let raw_status = item.get("status").and_then(Value::as_str).unwrap_or("");
                        let status = if kind == "item.started" && raw_status.is_empty() {
                            ToolStatus::Running
                        } else {
                            command_status(raw_status)
                        };
                        emit(ChatEvent::Tool(ToolActivity {
                            id: String::new(),
                            parent: String::new(),
                            name: "file_change".to_string(),
                            detail: truncate_chars(&changes.join(", "), DETAIL_TEXT_CHARS),
                            status,
                            result: String::new(),
                        }));
                    }
                    "mcp_tool_call" => {
                        let server = item.get("server").and_then(Value::as_str).unwrap_or("mcp");
                        let tool = item.get("tool").and_then(Value::as_str).unwrap_or("tool");
                        let raw_status = item.get("status").and_then(Value::as_str).unwrap_or("");
                        let status = if kind == "item.started" && raw_status.is_empty() {
                            ToolStatus::Running
                        } else {
                            command_status(raw_status)
                        };
                        emit(ChatEvent::Tool(ToolActivity {
                            id: String::new(),
                            parent: String::new(),
                            name: format!("mcp__{server}__{tool}"),
                            detail: truncate_chars(&format!("{server}/{tool}"), DETAIL_TEXT_CHARS),
                            status,
                            result: String::new(),
                        }));
                    }
                    _ => {}
                }
            }
            "turn.completed" => {
                let usage = value.get("usage").or_else(|| value.pointer("/turn/usage"));
                if let Some(usage) = usage.filter(|u| u.is_object()) {
                    let numbers = usage_numbers(usage);
                    emit(ChatEvent::Usage {
                        input_tokens: numbers.input_tokens,
                        output_tokens: numbers.output_tokens,
                        cached_input_tokens: numbers.cached_input_tokens,
                        cost_usd: numbers.cost_usd,
                    });
                }
            }
            "turn.failed" => {
                let message =
                    error_message(&value).unwrap_or_else(|| "codex turn failed".to_string());
                self.report_error(message, emit);
            }
            "error" => {
                let message = error_message(&value).unwrap_or_else(|| "codex error".to_string());
                self.report_error(message, emit);
            }
            _ => {}
        }
    }
}

impl Default for CodexParser {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn send_codex(
    executable: &Path,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    check_cancel(request, emit)?;
    // With an approval channel Codex runs as `codex app-server` (approvals, questions, resume);
    // without one it runs one-shot with `codex exec`.
    if request.approval.is_some() {
        return crate::agentproto::codex::send_codex_app_server(executable, request, emit);
    }
    // `codex exec` runs what its sandbox allows without asking: only the read-only one of Plan
    // mode and full access may run with nobody to ask.
    let plan = request.mode == HarnessMode::Plan;
    if decide(request.mode, false, plan, false) == Decision::Refuse {
        return fail(emit, unapprovable("Codex"));
    }
    let prompt = build_prompt(&request.system, &request.messages, PROMPT_HISTORY);
    let mut cmd = lumen_common::proc::agent_command(executable);
    cmd.args(command_args(request));
    let child = match StreamingChild::spawn(cmd, Some(&prompt)) {
        Ok(child) => child,
        Err(err) => return fail(emit, err),
    };
    let mut parser = CodexParser::new();
    let finished = child.wait(&request.cancel, |line| {
        parser.parse_line(line, emit);
    });
    if finished.cancelled {
        return cancelled(emit);
    }
    if let Some(err) = finished.wait_error {
        return fail(
            emit,
            ProviderError::Io {
                context: "failed to wait for process",
                source: err,
            },
        );
    }
    if parser.saw_error {
        return Err(ProviderError::Api("codex reported an error".to_string()));
    }
    let status = finished.status;
    let success = status.map(|s| s.success()).unwrap_or(false);
    if !success {
        let code = status
            .and_then(|s| s.code())
            .map(|c| c.to_string())
            .unwrap_or_else(|| "unknown".to_string());
        let stderr = truncate_bytes(finished.stderr.trim(), STDERR_TEXT_BYTES);
        let detail = if stderr.is_empty() {
            format!("codex exited with status {code}")
        } else {
            format!("codex exited with status {code}: {stderr}")
        };
        return fail(emit, ProviderError::Api(detail));
    }
    emit(ChatEvent::Done { text: parser.text });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // The `model/list` reply is composed.
    #[test]
    fn the_top_efforts_are_offered_only_where_the_model_list_names_them() {
        let reply = serde_json::json!({"id": 2, "result": {"data": [
            {"model": "deep", "supportedReasoningEfforts": [{"reasoningEffort": "xhigh"},
                {"reasoningEffort": "max"}, {"reasoningEffort": "ultra"},
                {"reasoningEffort": "persistent"}]},
            {"model": "plain"}
        ]}});
        let listed = crate::discovery::parse_codex_models(&reply).unwrap_or_default();
        let offered = models(&None, &listed);
        assert_eq!(
            offered[0].efforts,
            [
                Effort::XHigh,
                Effort::Max,
                Effort::Ultra,
                Effort::Persistent
            ]
        );
        assert_eq!(
            offered[1].efforts,
            [Effort::Low, Effort::Medium, Effort::High, Effort::XHigh]
        );
    }

    #[test]
    fn accumulated_text_is_bounded() {
        let mut parser = CodexParser::new();
        let big = "x".repeat(MAX_RESPONSE_BYTES / 2 + 2);
        let line = serde_json::json!({
            "type": "item.completed",
            "item": {"type": "agent_message", "text": big}
        })
        .to_string();
        let mut events = Vec::new();
        for _ in 0..3 {
            parser.parse_line(&line, &mut |event| events.push(event));
        }
        assert!(
            parser.saw_error,
            "stream beyond the cap must report an error"
        );
        assert!(parser.text.len() <= MAX_RESPONSE_BYTES);
    }
}
