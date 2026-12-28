//! MCP Streamable HTTP transport (2025-03-26+).
//!
//! One POST carries one JSON-RPC message. The server answers with either a single
//! `application/json` body or a `text/event-stream` whose events contain the answer (and possibly
//! requests/notifications of its own). `initialize` returns `Mcp-Session-Id`; every later request
//! echoes it. Requests and responses use the same bounded JSON-RPC helpers as stdio.

use super::error::McpError;
use super::jsonrpc::RequestId;
use crate::mcp::config::{McpServerConfig, without_userinfo};
use crate::mcp::content::{
    MAX_PROMPTS, MAX_RESOURCES, McpPrompt, McpResource, extract_prompt_messages,
    extract_resource_contents, parse_prompt, parse_resource,
};
use crate::mcp::jsonrpc::{
    Incoming, MAX_MESSAGE_BYTES, PROTOCOL_VERSION, SUPPORTED_VERSIONS, extract_tool_result,
    initialize_params, match_response, notification_message, reply_to_server_request,
    request_message, rpc_error, tools_call_params, tools_list_params, unbatch,
};
use crate::mcp::manager::{MAX_TOOL_PAGES, MAX_TOOLS, McpTool, parse_tool};
use crate::mcp::modern::{self, Era, Freshness, Interaction, MODERN_VERSION, Session};
use crate::mcp::redact::redact;
use crate::sse::SseReader;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufReader, Read};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

pub(super) const MAX_SESSION_ID_BYTES: usize = 256;
pub(super) const SESSION_HEADER: &str = "Mcp-Session-Id";

/// How often a waiting request looks for Stop.
const CANCEL_POLL: Duration = Duration::from_millis(50);
/// How long an answered event stream is still read for notifications that follow the answer.
const TRAILING_GRACE: Duration = Duration::from_millis(100);

/// What the exchange thread reports about one POST.
enum Part {
    /// A 2xx status line and headers.
    Accepted {
        session: Option<String>,
    },
    /// Any other status, with its body.
    Refused {
        status: u16,
        body: String,
    },
    Message(Incoming),
}

fn timeout_for(method: &str) -> Duration {
    match method {
        "initialize" | "server/discover" => super::client::HANDSHAKE_TIMEOUT,
        "tools/list" => super::client::LIST_TIMEOUT,
        _ => super::client::CALL_TIMEOUT,
    }
}

pub(super) struct McpHttpClient {
    agent: ureq::Agent,
    url: String,
    headers: Vec<(String, String)>,
    session_id: Option<String>,
    expired: bool,
    next_id: RequestId,
    secrets: Vec<String>,
    pub(super) protocol_version: String,
    pub(super) offers_tools: bool,
    pub(super) offers_resources: bool,
    pub(super) offers_prompts: bool,
    tools_dirty: bool,
    resources_dirty: bool,
    prompts_dirty: bool,
    tools_fresh: Freshness,
    resources_fresh: Freshness,
    prompts_fresh: Freshness,
    /// Arguments a modern server wants repeated as headers, by tool name.
    param_headers: BTreeMap<String, Vec<(String, Vec<String>)>>,
}

impl std::fmt::Debug for McpHttpClient {
    /// Header values, the session id and URL credentials are secrets: names and presence only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpHttpClient")
            .field("url", &without_userinfo(&self.url))
            .field(
                "headers",
                &self
                    .headers
                    .iter()
                    .map(|(name, _)| name)
                    .collect::<Vec<_>>(),
            )
            .field("session", &self.session_id.is_some())
            .field("next_id", &self.next_id)
            .field("protocol_version", &self.protocol_version)
            .field("offers_tools", &self.offers_tools)
            .field("offers_resources", &self.offers_resources)
            .field("offers_prompts", &self.offers_prompts)
            .field("tools_dirty", &self.tools_dirty)
            .field("resources_dirty", &self.resources_dirty)
            .field("prompts_dirty", &self.prompts_dirty)
            .finish_non_exhaustive()
    }
}

