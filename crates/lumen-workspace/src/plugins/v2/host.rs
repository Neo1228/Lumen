//! The host API a `command` plugin calls: JSON methods, each tied to one capability and the host
//! API version that introduced it. [`HostContext::dispatch`] is the single gate: version floor,
//! capability grant, scope, rate limit, then the handler, with every decision audited.

use super::audit::{Audit, Outcome};
use super::caps::{Capability, CapabilityKind, Scope};
use super::live::{LiveUi, StatusOverride};
use super::manifest::{HOST_API, ManifestV2};
use super::semver::parse_api;
use super::store::PluginStore;
use super::ui_tree::parse_tree;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, VecDeque};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// JSON-RPC style error codes the host returns.
pub mod code {
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const FAILED: i64 = -32000;
    pub const DENIED: i64 = -32001;
    pub const RATE_LIMITED: i64 = -32003;
    pub const NOT_DECLARED: i64 = -32004;
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl HostError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(code::INVALID_PARAMS, message)
    }

    pub fn failed(message: impl Into<String>) -> Self {
        Self::new(code::FAILED, message)
    }

    #[must_use]
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
}

pub(crate) type HostResult = Result<Value, HostError>;

/// Reads and actions that need the running app. See [`super::bridge::SharedBridge`].
pub trait AppBridge: Send + Sync + std::fmt::Debug {
    fn call(&self, plugin: &str, method: &str, params: &Value) -> HostResult;
}

#[derive(Clone, Debug)]
pub struct NetRequest {
    pub url: String,
    pub host: String,
    pub addrs: Vec<SocketAddr>,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Duration,
    pub max_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct NetResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub truncated: bool,
}

/// Outbound HTTP for `net.fetch`. Implementations connect to `NetRequest::addrs` (already vetted
/// against the SSRF policy), send one request and must **not** follow redirects: the host follows
/// them itself so every hop is checked against the plugin's granted hosts.
pub trait NetClient: Send + Sync + std::fmt::Debug {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
        use std::net::ToSocketAddrs as _;
        (host, port)
            .to_socket_addrs()
            .map(Iterator::collect)
            .map_err(|err| format!("could not resolve host '{host}': {err}"))
    }
    fn fetch_once(&self, request: &NetRequest) -> Result<NetResponse, String>;
}

/// A client for builds and tests with no network: every request fails.
#[derive(Debug, Default)]
pub struct NoNet;

impl NetClient for NoNet {
    fn fetch_once(&self, _request: &NetRequest) -> Result<NetResponse, String> {
        Err("network access is not available in this build".into())
    }
}

struct MethodSpec {
    name: &'static str,
    cap: Option<CapabilityKind>,
    since: (u32, u32),
}

const fn m(name: &'static str, cap: Option<CapabilityKind>, minor: u32) -> MethodSpec {
    MethodSpec {
        name,
        cap,
        since: (1, minor),
    }
}

use CapabilityKind as K;

