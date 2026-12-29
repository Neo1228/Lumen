//! One MCP server process over stdio: framing, handshake, requests with timeout and cancellation, and
//! the messages a server may send on its own (pings, `tools/list_changed`).

use super::error::McpError;
use super::jsonrpc::RequestId;
use crate::mcp::config::McpServerConfig;
use crate::mcp::content::{
    MAX_PROMPTS, MAX_RESOURCES, McpPrompt, McpResource, extract_prompt_messages,
    extract_resource_contents, parse_prompt, parse_resource,
};
use crate::mcp::jsonrpc::{
    Incoming, MAX_MESSAGE_BYTES, SUPPORTED_VERSIONS, encode_line, extract_tool_result,
    initialize_params, initialized_notification, match_response, notification_message,
    read_message, reply_to_server_request, request_message, tools_call_params, tools_list_params,
    unbatch,
};
use crate::mcp::manager::{MAX_TOOL_PAGES, MAX_TOOLS, McpTool, parse_tool};
use crate::mcp::modern::{self, Era, Freshness, Interaction, MODERN_VERSION, Session};
use crate::mcp::redact::redact;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// `npx`-style servers may download on first start: the handshake gets room.
pub(super) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
pub(super) const LIST_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a stdio server may stay silent to `server/discover` before it is taken for a legacy one.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// How often a waiting request looks for Stop.
const CANCEL_POLL: Duration = Duration::from_millis(50);

#[cfg(test)]
thread_local! {
    /// Lets a test shorten the call timeout on its own thread.
    pub(super) static CALL_TIMEOUT_OVERRIDE: std::cell::Cell<Option<Duration>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Live helpers spawned from this thread, so tests running in parallel do not see each other's.
    static ACTIVE_HELPERS: Arc<std::sync::atomic::AtomicUsize> =
        Arc::default();
}

#[cfg(test)]
struct HelperGuard(Arc<std::sync::atomic::AtomicUsize>);

#[cfg(test)]
impl HelperGuard {
    fn new() -> Self {
        let count = ACTIVE_HELPERS.with(Arc::clone);
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

#[cfg(test)]
impl Drop for HelperGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
#[cfg(unix)]
pub(super) fn active_helpers() -> usize {
    ACTIVE_HELPERS.with(|count| count.load(Ordering::SeqCst))
}

/// Spawn a named MCP helper thread; tests count live helpers.
fn spawn_helper(
    name: &str,
    work: impl FnOnce() + Send + 'static,
) -> std::io::Result<JoinHandle<()>> {
    // Dropped with the closure, so a failed spawn is not counted.
    #[cfg(test)]
    let guard = HelperGuard::new();
    thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            #[cfg(test)]
            let _guard = guard;
            work();
        })
}

fn call_timeout() -> Duration {
    #[cfg(test)]
    if let Some(shorter) = CALL_TIMEOUT_OVERRIDE.with(std::cell::Cell::get) {
        return shorter;
    }
    CALL_TIMEOUT
}
/// How long a write may still take once Stop was pressed.
const CANCEL_WRITE_GRACE: Duration = Duration::from_millis(500);
/// Messages queued between the reader thread and the client. A server that talks while nobody
/// listens (a pooled idle server) blocks on its own stdout instead of growing this queue: each
/// message may be [`MAX_MESSAGE_BYTES`].
const INCOMING_QUEUE: usize = 64;
/// Tail of the server's stderr kept for crash diagnostics.
const STDERR_TAIL_BYTES: usize = 2048;
/// Environment variables a server inherits besides its configured `env`: the set the MCP SDKs use for
/// stdio servers (HOME, LOGNAME, PATH, SHELL, TERM, USER) plus locale, temp dir and time zone. Lumen's
/// own API keys and tokens are not among them.
const INHERITED_ENV: [&str; 10] = [
    "HOME", "LOGNAME", "PATH", "SHELL", "TERM", "USER", "LANG", "LC_ALL", "TMPDIR", "TZ",
];

