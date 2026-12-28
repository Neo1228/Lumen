use super::error::McpError;
use crate::config::{truncate_bytes, truncate_chars};
use crate::mcp::client::McpClient;
use crate::mcp::config::{McpConfig, McpServerConfig, push_warning};
use crate::mcp::content::{McpPrompt, McpResource};
use crate::mcp::deferred::{self, Searchable, TOOL_SEARCH};
use crate::mcp::http_transport::McpHttpClient;
use crate::mcp::jsonrpc::MAX_TOOL_OUTPUT_BYTES;
use crate::mcp::modern::Interaction;
use crate::mcp::names::{disambiguated_name, mcp_tool_name};
use crate::mcp::pins;
use crate::types::ApprovalHook;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

pub(super) const MAX_TOOLS: usize = 256;

pub(super) const MAX_TOOL_PAGES: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct McpTool {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) input_schema: Value,
}

pub(super) fn parse_tool(value: &Value) -> Option<McpTool> {
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())?;
    let description = value
        .get("description")
        .and_then(Value::as_str)
        .map(|text| truncate_chars(text, 1024))
        .unwrap_or_default();
    let input_schema = match value.get("inputSchema") {
        Some(Value::Object(_)) => value
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
        _ => json!({"type": "object", "properties": {}}),
    };
    Some(McpTool {
        name: name.to_string(),
        description,
        input_schema,
    })
}

pub(super) fn openai_tool_definition(name: &str, description: &str, input_schema: &Value) -> Value {
    let description = if description.trim().is_empty() {
        format!("MCP tool {name}")
    } else {
        description.to_string()
    };
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": input_schema,
        }
    })
}

/// First restart delay after a crash; doubles per consecutive failure up to [`MAX_BACKOFF`].
const BASE_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(15);
/// Idle servers kept for the next turn, and for how long.
const MAX_POOLED: usize = 16;
const POOL_IDLE: Duration = Duration::from_secs(10 * 60);
/// How often the pool reaper checks for idle servers.
const POOL_REAP_INTERVAL: Duration = Duration::from_secs(30);

/// A configured server: its process (when running), its tools and its restart bookkeeping.
enum Transport {
    Stdio(McpClient),
    Http(McpHttpClient),
}

impl Transport {
    fn is_alive(&mut self) -> bool {
        match self {
            Self::Stdio(client) => client.is_alive(),
            Self::Http(client) => client.is_alive(),
        }
    }

    fn take_tools_dirty(&mut self) -> bool {
        match self {
            Self::Stdio(client) => client.take_tools_dirty(),
            Self::Http(client) => client.take_tools_dirty(),
        }
    }

    fn take_resources_dirty(&mut self) -> bool {
        match self {
            Self::Stdio(client) => client.take_resources_dirty(),
            Self::Http(client) => client.take_resources_dirty(),
        }
    }

    fn take_prompts_dirty(&mut self) -> bool {
        match self {
            Self::Stdio(client) => client.take_prompts_dirty(),
            Self::Http(client) => client.take_prompts_dirty(),
        }
    }

    fn list_tools(&mut self) -> Result<Vec<McpTool>, McpError> {
        match self {
            Self::Stdio(client) => Ok(client.list_tools()?),
            Self::Http(client) => client.list_tools(),
        }
    }

    fn call_tool(
        &mut self,
        tool_name: &str,
        arguments: &Value,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        match self {
            Self::Stdio(client) => client.call_tool(tool_name, arguments, interaction),
            Self::Http(client) => client.call_tool(tool_name, arguments, interaction),
        }
    }

    fn redacted(&self, text: &str) -> String {
        match self {
            Self::Stdio(client) => client.redacted(text),
            Self::Http(client) => client.redacted(text),
        }
    }

    fn list_resources(&mut self) -> Result<Vec<McpResource>, McpError> {
        match self {
            Self::Stdio(client) => client.list_resources(),
            Self::Http(client) => client.list_resources(),
        }
    }

    fn read_resource(
        &mut self,
        uri: &str,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        match self {
            Self::Stdio(client) => client.read_resource(uri, interaction),
            Self::Http(client) => client.read_resource(uri, interaction),
        }
    }

