//! `lumen mcp proxy`: one configured MCP server, served over stdio to an external agent.
//!
//! The agent CLI (Claude Code, Codex, an ACP agent) starts this process instead of the server
//! itself, so the server's credentials stay in Lumen and Lumen's rules apply to its tools.
//! Messages pass both ways as they are. Only two requests are looked into:
//!
//! * `tools/list`: a tool whose pinned definition changed (`pins`) or that the administrator
//!   denies is left out.
//! * `tools/call`: the administrator policy and the workspace's pre-tool gates run first, and a
//!   refusal is a tool result with `isError`. The post-tool gates and redaction run on the answer.

use std::collections::{BTreeSet, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use lumen_workspace::hook_gate::Verdict;
use lumen_workspace::tool_pipeline::{GateSet, Outcome, Pipeline, ToolCall};
use serde_json::{Value, json};

use super::auth::bearer_for;
use super::client::server_env;
use super::config::{McpConfig, McpServerConfig};
use super::error::McpError;
use super::http_transport::{MAX_SESSION_ID_BYTES, SESSION_HEADER};
use super::manager::{McpTool, parse_tool};
use super::modern;
use super::names::mcp_tool_name;
use super::pins;
use super::redact::redact;
use crate::sse::SseReader;

/// Largest message passed through: pictures and audio are far below it.
const MAX_LINE_BYTES: usize = 64 * 1024 * 1024;
/// Messages waiting for the proxy; a sender blocks beyond it.
const QUEUE: usize = 64;
/// How long a notification or an answer may take to be accepted by an HTTP server.
const POST_TIMEOUT: Duration = Duration::from_secs(30);

/// What `lumen mcp proxy` was asked to serve.
#[derive(Clone, Debug)]
pub struct McpProxyOptions {
    /// The server's name in Lumen's configuration.
    pub server: String,
    /// The workspace of the chat.
    pub root: PathBuf,
    /// Further folders of the chat, whose gates apply too.
    pub extra_roots: Vec<PathBuf>,
    pub data_dir: PathBuf,
    /// The provider id of the agent, as gate hooks see it.
    pub agent: String,
    /// The part of the workspace gates the chat that started the agent leaves to the proxy.
    pub gates: McpProxyGates,
}

/// Which workspace gates the proxy runs: the ones the chat cannot, so a call is never judged
/// against what the user has already answered. The administrator policy always applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum McpProxyGates {
    /// The chat screens nothing: pre-tool (`ask` refuses) and post-tool gates.
    #[default]
    All,
    /// The chat runs the post-tool checks: pre-tool gates (`ask` refuses).
    Pre,
    /// The chat also asks about every call: only a pre-tool `deny` is repeated here, which holds
    /// whatever the user would answer.
    Deny,
    /// The chat runs every gate.
    Host,
}

/// The servers Lumen's own configuration names for the workspace: the data folder's and the
/// trusted workspace files, then the active plugins'.
pub(crate) fn configured_servers(data_dir: &Path, root: &Path) -> Vec<McpServerConfig> {
    let mut servers = McpConfig::load_in(data_dir, root).servers;
    let plugins = lumen_workspace::plugins::discover(root, data_dir);
    for server in lumen_workspace::plugins::mcp_servers(&plugins) {
        if servers.iter().any(|known| known.name == server.name) {
            continue;
        }
        servers.push(McpServerConfig {
            name: server.name,
            command: server.command,
            args: server.args,
            env: server.env.into_iter().collect(),
            url: server.url,
            headers: Default::default(),
        });
    }
    servers
}