impl McpHttpClient {
    pub(super) fn connect(config: &McpServerConfig) -> Result<Self, McpError> {
        let Some(url) = config.url.clone() else {
            return Err(McpError::Message("MCP server has no url".to_string()));
        };
        let mut secrets: Vec<String> = config.headers.values().cloned().collect();
        if let Some((_, userinfo)) = url
            .split_once("//")
            .and_then(|(_, rest)| rest.split_once('@'))
        {
            secrets.push(userinfo.to_string());
        }
        let mut headers: Vec<(String, String)> = config
            .headers
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        // A server the user signed in to gets its token, unless a key is configured.
        if let Some(token) = super::auth::bearer_for(config) {
            headers.push(("Authorization".to_string(), format!("Bearer {token}")));
            secrets.push(token);
        }
        Ok(Self {
            agent: crate::http::new_agent(|config| {
                config
                    .timeout_connect(Some(crate::http::CONNECT_TIMEOUT))
                    .timeout_global(Some(super::client::CALL_TIMEOUT))
            }),
            url,
            headers,
            session_id: None,
            expired: false,
            next_id: RequestId::new(1),
            secrets,
            protocol_version: String::new(),
            offers_tools: false,
            offers_resources: false,
            offers_prompts: false,
            tools_dirty: false,
            resources_dirty: false,
            prompts_dirty: false,
            tools_fresh: Freshness::default(),
            resources_fresh: Freshness::default(),
            prompts_fresh: Freshness::default(),
            param_headers: BTreeMap::new(),
        })
    }

    /// False once the server forgot the session or refused the token: only a new connection,
    /// with a new handshake and a freshly read token, can recover.
    pub(super) fn is_alive(&mut self) -> bool {
        !self.expired
    }

    pub(super) fn take_tools_dirty(&mut self) -> bool {
        std::mem::take(&mut self.tools_dirty) | self.tools_fresh.take_stale()
    }

    pub(super) fn take_resources_dirty(&mut self) -> bool {
        std::mem::take(&mut self.resources_dirty) | self.resources_fresh.take_stale()
    }

    pub(super) fn take_prompts_dirty(&mut self) -> bool {
        std::mem::take(&mut self.prompts_dirty) | self.prompts_fresh.take_stale()
    }

    pub(super) fn redacted(&self, text: &str) -> String {
        redact(text, &self.secrets)
    }

    /// Find out which protocol the server speaks: a modern `server/discover` first, the
    /// `initialize` handshake when it is not understood.
    pub(super) fn negotiate(&mut self) -> Result<(), McpError> {
        self.protocol_version = MODERN_VERSION.to_string();
        let params = modern::with_meta(json!({}), json!({}));
        let probe = self.request("server/discover", params);
        if self.expired {
            // A refused token: the handshake would be refused too.
            return probe.map(drop);
        }
        match modern::judge_probe(probe, &SUPPORTED_VERSIONS)? {
            Era::Modern(result) => {
                self.adopt_capabilities(&result);
                Ok(())
            }
            Era::Legacy => {
                self.protocol_version.clear();
                self.initialize()
            }
        }
    }

    fn adopt_capabilities(&mut self, result: &Value) {
        self.offers_tools = result
            .pointer("/capabilities/tools")
            .is_some_and(Value::is_object);
        self.offers_resources = result
            .pointer("/capabilities/resources")
            .is_some_and(Value::is_object);
        self.offers_prompts = result
            .pointer("/capabilities/prompts")
            .is_some_and(Value::is_object);
    }

    pub(super) fn initialize(&mut self) -> Result<(), McpError> {
        let result = self.request("initialize", initialize_params())?;
        let version = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .ok_or("initialize result has no protocolVersion")?;
        if !SUPPORTED_VERSIONS.contains(&version) {
            return Err(format!(
                "server speaks MCP {version}; this client supports {}",
                SUPPORTED_VERSIONS.join(", ")
            )
            .into());
        }
        self.protocol_version = version.to_string();
        self.adopt_capabilities(&result);
        self.notify("notifications/initialized", json!({}))
    }