    fn list_prompts(&mut self) -> Result<Vec<McpPrompt>, McpError> {
        match self {
            Self::Stdio(client) => client.list_prompts(),
            Self::Http(client) => client.list_prompts(),
        }
    }

    fn get_prompt(
        &mut self,
        name: &str,
        arguments: &BTreeMap<String, String>,
        interaction: &mut Interaction<'_>,
    ) -> Result<String, McpError> {
        match self {
            Self::Stdio(client) => client.get_prompt(name, arguments, interaction),
            Self::Http(client) => client.get_prompt(name, arguments, interaction),
        }
    }

    #[cfg(test)]
    fn protocol_version(&self) -> &str {
        match self {
            Self::Stdio(client) => &client.protocol_version,
            Self::Http(client) => &client.protocol_version,
        }
    }
}

struct Server {
    config: McpServerConfig,
    cwd: PathBuf,
    client: Option<Transport>,
    tools: Vec<McpTool>,
    /// Last listed resources/prompts; refetched when the server sends `list_changed`.
    resources: Vec<McpResource>,
    prompts: Vec<McpPrompt>,
    resources_loaded: bool,
    prompts_loaded: bool,
    /// Server advertised `resources` / `prompts` capabilities at initialize.
    offers_resources: bool,
    offers_prompts: bool,
    /// Consecutive failed starts or crashes; reset by a good handshake.
    failures: u32,
    retry_at: Option<Instant>,
}

impl Server {
    fn new(cwd: &Path, config: McpServerConfig) -> Self {
        Self {
            config,
            cwd: cwd.to_path_buf(),
            client: None,
            tools: Vec::new(),
            resources: Vec::new(),
            prompts: Vec::new(),
            resources_loaded: false,
            prompts_loaded: false,
            offers_resources: false,
            offers_prompts: false,
            failures: 0,
            retry_at: None,
        }
    }

    fn key(&self) -> String {
        format!("{}\0{:?}", self.cwd.display(), self.config)
    }

    /// Start (or restart) the process and list its tools. After a failure the next attempt waits out an
    /// exponential backoff, so a server that dies on start is not respawned in a tight loop.
    fn ensure_running(&mut self) -> Result<(), McpError> {
        if let Some(client) = self.client.as_mut() {
            if client.is_alive() {
                return Ok(());
            }
            self.client = None;
            self.record_failure();
        }
        if let Some(retry_at) = self.retry_at {
            let wait = retry_at.saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                return Err(format!(
                    "MCP server '{}' is restarting after a failure; try again in {}s",
                    self.config.name,
                    wait.as_secs() + 1
                )
                .into());
            }
        }
        match self.start() {
            Ok(()) => {
                self.failures = 0;
                self.retry_at = None;
                Ok(())
            }
            Err(err) => {
                self.record_failure();
                Err(err)
            }
        }
    }

    fn start(&mut self) -> Result<(), McpError> {
        // The one place a configured server is launched or connected to.
        lumen_common::admin_policy::current().check_mcp(self.config.launch())?;
        if self.config.is_http() {
            let mut client = McpHttpClient::connect(&self.config)?;
            client.negotiate()?;
            self.tools = if client.offers_tools {
                client.list_tools()?
            } else {
                Vec::new()
            };
            self.offers_resources = client.offers_resources;
            self.offers_prompts = client.offers_prompts;
            self.resources.clear();
            self.prompts.clear();
            self.resources_loaded = false;
            self.prompts_loaded = false;
            self.client = Some(Transport::Http(client));
            return Ok(());
        }
        let mut client = McpClient::spawn(&self.cwd, &self.config)?;
        client.negotiate()?;
        let tools = if client.offers_tools {
            client.list_tools()?
        } else {
            Vec::new()
        };
        self.tools = tools;
        self.offers_resources = client.offers_resources;
        self.offers_prompts = client.offers_prompts;
        self.resources.clear();
        self.prompts.clear();
        self.resources_loaded = false;
        self.prompts_loaded = false;
        self.client = Some(Transport::Stdio(client));
        Ok(())
    }

    fn record_failure(&mut self) {
        self.failures = self.failures.saturating_add(1);
        let factor = 1u32 << self.failures.saturating_sub(1).min(6);
        self.retry_at = Some(Instant::now() + (BASE_BACKOFF * factor).min(MAX_BACKOFF));
    }

    /// Re-read the tool list when the server announced a change; true when it changed.
    fn refresh_if_dirty(&mut self) -> bool {
        let Some(client) = self.client.as_mut() else {
            return false;
        };
        if !client.take_tools_dirty() {
            return false;
        }
        match client.list_tools() {
            Ok(tools) => {
                let changed = tools != self.tools;
                self.tools = tools;
                changed
            }
            Err(_) => false,
        }
    }

    /// Cached resources, refetched when the server announced `resources/list_changed` or when the
    /// first listing failed.
    fn fresh_resources(&mut self) -> &[McpResource] {
        let Some(client) = self.client.as_mut() else {
            return &self.resources;
        };
        let dirty = client.take_resources_dirty();
        if (dirty || !self.resources_loaded)
            && self.offers_resources
            && let Ok(resources) = client.list_resources()
        {
            self.resources = resources;
            self.resources_loaded = true;
        }
        &self.resources
    }

    /// Cached prompts, refetched when the server announced `prompts/list_changed` or when the
    /// first listing failed.
    fn fresh_prompts(&mut self) -> &[McpPrompt] {
        let Some(client) = self.client.as_mut() else {
            return &self.prompts;
        };
        let dirty = client.take_prompts_dirty();
        if (dirty || !self.prompts_loaded)
            && self.offers_prompts
            && let Ok(prompts) = client.list_prompts()
        {
            self.prompts = prompts;
            self.prompts_loaded = true;
        }
        &self.prompts
    }
}