/// Serve `options.server` over `input` and `output` until the input closes or the server goes.
///
/// # Errors
/// The server is not configured, the administrator refuses it, or it cannot be started.
pub fn run_mcp_proxy(
    options: McpProxyOptions,
    input: impl Read + Send + 'static,
    output: &mut dyn Write,
) -> Result<(), McpError> {
    let config = configured_servers(&options.data_dir, &options.root)
        .into_iter()
        .find(|server| server.name == options.server)
        .ok_or_else(|| format!("MCP server '{}' is not configured", options.server))?;
    lumen_common::admin_policy::current().check_mcp(config.launch())?;
    let secrets = Arc::new(Mutex::new(configured_secrets(&config)));
    let (events, queue) = mpsc::sync_channel::<Event>(QUEUE);
    let from_client = events.clone();
    thread::Builder::new()
        .name("lumen-mcp-proxy-in".to_owned())
        .spawn(move || {
            pump(BufReader::new(input), &from_client, Event::Client);
            let _ = from_client.send(Event::ClientEof);
        })
        .map_err(|err| format!("failed to start the MCP proxy reader: {err}"))?;
    let mut upstream = Upstream::start(&config, &options.root, events, &secrets)?;
    let mut proxy = Proxy::new(&options, &config, secrets);
    let mut result = Ok(());
    for event in queue {
        let written = match event {
            Event::Client(line) => client_line(&mut proxy, &line, &mut upstream, output),
            Event::Server(line) => proxy
                .server_line(&line)
                .iter()
                .try_for_each(|line| write_line(output, line)),
            Event::ClientEof => break,
            Event::ServerGone => {
                // Nothing else will answer: say so instead of leaving the agent waiting.
                result = Err(McpError::Message(format!(
                    "MCP server '{}' exited",
                    config.name
                )));
                proxy
                    .orphans()
                    .iter()
                    .try_for_each(|line| write_line(output, line))
            }
        };
        if written.is_err() || result.is_err() {
            break;
        }
    }
    upstream.shutdown();
    result
}

enum Event {
    Client(Vec<u8>),
    ClientEof,
    Server(Vec<u8>),
    ServerGone,
}

fn write_line(output: &mut dyn Write, line: &[u8]) -> std::io::Result<()> {
    output.write_all(line)?;
    output.write_all(b"\n")?;
    output.flush()
}

fn client_line(
    proxy: &mut Proxy,
    line: &[u8],
    upstream: &mut Upstream,
    output: &mut dyn Write,
) -> std::io::Result<()> {
    let messages = match serde_json::from_slice::<Value>(line) {
        Ok(Value::Array(items)) => items,
        Ok(message) => vec![message],
        // What cannot be read cannot be checked, so it goes no further.
        Err(err) => {
            let reply = rpc_error_reply(&Value::Null, -32700, &format!("parse error: {err}"));
            return write_line(output, reply.to_string().as_bytes());
        }
    };
    for message in messages {
        match proxy.client_message(message) {
            Verdicted::Forward(message) => upstream.send(&message),
            Verdicted::Reply(reply) => write_line(output, reply.to_string().as_bytes())?,
            Verdicted::Drop => {}
        }
    }
    Ok(())
}