    fn request_builder(&self) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
        let mut builder = self
            .agent
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header(
                "MCP-Protocol-Version",
                if self.protocol_version.is_empty() {
                    PROTOCOL_VERSION
                } else {
                    &self.protocol_version
                },
            );
        for (name, value) in &self.headers {
            builder = builder.header(name, value);
        }
        if let Some(session) = &self.session_id {
            builder = builder.header(SESSION_HEADER, session);
        }
        builder
    }

    /// POST one message on a helper thread, so the caller can stop waiting at any time and can
    /// act on each event of a stream as it arrives. The thread ends with the response, with the
    /// request's timeout, or on its next report once the receiver is gone.
    fn post(
        &self,
        value: &Value,
        method: &str,
    ) -> Result<Receiver<Result<Part, String>>, McpError> {
        let payload = serde_json::to_vec(value)
            .map_err(|err| format!("failed to encode MCP message: {err}"))?;
        if payload.len() > MAX_MESSAGE_BYTES {
            return Err(format!("MCP request exceeds {MAX_MESSAGE_BYTES} bytes").into());
        }
        let timeout = timeout_for(method);
        let mut builder = self.request_builder();
        if self.is_modern() {
            for (name, value) in self.routing_headers(value, method) {
                builder = builder.header(name, value);
            }
        }
        let request = builder
            .config()
            .timeout_global(Some(timeout))
            // A tool may work for its whole budget before it says anything.
            .timeout_per_read(Some(timeout))
            .build();
        let (tx, rx) = mpsc::sync_channel(16);
        std::thread::Builder::new()
            .name("lumen-mcp-http".to_string())
            .spawn(move || {
                if let Err(err) = exchange(request.send(&payload), &tx) {
                    let _ = tx.send(Err(err));
                }
            })
            .map_err(|err| format!("failed to start MCP request thread: {err}"))?;
        Ok(rx)
    }

    /// The headers a modern server routes by, mirrored from the body.
    fn routing_headers(&self, message: &Value, method: &str) -> Vec<(String, String)> {
        let mut headers = vec![("Mcp-Method".to_string(), method.to_string())];
        let field = match method {
            "tools/call" | "prompts/get" => "name",
            "resources/read" => "uri",
            "tasks/get" | "tasks/update" | "tasks/cancel" => "taskId",
            _ => return headers,
        };
        let Some(name) = message
            .get("params")
            .and_then(|params| params.get(field))
            .and_then(Value::as_str)
        else {
            return headers;
        };
        headers.push(("Mcp-Name".to_string(), modern::header_value(name)));
        if method == "tools/call"
            && let Some(annotated) = self.param_headers.get(name)
            && let Some(arguments) = message.pointer("/params/arguments")
        {
            for (header, path) in annotated {
                if let Some(text) = modern::parameter_text(arguments, path) {
                    headers.push((format!("Mcp-Param-{header}"), modern::header_value(&text)));
                }
            }
        }
        headers
    }

    /// Send `value`. With `id` set, returns the matching answer, if the server gave one; without
    /// it, returns once the server accepted the message.
    fn exchange_value(
        &mut self,
        value: &Value,
        method: &str,
        id: Option<u64>,
    ) -> Result<Option<Value>, McpError> {
        let cancel = crate::native::cancel_current();
        let rx = self.post(value, method)?;
        let mut answer = None;
        let mut answered_at = None;
        loop {
            if cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Relaxed))
            {
                // Over modern HTTP, closing the response stream is the cancellation.
                if let Some(id) = id
                    && !self.is_modern()
                {
                    // Tell the server to stop; nobody waits for this to arrive.
                    let _ = self.post(
                        &notification_message(
                            "notifications/cancelled",
                            json!({"requestId": id, "reason": "stopped by the user"}),
                        ),
                        "notifications/cancelled",
                    );
                }
                return Err(format!("MCP request '{method}' cancelled").into());
            }
            if answered_at.is_some_and(|at: Instant| at.elapsed() >= TRAILING_GRACE) {
                return Ok(answer);
            }
            match rx.recv_timeout(CANCEL_POLL) {
                Ok(Ok(Part::Accepted { session })) => {
                    if let Some(session) = session
                        && !self.is_modern()
                    {
                        self.set_session(&session)?;
                    }
                    if id.is_none() {
                        return Ok(None);
                    }
                }
                Ok(Ok(Part::Refused { status, body })) => {
                    self.expired |= status == 401 || (status == 404 && self.session_id.is_some());
                    let text = self.redacted(&format!(
                        "MCP HTTP {status}: {}",
                        crate::wire::extract_api_error(&body)
                    ));
                    // A modern server explains a refusal with a JSON-RPC error.
                    let code = serde_json::from_str::<Value>(&body)
                        .ok()
                        .and_then(|body| body.get("error").map(rpc_error));
                    return Err(match code {
                        Some(McpError::Rpc {
                            code, supported, ..
                        }) => McpError::Rpc {
                            code,
                            text,
                            supported,
                        },
                        _ => McpError::Message(text),
                    });
                }
                Ok(Ok(Part::Message(Incoming::Message(message)))) => {
                    if let Some(outcome) = id.and_then(|id| match_response(&message, id)) {
                        answer =
                            Some(outcome.map_err(|err| err.map_text(|text| self.redacted(text)))?);
                        answered_at = Some(Instant::now());
                    } else {
                        self.handle_unsolicited(&message)?;
                    }
                }
                Ok(Ok(Part::Message(Incoming::Rejected(why)))) => {
                    return Err(format!("{method}: {why}").into());
                }
                Ok(Err(_)) if answer.is_some() => return Ok(answer),
                Ok(Err(why)) => return Err(McpError::Message(self.redacted(&why))),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(answer),
            }
        }
    }

    fn set_session(&mut self, session: &str) -> Result<(), McpError> {
        if session.is_empty()
            || session.len() > MAX_SESSION_ID_BYTES
            || !session.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
        {
            return Err(McpError::Message(
                "server sent an invalid Mcp-Session-Id".to_string(),
            ));
        }
        if let Some(existing) = &self.session_id
            && existing != session
        {
            return Err(McpError::Message(
                "server changed Mcp-Session-Id mid-session".to_string(),
            ));
        }
        self.session_id = Some(session.to_string());
        Ok(())
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<(), McpError> {
        let message = notification_message(method, params);
        self.exchange_value(&message, method, None)?;
        Ok(())
    }

    pub(super) fn request(&mut self, method: &str, params: Value) -> Result<Value, McpError> {
        let id = self.next_id.get();
        self.next_id = RequestId::new(id.wrapping_add(1).max(1));
        let message = request_message(id, method, params);
        let answer = self.exchange_value(&message, method, Some(id))?;
        Ok(answer.ok_or_else(|| format!("MCP {method} response contained no matching result"))?)
    }

    fn handle_unsolicited(&mut self, message: &Value) -> Result<(), McpError> {
        // A modern server sends no requests, and takes no responses.
        if !self.is_modern()
            && let Some(reply) = reply_to_server_request(message)
        {
            self.exchange_value(&reply, "response", None)?;
            return Ok(());
        }
        match message.get("method").and_then(Value::as_str) {
            Some("notifications/tools/list_changed") => self.tools_dirty = true,
            Some("notifications/resources/list_changed") => self.resources_dirty = true,
            Some("notifications/prompts/list_changed") => self.prompts_dirty = true,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn list_tools(&mut self) -> Result<Vec<McpTool>, McpError> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen_cursors = BTreeSet::new();
        self.param_headers.clear();
        for _page in 0..MAX_TOOL_PAGES {
            let result = self.list("tools/list", tools_list_params(cursor.as_deref()))?;
            let Some(items) = result.get("tools").and_then(Value::as_array) else {
                return Err(McpError::Message(
                    "tools/list result missing tools array".to_string(),
                ));
            };
            for item in items {
                if tools.len() >= MAX_TOOLS {
                    return Ok(tools);
                }
                if let Some(tool) = parse_tool(item)
                    && self.accept_headers(&tool)
                {
                    tools.push(tool);
                }
            }
            let next = result
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|next| !next.is_empty())
                .map(str::to_string);
            let Some(next) = next else {
                break;
            };
            if tools.len() >= MAX_TOOLS || !seen_cursors.insert(next.clone()) {
                break;
            }
            cursor = Some(next);
        }
        Ok(tools)
    }

    /// Note which arguments of `tool` travel as headers; false for a definition the
    /// specification says a client must not offer.
    fn accept_headers(&mut self, tool: &McpTool) -> bool {
        if !self.is_modern() {
            return true;
        }
        match modern::header_parameters(&tool.input_schema) {
            Ok(headers) => {
                if !headers.is_empty() {
                    self.param_headers.insert(tool.name.clone(), headers);
                }
                true
            }
            Err(_) => false,
        }
    }

    /// A list request: the answer is final.
    fn list(&mut self, method: &str, params: Value) -> Result<Value, McpError> {
        if !self.is_modern() {
            return self.request(method, params);
        }
        let result = self.request(method, modern::with_meta(params, json!({})))?;
        match method {
            "tools/list" => self.tools_fresh.record(&result),
            "resources/list" => self.resources_fresh.record(&result),
            _ => self.prompts_fresh.record(&result),
        }
        modern::complete(method, result)
    }

    pub(super) fn call_tool(
        &mut self,
        tool_name: &str,
        arguments: &Value,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        let params = tools_call_params(tool_name, arguments);
        let mut outcome = modern::drive(self, "tools/call", params.clone(), interaction);
        // The tool's headers changed since it was listed: read them and try once more.
        if outcome.as_ref().is_err_and(modern::is_header_mismatch) {
            self.list_tools()?;
            outcome = modern::drive(self, "tools/call", params, interaction);
        }
        let result = outcome.map_err(|err| err.map_text(|text| self.redacted(text)))?;
        extract_tool_result(&result)
            .map_err(|err| McpError::Message(self.redacted(&err.to_string())))
    }

    pub(super) fn list_resources(&mut self) -> Result<Vec<McpResource>, McpError> {
        let mut resources = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen_cursors = BTreeSet::new();
        for _page in 0..MAX_TOOL_PAGES {
            let result = self.list("resources/list", tools_list_params(cursor.as_deref()))?;
            let Some(items) = result.get("resources").and_then(Value::as_array) else {
                return Err(McpError::Message(
                    "resources/list result missing resources array".to_string(),
                ));
            };
            for item in items {
                if resources.len() >= MAX_RESOURCES {
                    return Ok(resources);
                }
                if let Some(resource) = parse_resource(item) {
                    resources.push(resource);
                }
            }
            let next = result
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|next| !next.is_empty())
                .map(str::to_string);
            let Some(next) = next else {
                break;
            };
            if resources.len() >= MAX_RESOURCES || !seen_cursors.insert(next.clone()) {
                break;
            }
            cursor = Some(next);
        }
        Ok(resources)
    }

    pub(super) fn read_resource(
        &mut self,
        uri: &str,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        let params = crate::mcp::content::resources_read_params(uri);
        let result = modern::drive(self, "resources/read", params, interaction)?;
        extract_resource_contents(&result)
            .map_err(|err| McpError::Message(self.redacted(&err.to_string())))
    }

    pub(super) fn list_prompts(&mut self) -> Result<Vec<McpPrompt>, McpError> {
        let mut prompts = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen_cursors = BTreeSet::new();
        for _page in 0..MAX_TOOL_PAGES {
            let result = self.list("prompts/list", tools_list_params(cursor.as_deref()))?;
            let Some(items) = result.get("prompts").and_then(Value::as_array) else {
                return Err(McpError::Message(
                    "prompts/list result missing prompts array".to_string(),
                ));
            };
            for item in items {
                if prompts.len() >= MAX_PROMPTS {
                    return Ok(prompts);
                }
                if let Some(prompt) = parse_prompt(item) {
                    prompts.push(prompt);
                }
            }
            let next = result
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|next| !next.is_empty())
                .map(str::to_string);
            let Some(next) = next else {
                break;
            };
            if prompts.len() >= MAX_PROMPTS || !seen_cursors.insert(next.clone()) {
                break;
            }
            cursor = Some(next);
        }
        Ok(prompts)
    }

    pub(super) fn get_prompt(
        &mut self,
        name: &str,
        arguments: &BTreeMap<String, String>,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        let params = crate::mcp::content::prompts_get_params(name, arguments);
        let result = modern::drive(self, "prompts/get", params, interaction)?;
        extract_prompt_messages(&result)
            .map_err(|err| McpError::Message(self.redacted(&err.to_string())))
    }
}