/// Whether servers are shared across turns and agents (pooled) instead of started per turn.
static SHARE_PROCESSES: AtomicBool = AtomicBool::new(true);

/// Choose between one shared process per server (the default, less memory) and a fresh process
/// for every turn that is stopped when the turn ends.
pub fn set_shared_processes(on: bool) {
    SHARE_PROCESSES.store(on, Ordering::Relaxed);
}

/// Servers kept alive between turns (and between requests) of the same workspace.
static POOL: Mutex<Vec<(Instant, Server)>> = Mutex::new(Vec::new());

/// Drop pooled servers that idled past [`POOL_IDLE`] or whose process is gone.
fn retain_live(pool: &mut Vec<(Instant, Server)>, now: Instant) {
    pool.retain_mut(|(idle_since, server)| {
        now.saturating_duration_since(*idle_since) < POOL_IDLE
            && server.client.as_mut().is_some_and(Transport::is_alive)
    });
}

/// Start the one process-lifetime pool reaper so idle servers are stopped even when no later
/// turn checks a server out.
fn ensure_reaper() {
    static REAPER: OnceLock<()> = OnceLock::new();
    REAPER.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("lumen-mcp-reaper".to_string())
            .spawn(|| {
                loop {
                    std::thread::sleep(POOL_REAP_INTERVAL);
                    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
                    retain_live(&mut pool, Instant::now());
                }
            });
    });
}

fn checkout(cwd: &Path, config: &McpServerConfig) -> Server {
    ensure_reaper();
    let fresh = Server::new(cwd, config.clone());
    let key = fresh.key();
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    retain_live(&mut pool, Instant::now());
    match pool.iter().position(|(_, server)| server.key() == key) {
        Some(index) => pool.swap_remove(index).1,
        None => fresh,
    }
}

fn check_in(mut server: Server) {
    ensure_reaper();
    let alive = server.client.as_mut().is_some_and(Transport::is_alive);
    if !alive {
        return;
    }
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    if pool.len() < MAX_POOLED {
        pool.push((Instant::now(), server));
    }
}

struct McpToolRoute {
    exposed_name: String,
    /// The name it would have had alone; the administrator's rules may use it.
    base_name: String,
    server_index: usize,
    server_name: String,
    tool_name: String,
    description: String,
    input_schema: Value,
}

impl McpToolRoute {
    fn definition(&self) -> Value {
        let description = if self.description.trim().is_empty() {
            format!(
                "MCP tool '{}' from server '{}'",
                self.tool_name, self.server_name
            )
        } else {
            self.description.clone()
        };
        openai_tool_definition(&self.exposed_name, &description, &self.input_schema)
    }
}