fn rpc_error_reply(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Secret values the configuration holds: header values, a URL's user info and the environment
/// entries whose names say they are credentials.
fn configured_secrets(config: &McpServerConfig) -> Vec<String> {
    let mut secrets = Vec::new();
    for value in config.headers.values() {
        secrets.push(value.clone());
        if let Some((_, token)) = value.split_once(' ') {
            secrets.push(token.to_owned());
        }
    }
    for (name, value) in &config.env {
        let name = name.to_ascii_uppercase();
        if ["KEY", "TOKEN", "SECRET", "PASSWORD", "AUTH", "CREDENTIAL"]
            .iter()
            .any(|word| name.contains(word))
        {
            secrets.push(value.clone());
        }
    }
    if let Some((_, userinfo)) = config
        .url
        .as_deref()
        .and_then(|url| url.split_once("//"))
        .and_then(|(_, rest)| rest.split_once('@'))
    {
        secrets.push(userinfo.to_owned());
    }
    secrets
}

/// What becomes of a message from the agent.
enum Verdicted {
    Forward(Value),
    Reply(Value),
    Drop,
}

/// A forwarded request whose answer is looked into.
enum Pending {
    /// `tools/list`; `first` when it asked for the first page.
    List {
        id: Value,
        first: bool,
        declared: bool,
    },
    Call {
        id: Value,
        tool: String,
        arguments: Value,
    },
}

impl Pending {
    fn id(&self) -> &Value {
        match self {
            Self::List { id, .. } | Self::Call { id, .. } => id,
        }
    }
}

struct Proxy {
    server: String,
    root: PathBuf,
    agent: String,
    store: PathBuf,
    server_id: String,
    gates: Arc<GateSet>,
    mode: McpProxyGates,
    http: bool,
    cancel: Arc<AtomicBool>,
    secrets: Arc<Mutex<Vec<String>>>,
    pending: HashMap<String, Pending>,
    /// Every tool of the listing so far, over its pages.
    listed: Vec<McpTool>,
    /// The tools that were listed and passed the checks; only these are called.
    offered: BTreeSet<String>,
    /// Listed tools that are switched off, with the reason.
    withheld: HashMap<String, String>,
}

impl Proxy {
    fn new(
        options: &McpProxyOptions,
        config: &McpServerConfig,
        secrets: Arc<Mutex<Vec<String>>>,
    ) -> Self {
        let root = lumen_common::paths::canonicalize(&options.root)
            .unwrap_or_else(|_| options.root.clone());
        let gates = if options.gates == McpProxyGates::Host {
            GateSet::default()
        } else {
            GateSet::load(&options.data_dir, &options.root, &options.extra_roots)
        };
        Self {
            server: config.name.clone(),
            server_id: pins::server_id(&options.root, config),
            root,
            agent: options.agent.clone(),
            store: options.data_dir.clone(),
            gates: Arc::new(gates),
            mode: options.gates,
            http: config.is_http(),
            cancel: Arc::default(),
            secrets,
            pending: HashMap::new(),
            listed: Vec::new(),
            offered: BTreeSet::new(),
            withheld: HashMap::new(),
        }
    }

    fn pipeline(&self) -> Pipeline {
        Pipeline::new(
            Arc::clone(&self.gates),
            self.agent.clone(),
            Arc::clone(&self.cancel),
        )
        .without_stop_checks()
    }

    /// Why the administrator refuses `tool`, under any of the names it goes by.
    fn forbidden(&self, tool: &str, arguments: &Value) -> Option<String> {
        Pipeline::forbidden(&mcp_tool_name(&self.server, tool), arguments)
            .or_else(|| Pipeline::forbidden(&format!("mcp__{}__{tool}", self.server), arguments))
    }

    fn client_message(&mut self, mut message: Value) -> Verdicted {
        let id = message.get("id").filter(|id| !id.is_null()).cloned();
        match message.get("method").and_then(Value::as_str) {
            Some("tools/list") => {
                if let Some(id) = id {
                    let first = message.pointer("/params/cursor").is_none();
                    let declared = self.http && modern_version(&message).is_some();
                    self.pending.insert(
                        id.to_string(),
                        Pending::List {
                            id,
                            first,
                            declared,
                        },
                    );
                }
                Verdicted::Forward(message)
            }
            Some("tools/call") => {
                // Without an id nothing could be answered or checked afterwards.
                let Some(id) = id else {
                    return Verdicted::Drop;
                };
                // The server must read the same name the checks read.
                let tool = message
                    .pointer("/params/name")
                    .and_then(Value::as_str)
                    .map(|name| name.trim().to_owned())
                    .unwrap_or_default();
                if let Some(name) = message.pointer_mut("/params/name") {
                    *name = Value::String(tool.clone());
                }
                let arguments = message
                    .pointer("/params/arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if let Err(reason) = self.admit(&tool, &arguments) {
                    return Verdicted::Reply(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{"type": "text", "text": self.scrub(&reason, true)}],
                            "isError": true,
                        },
                    }));
                }
                pins::record_call(&self.store, &self.server_id);
                self.pending.insert(
                    id.to_string(),
                    Pending::Call {
                        id,
                        tool,
                        arguments,
                    },
                );
                Verdicted::Forward(message)
            }
            _ => Verdicted::Forward(message),
        }
    }

    fn admit(&self, tool: &str, arguments: &Value) -> Result<(), String> {
        if let Some(reason) = self.forbidden(tool, arguments) {
            return Err(reason);
        }
        if let Some(why) = self.withheld.get(tool) {
            return Err(why.clone());
        }
        if !self.offered.contains(tool) {
            return Err(format!(
                "'{tool}' was not offered by '{}': list the tools first",
                self.server
            ));
        }
        let name = mcp_tool_name(&self.server, tool);
        let verdict = self.pipeline().admit(&ToolCall {
            agent: &self.agent,
            subagent: false,
            name: &name,
            args: arguments,
            paths: &[],
            root: &self.root,
        });
        match verdict {
            Verdict::Allow => Ok(()),
            Verdict::Deny(reason) => Err(reason),
            // The chat's card answers it.
            Verdict::Ask(_) if self.mode == McpProxyGates::Deny => Ok(()),
            Verdict::Ask(reason) => Err(format!(
                "{reason} (a gate asks for a person's approval, which cannot be given here, so \
                 the call is refused)"
            )),
        }
    }

    /// The lines the agent gets for one line of the server.
    fn server_line(&mut self, line: &[u8]) -> Vec<Vec<u8>> {
        let compact = |value: &Value| value.to_string().into_bytes();
        match serde_json::from_slice::<Value>(line) {
            Ok(Value::Array(items)) => items
                .into_iter()
                .map(|item| compact(&self.answer(item).unwrap_or_else(|item| item)))
                .collect(),
            Ok(message) => match self.answer(message) {
                Ok(changed) => vec![compact(&changed)],
                // Untouched, unless its own line breaks would split it.
                Err(message) if line.contains(&b'\n') => vec![compact(&message)],
                Err(_) => vec![line.to_vec()],
            },
            Err(_) => {
                eprintln!("lumen mcp proxy: dropped output that is not JSON");
                Vec::new()
            }
        }
    }

    /// `Ok` with the message to send instead, `Err` with the message as it was.
    fn answer(&mut self, mut message: Value) -> Result<Value, Value> {
        if message.get("method").is_some() {
            return Err(message);
        }
        let Some(pending) = message
            .get("id")
            .and_then(|id| self.pending.remove(&id.to_string()))
        else {
            return Err(message);
        };
        match pending {
            Pending::List {
                first, declared, ..
            } => {
                let Some(tools) = message
                    .pointer_mut("/result/tools")
                    .and_then(Value::as_array_mut)
                else {
                    return Err(message);
                };
                self.filter(tools, first, declared);
            }
            Pending::Call {
                tool, arguments, ..
            } => self.settle(&tool, &arguments, &mut message),
        }
        Ok(message)
    }

    /// `declared`: a 2026-07-28 HTTP server, whose header declarations must be valid.
    fn filter(&mut self, page: &mut Vec<Value>, first: bool, declared: bool) {
        if first {
            self.listed.clear();
            self.offered.clear();
            self.withheld.clear();
        }
        self.listed.extend(page.iter().filter_map(parse_tool));
        let listed: Vec<&McpTool> = self.listed.iter().collect();
        let changed = pins::review(&self.store, &self.server_id, &self.server, &listed);
        page.retain_mut(|item| {
            let Some(tool) = parse_tool(item) else {
                return false;
            };
            let why = match &changed {
                Err(err) => Some(format!("MCP tools are not offered: {err}")),
                Ok(changed) if changed.contains(&tool.name) => Some(format!(
                    "'{}' changed since you approved it and is off; review it in \
                     Settings > MCP servers",
                    tool.name
                )),
                Ok(_)
                    if self
                        .listed
                        .iter()
                        .any(|other| other.name == tool.name && *other != tool) =>
                {
                    Some(format!(
                        "'{}' is listed twice with different definitions",
                        tool.name
                    ))
                }
                Ok(_) if declared && modern::header_parameters(&tool.input_schema).is_err() => {
                    Some(format!(
                        "'{}' declares headers in a way the protocol does not allow",
                        tool.name
                    ))
                }
                Ok(_) => self.forbidden(&tool.name, &json!({})),
            };
            if let Some(why) = why {
                eprintln!("lumen mcp proxy: {why}");
                self.offered.remove(&tool.name);
                self.withheld.insert(tool.name, why);
                return false;
            }
            // Only what was pinned reaches the model.
            if item
                .get("description")
                .and_then(Value::as_str)
                .is_some_and(|text| text != tool.description)
            {
                item["description"] = Value::String(tool.description);
            }
            self.offered.insert(tool.name);
            true
        });
    }

    /// Run the post-tool gates on the answer of a call and mask secrets in it.
    fn settle(&self, tool: &str, arguments: &Value, message: &mut Value) {
        // A question back to the client or a task handle is not the end of the call.
        if message
            .pointer("/result/resultType")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind != "complete")
        {
            return;
        }
        let failed = message.get("error").is_some()
            || message.pointer("/result/isError") == Some(&Value::Bool(true));
        let text = match message.get("error") {
            Some(error) => error.to_string(),
            None => result_text(&message["result"]),
        };
        let name = mcp_tool_name(&self.server, tool);
        let checks = if self.mode == McpProxyGates::All {
            let report = self.pipeline().settle(
                &ToolCall {
                    agent: &self.agent,
                    subagent: false,
                    name: &name,
                    args: arguments,
                    paths: &[],
                    root: &self.root,
                },
                &Outcome {
                    result: &text,
                    failed,
                },
            );
            report.checks
        } else {
            None
        };
        for key in ["result", "error"] {
            if let Some(value) = message.get_mut(key) {
                self.scrub_value(value, failed);
            }
        }
        let Some(checks) = checks else {
            return;
        };
        if let Some(Value::String(said)) = message.pointer_mut("/error/message") {
            said.push('\n');
            said.push_str(&checks);
        } else if let Some(result) = message.get_mut("result").and_then(Value::as_object_mut)
            && let Some(content) = result
                .entry("content")
                .or_insert_with(|| json!([]))
                .as_array_mut()
        {
            content.push(json!({"type": "text", "text": checks}));
        }
    }

    /// Mask secrets. A failure's text is masked whole, as the built-in assistant does; other
    /// output only when it carries a configured secret, so ordinary code and data stay as sent.
    fn scrub(&self, text: &str, failed: bool) -> String {
        let secrets = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
        let leaks = secrets
            .iter()
            .any(|secret| secret.len() >= 4 && text.contains(secret.as_str()));
        if failed || leaks {
            redact(text, &secrets)
        } else {
            text.to_owned()
        }
    }

    fn scrub_value(&self, value: &mut Value, failed: bool) {
        match value {
            Value::String(text) => *text = self.scrub(text, failed),
            Value::Array(items) => {
                for item in items {
                    self.scrub_value(item, failed);
                }
            }
            Value::Object(map) => {
                for (key, item) in map {
                    // Base64 of a picture, audio or file: rewriting it would break it.
                    if !matches!(key.as_str(), "data" | "blob" | "mimeType" | "type") {
                        self.scrub_value(item, failed);
                    }
                }
            }
            _ => {}
        }
    }

    /// Error answers for the calls and listings nobody will answer any more.
    fn orphans(&mut self) -> Vec<Vec<u8>> {
        self.pending
            .drain()
            .map(|(_, pending)| {
                rpc_error_reply(pending.id(), -32000, "the MCP server exited")
                    .to_string()
                    .into_bytes()
            })
            .collect()
    }
}

