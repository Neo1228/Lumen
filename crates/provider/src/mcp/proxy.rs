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

mod filter;
mod pipeline;
mod upstream_http;
mod upstream_stdio;
use upstream_http::Http;
use upstream_stdio::{Upstream, pump, result_text};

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
}

/// The protocol version a 2026-07-28 request names in its body.
fn modern_version(message: &Value) -> Option<&str> {
    message
        .pointer("/params/_meta")?
        .get("io.modelcontextprotocol/protocolVersion")?
        .as_str()
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