pub(crate) struct McpManager {
    servers: Vec<Server>,
    /// Offered tools, sorted by name.
    tools: Vec<McpToolRoute>,
    /// Switched-off tools by name, with what to tell the model that calls one.
    blocked: BTreeMap<String, String>,
    /// Names several tools would share, with the names they got instead.
    ambiguous: BTreeMap<String, Vec<String>>,
    /// Where approved definitions are kept.
    store: Option<PathBuf>,
    /// Tools loaded on demand, in load order.
    loaded: Vec<String>,
    conversation: String,
    /// Who answers a server that asks for input during a call.
    ask: Option<ApprovalHook>,
    pub(super) warnings: Vec<String>,
    pooled: bool,
}

/// The server's tools with repeats of the same definition dropped, and the names it gives to two
/// different definitions, which cannot be told apart and so are not offered.
fn distinct_tools(tools: &[McpTool]) -> (Vec<&McpTool>, Vec<&str>) {
    let mut unique: Vec<&McpTool> = Vec::new();
    let mut conflicting: Vec<&str> = Vec::new();
    for tool in tools {
        match unique.iter().find(|seen| seen.name == tool.name) {
            Some(seen) if *seen != tool => conflicting.push(&tool.name),
            Some(_) => {}
            None => unique.push(tool),
        }
    }
    unique.retain(|tool| !conflicting.contains(&tool.name.as_str()));
    (unique, conflicting)
}

/// Cut the text of a tool result, never the picture that follows it.
fn bounded_result(result: String) -> String {
    let (text, image) = crate::native::split_image_result(&result);
    let mut text = truncate_bytes(text, MAX_TOOL_OUTPUT_BYTES);
    if let Some((mime, data)) = image {
        text.push_str(&format!("{}{mime};{data}]", crate::native::IMAGE_MARKER));
    }
    text
}

impl McpManager {
    /// Start every configured server, reusing a live one from an earlier turn when the same workspace
    /// and configuration started it. Servers are returned to the pool when the manager is dropped.
    pub(crate) fn start_with_config(cwd: &Path, config: McpConfig) -> Self {
        Self::start(cwd, config, SHARE_PROCESSES.load(Ordering::Relaxed))
    }

    /// Like [`start_with_config`](Self::start_with_config), but every server is spawned fresh and
    /// stopped on drop.
    #[cfg(test)]
    pub(crate) fn start_isolated(cwd: &Path, config: McpConfig) -> Self {
        Self::start(cwd, config, false)
    }

    fn start(cwd: &Path, config: McpConfig, pooled: bool) -> Self {
        let mut manager = Self::none();
        manager.store = pins::store_dir();
        manager.pooled = pooled;
        for warning in config.warnings {
            push_warning(&mut manager.warnings, warning);
        }
        for server in config.servers {
            let mut server = if pooled {
                checkout(cwd, &server)
            } else {
                Server::new(cwd, server)
            };
            match server.ensure_running() {
                Ok(())
                    if server.tools.is_empty()
                        && !server.offers_resources
                        && !server.offers_prompts => {}
                Ok(()) => manager.servers.push(server),
                Err(err) => {
                    let shown = server.client.as_ref().map_or_else(
                        || {
                            crate::mcp::redact::redact(
                                &err.to_string(),
                                &secret_values(&server.config),
                            )
                        },
                        |client| client.redacted(&err.to_string()),
                    );
                    push_warning(
                        &mut manager.warnings,
                        format!(
                            "MCP server '{}' failed: {}",
                            truncate_chars(&server.config.name, 64),
                            truncate_chars(&shown, 200)
                        ),
                    );
                }
            }
        }
        manager.rebuild_routes();
        manager
    }

    #[cfg(test)]
    pub(crate) fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// A manager with no servers (Plan mode: MCP tools are not offered, so nothing is spawned).
    pub(crate) fn none() -> Self {
        Self {
            servers: Vec::new(),
            tools: Vec::new(),
            blocked: BTreeMap::new(),
            ambiguous: BTreeMap::new(),
            store: None,
            loaded: Vec::new(),
            conversation: String::new(),
            ask: None,
            warnings: Vec::new(),
            pooled: false,
        }
    }