const METHODS: [MethodSpec; 45] = [
    m("host.info", None, 0),
    m("workspace.readContext", Some(K::WorkspaceRead), 0),
    m("notifications.show", Some(K::NotificationsShow), 0),
    m("storage.get", Some(K::StorageOwn), 0),
    m("storage.set", Some(K::StorageOwn), 0),
    m("storage.delete", Some(K::StorageOwn), 0),
    m("storage.keys", Some(K::StorageOwn), 0),
    m("settings.get", Some(K::SettingsOwn), 0),
    m("settings.set", Some(K::SettingsOwn), 0),
    m("terminal.sendText", Some(K::TerminalSend), 0),
    m("secrets.get", Some(K::SecretsOwn), 1),
    m("secrets.set", Some(K::SecretsOwn), 1),
    m("secrets.delete", Some(K::SecretsOwn), 1),
    m("secrets.protection", Some(K::SecretsOwn), 1),
    m("fs.read", Some(K::FsRead), 2),
    m("fs.list", Some(K::FsRead), 2),
    m("fs.stat", Some(K::FsRead), 2),
    m("fs.write", Some(K::FsWrite), 2),
    m("fs.mkdir", Some(K::FsWrite), 2),
    m("fs.remove", Some(K::FsWrite), 2),
    m("net.fetch", Some(K::NetFetch), 3),
    m("process.run", Some(K::ProcessSpawn), 4),
    m("events.subscribe", None, 5),
    m("statusBar.update", None, 5),
    m("ui.render", None, 5),
    m("workspace.list", Some(K::WorkspaceRead), 6),
    m("workspace.open", Some(K::WorkspaceWrite), 6),
    m("terminal.create", Some(K::TerminalSend), 6),
    m("terminal.focus", Some(K::TerminalSend), 6),
    m("terminal.close", Some(K::TerminalSend), 6),
    m("terminal.read", Some(K::TerminalRead), 6),
    m("terminal.list", Some(K::TerminalRead), 6),
    m("editor.open", Some(K::WorkspaceWrite), 6),
    m("commands.run", Some(K::WorkspaceWrite), 6),
    m("agents.list", Some(K::AgentRead), 7),
    m("agent.launch", Some(K::AgentLaunch), 7),
    m("agent.resume", Some(K::AgentLaunch), 7),
    m("appearance.read", None, 7),
    m("appearance.apply", Some(K::AppearanceWrite), 7),
    m("automation.list", Some(K::AutomationRead), 8),
    m("automation.create", Some(K::AutomationWrite), 8),
    m("automation.update", Some(K::AutomationWrite), 8),
    m("automation.delete", Some(K::AutomationWrite), 8),
    m("agent.listSessions", Some(K::HistoryRead), 9),
    m("shell.openExternal", Some(K::NetFetch), 10),
];

/// Every host API method name with its capability and first version, for docs and tooling.
pub(crate) fn method_table() -> Vec<(&'static str, Option<&'static str>, (u32, u32))> {
    let mut rows: Vec<_> = METHODS
        .iter()
        .map(|spec| (spec.name, spec.cap.map(CapabilityKind::name), spec.since))
        .collect();
    rows.push(("plugin.request", None, (1, 10)));
    rows
}

const MAX_PARAMS_BYTES: usize = 256 * 1024;
const RATE_WINDOW: Duration = Duration::from_secs(10);
const RATE_CALLS: usize = 400;
const NOTIFY_WINDOW: Duration = Duration::from_secs(60);
const NOTIFY_CALLS: usize = 10;

#[derive(Debug, Default)]
struct Limiter {
    calls: VecDeque<Instant>,
    notifications: VecDeque<Instant>,
}

impl Limiter {
    fn admit(queue: &mut VecDeque<Instant>, window: Duration, max: usize) -> bool {
        let now = Instant::now();
        while queue
            .front()
            .is_some_and(|at| now.duration_since(*at) > window)
        {
            queue.pop_front();
        }
        if queue.len() >= max {
            return false;
        }
        queue.push_back(now);
        true
    }
}

#[derive(Debug)]
pub struct HostContext {
    pub plugin_id: String,
    pub manifest: Arc<ManifestV2>,
    pub plugin_dir: PathBuf,
    /// The checked copy the process runs from, instead of `plugin_dir`.
    pub(super) copy_dir: Mutex<Option<PathBuf>>,
    pub workspace: Option<PathBuf>,
    pub store: PluginStore,
    pub granted: Vec<Capability>,
    pub audit: Audit,
    pub bridge: Arc<dyn AppBridge>,
    pub net: Arc<dyn NetClient>,
    pub live: Arc<LiveUi>,
    pub(super) subscriptions: Mutex<BTreeSet<String>>,
    limiter: Mutex<Limiter>,
    /// Host calls that were refused or failed.
    failed: AtomicU64,
}

