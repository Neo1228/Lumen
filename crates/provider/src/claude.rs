use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use lumen_common::ToolStatus;
use serde_json::Value;

use crate::config::{
    ERROR_TEXT_CHARS, STDERR_TEXT_BYTES, build_prompt, truncate_bytes, truncate_chars,
};
use crate::emit::{cancelled, check_cancel, fail, refuse_unapprovable};
use crate::openai::MAX_RESPONSE_BYTES;
use crate::process::StreamingChild;
use crate::types::{
    ChatEvent, ChatRequest, Effort, HarnessMode, ModelSpec, ProviderError, ToolActivity,
};
use crate::wire::{usage_numbers, value_f64};

pub(crate) const PROVIDER_ID: &str = "claude-cli";
const PROMPT_HISTORY: usize = 12;
/// Tool ids remembered for matching later `tool_result` blocks.
const MAX_TRACKED_TOOLS: usize = 256;

pub(crate) fn models(executable: &Option<PathBuf>) -> Vec<ModelSpec> {
    let available = executable.is_some();
    let note = if available {
        String::new()
    } else {
        "claude executable not found on PATH".to_string()
    };
    vec![
        ModelSpec {
            provider: PROVIDER_ID.to_string(),
            provider_label: "Claude Code".to_string(),
            id: "opus".to_string(),
            label: "Claude Opus 5.5".to_string(),
            efforts: Effort::for_provider(PROVIDER_ID),
            available,
            note: note.clone(),
            agentic: true,
        },
        ModelSpec {
            provider: PROVIDER_ID.to_string(),
            provider_label: "Claude Code".to_string(),
            id: "sonnet".to_string(),
            label: "Claude Sonnet".to_string(),
            efforts: Effort::for_provider(PROVIDER_ID),
            available,
            note: note.clone(),
            agentic: true,
        },
        ModelSpec {
            provider: PROVIDER_ID.to_string(),
            provider_label: "Claude Code".to_string(),
            id: "fable".to_string(),
            label: "Claude Fable".to_string(),
            efforts: Effort::for_provider(PROVIDER_ID),
            available,
            note,
            agentic: true,
        },
    ]
}

pub(crate) fn permission_mode(mode: HarnessMode) -> &'static str {
    match mode {
        HarnessMode::Plan => "plan",
        HarnessMode::Build => "acceptEdits",
        HarnessMode::Full => "bypassPermissions",
    }
}

pub(crate) fn command_args(request: &ChatRequest) -> Vec<String> {
    vec![
        "-p".to_string(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--include-partial-messages".to_string(),
        "--verbose".to_string(),
        "--model".to_string(),
        request.model.clone(),
        "--effort".to_string(),
        request.effort.as_str().to_string(),
        "--permission-mode".to_string(),
        permission_mode(request.mode).to_string(),
    ]
}

/// True when the current process runs as root (Unix).
pub(crate) fn running_as_root() -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata("/proc/self").is_ok_and(|meta| meta.uid() == 0)
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        Command::new("id")
            .arg("-u")
            .output()
            .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "0")
    }
    #[cfg(not(unix))]
    {
        false
    }
}

fn sandbox_declared() -> bool {
    ["IS_SANDBOX", "CLAUDE_CODE_BUBBLEWRAP"]
        .iter()
        .any(|key| std::env::var(key).is_ok_and(|value| !value.is_empty()))
}

/// Claude refuses `--permission-mode bypassPermissions` as root outside a declared sandbox.
pub(crate) fn full_access_refusal(request: &ChatRequest) -> Option<ProviderError> {
    if request.mode == HarnessMode::Full && running_as_root() && !sandbox_declared() {
        Some(ProviderError::Api(
            "Claude Code refuses full access (bypassPermissions) when running as root outside a declared sandbox; choose Build or Plan mode, or run Lumen as a non-root user".to_owned(),
        ))
    } else {
        None
    }
}