    /// Say something once, however often the tool lists are read again.
    fn warn(&mut self, warning: String) {
        if !self.warnings.contains(&warning) {
            push_warning(&mut self.warnings, warning);
        }
    }

    /// Keep loading on demand stable across the turns of one conversation.
    pub(crate) fn resume(&mut self, conversation: String) {
        self.loaded = deferred::recall(&conversation);
        self.conversation = conversation;
    }

    /// The turn's approval hook, which also answers a server's requests for input.
    pub(crate) fn set_asker(&mut self, ask: Option<ApprovalHook>) {
        self.ask = ask;
    }

    fn load(&mut self, name: &str) {
        if !self.loaded.iter().any(|loaded| loaded == name) {
            self.loaded.push(name.to_string());
            if !self.conversation.is_empty() {
                deferred::remember(&self.conversation, &self.loaded);
            }
        }
    }

    /// Recompute the exposed tool names from every server's current tool list.
    fn rebuild_routes(&mut self) {
        let mut listed = Vec::new();
        let mut notes = Vec::new();
        for (server_index, server) in self.servers.iter().enumerate() {
            let name = &server.config.name;
            let shown = truncate_chars(name, 64);
            let (tools, conflicting) = distinct_tools(&server.tools);
            for tool in conflicting {
                notes.push(format!(
                    "MCP tool '{}' from '{shown}' not offered: the server lists it twice with different definitions",
                    truncate_chars(tool, 64)
                ));
            }
            let changed = self.store.as_deref().map_or_else(
                || Ok(BTreeSet::new()),
                |dir| {
                    let id = pins::server_id(&server.cwd, &server.config);
                    pins::review(dir, &id, name, &tools)
                },
            );
            let changed = match changed {
                Ok(changed) => changed,
                Err(err) => {
                    notes.push(format!("MCP tools from '{shown}' not offered: {err}"));
                    continue;
                }
            };
            for tool in tools {
                let blocked = changed.contains(&tool.name);
                if blocked {
                    notes.push(format!(
                        "MCP tool '{}' from '{shown}' changed since you approved it and is off; review it in Settings > MCP servers",
                        truncate_chars(&tool.name, 64)
                    ));
                }
                listed.push((mcp_tool_name(name, &tool.name), server_index, tool, blocked));
            }
        }
        // Names are decided over every listed tool, so switching one off renames no other.
        let mut shared: BTreeMap<&str, usize> = BTreeMap::new();
        for (base, ..) in &listed {
            *shared.entry(base).or_default() += 1;
        }
        let mut tools = Vec::new();
        let mut blocked_names = BTreeMap::new();
        let mut ambiguous: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (base, server_index, tool, blocked) in &listed {
            let server_name = &self.servers[*server_index].config.name;
            let exposed = if shared.get(base.as_str()).is_some_and(|count| *count > 1) {
                let exposed = disambiguated_name(base, server_name, &tool.name);
                ambiguous
                    .entry(base.clone())
                    .or_default()
                    .push(exposed.clone());
                exposed
            } else {
                base.clone()
            };
            if *blocked {
                blocked_names.insert(
                    exposed,
                    format!(
                        "MCP tool '{}' from server '{server_name}' is off: its definition changed since the user approved it. Ask the user to review it in Settings > MCP servers.",
                        tool.name
                    ),
                );
                continue;
            }
            tools.push(McpToolRoute {
                exposed_name: exposed,
                base_name: base.clone(),
                server_index: *server_index,
                server_name: server_name.clone(),
                tool_name: tool.name.clone(),
                description: tool.description.clone(),
                input_schema: tool.input_schema.clone(),
            });
        }
        for (base, names) in &ambiguous {
            notes.push(format!(
                "MCP tool name '{base}' is shared by several tools; offered as {}",
                names.join(", ")
            ));
        }
        // A fixed order keeps the request prefix, and so the provider's cache, stable.
        tools.sort_by(|a, b| a.exposed_name.cmp(&b.exposed_name));
        self.tools = tools;
        self.blocked = blocked_names;
        self.ambiguous = ambiguous;
        for note in notes {
            self.warn(note);
        }
    }