impl Session for McpHttpClient {
    fn is_modern(&self) -> bool {
        self.protocol_version == MODERN_VERSION
    }

    fn round_trip(
        &mut self,
        method: &str,
        params: Value,
        capabilities: Value,
    ) -> Result<Value, McpError> {
        if self.is_modern() {
            self.request(method, modern::with_meta(params, capabilities))
        } else {
            self.request(method, params)
        }
    }

    fn send_and_forget(&mut self, method: &str, params: Value, capabilities: Value) {
        let id = self.next_id.get();
        self.next_id = RequestId::new(id.wrapping_add(1).max(1));
        let message = request_message(id, method, modern::with_meta(params, capabilities));
        // The request thread sends it whether or not anyone reads the answer.
        let _ = self.post(&message, method);
    }
}

/// Report one POST's outcome: the status first, then each message of the body as it arrives.
fn exchange(
    sent: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    tx: &SyncSender<Result<Part, String>>,
) -> Result<(), String> {
    let mut response = sent.map_err(|err| format!("MCP HTTP request failed: {err}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let body = crate::http::read_capped(response.body_mut().as_reader());
        let _ = tx.send(Ok(Part::Refused { status, body }));
        return Ok(());
    }
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    let session = header("mcp-session-id").map(str::to_string);
    let stream = header("content-type")
        .is_some_and(|kind| kind.to_ascii_lowercase().contains("text/event-stream"));
    if tx.send(Ok(Part::Accepted { session })).is_err() || status == 202 {
        return Ok(());
    }
    let mut reader = response
        .body_mut()
        .as_reader()
        .take(MAX_MESSAGE_BYTES as u64 + 1);
    if stream {
        let mut events = SseReader::new(BufReader::new(reader));
        while let Some(payload) = events.next_payload().map_err(|err| err.to_string())? {
            if payload.trim() == "[DONE]" || !report(tx, &payload) {
                break;
            }
        }
        return Ok(());
    }
    let mut body = Vec::new();
    reader
        .read_to_end(&mut body)
        .map_err(|err| format!("MCP HTTP body read failed: {err}"))?;
    if body.len() > MAX_MESSAGE_BYTES {
        return Err(format!("MCP response exceeds {MAX_MESSAGE_BYTES} bytes"));
    }
    if !body.is_empty() {
        let text =
            std::str::from_utf8(&body).map_err(|err| format!("MCP response not UTF-8: {err}"))?;
        report(tx, text);
    }
    Ok(())
}

/// Pass on the message or batch in `payload`; false once nobody listens.
fn report(tx: &SyncSender<Result<Part, String>>, payload: &str) -> bool {
    unbatch(parse_message(payload))
        .into_iter()
        .all(|message| tx.send(Ok(Part::Message(message))).is_ok())
}

fn parse_message(payload: &str) -> Incoming {
    match serde_json::from_str::<Value>(payload) {
        Ok(value) => Incoming::Message(value),
        Err(err) => Incoming::Rejected(format!("invalid MCP JSON: {err}")),
    }
}

#[cfg(test)]
mod expiry_tests {
    use super::McpHttpClient;
    use crate::mcp::config::McpServerConfig;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Whether the headers and the body they announce have arrived.
    fn whole_request(bytes: &[u8]) -> bool {
        let text = String::from_utf8_lossy(bytes);
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            return false;
        };
        let length = head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.trim().parse::<usize>().ok());
        body.len() >= length.unwrap_or(0)
    }

    #[test]
    fn a_forgotten_session_marks_the_client_for_reconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let address = listener.local_addr().expect("address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            // Read the whole request first: closing with unread bytes resets the
            // connection on Windows, and the client never sees the status.
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            while !whole_request(&request) {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&chunk[..n]),
                }
            }
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        });
        let config = McpServerConfig {
            name: "remote".to_string(),
            command: String::new(),
            args: Vec::new(),
            env: std::collections::BTreeMap::new(),
            url: Some(format!("http://{address}/mcp")),
            headers: std::collections::BTreeMap::new(),
        };
        let mut client = McpHttpClient::connect(&config).expect("client");
        client.session_id = Some("old-session".to_string());
        assert!(client.request("tools/call", serde_json::json!({})).is_err());
        assert!(!client.is_alive());
        let _ = server.join();
    }
}
