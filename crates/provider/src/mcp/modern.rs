//! MCP revision 2026-07-28, shared by both transports.
//!
//! A modern server has no handshake: every request names its revision and the client's
//! capabilities in `_meta`, and every result says what it is (`resultType`). A server that needs
//! something from the user answers `input_required` and the request is sent again with the answers
//! (multi round-trip requests). A slow tool call may answer `task`: the client polls it, and hands
//! over the answers it asks for, until it ends (the `io.modelcontextprotocol/tasks` extension).

use super::error::McpError;
use crate::agentproto::ask::{elicitation_content, questions_from_elicitation};
use crate::config::{truncate_bytes, truncate_chars};
use crate::native::escape_controls;
use crate::types::{
    AgentQuestion, ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalRequest, QuestionOption,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// The revision of the stateless protocol this client speaks.
pub(super) const MODERN_VERSION: &str = "2026-07-28";

pub(super) const TASKS_EXTENSION: &str = "io.modelcontextprotocol/tasks";

/// JSON-RPC codes a modern server answers with.
const HEADER_MISMATCH: i64 = -32020;
const MISSING_CAPABILITY: i64 = -32021;
const UNSUPPORTED_VERSION: i64 = -32022;

/// How often one request may come back asking for more.
const MAX_ROUNDS: usize = 8;
/// Questions one result may ask at once.
const MAX_INPUT_REQUESTS: usize = 8;
const MAX_STATE_BYTES: usize = 64 * 1024;
const MAX_TASK_ID_BYTES: usize = 512;
const MAX_MESSAGE_CHARS: usize = 2_000;
const MAX_URL_CHARS: usize = 2_048;
/// Longest a turn waits for one task.
const MAX_TASK_WAIT: Duration = Duration::from_secs(60 * 60);
const DEFAULT_POLL: Duration = Duration::from_secs(1);
const MIN_POLL: Duration = Duration::from_millis(50);
const MAX_POLL: Duration = Duration::from_secs(30);
/// Pause before repeating a request the server answered with only its own state.
const STATE_RETRY_PAUSE: Duration = Duration::from_millis(250);
/// Lists are not read again sooner than this, however short the server says they stay fresh.
const MIN_TTL: Duration = Duration::from_secs(5);

/// What a transport does for this module: one request and its answer.
pub(super) trait Session {
    /// Whether the server speaks [`MODERN_VERSION`].
    fn is_modern(&self) -> bool;
    /// One request with the method's own parameters; a modern session adds `_meta`.
    fn round_trip(
        &mut self,
        method: &str,
        params: Value,
        capabilities: Value,
    ) -> Result<Value, McpError>;
    /// Send a request whose answer nobody waits for.
    fn send_and_forget(&mut self, method: &str, params: Value, capabilities: Value);
}

/// Who answers a server while one of its requests runs.
pub(super) struct Interaction<'a> {
    pub(super) server: &'a str,
    /// The turn's approval hook; `None` when nobody can be asked.
    pub(super) ask: Option<&'a ApprovalHook>,
    /// Receives one line when a task says something new.
    pub(super) progress: &'a mut dyn FnMut(String),
}