/// Everything a [`HostContext`] is built from.
#[derive(Debug)]
pub struct HostParts {
    pub manifest: Arc<ManifestV2>,
    pub plugin_dir: PathBuf,
    pub data_dir: PathBuf,
    pub workspace: Option<PathBuf>,
    pub granted: Vec<Capability>,
    pub bridge: Arc<dyn AppBridge>,
    pub net: Arc<dyn NetClient>,
    pub live: Arc<LiveUi>,
}

impl HostContext {
    pub fn new(parts: HostParts) -> Self {
        let HostParts {
            manifest,
            plugin_dir,
            data_dir,
            workspace,
            granted,
            bridge,
            net,
            live,
        } = parts;
        Self {
            plugin_id: manifest.id.clone(),
            store: PluginStore::new(&data_dir, &manifest.id),
            audit: Audit::new(&data_dir.join("plugins")),
            manifest,
            plugin_dir,
            copy_dir: Mutex::default(),
            workspace,
            granted,
            bridge,
            net,
            live,
            subscriptions: Mutex::new(BTreeSet::new()),
            limiter: Mutex::new(Limiter::default()),
            failed: AtomicU64::new(0),
        }
    }

    /// The plugin's folder as its process and the host methods see it.
    pub(super) fn dir(&self) -> PathBuf {
        let copy = self.copy_dir.lock();
        copy.unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| self.plugin_dir.clone())
    }

    pub(super) fn granted_cap(&self, kind: CapabilityKind) -> Option<&Capability> {
        self.granted
            .iter()
            .find(|capability| capability.kind == kind)
    }

    fn declared_api(&self) -> (u32, u32) {
        self.manifest
            .host_api
            .as_deref()
            .and_then(parse_api)
            .unwrap_or((1, 0))
    }

    pub(super) fn log(
        &self,
        method: &str,
        kind: Option<CapabilityKind>,
        outcome: Outcome,
        detail: &str,
    ) {
        self.audit.record(
            &self.plugin_id,
            method,
            kind.map(CapabilityKind::name),
            outcome,
            detail,
        );
    }

    /// Check scope and run one host API call.
    pub fn dispatch(&self, method: &str, params: &Value) -> HostResult {
        let result = self.checked(method, params);
        if result.is_err() {
            self.note_failed();
        }
        result
    }

    /// Count a host call that failed, before the plugin hears of it.
    pub(super) fn note_failed(&self) {
        self.failed.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) fn failed_calls(&self) -> u64 {
        self.failed.load(Ordering::SeqCst)
    }

    fn checked(&self, method: &str, params: &Value) -> HostResult {
        if method == "plugin.request" {
            return self.gated(method, None, (1, 10), params);
        }
        let Some(spec) = METHODS.iter().find(|spec| spec.name == method) else {
            return Err(HostError::new(
                code::METHOD_NOT_FOUND,
                format!("unknown host method \"{method}\""),
            ));
        };
        self.gated(method, spec.cap, spec.since, params)
    }

    fn gated(
        &self,
        method: &str,
        cap: Option<CapabilityKind>,
        since: (u32, u32),
        params: &Value,
    ) -> HostResult {
        if since > self.declared_api() {
            let message = format!(
                "{method} needs host API {}.{}; the manifest declares engines.hostApi {}.{}",
                since.0,
                since.1,
                self.declared_api().0,
                self.declared_api().1
            );
            self.log(
                method,
                cap,
                Outcome::Denied,
                "newer than the declared host API",
            );
            return Err(HostError::new(code::NOT_DECLARED, message));
        }
        if since > HOST_API {
            return Err(HostError::new(
                code::METHOD_NOT_FOUND,
                "this Lumen does not serve that host API version",
            ));
        }
        if let Some(kind) = cap
            && self.granted_cap(kind).is_none()
        {
            self.log(method, cap, Outcome::Denied, "capability not granted");
            return Err(HostError::new(
                code::DENIED,
                format!(
                    "{method} needs the \"{}\" capability, which the user has not granted",
                    kind.name()
                ),
            )
            .with_data(json!({"capability": kind.name()})));
        }
        if params.to_string().len() > MAX_PARAMS_BYTES {
            return Err(HostError::invalid("the parameters are larger than 256 KiB"));
        }
        {
            let mut limiter = self
                .limiter
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !Limiter::admit(&mut limiter.calls, RATE_WINDOW, RATE_CALLS) {
                self.log(method, cap, Outcome::Denied, "rate limited");
                return Err(HostError::new(
                    code::RATE_LIMITED,
                    "too many host calls; slow down",
                ));
            }
            if method == "notifications.show"
                && !Limiter::admit(&mut limiter.notifications, NOTIFY_WINDOW, NOTIFY_CALLS)
            {
                self.log(method, cap, Outcome::Denied, "notification rate limited");
                return Err(HostError::new(
                    code::RATE_LIMITED,
                    "at most 10 notifications a minute",
                ));
            }
        }
        let result = self.handle(method, params);
        match &result {
            Ok(_) => {
                if cap.is_some() {
                    self.log(method, cap, Outcome::Allowed, &self.detail(method, params));
                }
            }
            Err(err) => self.log(
                method,
                cap,
                if err.code == code::DENIED {
                    Outcome::Denied
                } else {
                    Outcome::Error
                },
                &format!("{}: {}", self.detail(method, params), err.message),
            ),
        }
        result
    }

    /// A short, secret-free description of what a call touched, for the audit log.
    fn detail(&self, method: &str, params: &Value) -> String {
        let text = |key: &str| params.get(key).and_then(Value::as_str).unwrap_or_default();
        match method.split('.').next().unwrap_or_default() {
            "fs" => format!("{}:{}", text("root"), text("path")),
            "net" | "shell" => url_host(text("url")),
            "process" => text("program").to_owned(),
            "storage" | "secrets" | "settings" => text("key").to_owned(),
            "terminal" => text("terminalId").to_owned(),
            _ => String::new(),
        }
    }

    fn handle(&self, method: &str, params: &Value) -> HostResult {
        match method {
            "host.info" => Ok(self.info()),
            "storage.get" => self
                .store
                .storage_get(&key(params)?)
                .map(|value| json!({"value": value}))
                .map_err(HostError::failed),
            "storage.set" => {
                let value = params
                    .get("value")
                    .cloned()
                    .ok_or_else(|| HostError::invalid("value: required"))?;
                self.store
                    .storage_set(&key(params)?, value)
                    .map(|()| json!({}))
                    .map_err(HostError::failed)
            }
            "storage.delete" => self
                .store
                .storage_delete(&key(params)?)
                .map(|had| json!({"deleted": had}))
                .map_err(HostError::failed),
            "storage.keys" => self
                .store
                .storage_keys()
                .map(|keys| json!({"keys": keys}))
                .map_err(HostError::failed),
            "secrets.get" => self
                .store
                .secret_get(&key(params)?)
                .map(|value| json!({"value": value}))
                .map_err(HostError::failed),
            "secrets.set" => {
                let value = params
                    .get("value")
                    .and_then(Value::as_str)
                    .ok_or_else(|| HostError::invalid("value: expected a string"))?;
                self.store
                    .secret_set(&key(params)?, value)
                    .map(|()| json!({}))
                    .map_err(HostError::failed)
            }
            "secrets.delete" => self
                .store
                .secret_delete(&key(params)?)
                .map(|had| json!({"deleted": had}))
                .map_err(HostError::failed),
            "secrets.protection" => Ok(json!({"protection": PluginStore::protection()})),
            "settings.get" => self
                .store
                .setting_get(&self.manifest.contributes.settings, &key(params)?)
                .map(|value| json!({"value": value}))
                .map_err(HostError::invalid),
            "settings.set" => {
                let value = params
                    .get("value")
                    .cloned()
                    .ok_or_else(|| HostError::invalid("value: required"))?;
                self.store
                    .setting_set(&self.manifest.contributes.settings, &key(params)?, value)
                    .map(|()| json!({}))
                    .map_err(HostError::invalid)
            }
            "events.subscribe" => self.subscribe(params),
            "statusBar.update" => self.status_update(params),
            "ui.render" => self.ui_render(params),
            name if name.starts_with("fs.") => super::hostfs::handle(self, name, params),
            "net.fetch" => super::hostnet::fetch(self, params),
            "shell.openExternal" => super::hostnet::open_external(self, params),
            "process.run" => super::hostproc::run(self, params),
            "plugin.request" => self.plugin_request(params),
            _ => self.bridge_call(method, params),
        }
    }

    fn bridge_call(&self, method: &str, params: &Value) -> HostResult {
        if !params.is_object() && !params.is_null() {
            return Err(HostError::invalid("params must be an object"));
        }
        match method {
            "notifications.show" => {
                let body = str_param(params, "body", 512)?;
                let title = opt_str_param(params, "title", 96)?
                    .unwrap_or_else(|| self.manifest.name.clone());
                self.bridge.call(
                    &self.plugin_id,
                    method,
                    &json!({"title": title, "body": body, "plugin": self.manifest.name}),
                )
            }
            "terminal.sendText" => {
                let text = str_param(params, "text", 8192)?;
                self.bridge.call(&self.plugin_id, method, &json!({"terminalId": opt_str_param(params, "terminalId", 128)?, "text": text, "enter": params.get("enter").and_then(Value::as_bool).unwrap_or(false)}))
            }
            "commands.run" => {
                let line = str_param(params, "command", 512)?;
                if !line.starts_with('/') {
                    return Err(HostError::invalid(
                        "command: a slash command line starting with '/'",
                    ));
                }
                self.bridge
                    .call(&self.plugin_id, method, &json!({"command": line}))
            }
            _ => self.bridge.call(&self.plugin_id, method, params),
        }
    }

    fn info(&self) -> Value {
        json!({
            "hostApi": format!("{}.{}", HOST_API.0, HOST_API.1),
            "plugin": self.plugin_id,
            "version": self.manifest.version.to_string(),
            "profile": self.manifest.profile.name(),
            "granted": self.granted.iter().map(|c| c.kind.name()).collect::<Vec<_>>(),
            "hasWorkspace": self.workspace.is_some(),
            "secretsProtection": PluginStore::protection(),
        })
    }

    fn subscribe(&self, params: &Value) -> HostResult {
        let list = params
            .get("events")
            .and_then(Value::as_array)
            .ok_or_else(|| HostError::invalid("events: expected an array"))?;
        let mut chosen = BTreeSet::new();
        for item in list {
            let name = item
                .as_str()
                .ok_or_else(|| HostError::invalid("events: expected strings"))?;
            if !self
                .manifest
                .contributes
                .events
                .iter()
                .any(|declared| declared == name)
            {
                return Err(HostError::invalid(format!(
                    "\"{name}\" is not in the manifest's contributes.events"
                )));
            }
            chosen.insert(name.to_owned());
        }
        let mut subs = self
            .subscriptions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        subs.extend(chosen);
        Ok(json!({"events": subs.iter().cloned().collect::<Vec<_>>()}))
    }

    fn status_update(&self, params: &Value) -> HostResult {
        let id = str_param(params, "id", 64)?;
        if !self
            .manifest
            .contributes
            .status_bar_items
            .iter()
            .any(|item| item.id == id)
        {
            return Err(HostError::invalid(format!(
                "\"{id}\" is not a status bar item this plugin contributes"
            )));
        }
        let tone = opt_str_param(params, "tone", 16)?;
        if let Some(tone) = &tone
            && !["neutral", "accent", "success", "warning", "danger"].contains(&tone.as_str())
        {
            return Err(HostError::invalid(
                "tone: not one of neutral, accent, success, warning, danger",
            ));
        }
        let icon = opt_str_param(params, "icon", 32)?;
        if let Some(icon) = &icon
            && !super::contrib::ICONS.contains(&icon.as_str())
        {
            return Err(HostError::invalid("icon: unknown icon name"));
        }
        let text = opt_str_param(params, "text", 48)?;
        let tooltip = opt_str_param(params, "tooltip", 128)?;
        for shown in [&text, &tooltip].into_iter().flatten() {
            if shown.chars().any(char::is_control) {
                return Err(HostError::invalid("text must be one plain line"));
            }
        }
        self.live.set_status(
            &id,
            StatusOverride {
                text,
                icon,
                tone,
                tooltip,
            },
        );
        Ok(json!({}))
    }

    fn ui_render(&self, params: &Value) -> HostResult {
        let id = str_param(params, "id", 64)?;
        let page = match params.get("kind").and_then(Value::as_str) {
            Some("panel") => false,
            Some("page") => true,
            _ => return Err(HostError::invalid("kind: \"panel\" or \"page\"")),
        };
        let c = &self.manifest.contributes;
        let known = if page {
            c.pages.iter().any(|p| p.id == id)
        } else {
            c.panels.iter().any(|p| p.id == id)
        };
        if !known {
            return Err(HostError::invalid(format!(
                "\"{id}\" is not a {} this plugin contributes",
                if page { "page" } else { "panel" }
            )));
        }
        let tree = parse_tree(
            params
                .get("tree")
                .ok_or_else(|| HostError::invalid("tree: required"))?,
            "tree",
        )
        .map_err(HostError::invalid)?;
        let mut used = Vec::new();
        tree.commands(&mut used);
        if let Some(missing) = used
            .iter()
            .find(|command| !c.commands.iter().any(|known| &known.id == *command))
        {
            return Err(HostError::invalid(format!(
                "tree: \"{missing}\" is not a command this plugin contributes"
            )));
        }
        self.live.set_tree(page, &id, tree);
        Ok(json!({}))
    }

    fn plugin_request(&self, params: &Value) -> HostResult {
        let plugin = str_param(params, "plugin", 64)?;
        let command = str_param(params, "command", 64)?;
        self.bridge.call(&self.plugin_id, "plugin.request", &json!({"plugin": plugin, "command": command, "args": params.get("args").cloned().unwrap_or(Value::Null)}))
    }

    /// Does the grant for `kind` list `item` in its scope? (`Roots`, `Hosts`, `Programs`.)
    pub(super) fn scope_allows(&self, kind: CapabilityKind, item: &str) -> bool {
        self.granted_cap(kind)
            .is_some_and(|capability| match &capability.scope {
                Scope::None => true,
                Scope::Roots(roots) => roots.iter().any(|root| root.name() == item),
                Scope::Hosts(hosts) => hosts
                    .iter()
                    .any(|pattern| super::caps::host_matches(pattern, item)),
                Scope::Programs(programs) => programs.iter().any(|program| program == item),
            })
    }
}

fn url_host(url: &str) -> String {
    lumen_common::web_policy::split_url(url)
        .map(|(_, host, _, _)| host)
        .unwrap_or_default()
}

pub(super) fn key(params: &Value) -> Result<String, HostError> {
    str_param(params, "key", 128)
}

pub(super) fn obj(params: &Value) -> Result<&Map<String, Value>, HostError> {
    params
        .as_object()
        .ok_or_else(|| HostError::invalid("params must be an object"))
}

pub(super) fn str_param(params: &Value, name: &str, max: usize) -> Result<String, HostError> {
    let text = obj(params)?
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::invalid(format!("{name}: expected a string")))?;
    if text.is_empty() || text.chars().count() > max {
        return Err(HostError::invalid(format!("{name}: 1-{max} characters")));
    }
    Ok(text.to_owned())
}

pub(super) fn opt_str_param(
    params: &Value,
    name: &str,
    max: usize,
) -> Result<Option<String>, HostError> {
    match obj(params)?.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.chars().count() <= max => Ok(Some(text.clone())),
        Some(_) => Err(HostError::invalid(format!(
            "{name}: a string of at most {max} characters"
        ))),
    }
}