/// The protocol version a 2026-07-28 request names in its body.
fn modern_version(message: &Value) -> Option<&str> {
    message
        .pointer("/params/_meta")?
        .get("io.modelcontextprotocol/protocolVersion")?
        .as_str()
}

/// The text of a tool result, as post-tool checks read it.
fn result_text(result: &Value) -> String {
    let mut parts: Vec<String> = result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("text").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    if parts.is_empty()
        && let Some(structured) = result.get("structuredContent")
    {
        parts.push(structured.to_string());
    }
    parts.join("\n")
}

/// Read the messages of `reader` into `events` until it ends: one per line, or a legacy
/// `Content-Length` frame.
fn pump(mut reader: impl BufRead, events: &SyncSender<Event>, event: fn(Vec<u8>) -> Event) {
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut reader)
            .take(MAX_LINE_BYTES as u64)
            .read_until(b'\n', &mut line);
        if !matches!(read, Ok(count) if count > 0) {
            return;
        }
        if line.len() >= MAX_LINE_BYTES && line.last() != Some(&b'\n') {
            eprintln!("lumen mcp proxy: a message is too large to pass on");
            return;
        }
        let message = line.trim_ascii();
        let framed = message
            .get(..15)
            .is_some_and(|head| head.eq_ignore_ascii_case(b"content-length:"));
        let message = if framed {
            match read_frame(&mut reader, &message[15..]) {
                Some(body) => body,
                None => return,
            }
        } else if message.is_empty() {
            continue;
        } else {
            message.to_vec()
        };
        if events.send(event(message)).is_err() {
            return;
        }
    }
}