    /// Tool definitions for the next model request. A server that announced `tools/list_changed` is
    /// re-listed first, so a tool it added or removed shows up on the very next turn.
    ///
    /// Past the size threshold these are `tool_search` and the tools loaded so far (`deferred`).
    pub(crate) fn tool_definitions(&mut self) -> Vec<Value> {
        let mut changed = false;
        for server in &mut self.servers {
            changed |= server.refresh_if_dirty();
        }
        if changed {
            self.rebuild_routes();
        }
        let all: Vec<Value> = self.tools.iter().map(McpToolRoute::definition).collect();
        if !deferred::should_defer(&all) {
            return all;
        }
        let names: Vec<&str> = self
            .tools
            .iter()
            .map(|route| route.exposed_name.as_str())
            .collect();
        let mut out = vec![deferred::search_definition(&names)];
        out.extend(self.loaded.iter().filter_map(|name| {
            self.tools
                .iter()
                .position(|route| &route.exposed_name == name)
                .map(|index| all[index].clone())
        }));
        out
    }

    /// Answer `tool_search`: load the matching tools and name them.
    fn search_tools(&mut self, args: &Value) -> String {
        let entries: Vec<Searchable<'_>> = self
            .tools
            .iter()
            .map(|route| Searchable {
                exposed: &route.exposed_name,
                tool: &route.tool_name,
                server: &route.server_name,
                description: &route.description,
            })
            .collect();
        let found: Vec<(String, String)> = deferred::search(args, &entries)
            .into_iter()
            .map(|index| {
                let route = &self.tools[index];
                let summary = route.description.lines().next().unwrap_or_default();
                (route.exposed_name.clone(), truncate_chars(summary, 160))
            })
            .collect();
        if found.is_empty() {
            return "No tool matches. Use names or keywords from the tool list in tool_search's description.".to_string();
        }
        let mut out = String::from("Loaded; call them from your next step:");
        for (name, summary) in found {
            out.push_str(&format!("\n- {name}: {summary}"));
            self.load(&name);
        }
        out
    }

    /// Run a tool. A server that died is restarted first (with backoff); a server that dies during the
    /// call fails this call (it may have had side effects, so it is not retried) and restarts on the next.
    pub(crate) fn call_tool(
        &mut self,
        exposed_name: &str,
        arguments: &Value,
    ) -> Result<String, McpError> {
        self.call_tool_reporting(exposed_name, arguments, &mut |_| {})
    }

    /// [`call_tool`](Self::call_tool), with `progress` hearing what a long task says.
    pub(crate) fn call_tool_reporting(
        &mut self,
        exposed_name: &str,
        arguments: &Value,
        progress: &mut dyn FnMut(String),
    ) -> Result<String, McpError> {
        if exposed_name == TOOL_SEARCH {
            return Ok(self.search_tools(arguments));
        }
        if let Some(why) = self.blocked.get(exposed_name) {
            return Err(why.clone().into());
        }
        if let Some(names) = self.ambiguous.get(exposed_name) {
            return Err(format!(
                "'{exposed_name}' could mean several tools; call one of: {}",
                names.join(", ")
            )
            .into());
        }
        let Some(route) = self
            .tools
            .iter()
            .find(|route| route.exposed_name == exposed_name)
        else {
            return Err(format!("unknown MCP tool: {exposed_name}").into());
        };
        let (server_index, tool_name) = (route.server_index, route.tool_name.clone());
        let policy = lumen_common::admin_policy::current();
        policy.check_tool(exposed_name, None)?;
        policy.check_tool(&route.base_name, None)?;
        // Called without a search (from an earlier turn's memory): its definition follows.
        self.load(exposed_name);
        let Some(server) = self.servers.get_mut(server_index) else {
            return Err(format!("MCP server for {exposed_name} is not running").into());
        };
        server.ensure_running()?;
        if let Some(dir) = self.store.as_deref() {
            pins::record_call(dir, &pins::server_id(&server.cwd, &server.config));
        }
        let Some(client) = server.client.as_mut() else {
            return Err(format!("MCP server for {exposed_name} is not running").into());
        };
        let mut interaction = Interaction {
            server: &server.config.name,
            ask: self.ask.as_ref(),
            progress,
        };
        let result = client
            .call_tool(&tool_name, arguments, &mut interaction)
            .map(bounded_result);
        if !server.client.as_mut().is_some_and(Transport::is_alive) {
            server.client = None;
            server.record_failure();
        }
        result
    }