/// `params` with the per-request metadata a modern server requires.
pub(super) fn with_meta(params: Value, capabilities: Value) -> Value {
    let mut params = match params {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    params.insert(
        "_meta".to_string(),
        json!({
            "io.modelcontextprotocol/protocolVersion": MODERN_VERSION,
            "io.modelcontextprotocol/clientInfo": {
                "name": "lumen",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "io.modelcontextprotocol/clientCapabilities": capabilities,
        }),
    );
    Value::Object(params)
}

/// Which protocol a server speaks, judged from its answer to `server/discover`.
#[derive(Debug, PartialEq)]
pub(super) enum Era {
    /// Stateless; holds the discovery result.
    Modern(Value),
    /// Wants the `initialize` handshake.
    Legacy,
}

/// Anything that is not a recognised modern answer marks a legacy server (the specification's
/// backward-compatibility rule); `legacy` lists the handshake revisions this client speaks.
pub(super) fn judge_probe(
    outcome: Result<Value, McpError>,
    legacy: &[&str],
) -> Result<Era, McpError> {
    let speaks = |versions: &[String]| versions.iter().any(|v| legacy.contains(&v.as_str()));
    let unsupported = |versions: &[String]| {
        McpError::Protocol(format!(
            "server speaks MCP {}; this client supports {MODERN_VERSION}, {}",
            truncate_chars(&versions.join(", "), 200),
            legacy.join(", ")
        ))
    };
    match outcome {
        Ok(result) => {
            let Some(versions) = result.get("supportedVersions").and_then(Value::as_array) else {
                return Ok(Era::Legacy);
            };
            let versions: Vec<String> = versions
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            if versions.iter().any(|v| v == MODERN_VERSION) {
                Ok(Era::Modern(result))
            } else if speaks(&versions) {
                Ok(Era::Legacy)
            } else {
                Err(unsupported(&versions))
            }
        }
        Err(McpError::Rpc {
            code: UNSUPPORTED_VERSION,
            supported,
            ..
        }) => {
            if speaks(&supported) {
                Ok(Era::Legacy)
            } else {
                Err(unsupported(&supported))
            }
        }
        Err(
            err @ McpError::Rpc {
                code: HEADER_MISMATCH | MISSING_CAPABILITY,
                ..
            },
        ) => Err(err),
        Err(_) => Ok(Era::Legacy),
    }
}

/// Whether `err` says the request's mirrored headers did not match what the server expects.
pub(super) fn is_header_mismatch(err: &McpError) -> bool {
    matches!(
        err,
        McpError::Rpc {
            code: HEADER_MISMATCH,
            ..
        }
    )
}

/// When the lists read from a modern server stop being fresh (`ttlMs`). Without
/// `subscriptions/listen` this is how a changed list is noticed.
#[derive(Debug, Default)]
pub(super) struct Freshness {
    until: Option<Instant>,
}

impl Freshness {
    /// A whole list was just read; its pages stay fresh for `ttl_ms`.
    pub(super) fn record(&mut self, ttl_ms: u64) {
        self.until = Instant::now().checked_add(Duration::from_millis(ttl_ms).max(MIN_TTL));
    }

    /// True once after the list went stale. Should reading it again fail, it is due again
    /// after the shortest lifetime, not never.
    pub(super) fn take_stale(&mut self) -> bool {
        let now = Instant::now();
        let stale = self.until.is_some_and(|until| now >= until);
        if stale {
            self.until = now.checked_add(MIN_TTL);
        }
        stale
    }
}

/// The `resultType` of a modern result; absent means complete.
fn result_type(result: &Value) -> &str {
    result
        .get("resultType")
        .and_then(Value::as_str)
        .unwrap_or("complete")
}

/// A result that must be final: what lists and other plain requests return.
pub(super) fn complete(method: &str, result: Value) -> Result<Value, McpError> {
    match result_type(&result) {
        "complete" => Ok(result),
        other => Err(McpError::Protocol(format!(
            "{method}: server answered with an unexpected result type '{}'",
            escape_controls(&truncate_chars(other, 40))
        ))),
    }
}

fn capabilities(method: &str, interaction: &Interaction<'_>) -> Value {
    let mut capabilities = Map::new();
    if interaction.ask.is_some() {
        capabilities.insert("elicitation".to_string(), json!({"form": {}, "url": {}}));
    }
    if method == "tools/call" || method.starts_with("tasks/") {
        capabilities.insert("extensions".to_string(), json!({ TASKS_EXTENSION: {} }));
    }
    Value::Object(capabilities)
}

fn cancelled() -> bool {
    crate::native::cancel_current().is_some_and(|flag| flag.load(Ordering::Relaxed))
}

/// Sleep for `pause`, looking for Stop.
fn pause(pause: Duration) -> Result<(), McpError> {
    let until = Instant::now() + pause;
    loop {
        if cancelled() {
            return Err("MCP request cancelled".into());
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

/// Run a request that may ask for input or become a task, and return its final result. `method` is
/// one of `tools/call`, `resources/read` and `prompts/get`.
pub(super) fn drive(
    session: &mut dyn Session,
    method: &str,
    params: Value,
    interaction: &mut Interaction<'_>,
) -> Result<Value, McpError> {
    if !session.is_modern() {
        return session.round_trip(method, params, json!({}));
    }
    let capabilities = capabilities(method, interaction);
    let mut current = params.clone();
    for _round in 0..MAX_ROUNDS {
        let result = session.round_trip(method, current, capabilities.clone())?;
        match result_type(&result) {
            "complete" => return Ok(result),
            "task" if method == "tools/call" => {
                return follow_task(session, &result, interaction);
            }
            "input_required" => {}
            _ => return complete(method, result),
        }
        let requests = result
            .get("inputRequests")
            .and_then(Value::as_object)
            .filter(|requests| !requests.is_empty());
        let state = result.get("requestState").and_then(Value::as_str);
        if requests.is_none() && state.is_none() {
            return Err(McpError::Protocol(format!(
                "{method}: server asked for input without saying what"
            )));
        }
        if state.is_some_and(|state| state.len() > MAX_STATE_BYTES) {
            return Err(McpError::Protocol(format!(
                "{method}: the server's request state is too large"
            )));
        }
        current = params.clone();
        let Some(map) = current.as_object_mut() else {
            return Err(McpError::Protocol(format!("{method}: invalid parameters")));
        };
        match requests {
            Some(requests) => {
                let responses = answer(requests.iter(), interaction)?;
                map.insert("inputResponses".to_string(), Value::Object(responses));
            }
            None => pause(STATE_RETRY_PAUSE)?,
        }
        if let Some(state) = state {
            map.insert("requestState".to_string(), Value::String(state.to_string()));
        }
        if cancelled() {
            return Err(format!("MCP request '{method}' cancelled").into());
        }
    }
    Err(McpError::Protocol(format!(
        "{method}: server still asks for input after {MAX_ROUNDS} rounds"
    )))
}

/// Poll the task `created` until it ends.
fn follow_task(
    session: &mut dyn Session,
    created: &Value,
    interaction: &mut Interaction<'_>,
) -> Result<Value, McpError> {
    let id = created
        .get("taskId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= MAX_TASK_ID_BYTES)
        .ok_or_else(|| McpError::Protocol("MCP task has no usable id".to_string()))?
        .to_string();
    let outcome = poll_task(session, created.clone(), &id, interaction);
    // A task the turn gives up on is told to stop; the server decides what that means.
    if outcome.is_err() {
        let capabilities = capabilities("tasks/cancel", interaction);
        session.send_and_forget("tasks/cancel", json!({"taskId": id}), capabilities);
    }
    outcome?
}

/// The outer error means the task is abandoned; the inner one is how the task ended.
fn poll_task(
    session: &mut dyn Session,
    mut state: Value,
    id: &str,
    interaction: &mut Interaction<'_>,
) -> Result<Result<Value, McpError>, McpError> {
    let started = Instant::now();
    let capabilities = capabilities("tasks/get", interaction);
    let mut answered: BTreeSet<String> = BTreeSet::new();
    let mut said = String::new();
    loop {
        let server = escape_controls(&truncate_chars(interaction.server, 64));
        let note = state
            .get("statusMessage")
            .and_then(Value::as_str)
            .map(|text| escape_controls(&truncate_chars(text, 200)))
            .unwrap_or_default();
        match state.get("status").and_then(Value::as_str) {
            Some("completed") => {
                return Ok(state
                    .get("result")
                    .filter(|result| result.is_object())
                    .cloned()
                    .ok_or_else(|| {
                        McpError::Protocol("MCP task completed without a result".to_string())
                    }));
            }
            Some("failed") => {
                let message = state
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error");
                return Ok(Err(McpError::Message(format!(
                    "MCP task failed: {}",
                    truncate_bytes(message, 2_000)
                ))));
            }
            Some("cancelled") => {
                return Ok(Err(McpError::Message(format!(
                    "MCP task was cancelled by the server {note}"
                ))));
            }
            Some("working") => {
                let line = format!("MCP server '{server}': task running {note}");
                if line != said {
                    (interaction.progress)(line.trim_end().to_string());
                    said = line;
                }
            }
            Some("input_required") => {
                let waiting: Vec<(&String, &Value)> = state
                    .get("inputRequests")
                    .and_then(Value::as_object)
                    .map(|requests| {
                        requests
                            .iter()
                            .filter(|(key, _)| !answered.contains(*key))
                            .collect()
                    })
                    .unwrap_or_default();
                if !waiting.is_empty() {
                    if answered.len() + waiting.len() > MAX_INPUT_REQUESTS * MAX_ROUNDS {
                        return Err(McpError::Protocol(
                            "MCP task asks for input too many times".to_string(),
                        ));
                    }
                    let keys: Vec<String> = waiting.iter().map(|(key, _)| (*key).clone()).collect();
                    let responses = answer(waiting.into_iter(), interaction)?;
                    if cancelled() {
                        return Err("MCP request 'tools/call' cancelled".into());
                    }
                    complete(
                        "tasks/update",
                        session.round_trip(
                            "tasks/update",
                            json!({"taskId": id, "inputResponses": responses}),
                            capabilities.clone(),
                        )?,
                    )?;
                    answered.extend(keys);
                }
            }
            other => {
                return Err(McpError::Protocol(format!(
                    "MCP task has an unknown status '{}'",
                    escape_controls(&truncate_chars(other.unwrap_or("none"), 40))
                )));
            }
        }
        let lifetime = state
            .get("ttlMs")
            .and_then(Value::as_u64)
            .map_or(MAX_TASK_WAIT, Duration::from_millis)
            .min(MAX_TASK_WAIT);
        if started.elapsed() >= lifetime {
            return Err(McpError::Timeout(format!(
                "MCP task timed out after {}s",
                lifetime.as_secs()
            )));
        }
        let interval = state
            .get("pollIntervalMs")
            .and_then(Value::as_u64)
            .map_or(DEFAULT_POLL, Duration::from_millis)
            .clamp(MIN_POLL, MAX_POLL);
        pause(interval)?;
        state = complete(
            "tasks/get",
            session.round_trip("tasks/get", json!({"taskId": id}), capabilities.clone())?,
        )?;
    }
}

fn answer<'r>(
    requests: impl Iterator<Item = (&'r String, &'r Value)>,
    interaction: &Interaction<'_>,
) -> Result<Map<String, Value>, McpError> {
    let mut responses = Map::new();
    for (key, request) in requests {
        if responses.len() >= MAX_INPUT_REQUESTS {
            return Err(McpError::Protocol(
                "MCP server asks too many things at once".to_string(),
            ));
        }
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        if method != "elicitation/create" {
            return Err(McpError::Protocol(format!(
                "MCP server asked for '{}', which Lumen does not offer",
                escape_controls(&truncate_chars(method, 60))
            )));
        }
        let Some(ask) = interaction.ask else {
            return Err(McpError::Message(
                "MCP server needs input from the user, and nobody can be asked here".to_string(),
            ));
        };
        let params = request.get("params").cloned().unwrap_or_default();
        responses.insert(key.clone(), elicit(interaction.server, &params, ask));
    }
    Ok(responses)
}

/// Ask the user what one `elicitation/create` wants and shape the answer.
fn elicit(server: &str, params: &Value, ask: &ApprovalHook) -> Value {
    let server = escape_controls(&truncate_chars(server, 64));
    let message = escape_controls(&truncate_chars(
        params.get("message").and_then(Value::as_str).unwrap_or(""),
        MAX_MESSAGE_CHARS,
    ));
    let request = |tool: &str, detail: String, kind: ApprovalKind| {
        let mut request = ApprovalRequest {
            kind,
            ..ApprovalRequest::tool(tool, detail)
        };
        // Only a person may answer: no mode, saved rule or unattended hook.
        request.context.explicit = true;
        request
    };
    let detail = truncate_chars(&format!("MCP server '{server}': {message}"), 400);
    match params.get("mode").and_then(Value::as_str) {
        Some("url") => {
            let url = params.get("url").and_then(Value::as_str).unwrap_or("");
            let Some(host) = web_host(url) else {
                return json!({"action": "decline"});
            };
            let instructions = format!(
                "MCP server '{server}' asks you to open a page yourself, on {host}:\n{url}\n\n{message}"
            );
            match ask(request(
                "wait_for_user",
                detail,
                ApprovalKind::ManualStep { instructions },
            )) {
                ApprovalDecision::Approve | ApprovalDecision::ApproveAlways => {
                    json!({"action": "accept"})
                }
                _ => json!({"action": "decline"}),
            }
        }
        None | Some("form") => {
            let Some(schema) = params.get("requestedSchema").and_then(visible_schema) else {
                return json!({"action": "decline"});
            };
            let asked = format!("MCP server '{server}': {message}");
            let mut questions = questions_from_elicitation(&asked, &schema);
            let confirm_only = questions.is_empty();
            if confirm_only {
                questions = vec![confirmation(asked)];
            }
            match ask(request(
                "ask_user",
                detail,
                ApprovalKind::Questions(questions.clone()),
            )) {
                ApprovalDecision::Answers(answers) if confirm_only => {
                    let yes = answers
                        .iter()
                        .any(|answer| answer.answers.iter().any(|value| value == "Yes"));
                    if yes {
                        json!({"action": "accept", "content": {}})
                    } else {
                        json!({"action": "decline"})
                    }
                }
                ApprovalDecision::Answers(answers) => json!({
                    "action": "accept",
                    "content": elicitation_content(&schema, &questions, &answers),
                }),
                ApprovalDecision::Deny | ApprovalDecision::DenyWith(_) => {
                    json!({"action": "decline"})
                }
                _ => json!({"action": "cancel"}),
            }
        }
        Some(_) => json!({"action": "decline"}),
    }
}

/// The question for a schema with no fields: the server only asks to go ahead.
fn confirmation(question: String) -> AgentQuestion {
    let option = |label: &str| QuestionOption {
        label: label.to_string(),
        description: String::new(),
        preview: None,
    };
    AgentQuestion {
        id: "confirm".to_string(),
        question,
        options: vec![option("Yes"), option("No")],
        ..AgentQuestion::default()
    }
}

/// `schema` with its display texts escaped. Field names and values go back to the server as they
/// are, so a schema that hides control characters in them is refused.
fn visible_schema(schema: &Value) -> Option<Value> {
    fn hidden(value: &Value) -> bool {
        match value {
            Value::String(text) => escape_controls(text) != *text,
            Value::Array(items) => items.iter().any(hidden),
            Value::Object(map) => map.values().any(hidden),
            _ => false,
        }
    }
    fn walk(value: &Value) -> Option<Value> {
        Some(match value {
            Value::Object(map) => {
                let mut out = Map::new();
                for (key, item) in map {
                    if escape_controls(key) != *key
                        || (matches!(key.as_str(), "enum" | "const") && hidden(item))
                    {
                        return None;
                    }
                    let item = match (key.as_str(), item) {
                        ("enum" | "const", _) => item.clone(),
                        (_, Value::String(text)) => {
                            Value::String(escape_controls(&truncate_chars(text, MAX_MESSAGE_CHARS)))
                        }
                        _ => walk(item)?,
                    };
                    out.insert(key.clone(), item);
                }
                Value::Object(out)
            }
            Value::Array(items) => Value::Array(items.iter().map(walk).collect::<Option<_>>()?),
            Value::String(text) => Value::String(escape_controls(text)),
            other => other.clone(),
        })
    }
    schema.is_object().then(|| walk(schema)).flatten()
}

/// The host of an `http(s)` address that can be shown to the user truthfully.
fn web_host(url: &str) -> Option<&str> {
    if url.chars().count() > MAX_URL_CHARS
        || url.chars().any(char::is_whitespace)
        || escape_controls(url) != url
        || url.contains('\\')
    {
        return None;
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // `user@host` reads as if `user` were the site.
    (!authority.is_empty() && !authority.contains('@') && authority.is_ascii()).then_some(authority)
}

/// Parameters a tool's schema asks to be repeated as `Mcp-Param-*` headers: header name and the
/// property path holding the value. `Err` names why the tool must not be offered over HTTP.
pub(super) fn header_parameters(schema: &Value) -> Result<Vec<(String, Vec<String>)>, String> {
    fn annotations(value: &Value) -> usize {
        match value {
            Value::Object(map) => map
                .iter()
                .map(|(key, item)| match key.as_str() {
                    "x-mcp-header" => 1,
                    "properties" | "$defs" | "definitions" | "patternProperties" => item
                        .as_object()
                        .map_or(0, |named| named.values().map(annotations).sum()),
                    "default" | "examples" | "const" | "enum" => 0,
                    _ => annotations(item),
                })
                .sum(),
            Value::Array(items) => items.iter().map(annotations).sum(),
            _ => 0,
        }
    }
    fn walk(
        schema: &Value,
        path: &mut Vec<String>,
        found: &mut Vec<(String, Vec<String>)>,
    ) -> Result<(), String> {
        let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
            return Ok(());
        };
        for (key, property) in properties {
            path.push(key.clone());
            if let Some(annotation) = property.get("x-mcp-header") {
                let name = annotation
                    .as_str()
                    .filter(|name| {
                        !name.is_empty()
                            && name.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
                            })
                    })
                    .ok_or("x-mcp-header is not a header name")?;
                let kind = property.get("type").and_then(Value::as_str);
                if !matches!(kind, Some("string" | "integer" | "boolean")) {
                    return Err("x-mcp-header on a parameter that is not a plain value".to_string());
                }
                if found
                    .iter()
                    .any(|(known, _)| known.eq_ignore_ascii_case(name))
                {
                    return Err("two parameters use the same x-mcp-header".to_string());
                }
                found.push((name.to_string(), path.clone()));
            }
            walk(property, path, found)?;
            path.pop();
        }
        Ok(())
    }
    let mut found = Vec::new();
    walk(schema, &mut Vec::new(), &mut found)?;
    if annotations(schema) != found.len() {
        return Err("x-mcp-header outside a plain property".to_string());
    }
    Ok(found)
}

/// A value as a header field, Base64-wrapped when it cannot travel as plain ASCII.
pub(super) fn header_value(text: &str) -> String {
    let plain = text.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
        && text.trim() == text
        && !(text.starts_with("=?base64?") && text.ends_with("?="));
    if plain {
        text.to_string()
    } else {
        format!(
            "=?base64?{}?=",
            crate::images::base64_encode(text.as_bytes())
        )
    }
}

/// The header text of one annotated argument; `None` when the header is left out.
pub(super) fn parameter_text(arguments: &Value, path: &[String]) -> Option<String> {
    const SAFE: i64 = (1 << 53) - 1;
    let value = path
        .iter()
        .try_fold(arguments, |value, key| value.get(key))?;
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => number
            .as_i64()
            .filter(|number| (-SAFE..=SAFE).contains(number))
            .map(|number| number.to_string()),
        _ => None,
    }
}

#[cfg(test)]
#[path = "modern_unit_tests.rs"]
mod tests;