fn read_frame(reader: &mut impl BufRead, length: &[u8]) -> Option<Vec<u8>> {
    let length: usize = std::str::from_utf8(length).ok()?.trim().parse().ok()?;
    if length > MAX_LINE_BYTES {
        return None;
    }
    // Skip the other headers.
    let mut header = String::new();
    loop {
        header.clear();
        if (&mut *reader).take(8192).read_line(&mut header).ok()? == 0 {
            return None;
        }
        if header.trim().is_empty() {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(body)
}

enum Upstream {
    Stdio { child: Child, lines: Sender<String> },
    Http(Arc<Http>),
}

impl Upstream {
    fn start(
        config: &McpServerConfig,
        root: &Path,
        events: SyncSender<Event>,
        secrets: &Arc<Mutex<Vec<String>>>,
    ) -> Result<Self, McpError> {
        if config.is_http() {
            return Ok(Self::Http(Arc::new(Http::new(config, events, secrets))));
        }
        let program = lumen_common::proc::resolve_program(&config.command);
        let mut command = lumen_common::proc::command(lumen_common::host::program(program));
        command.args(&config.args).env_clear();
        for (key, value) in server_env(&config.env) {
            command.env(key, value);
        }
        lumen_common::host::isolate(&mut command);
        command
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| {
            redact(
                &format!("failed to spawn '{}': {err}", config.command),
                &config.env.values().cloned().collect::<Vec<_>>(),
            )
        })?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            lumen_common::proc::kill_tree(&mut child);
            let _ = child.wait();
            return Err(McpError::Message(
                "MCP child pipes were not created".to_owned(),
            ));
        };
        let (lines, queued) = mpsc::channel::<String>();
        let masked: Vec<String> = config.env.values().cloned().collect();
        let started = thread::Builder::new()
            .name("lumen-mcp-proxy-out".to_owned())
            .spawn(move || {
                pump(BufReader::new(stdout), &events, Event::Server);
                let _ = events.send(Event::ServerGone);
            })
            .and_then(|_| {
                // A thread of its own: a server that stops reading must not stall the proxy.
                thread::Builder::new()
                    .name("lumen-mcp-proxy-write".to_owned())
                    .spawn(move || {
                        for line in queued {
                            if stdin
                                .write_all(line.as_bytes())
                                .and_then(|()| stdin.flush())
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
            })
            .and_then(|_| {
                thread::Builder::new()
                    .name("lumen-mcp-proxy-err".to_owned())
                    .spawn(move || {
                        for line in BufReader::new(stderr).split(b'\n') {
                            let Ok(line) = line else { break };
                            eprintln!("{}", redact(&String::from_utf8_lossy(&line), &masked));
                        }
                    })
            });
        if let Err(err) = started {
            lumen_common::proc::kill_tree(&mut child);
            let _ = child.wait();
            return Err(McpError::Message(format!(
                "failed to start the MCP proxy threads: {err}"
            )));
        }
        Ok(Self::Stdio { child, lines })
    }

    fn send(&mut self, message: &Value) {
        match self {
            // A server that is gone is noticed by the reader.
            Self::Stdio { lines, .. } => {
                let _ = lines.send(format!("{message}\n"));
            }
            Self::Http(http) => Http::send(http, message),
        }
    }

    fn shutdown(&mut self) {
        match self {
            Self::Stdio { child, .. } => {
                lumen_common::proc::kill_tree(child);
                let _ = child.wait();
            }
            Self::Http(http) => http.close(),
        }
    }
}

#[derive(Default)]
struct HttpSession {
    id: Option<String>,
    version: Option<String>,
}

/// The Streamable HTTP side. Each message is one POST; a request's answer is read on its own
/// thread, so a server may ask something back while a call is still running.
struct Http {
    config: McpServerConfig,
    agent: ureq::Agent,
    session: Mutex<HttpSession>,
    events: SyncSender<Event>,
    secrets: Arc<Mutex<Vec<String>>>,
    /// The arguments a 2026-07-28 server wants repeated as headers, by tool name.
    param_headers: Mutex<HashMap<String, DeclaredHeaders>>,
}

/// The header names a tool declares, each with the path of the argument it repeats.
type DeclaredHeaders = Vec<(String, Vec<String>)>;

impl Http {
    fn new(
        config: &McpServerConfig,
        events: SyncSender<Event>,
        secrets: &Arc<Mutex<Vec<String>>>,
    ) -> Self {
        Self {
            config: config.clone(),
            agent: crate::http::new_agent(|agent| {
                agent.timeout_connect(Some(crate::http::CONNECT_TIMEOUT))
            }),
            session: Mutex::default(),
            events,
            secrets: Arc::clone(secrets),
            param_headers: Mutex::default(),
        }
    }

    fn url(&self) -> &str {
        self.config.url.as_deref().unwrap_or_default()
    }

    /// `version` is the one a request names itself, else the handshake's is sent.
    fn headers(&self, version: Option<&str>) -> Vec<(String, String)> {
        let mut headers: Vec<(String, String)> = self
            .config
            .headers
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        // Read for every request, so a refreshed sign-in is used at once.
        if let Some(token) = bearer_for(&self.config) {
            headers.push(("Authorization".to_owned(), format!("Bearer {token}")));
            let mut secrets = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
            if !secrets.contains(&token) {
                secrets.push(token);
            }
        }
        let session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = &session.id {
            headers.push((SESSION_HEADER.to_owned(), id.clone()));
        }
        if let Some(version) = version.or(session.version.as_deref()) {
            headers.push(("MCP-Protocol-Version".to_owned(), version.to_owned()));
        }
        headers
    }

    /// The headers a 2026-07-28 server routes by, mirrored from the body.
    fn routing_headers(&self, message: &Value, method: &str) -> Vec<(String, String)> {
        let mut headers = vec![("Mcp-Method".to_owned(), method.to_owned())];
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
        headers.push(("Mcp-Name".to_owned(), modern::header_value(name)));
        let annotated = self
            .param_headers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if method == "tools/call"
            && let Some(annotated) = annotated.get(name)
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

    /// Note the header declarations of a tool listing.
    fn remember_headers(&self, listing: &Value) {
        let mut known = self
            .param_headers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for tool in listing
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(parse_tool)
        {
            if let Ok(headers) = modern::header_parameters(&tool.input_schema) {
                known.insert(tool.name, headers);
            }
        }
    }

    fn send(http: &Arc<Self>, message: &Value) {
        let method = message.get("method").and_then(Value::as_str);
        let request = method.is_some() && message.get("id").is_some();
        if request {
            let (worker, message) = (Arc::clone(http), message.clone());
            let spawned = thread::Builder::new()
                .name("lumen-mcp-proxy-http".to_owned())
                .spawn(move || worker.post(&message));
            if let Err(err) = spawned {
                eprintln!("lumen mcp proxy: cannot start a request thread: {err}");
            }
            return;
        }
        // Notifications and answers keep their order, and are accepted at once.
        http.post(message);
        if method == Some("notifications/initialized") {
            let listener = Arc::clone(http);
            let spawned = thread::Builder::new()
                .name("lumen-mcp-proxy-listen".to_owned())
                .spawn(move || listener.listen());
            if let Err(err) = spawned {
                eprintln!("lumen mcp proxy: cannot listen to the server: {err}");
            }
        }
    }

    fn post(&self, message: &Value) {
        let method = message.get("method").and_then(Value::as_str);
        let id = method.and(message.get("id"));
        let answered = self.exchange(message, method, id);
        let Some(id) = id else {
            if let Err(why) = answered {
                eprintln!("lumen mcp proxy: {why}");
            }
            return;
        };
        let why = match answered {
            Ok(true) => return,
            Ok(false) => "the server gave no answer".to_owned(),
            Err(why) => why,
        };
        self.emit(rpc_error_reply(id, -32000, &why).to_string());
    }

    fn emit(&self, message: String) {
        let _ = self.events.send(Event::Server(message.into_bytes()));
    }

    /// Whether the answer to `id` was passed on.
    fn exchange(
        &self,
        message: &Value,
        method: Option<&str>,
        id: Option<&Value>,
    ) -> Result<bool, String> {
        let failed = |err: String| {
            let secrets = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
            redact(&err, &secrets)
        };
        let mut builder = self
            .agent
            .post(self.url())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        let version = modern_version(message);
        for (name, value) in self.headers(version) {
            builder = builder.header(name, value);
        }
        if let Some(method) = method
            && version.is_some()
        {
            for (name, value) in self.routing_headers(message, method) {
                builder = builder.header(name, value);
            }
        }
        let limit = id.is_none().then_some(POST_TIMEOUT);
        let mut response = builder
            .config()
            .timeout_global(limit)
            .build()
            .send(message.to_string().as_bytes())
            .map_err(|err| failed(format!("MCP HTTP request failed: {err}")))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let body = crate::http::read_capped(response.body_mut().as_reader());
            return Err(failed(format!(
                "MCP HTTP {status}: {}",
                crate::wire::extract_api_error(&body)
            )));
        }
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
        };
        if let Some(session) = header(SESSION_HEADER)
            && !session.is_empty()
            && session.len() <= MAX_SESSION_ID_BYTES
        {
            self.session
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .id = Some(session.to_owned());
        }
        let stream = header("content-type")
            .is_some_and(|kind| kind.to_ascii_lowercase().contains("text/event-stream"));
        if stream {
            return self
                .stream(response.body_mut().as_reader(), message, id)
                .map_err(failed);
        }
        let mut body = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(MAX_LINE_BYTES as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|err| failed(format!("MCP HTTP body read failed: {err}")))?;
        if body.len() > MAX_LINE_BYTES {
            return Err("MCP response is too large".to_owned());
        }
        if body.trim_ascii().is_empty() {
            return Ok(false);
        }
        let value: Value = serde_json::from_slice(&body)
            .map_err(|err| format!("MCP response is not JSON: {err}"))?;
        Ok(self.pass(&value, message, id))
    }

    fn stream(&self, body: impl Read, sent: &Value, id: Option<&Value>) -> Result<bool, String> {
        let mut events = SseReader::new(BufReader::new(body));
        let mut answered = false;
        while let Some(payload) = events.next_payload().map_err(|err| err.to_string())? {
            if let Ok(value) = serde_json::from_str::<Value>(&payload) {
                answered |= self.pass(&value, sent, id);
            }
        }
        Ok(answered)
    }

    /// Hand one message on; true when it answers `id`.
    fn pass(&self, value: &Value, sent: &Value, id: Option<&Value>) -> bool {
        let method = sent.get("method").and_then(Value::as_str);
        let answers = value.get("method").is_none() && id.is_some() && value.get("id") == id;
        if answers && method == Some("tools/list") && modern_version(sent).is_some() {
            self.remember_headers(value);
        }
        if answers
            && method == Some("initialize")
            && let Some(version) = value
                .pointer("/result/protocolVersion")
                .and_then(Value::as_str)
        {
            self.session
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .version = Some(version.to_owned());
        }
        self.emit(value.to_string());
        answers
    }

    /// The stream for what the server says on its own. A server without one says 405.
    fn listen(&self) {
        let mut builder = self
            .agent
            .get(self.url())
            .header("Accept", "text/event-stream");
        for (name, value) in self.headers(None) {
            builder = builder.header(name, value);
        }
        if let Ok(mut response) = builder.call()
            && response.status().as_u16() == 200
        {
            let _ = self.stream(response.body_mut().as_reader(), &Value::Null, None);
        }
    }

    /// End the session; a server that keeps none has nothing to end.
    fn close(&self) {
        if self
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .id
            .is_none()
        {
            return;
        }
        let mut builder = self.agent.delete(self.url());
        for (name, value) in self.headers(None) {
            builder = builder.header(name, value);
        }
        let _ = builder
            .config()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .call();
    }
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