    /// Every resource from every running server that advertised resources. Servers that sent
    /// `resources/list_changed` are re-listed first.
    pub(crate) fn list_all_resources(&mut self) -> Vec<(String, McpResource)> {
        let mut out = Vec::new();
        for server in &mut self.servers {
            if !server.offers_resources {
                continue;
            }
            if server.ensure_running().is_err() {
                continue;
            }
            let name = server.config.name.clone();
            for resource in server.fresh_resources() {
                if out.len() >= 512 {
                    return out;
                }
                out.push((name.clone(), resource.clone()));
            }
        }
        out
    }

    /// Read one resource from the named server (or the first server exposing its URI).
    pub(crate) fn read_resource(
        &mut self,
        server_name: Option<&str>,
        uri: &str,
    ) -> Result<String, McpError> {
        let mut candidates: Vec<usize> = self
            .servers
            .iter()
            .enumerate()
            .filter(|(_, server)| {
                server_name.is_none_or(|name| server.config.name == name) && server.offers_resources
            })
            .map(|(index, _)| index)
            .collect();
        if candidates.is_empty() {
            return Err(format!(
                "no MCP server with resources matches {}",
                server_name.unwrap_or("any server")
            )
            .into());
        }
        if server_name.is_none() && candidates.len() > 1 {
            // Prefer the server that lists the URI; fall back to trying each in order.
            let mut matched = None;
            for &index in &candidates {
                let Some(server) = self.servers.get_mut(index) else {
                    continue;
                };
                if server.ensure_running().is_err() {
                    continue;
                }
                if server
                    .fresh_resources()
                    .iter()
                    .any(|resource| resource.uri == uri)
                {
                    matched = Some(index);
                    break;
                }
            }
            if let Some(index) = matched {
                candidates = vec![index];
            }
        }
        let mut last_error: Option<McpError> = None;
        for index in candidates {
            let Some(server) = self.servers.get_mut(index) else {
                continue;
            };
            server.ensure_running()?;
            let Some(client) = server.client.as_mut() else {
                continue;
            };
            let mut interaction = Interaction {
                server: &server.config.name,
                ask: self.ask.as_ref(),
                progress: &mut |_| {},
            };
            match client.read_resource(uri, &mut interaction) {
                Ok(text) => return Ok(text),
                Err(err) => last_error = Some(err),
            }
        }
        Err(last_error.unwrap_or_else(|| "MCP resource could not be read".into()))
    }

    /// Every prompt from every running server that advertised prompts. Servers that sent
    /// `prompts/list_changed` are re-listed first.
    pub(crate) fn list_all_prompts(&mut self) -> Vec<(String, McpPrompt)> {
        let mut out = Vec::new();
        for server in &mut self.servers {
            if !server.offers_prompts {
                continue;
            }
            if server.ensure_running().is_err() {
                continue;
            }
            let name = server.config.name.clone();
            for prompt in server.fresh_prompts() {
                if out.len() >= 512 {
                    return out;
                }
                out.push((name.clone(), prompt.clone()));
            }
        }
        out
    }

    /// Fetch one prompt's expanded text from `server_name`.
    pub(crate) fn get_prompt(
        &mut self,
        server_name: &str,
        name: &str,
        arguments: &BTreeMap<String, String>,
    ) -> Result<String, McpError> {
        let Some(index) = self
            .servers
            .iter()
            .position(|server| server.config.name == server_name)
        else {
            return Err(format!("unknown MCP server: {server_name}").into());
        };
        let Some(server) = self.servers.get_mut(index) else {
            return Err(format!("unknown MCP server: {server_name}").into());
        };
        if !server.offers_prompts {
            return Err(format!("MCP server '{server_name}' does not offer prompts").into());
        }
        server.ensure_running()?;
        let Some(client) = server.client.as_mut() else {
            return Err(format!("MCP server '{server_name}' is not running").into());
        };
        let mut interaction = Interaction {
            server: &server.config.name,
            ask: self.ask.as_ref(),
            progress: &mut |_| {},
        };
        client.get_prompt(name, arguments, &mut interaction)
    }