/// The thread that owns a server's stdin, so a server that stops reading cannot block a turn.
struct Writer {
    lines: SyncSender<String>,
    done: Receiver<std::io::Result<()>>,
    thread: JoinHandle<()>,
}

impl Writer {
    fn start(mut stdin: ChildStdin) -> std::io::Result<Self> {
        let (lines, queued) = mpsc::sync_channel::<String>(1);
        let (report, done) = mpsc::sync_channel(1);
        let thread = spawn_helper("lumen-mcp-writer", move || {
            while let Ok(line) = queued.recv() {
                let written = stdin
                    .write_all(line.as_bytes())
                    .and_then(|()| stdin.flush());
                if report.send(written).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self {
            lines,
            done,
            thread,
        })
    }

    /// Write `line`, giving up after `limit`, or shortly after Stop was pressed.
    fn write(&self, line: String, limit: Duration) -> Result<(), String> {
        self.lines
            .try_send(line)
            .map_err(|_full| "stopped reading its input".to_string())?;
        let cancel = crate::native::cancel_current();
        let mut deadline = Instant::now() + limit;
        let mut cancelled = false;
        loop {
            if !cancelled
                && cancel
                    .as_ref()
                    .is_some_and(|flag| flag.load(Ordering::Relaxed))
            {
                cancelled = true;
                deadline = deadline.min(Instant::now() + CANCEL_WRITE_GRACE);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.done.recv_timeout(remaining.min(CANCEL_POLL)) {
                Ok(written) => return written.map_err(|err| format!("write failed: {err}")),
                Err(RecvTimeoutError::Timeout) if !remaining.is_zero() => {}
                Err(_) => return Err("stopped reading its input".to_string()),
            }
        }
    }
}

pub(super) struct McpClient {
    child: Child,
    stdin: Option<Writer>,
    rx: Receiver<Result<Incoming, McpError>>,
    reader: Option<JoinHandle<()>>,
    stderr_reader: Option<JoinHandle<()>>,
    stderr_tail: Arc<Mutex<Vec<u8>>>,
    /// Set once the reader saw EOF/error or a write failed: the process may still be exiting,
    /// but it can no longer serve a request and must be treated as dead.
    closed: Arc<AtomicBool>,
    next_id: RequestId,
    /// Values to hide from every message built from this server's output.
    secrets: Vec<String>,
    command: String,
    /// How long the last lists of a modern server stay fresh.
    tools_fresh: Freshness,
    resources_fresh: Freshness,
    prompts_fresh: Freshness,
    /// Protocol revision the server picked.
    pub(super) protocol_version: String,
    /// The server declared the `tools` capability.
    pub(super) offers_tools: bool,
    pub(super) offers_resources: bool,
    pub(super) offers_prompts: bool,
    tools_dirty: bool,
    resources_dirty: bool,
    prompts_dirty: bool,
}

/// The environment of a server: the allow-list from Lumen's environment, then the configured `env`.
pub(super) fn server_env(
    configured: &std::collections::BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = lumen_common::proc::login_env::vars()
        .filter(|(name, _)| INHERITED_ENV.contains(&name.as_str()) || name.starts_with("LC_"))
        .collect();
    for (name, value) in configured {
        env.retain(|(existing, _)| existing != name);
        env.push((name.clone(), value.clone()));
    }
    env
}

impl McpClient {
    pub(super) fn spawn(cwd: &Path, config: &McpServerConfig) -> Result<Self, McpError> {
        let program = lumen_common::proc::resolve_program(&config.command);
        let mut cmd = lumen_common::proc::command(lumen_common::host::program(program));
        cmd.args(&config.args).env_clear();
        for (key, value) in server_env(&config.env) {
            cmd.env(key, value);
        }
        lumen_common::host::isolate(&mut cmd);
        cmd.current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let secrets: Vec<String> = config.env.values().cloned().collect();
        let mut child = cmd.spawn().map_err(|err| {
            redact(
                &format!("failed to spawn '{}': {err}", config.command),
                &secrets,
            )
        })?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            crate::process::kill_child_tree(&mut child);
            let _ = child.wait();
            return Err(McpError::Message(
                "MCP child pipes were not created".to_string(),
            ));
        };
        let stderr_tail = Arc::new(Mutex::new(Vec::new()));
        let tail = Arc::clone(&stderr_tail);
        let closed = Arc::new(AtomicBool::new(false));
        let reader_closed = Arc::clone(&closed);
        let (tx, rx) = mpsc::sync_channel::<Result<Incoming, McpError>>(INCOMING_QUEUE);
        let reader = spawn_helper("lumen-mcp-reader", move || {
            reader_loop(stdout, tx, reader_closed);
        })
        .map_err(|err| format!("failed to start MCP reader thread: {err}"));
        let drain = spawn_helper("lumen-mcp-stderr", move || drain_stderr(stderr, &tail));
        let writer = Writer::start(stdin);
        let (reader, drain, writer) = match (reader, drain, writer) {
            (Ok(reader), Ok(drain), Ok(writer)) => (reader, drain, writer),
            (reader, _, writer) => {
                drop(writer);
                crate::process::kill_child_tree(&mut child);
                let _ = child.wait();
                if let Ok(reader) = reader {
                    join_for(reader, Duration::from_millis(300));
                }
                return Err(McpError::Message(
                    "failed to start MCP reader threads".to_string(),
                ));
            }
        };
        Ok(Self {
            child,
            stdin: Some(writer),
            rx,
            reader: Some(reader),
            stderr_reader: Some(drain),
            stderr_tail,
            closed,
            next_id: RequestId::new(1),
            secrets,
            command: config.command.clone(),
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
        })
    }

    /// Find out which protocol the server speaks: `server/discover` first, the `initialize`
    /// handshake when it is not understood.
    pub(super) fn negotiate(&mut self) -> Result<(), McpError> {
        let probe = self.discover(PROBE_TIMEOUT);
        if !self.is_alive() {
            return Err(probe
                .err()
                .unwrap_or_else(|| self.exited_message("exited").into()));
        }
        match modern::judge_probe(probe, &SUPPORTED_VERSIONS)? {
            Era::Modern(result) => {
                self.adopt_capabilities(&result);
                Ok(())
            }
            Era::Legacy => {
                self.protocol_version.clear();
                let Err(refused) = self.initialize() else {
                    return Ok(());
                };
                // A modern server that was slow to start answers only to discovery.
                if !matches!(refused, McpError::Rpc { .. }) || !self.is_alive() {
                    return Err(refused);
                }
                let probe = self.discover(HANDSHAKE_TIMEOUT);
                match modern::judge_probe(probe, &SUPPORTED_VERSIONS)? {
                    Era::Modern(result) => {
                        self.adopt_capabilities(&result);
                        Ok(())
                    }
                    Era::Legacy => Err(refused),
                }
            }
        }
    }

    fn discover(&mut self, timeout: Duration) -> Result<Value, McpError> {
        self.protocol_version = MODERN_VERSION.to_string();
        let params = modern::with_meta(json!({}), json!({}));
        self.request("server/discover", params, timeout)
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

    /// A list request: the answer is final.
    fn list(&mut self, method: &str, params: Value) -> Result<Value, McpError> {
        let params = self.addressed(params, json!({}));
        let result = self.request(method, params, LIST_TIMEOUT)?;
        if !self.is_modern() {
            return Ok(result);
        }
        match method {
            "tools/list" => self.tools_fresh.record(&result),
            "resources/list" => self.resources_fresh.record(&result),
            _ => self.prompts_fresh.record(&result),
        }
        modern::complete(method, result)
    }

    /// `params` with the metadata a modern server wants on every request.
    fn addressed(&self, params: Value, capabilities: Value) -> Value {
        if self.is_modern() {
            modern::with_meta(params, capabilities)
        } else {
            params
        }
    }

    /// `initialize` + `notifications/initialized`, negotiating the protocol revision.
    pub(super) fn initialize(&mut self) -> Result<(), McpError> {
        let result = self.request("initialize", initialize_params(), HANDSHAKE_TIMEOUT)?;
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
        self.send(&initialized_notification())
    }

    fn send(&mut self, message: &Value) -> Result<(), McpError> {
        let payload = serde_json::to_string(message)
            .map_err(|err| format!("failed to encode MCP message: {err}"))?;
        if payload.len() > MAX_MESSAGE_BYTES {
            return Err(format!("MCP request exceeds {MAX_MESSAGE_BYTES} bytes").into());
        }
        let line = encode_line(&payload);
        let write_result = match self.stdin.as_ref() {
            Some(writer) => writer.write(line, call_timeout()),
            None => Err("MCP stdin is closed".to_string()),
        };
        match write_result {
            Ok(()) => Ok(()),
            Err(what) => {
                self.closed.store(true, Ordering::Release);
                // Ending the server releases a writer blocked on its pipe.
                self.stdin = None;
                crate::process::kill_child_tree(&mut self.child);
                Err(self.exited_message(&what).into())
            }
        }
    }

    /// Is the process still running and able to talk?
    pub(super) fn is_alive(&mut self) -> bool {
        !self.closed.load(Ordering::Acquire) && matches!(self.child.try_wait(), Ok(None))
    }

    /// `tools/list_changed` arrived since the last call; clears the flag.
    pub(super) fn take_tools_dirty(&mut self) -> bool {
        std::mem::take(&mut self.tools_dirty) | self.tools_fresh.take_stale()
    }

    /// `resources/list_changed` arrived since the last call; clears the flag.
    pub(super) fn take_resources_dirty(&mut self) -> bool {
        std::mem::take(&mut self.resources_dirty) | self.resources_fresh.take_stale()
    }

    /// `prompts/list_changed` arrived since the last call; clears the flag.
    pub(super) fn take_prompts_dirty(&mut self) -> bool {
        std::mem::take(&mut self.prompts_dirty) | self.prompts_fresh.take_stale()
    }

    /// Why a server went away, with the redacted tail of what it said on stderr.
    fn exited_message(&mut self, what: &str) -> String {
        let status = self
            .child
            .try_wait()
            .ok()
            .flatten()
            .map(|status| format!(" ({status})"))
            .unwrap_or_default();
        let tail = self
            .stderr_tail
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let tail = String::from_utf8_lossy(&tail).trim().to_string();
        let tail = if tail.is_empty() {
            String::new()
        } else {
            format!("; stderr: {}", redact(&tail, &self.secrets))
        };
        format!("MCP server '{}' {what}{status}{tail}", self.command)
    }

    pub(super) fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, McpError> {
        let id = self.next_id.get();
        self.next_id = RequestId::new(id.wrapping_add(1).max(1));
        self.send(&request_message(id, method, params))?;
        self.wait_for_response(id, method, timeout)
    }

    fn wait_for_response(
        &mut self,
        id: u64,
        method: &str,
        timeout: Duration,
    ) -> Result<Value, McpError> {
        let deadline = Instant::now() + timeout;
        let cancel = crate::native::cancel_current();
        loop {
            if cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Relaxed))
            {
                // Stop was pressed: the server is told, and its late answer is ignored by id.
                let _ = self.send(&notification_message(
                    "notifications/cancelled",
                    json!({"requestId": id, "reason": "stopped by the user"}),
                ));
                return Err(format!("MCP request '{method}' cancelled").into());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let slice = remaining.min(CANCEL_POLL);
            match self.rx.recv_timeout(slice) {
                Err(RecvTimeoutError::Timeout) if slice < remaining => {}
                Ok(Ok(Incoming::Message(message))) => {
                    if let Some(outcome) = match_response(&message, id) {
                        return outcome
                            .map_err(|err| err.map_text(|text| redact(text, &self.secrets)));
                    }
                    self.handle_unsolicited(&message)?;
                }
                // The message that was set aside may have been our answer: do not wait out the timeout.
                Ok(Ok(Incoming::Rejected(why))) => return Err(format!("{method}: {why}").into()),
                Ok(Err(err)) => {
                    return Err(err.map_text(|text| redact(text, &self.secrets)));
                }
                Err(RecvTimeoutError::Timeout) => {
                    // Tell the server to stop (spec: cancellation); a late answer is ignored by id.
                    let _ = self.send(&notification_message(
                        "notifications/cancelled",
                        json!({"requestId": id, "reason": "client timeout"}),
                    ));
                    return Err(format!(
                        "MCP request '{method}' timed out after {}s",
                        timeout.as_secs()
                    )
                    .into());
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(McpError::Message(
                        self.exited_message(&format!("exited during '{method}'")),
                    ));
                }
            }
        }
    }

    /// Requests and notifications the server sends while we wait for an answer.
    fn handle_unsolicited(&mut self, message: &Value) -> Result<(), McpError> {
        if let Some(reply) = reply_to_server_request(message) {
            return self.send(&reply);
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
                if let Some(tool) = parse_tool(item) {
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

    pub(super) fn call_tool(
        &mut self,
        tool_name: &str,
        arguments: &Value,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        let params = tools_call_params(tool_name, arguments);
        let result = modern::drive(self, "tools/call", params, interaction)
            .map_err(|err| err.map_text(|text| redact(text, &self.secrets)))?;
        extract_tool_result(&result)
            .map_err(|err| McpError::Message(redact(&err.to_string(), &self.secrets)))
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
            .map_err(|err| McpError::Message(redact(&err.to_string(), &self.secrets)))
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
        arguments: &std::collections::BTreeMap<String, String>,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        let params = crate::mcp::content::prompts_get_params(name, arguments);
        let result = modern::drive(self, "prompts/get", params, interaction)?;
        extract_prompt_messages(&result)
            .map_err(|err| McpError::Message(redact(&err.to_string(), &self.secrets)))
    }

    /// Redact `text` with this server's configured secrets.
    pub(super) fn redacted(&self, text: &str) -> String {
        redact(text, &self.secrets)
    }
}

impl Session for McpClient {
    fn is_modern(&self) -> bool {
        self.protocol_version == MODERN_VERSION
    }

    fn round_trip(
        &mut self,
        method: &str,
        params: Value,
        capabilities: Value,
    ) -> Result<Value, McpError> {
        let params = self.addressed(params, capabilities);
        let timeout = if method == "resources/read" {
            LIST_TIMEOUT
        } else {
            call_timeout()
        };
        self.request(method, params, timeout)
    }

    fn send_and_forget(&mut self, method: &str, params: Value, capabilities: Value) {
        let id = self.next_id.get();
        self.next_id = RequestId::new(id.wrapping_add(1).max(1));
        let params = self.addressed(params, capabilities);
        let _ = self.send(&request_message(id, method, params));
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let writer = self.stdin.take().map(|writer| writer.thread);
        crate::process::kill_child_tree(&mut self.child);
        let _ = self.child.wait();
        if let Some(handle) = writer {
            join_for(handle, Duration::from_millis(300));
        }
        if let Some(handle) = self.reader.take() {
            let deadline = Instant::now() + Duration::from_millis(300);
            while !handle.is_finished() && Instant::now() < deadline {
                // A reader parked on a full queue only exits once the queue has room.
                while self.rx.try_recv().is_ok() {}
                thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
        if let Some(handle) = self.stderr_reader.take() {
            join_for(handle, Duration::from_millis(300));
        }
    }
}

/// Wait up to `limit` for `handle`; a helper stuck on a descendant-held pipe is left detached.
fn join_for(handle: JoinHandle<()>, limit: Duration) {
    let deadline = Instant::now() + limit;
    while !handle.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

fn reader_loop(
    stdout: impl Read + Send + 'static,
    tx: SyncSender<Result<Incoming, McpError>>,
    closed: Arc<AtomicBool>,
) {
    let mut reader = BufReader::new(stdout);
    loop {
        match read_message(&mut reader) {
            Ok(Some(incoming)) => {
                if unbatch(incoming)
                    .into_iter()
                    .any(|message| tx.send(Ok(message)).is_err())
                {
                    break;
                }
            }
            Ok(None) => break,
            Err(err) => {
                closed.store(true, Ordering::Release);
                let _ = tx.send(Err(err));
                break;
            }
        }
    }
    closed.store(true, Ordering::Release);
}

fn drain_stderr(mut stderr: impl Read, tail: &Mutex<Vec<u8>>) {
    let mut chunk = [0u8; 1024];
    while let Ok(read) = stderr.read(&mut chunk) {
        if read == 0 {
            break;
        }
        let mut tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
        tail.extend_from_slice(&chunk[..read]);
        let excess = tail.len().saturating_sub(STDERR_TAIL_BYTES);
        tail.drain(..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A server that keeps talking while nobody reads must park on the full queue, not grow it.
    #[test]
    fn reader_parks_on_a_full_queue_and_loses_nothing() {
        let total = INCOMING_QUEUE * 4;
        let stream: String = (0..total)
            .map(|n| {
                encode_line(
                    &json!({"jsonrpc": "2.0", "method": "ping", "params": {"n": n}}).to_string(),
                )
            })
            .collect();
        let (tx, rx) = mpsc::sync_channel(INCOMING_QUEUE);
        let closed = Arc::new(AtomicBool::new(false));
        let reader = thread::spawn(move || {
            reader_loop(Cursor::new(stream.into_bytes()), tx, closed);
        });
        // Fill the queue: once INCOMING_QUEUE messages have been received, the reader must be
        // parked on the next send (the stream holds 4x that), not finished and not grown.
        let mut seen = 0;
        while seen < INCOMING_QUEUE {
            let item = rx
                .recv_timeout(Duration::from_secs(5))
                .expect("reader parked early");
            assert!(matches!(item, Ok(Incoming::Message(_))));
            seen += 1;
        }
        assert!(
            !reader.is_finished(),
            "an unbounded queue would have swallowed the stream"
        );
        while let Ok(item) = rx.recv_timeout(Duration::from_secs(5)) {
            assert!(matches!(item, Ok(Incoming::Message(_))));
            seen += 1;
        }
        assert_eq!(seen, total);
        assert!(reader.join().is_ok());
    }
    #[cfg(unix)]
    #[test]
    fn a_server_that_stops_reading_cannot_block_a_write_forever() {
        let config = McpServerConfig {
            name: "deaf".to_string(),
            command: "/bin/sh".to_string(),
            args: vec!["-c".to_string(), "sleep 600".to_string()],
            env: std::collections::BTreeMap::new(),
            url: None,
            headers: std::collections::BTreeMap::new(),
        };
        CALL_TIMEOUT_OVERRIDE.with(|cell| cell.set(Some(Duration::from_millis(500))));
        let mut client =
            McpClient::spawn(Path::new("/tmp"), &config).unwrap_or_else(|err| panic!("{err}"));
        // Far more than a pipe buffers.
        let large = json!({"data": "x".repeat(2 * 1024 * 1024)});
        let started = Instant::now();
        assert!(client.send(&large).is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(!client.is_alive());
        CALL_TIMEOUT_OVERRIDE.with(|cell| cell.set(None));
    }

    #[cfg(unix)]
    #[test]
    fn many_spawned_servers_drop_without_leaking_helpers_or_children() {
        let baseline = active_helpers();
        let config = McpServerConfig {
            name: "soak".to_string(),
            command: "/bin/sh".to_string(),
            args: vec![
                "-c".to_string(),
                "sleep 600 & echo started; wait".to_string(),
            ],
            env: std::collections::BTreeMap::new(),
            url: None,
            headers: std::collections::BTreeMap::new(),
        };
        let mut pids = Vec::new();
        for _ in 0..50 {
            let client =
                McpClient::spawn(Path::new("/tmp"), &config).unwrap_or_else(|err| panic!("{err}"));
            pids.push(client.child.id());
            drop(client);
            assert_eq!(
                active_helpers(),
                baseline,
                "helper thread outlived the client"
            );
        }
        for pid in pids {
            let alive = lumen_common::proc::command("kill")
                .args(["-0", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
            assert!(!alive, "MCP child {pid} survived dropping its client");
        }
    }
}