pub(crate) fn looks_like_limit(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "rate limit",
        "rate_limit",
        "quota",
        "usage limit",
        "weekly limit",
        "monthly limit",
        "daily limit",
        "limit reached",
        "hit your",
        "too many requests",
        "insufficient credit",
        "credit balance",
        "exceeded your",
        "exceeded the",
        "billing limit",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn tool_result_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(parts) => {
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

fn input_detail(input: Option<&Value>) -> String {
    match input {
        Some(v) if v.is_null() => String::new(),
        Some(v) if v.as_object().map(|o| o.is_empty()).unwrap_or(false) => String::new(),
        Some(v) => truncate_chars(&v.to_string(), 160),
        None => String::new(),
    }
}

pub(crate) struct ClaudeParser {
    pub text: String,
    pub saw_error: bool,
    pub done_emitted: bool,
    streamed_since_message_start: bool,
    last_assistant_id: Option<String>,
    tool_names: HashMap<String, String>,
}

impl ClaudeParser {
    pub(crate) fn new() -> Self {
        Self {
            text: String::new(),
            saw_error: false,
            done_emitted: false,
            streamed_since_message_start: false,
            last_assistant_id: None,
            tool_names: HashMap::new(),
        }
    }

    fn mark_error(&mut self, message: String, emit: &mut dyn FnMut(ChatEvent)) {
        self.saw_error = true;
        emit(ChatEvent::Error(message));
    }

    /// Append assistant text under the shared response cap; returns false (and reports an error)
    /// when the cap would be exceeded.
    fn append_text(&mut self, text: &str, emit: &mut dyn FnMut(ChatEvent)) -> bool {
        if self.text.len().saturating_add(text.len()) > MAX_RESPONSE_BYTES {
            if !self.saw_error {
                self.mark_error(
                    format!("claude response exceeds {MAX_RESPONSE_BYTES} bytes"),
                    emit,
                );
            }
            return false;
        }
        self.text.push_str(text);
        true
    }

    fn remember_tool(&mut self, id: &str, name: &str) {
        if self.tool_names.len() < MAX_TRACKED_TOOLS || self.tool_names.contains_key(id) {
            self.tool_names.insert(id.to_string(), name.to_string());
        }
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
            "stream_event" => self.parse_stream_event(&value, emit),
            "assistant" => self.parse_assistant(&value, emit),
            "user" => self.parse_user(&value, emit),
            "result" => self.parse_result(&value, emit),
            "rate_limit_event" => {
                let status = value
                    .pointer("/rate_limit_info/status")
                    .and_then(Value::as_str)
                    .or_else(|| value.get("status").and_then(Value::as_str));
                let text = match status {
                    Some(s) => format!("Rate limit: {s}"),
                    None => "Rate limit event".to_string(),
                };
                emit(ChatEvent::Status(text));
            }
            _ => {}
        }
    }

    fn parse_stream_event(&mut self, value: &Value, emit: &mut dyn FnMut(ChatEvent)) {
        let Some(event) = value.get("event") else {
            return;
        };
        let event_type = event.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "message_start" => {
                self.streamed_since_message_start = false;
            }
            "content_block_delta" => {
                let Some(delta) = event.get("delta") else {
                    return;
                };
                let delta_type = delta.get("type").and_then(Value::as_str).unwrap_or("");
                match delta_type {
                    "text_delta" => {
                        if let Some(text) = delta.get("text").and_then(Value::as_str)
                            && !text.is_empty()
                        {
                            self.streamed_since_message_start = true;
                            if self.append_text(text, emit) {
                                emit(ChatEvent::Delta(text.to_string()));
                            }
                        }
                    }
                    "thinking_delta" => {
                        if let Some(text) = delta.get("thinking").and_then(Value::as_str)
                            && !text.is_empty()
                        {
                            emit(ChatEvent::Thought(text.to_string()));
                        }
                    }
                    _ => {}
                }
            }
            "content_block_start" => {
                let Some(block) = event.get("content_block") else {
                    return;
                };
                if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                    let id = block
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let name = block
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("tool")
                        .to_string();
                    if !id.is_empty() {
                        self.remember_tool(&id, &name);
                    }
                    emit(ChatEvent::Tool(ToolActivity {
                        name,
                        detail: input_detail(block.get("input")),
                        status: ToolStatus::Running,
                        result: String::new(),
                    }));
                }
            }
            _ => {}
        }
    }

    fn parse_assistant(&mut self, value: &Value, emit: &mut dyn FnMut(ChatEvent)) {
        let Some(message) = value.get("message") else {
            return;
        };
        let message_id = message
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if !message_id.is_empty() && self.last_assistant_id.as_deref() == Some(message_id.as_str())
        {
            return;
        }
        if !message_id.is_empty() {
            self.last_assistant_id = Some(message_id);
        }
        let Some(blocks) = message.get("content").and_then(Value::as_array) else {
            return;
        };
        let synthetic = message.get("model").and_then(Value::as_str) == Some("<synthetic>");
        let mut assistant_text = String::new();
        for block in blocks {
            let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
            match block_type {
                "text" => {
                    let text = block.get("text").and_then(Value::as_str).unwrap_or("");
                    if !text.is_empty() {
                        assistant_text.push_str(text);
                        if !self.streamed_since_message_start && self.append_text(text, emit) {
                            emit(ChatEvent::Delta(text.to_string()));
                        }
                    }
                }
                "tool_use" => {
                    let id = block
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let name = block
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("tool")
                        .to_string();
                    if !id.is_empty() && self.tool_names.contains_key(&id) {
                        continue;
                    }
                    if !id.is_empty() {
                        self.remember_tool(&id, &name);
                    }
                    emit(ChatEvent::Tool(ToolActivity {
                        name,
                        detail: input_detail(block.get("input")),
                        status: ToolStatus::Running,
                        result: String::new(),
                    }));
                }
                _ => {}
            }
        }
        if synthetic && !assistant_text.is_empty() && looks_like_limit(&assistant_text) {
            self.mark_error(truncate_chars(&assistant_text, ERROR_TEXT_CHARS), emit);
        }
    }

    fn parse_user(&mut self, value: &Value, emit: &mut dyn FnMut(ChatEvent)) {
        let Some(message) = value.get("message") else {
            return;
        };
        let Some(blocks) = message.get("content").and_then(Value::as_array) else {
            return;
        };
        for block in blocks {
            if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            let tool_id = block
                .get("tool_use_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let name = self
                .tool_names
                .get(tool_id)
                .cloned()
                .unwrap_or_else(|| "tool".to_string());
            let is_error = block
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let result_text = tool_result_text(block.get("content").unwrap_or(&Value::Null));
            let detail = truncate_chars(&result_text, 200);
            emit(ChatEvent::Tool(ToolActivity {
                name,
                detail,
                status: if is_error {
                    ToolStatus::Error
                } else {
                    ToolStatus::Done
                },
                result: truncate_chars(&result_text, 2_000),
            }));
        }
    }

    fn parse_result(&mut self, value: &Value, emit: &mut dyn FnMut(ChatEvent)) {
        let usage = value.get("usage").filter(|u| u.is_object());
        if let Some(usage) = usage {
            let numbers = usage_numbers(usage);
            let mut cost_usd = numbers.cost_usd;
            if cost_usd == 0.0 {
                cost_usd = value_f64(value.get("total_cost_usd"));
            }
            emit(ChatEvent::Usage {
                input_tokens: numbers.input_tokens,
                output_tokens: numbers.output_tokens,
                cached_input_tokens: numbers.cached_input_tokens,
                cost_usd,
            });
        } else if let Some(cost) = value.get("total_cost_usd") {
            emit(ChatEvent::Usage {
                input_tokens: 0,
                output_tokens: 0,
                cached_input_tokens: 0,
                cost_usd: value_f64(Some(cost)),
            });
        }
        let result_text = value
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let is_error = value
            .get("is_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let terminal_reason = value
            .get("terminal_reason")
            .and_then(Value::as_str)
            .unwrap_or("");
        let subtype = value.get("subtype").and_then(Value::as_str).unwrap_or("");
        // Only structured failure fields count here: a successful answer that discusses rate
        // limits must not be turned into an error by a substring match.
        let failed = is_error || terminal_reason == "api_error" || subtype.contains("error");
        if failed {
            let message = if result_text.trim().is_empty() {
                let mut parts = vec!["claude reported an error".to_string()];
                if !terminal_reason.is_empty() {
                    parts.push(format!("({terminal_reason})"));
                }
                parts.join(" ")
            } else {
                truncate_chars(&result_text, ERROR_TEXT_CHARS)
            };
            self.done_emitted = true;
            self.mark_error(message, emit);
            return;
        }
        let text = if self.text.is_empty() {
            if result_text.is_empty() {
                String::new()
            } else if self.append_text(&result_text, emit) {
                result_text
            } else {
                String::new()
            }
        } else {
            self.text.clone()
        };
        self.done_emitted = true;
        emit(ChatEvent::Done { text });
    }
}

impl Default for ClaudeParser {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn send_claude(
    executable: &Path,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    check_cancel(request, emit)?;
    // With an approval channel the CLI runs under the stream-json control protocol, so permission
    // prompts, questions and plan reviews reach the user; without one it runs one-shot.
    if let Some(err) = full_access_refusal(request) {
        return fail(emit, err);
    }
    if request.approval.is_some() {
        return crate::agentproto::claude::send_claude_stream(executable, request, emit);
    }
    if let Err(err) = refuse_unapprovable(request, "Claude Code") {
        return fail(emit, err);
    }
    let prompt = build_prompt(&request.system, &request.messages, PROMPT_HISTORY);
    let mut cmd = Command::new(executable);
    cmd.args(command_args(request));
    let child = match StreamingChild::spawn(cmd, Some(&prompt)) {
        Ok(child) => child,
        Err(err) => return fail(emit, err),
    };
    let mut parser = ClaudeParser::new();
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
        return Err(ProviderError::Api("claude reported an error".to_string()));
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
            format!("claude exited with status {code}")
        } else {
            format!("claude exited with status {code}: {stderr}")
        };
        return fail(emit, ProviderError::Api(detail));
    }
    if !parser.done_emitted {
        emit(ChatEvent::Done { text: parser.text });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulated_text_and_tool_ids_are_bounded() {
        let mut parser = ClaudeParser::new();
        let mut events = Vec::new();
        let big = "x".repeat(MAX_RESPONSE_BYTES / 2 + 2);
        for _ in 0..2 {
            let line = serde_json::json!({
                "type": "stream_event",
                "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": big}}
            })
            .to_string();
            parser.parse_line(&line, &mut |event| events.push(event));
        }
        assert!(
            parser.saw_error,
            "stream beyond the cap must report an error"
        );
        assert!(parser.text.len() <= MAX_RESPONSE_BYTES);
        let mut tools = ClaudeParser::new();
        for index in 0..MAX_TRACKED_TOOLS + 50 {
            let line = serde_json::json!({
                "type": "content_block_start",
                "content_block": {"type": "tool_use", "id": format!("t{index}"), "name": "x"}
            })
            .to_string();
            tools.parse_line(&line, &mut |_| {});
        }
        let mut events = Vec::new();
        for index in 0..MAX_TRACKED_TOOLS + 50 {
            let line = serde_json::json!({
                "type": "stream_event",
                "event": {"type": "content_block_start", "content_block": {"type": "tool_use", "id": format!("u{index}"), "name": "y"}}
            })
            .to_string();
            tools.parse_line(&line, &mut |event| events.push(event));
        }
        assert!(
            tools.tool_names.len() <= MAX_TRACKED_TOOLS,
            "tool_names grew to {}",
            tools.tool_names.len()
        );
    }
}