    pub(crate) fn status_summary(&self) -> Option<String> {
        if self.tools.is_empty() && self.warnings.is_empty() {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if !self.tools.is_empty() {
            parts.push(format!(
                "{} from {}",
                crate::count_noun(self.tools.len(), "tool", "tools"),
                crate::count_noun(self.servers.len(), "server", "servers")
            ));
        }
        if let Some(first) = self.warnings.first() {
            let extra = self.warnings.len().saturating_sub(1);
            let mut warning = format!("MCP warning: {}", truncate_chars(first, 160));
            if extra > 0 {
                warning.push_str(&format!(" (+{extra} more)"));
            }
            parts.push(warning);
        }
        Some(parts.join(" · "))
    }

    /// Call `tool` on the server behind the exposed tool `via`, even when the server never listed it.
    #[cfg(test)]
    pub(crate) fn call_unlisted_for_test(
        &mut self,
        via: &str,
        tool: &str,
        arguments: &Value,
    ) -> Result<String, McpError> {
        let Some(route) = self.tools.iter().find(|route| route.exposed_name == via) else {
            return Err(format!("unknown MCP tool: {via}").into());
        };
        let index = route.server_index;
        let server = self.servers.get_mut(index).ok_or("no such server")?;
        server.ensure_running()?;
        let client = server.client.as_mut().ok_or("server not running")?;
        let mut interaction = Interaction {
            server: &server.config.name,
            ask: self.ask.as_ref(),
            progress: &mut |_| {},
        };
        let result = client
            .call_tool(tool, arguments, &mut interaction)
            .map(|text| truncate_bytes(&text, MAX_TOOL_OUTPUT_BYTES));
        if !server.client.as_mut().is_some_and(Transport::is_alive) {
            server.client = None;
            server.record_failure();
        }
        result
    }

    /// Protocol revision each running server negotiated, by server name.
    #[cfg(test)]
    pub(crate) fn negotiated(&self) -> Vec<(String, String)> {
        self.servers
            .iter()
            .filter_map(|server| {
                Some((
                    server.config.name.clone(),
                    server.client.as_ref()?.protocol_version().to_string(),
                ))
            })
            .collect()
    }
}

fn secret_values(config: &McpServerConfig) -> Vec<String> {
    config
        .env
        .values()
        .chain(config.headers.values())
        .cloned()
        .collect()
}

impl Drop for McpManager {
    fn drop(&mut self) {
        if !self.pooled {
            return;
        }
        for server in self.servers.drain(..) {
            check_in(server);
        }
    }
}

#[cfg(test)]
mod pool_tests {
    use super::*;

    fn idle_server(cwd: &Path) -> Option<Server> {
        let config = McpServerConfig {
            name: "idle".to_string(),
            command: String::new(),
            args: Vec::new(),
            env: Default::default(),
            url: Some("http://127.0.0.1:1/mcp".to_string()),
            headers: Default::default(),
        };
        let client = McpHttpClient::connect(&config).ok()?;
        let mut server = Server::new(cwd, config);
        server.client = Some(Transport::Http(client));
        Some(server)
    }

    #[test]
    fn reaper_drops_servers_idle_past_their_ttl() {
        let cwd = Path::new("/tmp");
        let now = Instant::now();
        let old = now.checked_sub(POOL_IDLE + Duration::from_secs(1));
        let Some(old) = old else {
            return;
        };
        let (Some(old_server), Some(fresh_server)) = (idle_server(cwd), idle_server(cwd)) else {
            return;
        };
        let mut pool = vec![(old, old_server), (now, fresh_server)];
        retain_live(&mut pool, now);
        assert_eq!(pool.len(), 1, "only the fresh entry stays");
        assert!(now.saturating_duration_since(pool[0].0) < POOL_IDLE);
    }
}
