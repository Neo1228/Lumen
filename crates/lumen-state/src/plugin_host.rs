//! The app side of format-2 plugins: runtime lifecycle, consent, install actions, contributed
//! commands, status items, live panels and pages, and the effects plugins ask for.
//!
//! Plugin processes never touch `State`. They call the host API on their own threads; reads are
//! answered from snapshots published here each second, and actions come back as queued
//! [`Effect`]s that [`State::plugin_host_tick`] performs on the UI thread.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::textfield::{Lines, TextField};
use lumen_workspace::plugins::Plugin;
use lumen_workspace::plugins::v2::audit::{Audit, AuditEntry};
use lumen_workspace::plugins::v2::bridge::{Effect, SharedBridge};
use lumen_workspace::plugins::v2::consent;
use lumen_workspace::plugins::v2::contrib::{Action, Setting, SettingType, normalize_chord};
use lumen_workspace::plugins::v2::host::{NetClient, NetRequest, NetResponse};
use lumen_workspace::plugins::v2::install::{self, Source, SystemGit, UpdateStatus};
use lumen_workspace::plugins::v2::registry::{self, ConsentSummary, PluginV2, summarize};
use lumen_workspace::plugins::v2::runtime::{PluginRuntime, RuntimeStatus};
use lumen_workspace::plugins::v2::semver::Version;
use lumen_workspace::plugins::v2::store::PluginStore;
use lumen_workspace::plugins::v2::ui_tree::{FieldKind, UiNode};
use serde_json::{Value, json};

use crate::State;
use crate::i18n::{Arg, tr, tr_args};
use crate::palette::PaletteCommand;
use crate::status::StatusMessage;

const PUBLISH_EVERY: Duration = Duration::from_secs(1);
const SYNC_EVERY: Duration = Duration::from_millis(500);
/// Most plugin commands offered in the palette.
const MAX_PALETTE_ENTRIES: usize = 256;
/// Prefix of the palette ids of plugin commands: `plugin:<plugin>:<command>`.
pub(crate) const PALETTE_PREFIX: &str = "plugin:";
/// Marks a palette entry that opens a plugin terminal profile instead of running a command.
const TERMINAL_PREFIX: &str = "@terminal/";

/// Catalog id suffix of a capability kind (`fs:read` -> `fs_read`).
fn cap_key(kind: &str) -> String {
    kind.replace(':', "_")
}

pub(crate) fn cap_title(kind: &str) -> String {
    tr(&format!("plugins.cap.{}.title", cap_key(kind)))
}

pub(crate) fn cap_desc(kind: &str) -> String {
    tr(&format!("plugins.cap.{}.desc", cap_key(kind)))
}

pub(crate) fn profile_line(profile: lumen_workspace::plugins::v2::profile::Profile) -> String {
    tr(&format!("plugins.profile.{}", profile.name()))
}

/// `Commands: 3`, one per contribution point in use.
fn contribution_labels(summary: &ConsentSummary) -> Vec<String> {
    summary
        .contributions
        .iter()
        .map(|(point, count)| {
            tr_args(
                &format!("plugins.point.{}", point.to_lowercase()),
                &[("n", Arg::Usize(*count))],
            )
        })
        .collect()
}

/// The "this runs a program" warning, worded for what the operating system can enforce here.
fn command_warning() -> String {
    use lumen_workspace::plugins::v2::sandbox::{Mechanism, detect};
    let status = detect();
    let mechanism = match status.mechanism {
        Mechanism::SandboxExec => "macOS sandbox-exec",
        Mechanism::Bwrap => "bubblewrap",
        Mechanism::UnshareNet => "Linux unshare",
        Mechanism::None => return tr("plugins.warn.runs_program"),
    };
    tr_args(
        if status.level == "full" {
            "plugins.warn.runs_sandboxed"
        } else {
            "plugins.warn.runs_partial"
        },
        &[("mechanism", Arg::Str(mechanism))],
    )
}

/// The consent warnings of a plugin in the current language, most important first.
fn localized_warnings(
    v2: &PluginV2,
    profile: lumen_workspace::plugins::v2::profile::Profile,
) -> Vec<String> {
    use lumen_workspace::plugins::v2::profile::Profile;
    let c = &v2.manifest.contributes;
    let mut out = Vec::new();
    if profile == Profile::Command {
        out.push(command_warning());
    }
    if !c.mcp_servers.is_empty() {
        out.push(tr_args(
            "a11y_i18n.plural.plugins.warn.mcp",
            &[("n", Arg::Usize(c.mcp_servers.len()))],
        ));
    }
    if !c.terminal_profiles.is_empty() || !c.agents.is_empty() {
        out.push(tr("plugins.warn.programs"));
    }
    if !c.skills.is_empty() {
        out.push(tr("plugins.warn.skills"));
    }
    if !c.keybindings.is_empty() {
        out.push(tr_args(
            "a11y_i18n.plural.plugins.warn.keybindings",
            &[("n", Arg::Usize(c.keybindings.len()))],
        ));
    }
    out
}

/// What one declared setting looks like in the detail rows.
#[derive(Clone, Debug, PartialEq)]
pub enum DetailSettingKind {
    Switch(bool),
    /// A choice cycled by pressing; the label of the current value.
    Choice(String),
    /// Free text or a number, edited in the shared field; the current value as text.
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct DetailCapability {
    pub title: String,
    pub description: String,
    pub scope: String,
    pub sensitive: bool,
    pub granted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DetailSetting {
    pub key: String,
    pub title: String,
    pub description: String,
    pub kind: DetailSettingKind,
}

/// Everything the Plugins pane shows for one expanded format-2 plugin, in the current language.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginDetail {
    pub id: String,
    pub profile_line: String,
    pub source: Option<String>,
    pub capabilities: Vec<DetailCapability>,
    pub contributions: Vec<String>,
    pub warnings: Vec<String>,
    pub settings: Vec<DetailSetting>,
    pub activity: Vec<String>,
    /// Running, idle or the reason it stopped (command plugins only).
    pub process: Option<String>,
    pub update_note: Option<String>,
    pub surfaces: Vec<(Surface, String)>,
    pub installed: bool,
    pub trusted: bool,
    pub stale: bool,
}

/// Real outbound HTTP for `net.fetch` and catalogs: the vetted addresses only, one request, no
/// redirects.
#[derive(Debug, Default)]
pub struct UreqNet;

impl NetClient for UreqNet {
    fn fetch_once(&self, request: &NetRequest) -> Result<NetResponse, String> {
        let response = lumen_integrations::fetch_once_pinned(
            &request.method,
            &request.url,
            &request.addrs,
            &request.headers,
            request.body.clone(),
            request.timeout,
            request.max_bytes,
        )?;
        Ok(NetResponse {
            status: response.status,
            headers: response.headers,
            body: response.body,
            truncated: response.truncated,
        })
    }
}

/// A panel or page a plugin draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Surface {
    pub plugin: String,
    pub page: bool,
    pub id: String,
}

/// What the single plugin text field is editing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Editing {
    Setting { plugin: String, key: String },
    FormField { surface: Surface, key: String },
}

/// A panel listed by the inspector's Plugins tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockPanel {
    pub surface: Surface,
    pub title: String,
    pub plugin_name: String,
    pub selected: bool,
}

/// One status bar item, manifest defaults merged with what the plugin last pushed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginStatusItem {
    pub plugin: String,
    pub id: String,
    pub text: String,
    pub icon: Option<String>,
    pub tone: String,
    pub tooltip: String,
    pub right: bool,
    pub command: Option<String>,
}

/// An open panel or page, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceView {
    pub surface: Surface,
    pub title: String,
    pub plugin_name: String,
    /// `None` while a `command` plugin has not drawn anything yet.
    pub tree: Option<UiNode>,
}

/// One running call of a plugin command.
struct Call {
    plugin: String,
    command: String,
    job: Job<Result<Value, String>>,
}

pub(crate) struct PluginHost {
    runtime: Arc<PluginRuntime>,
    bridge: Arc<SharedBridge>,
    sync_key: String,
    last_sync: Option<Instant>,
    last_publish: Option<Instant>,
    calls: Vec<Call>,
    pub(crate) selected: Option<String>,
    pub(crate) surface: Option<Surface>,
    /// The panel the inspector's Plugins tab shows; `None` shows the first one.
    pub(crate) dock: Option<Surface>,
    pub(crate) dock_scroll: f32,
    /// Content and viewport height the dock reported last frame, for wheel clamping.
    pub(crate) dock_extent: std::cell::Cell<(f32, f32)>,
    pub(crate) editing: Option<Editing>,
    /// Text typed into a form field of an open plugin page: caret, selection, IME and undo come
    /// from the shared text field.
    pub(crate) edit_field: TextField,
    /// Form values the user is composing, keyed `<plugin>/<surface id>/<field>`.
    pub(crate) form_values: BTreeMap<String, Value>,
    /// Hidden by the user until the next load: results of a background action to show once.
    notes: Arc<Mutex<Vec<String>>>,
    /// Last update check per plugin id.
    pub(crate) update_status: BTreeMap<String, String>,
    /// Shell the next terminal tab starts instead of the configured one (set around one spawn).
    pub(crate) terminal_override: Mutex<Option<crate::plugin_actions::TerminalOverride>>,
    pub(crate) catalog: crate::plugin_catalog::CatalogUi,
}

impl std::fmt::Debug for PluginHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginHost")
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl PluginHost {
    #[allow(
        clippy::clone_on_ref_ptr,
        reason = "the clone coerces to a trait object"
    )]
    pub(crate) fn new(data_dir: &std::path::Path) -> Self {
        let bridge = Arc::new(SharedBridge::new());
        let runtime = Arc::new(PluginRuntime::new(
            data_dir,
            bridge.clone(),
            Arc::new(UreqNet),
        ));
        Self {
            runtime,
            bridge,
            sync_key: String::new(),
            last_sync: None,
            last_publish: None,
            calls: Vec::new(),
            selected: None,
            surface: None,
            dock: None,
            dock_scroll: 0.0,
            dock_extent: std::cell::Cell::new((0.0, 0.0)),
            editing: None,
            edit_field: TextField::new(Lines::Single).with_limit(4096),
            form_values: BTreeMap::new(),
            notes: Arc::default(),
            update_status: BTreeMap::new(),
            terminal_override: Mutex::new(None),
            catalog: crate::plugin_catalog::CatalogUi::default(),
        }
    }
}

fn lumen_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_else(|| Version::new(0, 0, 0))
}

/// Leak-free-enough interning for palette ids and labels, which the palette types as `&'static str`.
/// The set is bounded by the distinct commands plugins ever declared.
fn intern(text: String) -> &'static str {
    static SET: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut guard = SET
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let set = guard.get_or_insert_with(HashSet::new);
    if let Some(found) = set.get(text.as_str()) {
        return found;
    }
    let leaked: &'static str = Box::leak(text.into_boxed_str());
    set.insert(leaked);
    leaked
}

/// The program of a contributed terminal profile or agent: `./x` inside the plugin folder, or a
/// name looked up on `PATH`. `None` when `./x` escapes the folder or does not exist.
pub(crate) fn plugin_program(plugin: &PluginV2, program: &str) -> Option<String> {
    if program.starts_with("./") {
        return plugin_file(plugin, program).map(|path| path.to_string_lossy().into_owned());
    }
    Some(program.to_owned())
}

/// A file inside the plugin folder, symlinks resolved; `None` when missing or outside.
fn plugin_file(plugin: &PluginV2, relative: &str) -> Option<PathBuf> {
    let dir = lumen_common::paths::canonicalize(&plugin.dir).ok()?;
    let path = lumen_common::paths::canonicalize(dir.join(relative)).ok()?;
    path.starts_with(&dir).then_some(path)
}

fn v2_of<'a>(plugins: &'a [Plugin], id: &str) -> Option<&'a Arc<PluginV2>> {
    plugins
        .iter()
        .find(|plugin| plugin.id == id)
        .and_then(|plugin| plugin.v2.as_ref())
}

impl State {
    // ---- lifecycle ----

    /// Called every tick: keep the runtime in step with the plugin list, publish snapshots, perform
    /// queued plugin actions and collect finished command calls. True when something changed.
    pub(crate) fn plugin_host_tick(&mut self) -> bool {
        if self.host.headless && self.ext.plugins.iter().all(|plugin| plugin.v2.is_none()) {
            return false;
        }
        let mut changed = false;
        let now = Instant::now();
        if self
            .ext
            .plugin_host
            .last_sync
            .is_none_or(|at| now.duration_since(at) >= SYNC_EVERY)
        {
            self.ext.plugin_host.last_sync = Some(now);
            self.plugin_host_sync();
        }
        if self
            .ext
            .plugin_host
            .last_publish
            .is_none_or(|at| now.duration_since(at) >= PUBLISH_EVERY)
        {
            self.ext.plugin_host.last_publish = Some(now);
            self.plugin_publish_snapshots();
        }
        for effect in self.ext.plugin_host.bridge.drain_effects() {
            self.perform_plugin_effect(effect);
            changed = true;
        }
        changed |= self.poll_plugin_calls();
        changed |= self.poll_plugin_catalog();
        self.plugin_catalog_settle();
        let notes: Vec<String> = std::mem::take(
            &mut *self
                .ext
                .plugin_host
                .notes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        if let Some(last) = notes.last() {
            self.status = StatusMessage::info(last.clone());
            changed = true;
        }
        changed
    }

    fn plugin_host_sync(&mut self) {
        let key = format!(
            "{}|{}",
            self.ws.cwd.display(),
            self.ext
                .plugins
                .iter()
                .filter(|plugin| plugin.v2.is_some())
                .map(|plugin| format!(
                    "{}:{}:{}:{}",
                    plugin.id, plugin.manifest_hash, plugin.trusted, plugin.enabled
                ))
                .collect::<Vec<_>>()
                .join(",")
        );
        if key == self.ext.plugin_host.sync_key {
            return;
        }
        self.ext.plugin_host.sync_key = key;
        self.plugin_sync_contributions();
        let runtime = Arc::clone(&self.ext.plugin_host.runtime);
        let (plugins, cwd) = (self.ext.plugins.clone(), self.ws.cwd.clone());
        let data_dir = self.host.data_dir.clone();
        // Starting a plugin waits for its handshake and theme files are written: never on the UI thread.
        std::thread::spawn(crate::i18n::inherit(move || {
            sync_theme_files(&data_dir, &plugins);
            crate::plugin_language::reload(&plugins);
            runtime.sync(&plugins, Some(&cwd));
        }));
    }

    /// Push what active plugins contribute into the catalogs that read it: agent rows, skills.
    fn plugin_sync_contributions(&mut self) {
        let agents: Vec<lumen_agents::plugin::PluginAgent> =
            registry::entries(&self.ext.plugins, |c| c.agents.as_slice())
                .into_iter()
                .filter_map(|entry| {
                    Some(lumen_agents::plugin::PluginAgent {
                        owner: entry.plugin.id().to_owned(),
                        id: entry.item.id.clone(),
                        name: entry.item.name.clone(),
                        program: plugin_program(entry.plugin, &entry.item.command)?,
                        args: entry.item.args.clone(),
                        env: entry.item.env.clone(),
                    })
                })
                .collect();
        self.sync_plugin_agent_rows(&agents);
        let skills: Vec<crate::chat_context::PluginSkill> =
            registry::entries(&self.ext.plugins, |c| c.skills.as_slice())
                .into_iter()
                .filter_map(|entry| {
                    Some(crate::chat_context::PluginSkill {
                        plugin: entry.plugin.id().to_owned(),
                        name: entry.item.title.clone(),
                        description: entry.item.description.clone(),
                        path: plugin_file(entry.plugin, &entry.item.path)?,
                    })
                })
                .collect();
        if crate::chat_context::set_plugin_skills(&self.host.data_dir.display().to_string(), skills)
        {
            self.skills_invalidate();
        }
    }

    fn plugin_publish_snapshots(&mut self) {
        let bridge = &self.ext.plugin_host.bridge;
        let name = self
            .ws
            .cwd
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        bridge.publish(
            "workspace.readContext",
            json!({"displayName": name, "path": self.ws.cwd.display().to_string(), "branch": self.workspace_branch()}),
        );
        bridge.publish(
            "workspace.list",
            json!([{"name": name, "path": self.ws.cwd.display().to_string()}]),
        );
        bridge.publish("appearance.read", json!({"dark": self.app.theme_dark}));
        bridge.publish("terminal.list", json!([]));
        bridge.publish("agents.list", json!([]));
        bridge.publish("automation.list", self.plugin_automation_snapshot());
        bridge.publish("agent.listSessions", json!([]));
    }

    fn perform_plugin_effect(&mut self, effect: Effect) {
        if self.perform_plugin_app_effect(&effect) {
            return;
        }
        let text = |key: &str| {
            effect
                .params
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        match effect.method.as_str() {
            "notifications.show" => {
                let title = text("title");
                let body = text("body");
                self.push_toast(crate::notify::ToastKind::Job, &title, &body, "", None);
            }
            "commands.run" => self.handle_command(&text("command")),
            "terminal.sendText" => {
                if self.terms.term.session.is_some() {
                    self.terminal_leave_remote();
                    self.terminal_text(&text("text"));
                    if effect
                        .params
                        .get("enter")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        self.terminal_send(b"\r");
                    }
                }
            }
            "editor.open" => self.open_file(&text("path")),
            "shell.openExternal" => self.browser_navigate_to(&text("url")),
            "agent.launch" => {
                let agent = text("agent");
                let prompt = text("prompt");
                self.open_agent(
                    if agent.is_empty() { "claude" } else { &agent },
                    None,
                    (!prompt.is_empty()).then_some(prompt.as_str()),
                );
            }
            "plugin.request" => {
                let (plugin, command) = (text("plugin"), text("command"));
                self.run_plugin_command(
                    &plugin,
                    &command,
                    effect.params.get("args").cloned().unwrap_or(Value::Null),
                );
            }
            other => {
                let audit = Audit::new(&self.host.data_dir.join("plugins"));
                audit.record(
                    &effect.plugin,
                    other,
                    None,
                    lumen_workspace::plugins::v2::audit::Outcome::Error,
                    "this Lumen build does not perform that action yet",
                );
            }
        }
    }

    // ---- commands ----

    /// Run a contributed command: a declared action, or a call into the plugin's process.
    pub fn run_plugin_command(&mut self, plugin_id: &str, command_id: &str, args: Value) {
        let Some(v2) = v2_of(&self.ext.plugins, plugin_id).cloned() else {
            self.status = StatusMessage::error(tr_args(
                "plugins.msg.unavailable",
                &[("id", Arg::Str(plugin_id))],
            ));
            return;
        };
        let Some(command) = v2
            .manifest
            .contributes
            .commands
            .iter()
            .find(|command| command.id == command_id)
        else {
            self.status = StatusMessage::error(tr_args(
                "plugins.msg.no_command",
                &[
                    ("id", Arg::Str(plugin_id)),
                    ("command", Arg::Str(command_id)),
                ],
            ));
            return;
        };
        if !self.plugin_active(plugin_id) {
            self.status = StatusMessage::error(tr_args(
                "plugins.msg.needs_consent",
                &[("id", Arg::Str(plugin_id))],
            ));
            return;
        }
        match &command.action {
            Some(Action::Slash(line)) => self.handle_command(&line.clone()),
            Some(Action::OpenPanel(id)) => self.open_plugin_surface(plugin_id, false, id),
            Some(Action::OpenPage(id)) => self.open_plugin_surface(plugin_id, true, id),
            None => {
                let runtime = Arc::clone(&self.ext.plugin_host.runtime);
                let (plugin, command) = (plugin_id.to_owned(), command_id.to_owned());
                let (work_plugin, work_command) = (plugin.clone(), command.clone());
                self.ext.plugin_host.calls.push(Call {
                    plugin,
                    command,
                    job: Job::spawn(crate::i18n::inherit(move || {
                        runtime.run_command(&work_plugin, &work_command, &args)
                    })),
                });
                self.status = StatusMessage::info(tr_args(
                    "plugins.msg.running",
                    &[
                        ("plugin", Arg::Str(&v2.manifest.name)),
                        ("command", Arg::Str(command_id)),
                    ],
                ));
            }
        }
    }

    /// Whether a plugin command call is still running off the UI thread.
    pub(crate) fn plugin_calls_pending(&self) -> bool {
        !self.ext.plugin_host.calls.is_empty() || self.plugin_catalog_pending()
    }

    pub(crate) fn poll_plugin_calls(&mut self) -> bool {
        let mut changed = false;
        let mut index = 0;
        while index < self.ext.plugin_host.calls.len() {
            match self.ext.plugin_host.calls[index].job.poll() {
                JobPoll::Pending => index += 1,
                polled => {
                    let call = self.ext.plugin_host.calls.remove(index);
                    let label = format!("{} {}", call.plugin, call.command);
                    self.status = match polled {
                        JobPoll::Done(Ok(_)) => StatusMessage::info(tr_args(
                            "plugins.msg.done",
                            &[("label", Arg::Str(&label))],
                        )),
                        JobPoll::Done(Err(err)) => StatusMessage::error(format!("{label}: {err}")), // plugin-authored text
                        _ => StatusMessage::error(tr_args(
                            "plugins.msg.call_lost",
                            &[("label", Arg::Str(&label))],
                        )),
                    };
                    changed = true;
                }
            }
        }
        changed
    }

    fn plugin_active(&self, id: &str) -> bool {
        self.ext
            .plugins
            .iter()
            .any(|plugin| plugin.id == id && plugin.enabled && plugin.trusted)
    }

    /// Palette entries of active plugins: `<Plugin>: <title>`.
    pub(crate) fn plugin_palette_commands(&self) -> Vec<PaletteCommand> {
        let mut out = Vec::new();
        for entry in registry::entries(&self.ext.plugins, |c| c.commands.as_slice()) {
            if !entry.item.palette || out.len() >= MAX_PALETTE_ENTRIES {
                continue;
            }
            let label = format!("{}: {}", entry.plugin.manifest.name, entry.item.title);
            let id = format!("{PALETTE_PREFIX}{}:{}", entry.plugin.id(), entry.item.id);
            out.push(PaletteCommand {
                id: intern(id),
                label: intern(label),
                shortcut: "",
            });
        }
        for entry in registry::entries(&self.ext.plugins, |c| c.terminal_profiles.as_slice()) {
            if out.len() >= MAX_PALETTE_ENTRIES {
                break;
            }
            out.push(PaletteCommand {
                id: intern(format!(
                    "{PALETTE_PREFIX}{}:{TERMINAL_PREFIX}{}",
                    entry.plugin.id(),
                    entry.item.id
                )),
                label: intern(crate::i18n::tr_with(
                    "korean.msg.new_terminal",
                    &[
                        ("a1", &entry.plugin.manifest.name),
                        ("a2", &entry.item.title),
                    ],
                )),
                shortcut: "",
            });
        }
        out
    }

    /// Run a palette id produced by [`Self::plugin_palette_commands`].
    pub(crate) fn run_plugin_palette(&mut self, id: &str) {
        let Some(rest) = id.strip_prefix(PALETTE_PREFIX) else {
            return;
        };
        if let Some((plugin, command)) = rest.split_once(':') {
            if let Some(profile) = command.strip_prefix(TERMINAL_PREFIX) {
                self.open_plugin_terminal_profile(plugin, profile);
                return;
            }
            self.run_plugin_command(plugin, command, Value::Null);
        }
    }

    /// Fire a plugin keybinding for `chord`, if an active plugin bound it. Built-in chords win.
    pub(crate) fn plugin_chord(&mut self, chord: lumen_input::Chord) -> bool {
        let mut target = None;
        for entry in registry::entries(&self.ext.plugins, |c| c.keybindings.as_slice()) {
            if chord_matches(&entry.item.key, chord) {
                target = Some((entry.plugin.id().to_owned(), entry.item.command.clone()));
                break;
            }
        }
        let Some((plugin, command)) = target else {
            return false;
        };
        self.run_plugin_command(&plugin, &command, Value::Null);
        true
    }

    /// Hook events (`on_turn_complete`, ...) go to plugins that declared them.
    pub(crate) fn plugin_fire_hook(&self, event: &str, payload: &str) {
        if !self.ext.plugins.iter().any(|plugin| plugin.v2.is_some()) {
            return;
        }
        let runtime = Arc::clone(&self.ext.plugin_host.runtime);
        let (event, payload) = (
            event.to_owned(),
            serde_json::from_str::<Value>(payload).unwrap_or_else(|_| json!({"text": payload})),
        );
        std::thread::spawn(crate::i18n::inherit(move || {
            runtime.fire_hook(&event, &payload)
        }));
    }

    // ---- status bar, surfaces ----

    pub fn plugin_status_items(&self) -> Vec<PluginStatusItem> {
        registry::entries(&self.ext.plugins, |c| c.status_bar_items.as_slice())
            .into_iter()
            .map(|entry| {
                let live = self
                    .ext
                    .plugin_host
                    .runtime
                    .live(entry.plugin.id())
                    .status(&entry.item.id);
                let live = live.unwrap_or_default();
                PluginStatusItem {
                    plugin: entry.plugin.id().to_owned(),
                    id: entry.item.id.clone(),
                    text: live.text.unwrap_or_else(|| entry.item.text.clone()),
                    icon: live.icon.or_else(|| entry.item.icon.clone()),
                    tone: live.tone.unwrap_or_else(|| entry.item.tone.clone()),
                    tooltip: live.tooltip.unwrap_or_else(|| {
                        if entry.item.tooltip.is_empty() {
                            entry.plugin.manifest.name.clone()
                        } else {
                            entry.item.tooltip.clone()
                        }
                    }),
                    right: entry.item.right,
                    command: entry.item.command.clone(),
                }
            })
            .collect()
    }

    /// Panels and pages of active plugins, for the plugin list and the palette.
    pub fn plugin_surfaces(&self) -> Vec<(Surface, String)> {
        let mut out = Vec::new();
        for entry in registry::entries(&self.ext.plugins, |c| c.panels.as_slice()) {
            out.push((
                Surface {
                    plugin: entry.plugin.id().to_owned(),
                    page: false,
                    id: entry.item.id.clone(),
                },
                entry.item.title.clone(),
            ));
        }
        for entry in registry::entries(&self.ext.plugins, |c| c.pages.as_slice()) {
            out.push((
                Surface {
                    plugin: entry.plugin.id().to_owned(),
                    page: true,
                    id: entry.item.id.clone(),
                },
                entry.item.title.clone(),
            ));
        }
        out
    }

    /// Show a panel in the inspector's Plugins tab, or a page over the main card.
    pub fn open_plugin_surface(&mut self, plugin: &str, page: bool, id: &str) {
        if !self.plugin_active(plugin) {
            return;
        }
        let declared = v2_of(&self.ext.plugins, plugin).is_some_and(|v2| {
            let c = &v2.manifest.contributes;
            if page {
                c.pages.iter().any(|p| p.id == id)
            } else {
                c.panels.iter().any(|p| p.id == id)
            }
        });
        if !declared {
            return;
        }
        let surface = Surface {
            plugin: plugin.to_owned(),
            page,
            id: id.to_owned(),
        };
        if page {
            self.ext.plugin_host.surface = Some(surface);
            self.route_to_page(crate::pages::PageKind::Plugin);
        } else {
            self.select_plugin_dock(surface);
            self.set_inspector_tab(crate::InspectorTab::Plugins);
        }
    }

    /// Choose the panel the Plugins tab shows.
    pub fn select_plugin_dock(&mut self, surface: Surface) {
        if self.ext.plugin_host.dock.as_ref() != Some(&surface) {
            self.ext.plugin_host.dock_scroll = 0.0;
        }
        self.ext.plugin_host.dock = Some(surface);
    }

    /// Panels of active plugins, the ones the Plugins tab lists.
    pub fn plugin_dock_panels(&self) -> Vec<DockPanel> {
        let current = self.plugin_dock_surface();
        registry::entries(&self.ext.plugins, |c| c.panels.as_slice())
            .into_iter()
            .map(|entry| {
                let surface = Surface {
                    plugin: entry.plugin.id().to_owned(),
                    page: false,
                    id: entry.item.id.clone(),
                };
                DockPanel {
                    selected: current.as_ref() == Some(&surface),
                    surface,
                    title: entry.item.title.clone(),
                    plugin_name: entry.plugin.manifest.name.clone(),
                }
            })
            .collect()
    }

    fn plugin_dock_surface(&self) -> Option<Surface> {
        let panels: Vec<Surface> = registry::entries(&self.ext.plugins, |c| c.panels.as_slice())
            .into_iter()
            .map(|entry| Surface {
                plugin: entry.plugin.id().to_owned(),
                page: false,
                id: entry.item.id.clone(),
            })
            .collect();
        self.ext
            .plugin_host
            .dock
            .clone()
            .filter(|dock| panels.contains(dock))
            .or_else(|| panels.into_iter().next())
    }

    /// The panel the Plugins tab shows, with its tree.
    pub fn plugin_dock_view(&self) -> Option<SurfaceView> {
        self.plugin_surface_view_for(&self.plugin_dock_surface()?)
    }

    pub fn plugin_dock_scroll(&self) -> f32 {
        self.ext.plugin_host.dock_scroll
    }

    /// The view reports content and viewport heights each frame.
    pub fn report_plugin_dock_extent(&self, content: f32, view: f32) {
        self.ext.plugin_host.dock_extent.set((content, view));
    }

    /// Wheel over the inspector while the Plugins tab shows. True when handled.
    pub(crate) fn plugin_dock_wheel(&mut self, delta: f32) -> bool {
        if !self.layout.inspector_open || self.inspector_tab() != crate::InspectorTab::Plugins {
            return false;
        }
        let (content, view) = self.ext.plugin_host.dock_extent.get();
        let max = (content - view).max(0.0);
        self.ext.plugin_host.dock_scroll =
            (self.ext.plugin_host.dock_scroll - delta).clamp(0.0, max);
        true
    }

    /// The open page with its tree: static, or what the plugin last rendered.
    pub fn plugin_surface_view(&self) -> Option<SurfaceView> {
        self.plugin_surface_view_for(&self.ext.plugin_host.surface.clone()?)
    }

    fn plugin_surface_view_for(&self, surface: &Surface) -> Option<SurfaceView> {
        let surface = surface.clone();
        let v2 = v2_of(&self.ext.plugins, &surface.plugin)?;
        let c = &v2.manifest.contributes;
        let declared = if surface.page {
            c.pages.iter().find(|p| p.id == surface.id)
        } else {
            c.panels.iter().find(|p| p.id == surface.id)
        }?;
        let tree = self
            .ext
            .plugin_host
            .runtime
            .live(&surface.plugin)
            .tree(surface.page, &surface.id)
            .or_else(|| declared.tree.clone());
        Some(SurfaceView {
            title: declared.title.clone(),
            plugin_name: v2.manifest.name.clone(),
            tree,
            surface,
        })
    }

    /// A button, list row or form submission in a plugin's UI.
    pub fn plugin_ui_press(&mut self, command: &str, arg: Value) {
        let Some(surface) = self.ext.plugin_host.surface.clone() else {
            return;
        };
        self.plugin_ui_press_on(&surface, command, arg);
    }

    /// The same, for the panel or page that drew the control.
    pub fn plugin_ui_press_on(&mut self, surface: &Surface, command: &str, arg: Value) {
        let args = json!({"surface": {"kind": if surface.page { "page" } else { "panel" }, "id": surface.id}, "value": arg});
        self.run_plugin_command(&surface.plugin.clone(), command, args);
    }

    /// Value a form field currently holds on the open surface (user's edit or the default).
    pub fn plugin_form_value(
        &self,
        surface: &Surface,
        field: &str,
        default: Option<&Value>,
    ) -> Option<Value> {
        let key = format!("{}/{}/{field}", surface.plugin, surface.id);
        self.ext
            .plugin_host
            .form_values
            .get(&key)
            .cloned()
            .or_else(|| default.cloned())
    }

    pub fn plugin_form_set(&mut self, surface: &Surface, field: &str, value: Value) {
        self.ext
            .plugin_host
            .form_values
            .insert(format!("{}/{}/{field}", surface.plugin, surface.id), value);
    }

    /// Submit a form: check the values against its fields, then run its command.
    pub fn plugin_form_submit(
        &mut self,
        fields: &[lumen_workspace::plugins::v2::ui_tree::FormField],
        command: &str,
    ) {
        let Some(surface) = self.ext.plugin_host.surface.clone() else {
            return;
        };
        self.plugin_form_submit_on(&surface, fields, command);
    }

    /// Submit a form drawn by `surface`.
    pub fn plugin_form_submit_on(
        &mut self,
        surface: &Surface,
        fields: &[lumen_workspace::plugins::v2::ui_tree::FormField],
        command: &str,
    ) {
        let surface = surface.clone();
        // A value still being typed counts as entered.
        if matches!(
            self.ext.plugin_host.editing,
            Some(Editing::FormField { .. })
        ) {
            self.plugin_form_commit();
        }
        let mut values = serde_json::Map::new();
        for field in fields {
            if let Some(value) =
                self.plugin_form_value(&surface, &field.key, field.default.as_ref())
            {
                values.insert(field.key.clone(), value);
            }
        }
        match lumen_workspace::plugins::v2::ui_tree::check_submission(fields, &values) {
            Ok(clean) => self.plugin_ui_press(command, Value::Object(clean)),
            Err(err) => {
                self.status = StatusMessage::error(tr_args(
                    "plugins.msg.form_error",
                    &[("err", Arg::Str(&err))],
                ))
            }
        }
    }

    // ---- detail, settings, audit ----

    pub fn plugin_selected(&self) -> Option<&str> {
        self.ext.plugin_host.selected.as_deref()
    }

    pub fn toggle_plugin_selected(&mut self, id: &str) {
        self.ext.plugin_host.selected = if self.ext.plugin_host.selected.as_deref() == Some(id) {
            None
        } else {
            Some(id.to_owned())
        };
    }

    pub fn plugin_consent_summary(&self, id: &str) -> Option<ConsentSummary> {
        v2_of(&self.ext.plugins, id).map(|v2| summarize(v2))
    }

    pub fn plugin_runtime_status(&self, id: &str) -> Option<RuntimeStatus> {
        self.ext
            .plugin_host
            .runtime
            .status()
            .into_iter()
            .find(|row| row.id == id)
    }

    pub fn plugin_audit_tail(&self, id: &str, limit: usize) -> Vec<AuditEntry> {
        Audit::new(&self.host.data_dir.join("plugins")).tail(Some(id), limit)
    }

    pub fn plugin_update_note(&self, id: &str) -> Option<&str> {
        self.ext
            .plugin_host
            .update_status
            .get(id)
            .map(String::as_str)
    }

    /// Declared settings of a plugin with their current values.
    pub fn plugin_settings(&self, id: &str) -> Vec<(Setting, Option<Value>)> {
        let Some(v2) = v2_of(&self.ext.plugins, id) else {
            return Vec::new();
        };
        let store = PluginStore::new(&self.host.data_dir, id);
        v2.manifest
            .contributes
            .settings
            .iter()
            .map(|setting| {
                (
                    setting.clone(),
                    store
                        .setting_get(&v2.manifest.contributes.settings, &setting.key)
                        .ok()
                        .flatten(),
                )
            })
            .collect()
    }

    pub fn set_plugin_setting(&mut self, id: &str, key: &str, value: Value) {
        let Some(v2) = v2_of(&self.ext.plugins, id).cloned() else {
            return;
        };
        let store = PluginStore::new(&self.host.data_dir, id);
        match store.setting_set(&v2.manifest.contributes.settings, key, value) {
            Ok(()) => {
                self.status = StatusMessage::info(tr_args(
                    "plugins.msg.saved",
                    &[
                        ("plugin", Arg::Str(&v2.manifest.name)),
                        ("key", Arg::Str(key)),
                    ],
                ))
            }
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// Step a boolean setting or cycle an enum setting (the click on a settings row).
    pub fn cycle_plugin_setting(&mut self, id: &str, key: &str) {
        let Some((setting, current)) = self
            .plugin_settings(id)
            .into_iter()
            .find(|(setting, _)| setting.key == key)
        else {
            return;
        };
        let next = match (&setting.ty, &setting.options) {
            (SettingType::Boolean, _) => {
                Value::Bool(!current.and_then(|v| v.as_bool()).unwrap_or(false))
            }
            (_, options) if !options.is_empty() => {
                let at = options
                    .iter()
                    .position(|(value, _)| Some(value) == current.as_ref())
                    .map_or(0, |i| (i + 1) % options.len());
                options[at].0.clone()
            }
            _ => return,
        };
        self.set_plugin_setting(id, key, next);
    }

    /// Start editing a text or number setting in the shared plugin text field.
    pub fn begin_plugin_setting_edit(&mut self, id: &str, key: &str) {
        let current = self
            .plugin_settings(id)
            .into_iter()
            .find(|(setting, _)| setting.key == key)
            .and_then(|(_, value)| value);
        let text = match current {
            Some(Value::String(text)) => text,
            Some(other) => other.to_string(),
            None => String::new(),
        };
        self.ext.plugin_host.editing = Some(Editing::Setting {
            plugin: id.to_owned(),
            key: key.to_owned(),
        });
        self.settings_set_text(crate::SettingsField::PluginValue, &text);
        self.settings_focus_field(crate::SettingsField::PluginValue);
    }

    /// The `(plugin, setting key)` being edited in the Plugins pane's text field.
    pub fn plugin_editing_setting(&self) -> Option<(&str, &str)> {
        match &self.ext.plugin_host.editing {
            Some(Editing::Setting { plugin, key }) => Some((plugin.as_str(), key.as_str())),
            _ => None,
        }
    }

    /// Start typing into a text or number field of the open plugin page.
    pub fn begin_plugin_form_edit(&mut self, surface: &Surface, key: &str, current: &str) {
        self.ext.plugin_host.editing = Some(Editing::FormField {
            surface: surface.clone(),
            key: key.to_owned(),
        });
        let flat: String = current.chars().filter(|ch| !ch.is_control()).collect();
        self.ext.plugin_host.edit_field.set_text(&flat);
        self.ext.plugin_host.edit_field.clear_history();
        self.ext.plugin_host.edit_field.move_doc_end(false);
    }

    /// The field of the open page being typed into, with its text field.
    pub fn plugin_form_editing(&self) -> Option<(&str, &TextField)> {
        match &self.ext.plugin_host.editing {
            Some(Editing::FormField { key, .. }) => {
                Some((key.as_str(), &self.ext.plugin_host.edit_field))
            }
            _ => None,
        }
    }

    /// Keys while a plugin page field is being edited. True when the key was consumed.
    pub(crate) fn plugin_page_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        use lumen_input::KeyInput;
        if !matches!(
            self.ext.plugin_host.editing,
            Some(Editing::FormField { .. })
        ) {
            return false;
        }
        match key {
            KeyInput::Escape => self.ext.plugin_host.editing = None,
            KeyInput::Enter | KeyInput::Tab => self.plugin_form_commit(),
            KeyInput::Copy => {
                if let Some(text) = self.ext.plugin_host.edit_field.copy().map(str::to_owned) {
                    self.copy_text(&text, "text");
                }
            }
            KeyInput::Cut => {
                if let Some(text) = self.ext.plugin_host.edit_field.cut() {
                    self.copy_text(&text, "text");
                }
            }
            other => {
                if !crate::composer_field::field::edit_field_key(
                    &mut self.ext.plugin_host.edit_field,
                    other,
                ) {
                    return false;
                }
            }
        }
        true
    }

    /// A press elsewhere ends a plugin field edit, keeping what was typed.
    pub(crate) fn plugin_pointer_down(&mut self, key: Option<&str>) {
        if matches!(
            self.ext.plugin_host.editing,
            Some(Editing::FormField { .. })
        ) && !key
            .is_some_and(|key| key.starts_with("plugin.ui.field.") || key == "plugin.field.edit")
        {
            self.plugin_form_commit();
        }
    }

    fn plugin_form_commit(&mut self) {
        let Some(Editing::FormField { surface, key }) = self.ext.plugin_host.editing.take() else {
            return;
        };
        let text = self.ext.plugin_host.edit_field.text().to_owned();
        self.ext.plugin_host.edit_field.set_text("");
        let is_number = self
            .plugin_surface_view_for(&surface)
            .and_then(|view| view.tree)
            .is_some_and(|tree| form_field_is_number(&tree, &key));
        let value = if is_number {
            serde_json::from_str::<Value>(text.trim())
                .ok()
                .filter(Value::is_number)
                .unwrap_or(Value::String(text))
        } else {
            Value::String(text)
        };
        self.plugin_form_set(&surface, &key, value);
    }

    /// Enter in the plugin text field: store the value.
    pub(crate) fn plugin_commit_edit(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(crate::SettingsField::PluginValue)
            .to_owned();
        match self.ext.plugin_host.editing.take() {
            Some(Editing::Setting { plugin, key }) => {
                let number = self
                    .plugin_settings(&plugin)
                    .into_iter()
                    .find(|(s, _)| s.key == key)
                    .is_some_and(|(s, _)| matches!(s.ty, SettingType::Number { .. }));
                let value = if number {
                    serde_json::from_str::<Value>(text.trim()).unwrap_or(Value::String(text))
                } else {
                    Value::String(text)
                };
                self.set_plugin_setting(&plugin, &key, value);
            }
            Some(form @ Editing::FormField { .. }) => self.ext.plugin_host.editing = Some(form),
            None => {}
        }
        self.settings_blur();
    }

    /// The detail rows of a format-2 plugin, or `None` for a format-1 plugin.
    pub fn plugin_detail(&self, id: &str) -> Option<PluginDetail> {
        let plugin = self.ext.plugins.iter().find(|plugin| plugin.id == id)?;
        let v2 = plugin.v2.as_ref()?;
        let summary = summarize(v2);
        let capabilities = summary
            .capabilities
            .iter()
            .map(|row| DetailCapability {
                title: cap_title(row.kind),
                description: cap_desc(row.kind),
                scope: row.scope.clone(),
                sensitive: row.sensitive,
                granted: row.granted,
            })
            .collect();
        let settings = self
            .plugin_settings(id)
            .into_iter()
            .map(|(setting, value)| {
                let kind = match (&setting.ty, setting.options.is_empty()) {
                    (SettingType::Boolean, _) => DetailSettingKind::Switch(
                        value.as_ref().and_then(Value::as_bool).unwrap_or(false),
                    ),
                    (_, false) => {
                        let label = setting
                            .options
                            .iter()
                            .find(|(option, _)| Some(option) == value.as_ref())
                            .map_or_else(
                                || tr("plugins.detail.empty_value"),
                                |(_, label)| label.clone(),
                            );
                        DetailSettingKind::Choice(label)
                    }
                    _ => DetailSettingKind::Text(match &value {
                        Some(Value::String(text)) => text.clone(),
                        Some(other) => other.to_string(),
                        None => tr("plugins.detail.empty_value"),
                    }),
                };
                DetailSetting {
                    key: setting.key,
                    title: setting.title,
                    description: setting.description,
                    kind,
                }
            })
            .collect();
        let process = (v2.manifest.profile
            == lumen_workspace::plugins::v2::profile::Profile::Command
            && plugin.trusted)
            .then(|| match self.plugin_runtime_status(id) {
                Some(status)
                    if status.state == lumen_workspace::plugins::v2::runtime::RunState::Running =>
                {
                    tr("plugins.detail.process_running")
                }
                Some(status) if status.last_error.is_some() => tr_args(
                    "plugins.detail.process_failed",
                    &[(
                        "error",
                        Arg::Str(status.last_error.as_deref().unwrap_or_default()),
                    )],
                ),
                _ => tr("plugins.detail.process_idle"),
            });
        Some(PluginDetail {
            id: id.to_owned(),
            profile_line: profile_line(summary.profile),
            source: v2.provenance.as_ref().map(|p| {
                tr_args(
                    "plugins.detail.source_line",
                    &[
                        ("kind", Arg::Str(p.kind.name())),
                        (
                            "origin",
                            Arg::Str(&format!(
                                "{}{}",
                                p.origin,
                                p.commit
                                    .as_deref()
                                    .map(|c| format!(
                                        " @ {}",
                                        c.chars().take(10).collect::<String>()
                                    ))
                                    .unwrap_or_default()
                            )),
                        ),
                    ],
                )
            }),
            capabilities,
            contributions: contribution_labels(&summary),
            warnings: localized_warnings(v2, summary.profile),
            settings,
            activity: self
                .plugin_audit_tail(id, 5)
                .into_iter()
                .rev()
                .map(|row| format!("{} {} {}", row.outcome, row.method, row.detail))
                .collect(),
            process,
            update_note: self.plugin_update_note(id).map(str::to_owned),
            surfaces: if plugin.trusted && plugin.enabled {
                self.plugin_surfaces()
                    .into_iter()
                    .filter(|(surface, _)| surface.plugin == id)
                    .collect()
            } else {
                Vec::new()
            },
            installed: self.plugin_is_installed(id),
            trusted: plugin.trusted,
            stale: summary.stale.is_some(),
        })
    }

    // ---- consent ----

    /// Open the consent dialog for a plugin (format 2) or trust a format-1 plugin directly.
    pub(crate) fn request_plugin_consent(&mut self, id: &str) {
        let Some(plugin) = self.ext.plugins.iter().find(|plugin| plugin.id == id) else {
            return;
        };
        let Some(v2) = plugin.v2.clone() else {
            return;
        };
        let summary = summarize(&v2);
        let name = v2.manifest.name.clone();
        // The title names the plugin; the body starts with how it runs.
        let mut body = profile_line(summary.profile);
        if summary.capabilities.is_empty() {
            body.push_str("\n\n");
            body.push_str(&tr("plugins.consent.no_permissions"));
        } else {
            body.push_str("\n\n");
            body.push_str(&tr("plugins.consent.permissions"));
            for row in &summary.capabilities {
                let scope = if row.scope.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", row.scope)
                };
                body.push_str(&format!(
                    "\n{} {}{scope}: {}",
                    if row.sensitive { "!" } else { "-" },
                    cap_title(row.kind),
                    cap_desc(row.kind)
                ));
            }
        }
        let adds = contribution_labels(&summary);
        if !adds.is_empty() {
            body.push_str("\n\n");
            body.push_str(&tr_args(
                "plugins.consent.adds",
                &[("list", Arg::Str(&adds.join(", ")))],
            ));
        }
        let warning = localized_warnings(&v2, summary.profile).into_iter().next();
        let stale = summary.stale.is_some();
        self.set_confirm(crate::ConfirmState {
            kind: crate::ConfirmKind::PluginConsent { id: id.to_owned() },
            title: tr_args(
                if stale {
                    "plugins.consent.title_changed"
                } else {
                    "plugins.consent.title"
                },
                &[("name", Arg::Str(&name))],
            ),
            body,
            confirm_label: tr("plugins.consent.allow"),
            destructive: false,
            input: None,
            input_cursor: 0,
            focus: crate::ConfirmFocus::Cancel,
            error: None,
            warning,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// The Allow button of the consent dialog: grant everything the manifest declares.
    pub(crate) fn grant_plugin_consent(&mut self, id: &str) {
        let Some(plugin) = self.ext.plugins.iter().find(|plugin| plugin.id == id) else {
            return;
        };
        let Some(v2) = plugin.v2.clone() else {
            return;
        };
        let hash = plugin.manifest_hash.clone();
        let id = id.to_owned();
        let shown = v2.manifest.name.clone();
        self.change_plugins(
            crate::i18n::tr_with("korean.msg.plugin_consent", &[("id", &id)]),
            move |dir| consent::grant(dir, &v2.manifest, &hash, None),
            move |_| format!("Allowed {shown}"),
        );
    }

    pub(crate) fn revoke_plugin_consent(&mut self, id: &str) {
        let id = id.to_owned();
        let shown = id.clone();
        self.change_plugins(
            crate::i18n::tr_with("korean.msg.plugin_withdrawing_consent", &[("id", &id)]),
            move |dir| consent::revoke(dir, &id),
            move |_| crate::i18n::tr_with("korean.msg.withdrew_consent_from", &[("shown", &shown)]),
        );
    }

    // ---- install, update, uninstall ----

    /// Install from the text in the Plugins pane's source field.
    pub fn install_plugin_from_field(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(crate::SettingsField::PluginSource)
            .trim()
            .to_owned();
        self.install_plugin_source(&text);
        self.settings_set_text(crate::SettingsField::PluginSource, "");
    }

    /// Install a plugin from a git URL, a folder or an archive (the `/plugins install` argument).
    pub fn install_plugin_source(&mut self, text: &str) {
        let text = text.trim().to_owned();
        let source = match Source::parse(&text) {
            Ok(source) => source,
            Err(err) => {
                self.status = StatusMessage::error(err);
                return;
            }
        };
        self.note_feature("plugins");
        let data_dir = self.host.data_dir.clone();
        self.change_plugins(
            crate::i18n::tr_with("korean.msg.installing_plugin_from", &[("text", &text)]),
            move |_| install::install(&data_dir, &source, &SystemGit, &lumen_version()).map(|_| ()),
            move |_| tr("korean.msg.plugin_installed_review_its_permissions"),
        );
    }

    pub fn check_plugin_update(&mut self, id: &str) {
        let (data_dir, work_id, shown) = (self.host.data_dir.clone(), id.to_owned(), id.to_owned());
        self.spawn_task(
            crate::i18n::tr_with("korean.msg.checking_for_updates", &[("id", &id)]),
            move || install::check_update(&data_dir, &work_id, &SystemGit),
            move |s, result| {
                let note = match result {
                    Ok(UpdateStatus::UpToDate) => tr("korean.msg.up_to_date"),
                    Ok(UpdateStatus::Available { latest, .. }) => crate::i18n::tr_with(
                        "korean.msg.update_available",
                        &[("a1", &(latest.chars().take(10).collect::<String>()))],
                    ),
                    Ok(UpdateStatus::Unknown(why)) => why,
                    Err(err) => err,
                };
                s.ext.plugin_host.update_status.insert(shown, note);
            },
        );
    }

    pub fn update_plugin(&mut self, id: &str) {
        let (data_dir, work_id, shown) = (self.host.data_dir.clone(), id.to_owned(), id.to_owned());
        self.change_plugins(
            crate::i18n::tr_with("korean.msg.updating_plugin", &[("id", &id)]),
            move |_| install::update(&data_dir, &work_id, &SystemGit, &lumen_version()).map(|_| ()),
            move |_| {
                crate::i18n::tr_with(
                    "korean.msg.updated_it_needs_your_consent_again",
                    &[("shown", &shown)],
                )
            },
        );
    }

    pub fn uninstall_plugin(&mut self, id: &str) {
        let (data_dir, work_id, shown) = (self.host.data_dir.clone(), id.to_owned(), id.to_owned());
        self.ext.plugin_host.selected = None;
        self.change_plugins(
            crate::i18n::tr_with("korean.msg.removing_plugin", &[("id", &id)]),
            move |_| install::uninstall(&data_dir, &work_id, false),
            move |_| format!("Removed {shown}"),
        );
    }

    /// True for a plugin that was installed by Lumen (it has provenance and sits in the data dir).
    pub fn plugin_is_installed(&self, id: &str) -> bool {
        self.ext.plugins.iter().any(|plugin| {
            plugin.id == id
                && plugin.source == "local"
                && plugin.v2.as_ref().is_some_and(|v2| v2.provenance.is_some())
        })
    }
}

/// Mirror the themes of active plugins into `<data>/themes/plugin-<plugin>-<theme>.json`, where the
/// existing theme loader finds them, and remove mirrors of plugins that went away.
fn sync_theme_files(data_dir: &std::path::Path, plugins: &[Plugin]) {
    let dir = data_dir.join("themes");
    let mut wanted: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for entry in registry::entries(plugins, |c| c.themes.as_slice())
        .into_iter()
        .chain(registry::entries(plugins, |c| c.terminal_themes.as_slice()))
    {
        let Ok(bytes) = std::fs::read(entry.plugin.path(&entry.item.path)) else {
            continue;
        };
        if bytes.len() as u64 > lumen_workspace::plugins::v2::devtools::MAX_THEME_BYTES {
            continue;
        }
        wanted.insert(
            format!("plugin-{}-{}.json", entry.plugin.id(), entry.item.id),
            bytes,
        );
    }
    if wanted.is_empty() && !dir.is_dir() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(existing) = std::fs::read_dir(&dir) {
        for file in existing.filter_map(Result::ok) {
            let name = file.file_name().to_string_lossy().into_owned();
            if name.starts_with("plugin-") && name.ends_with(".json") && !wanted.contains_key(&name)
            {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }
    for (name, bytes) in wanted {
        let path = dir.join(&name);
        if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
            let _ = lumen_core::fsutil::write_atomic(&path, bytes);
        }
    }
}

fn form_field_is_number(tree: &UiNode, key: &str) -> bool {
    match tree {
        UiNode::Stack { children, .. } => children
            .iter()
            .any(|child| form_field_is_number(child, key)),
        UiNode::Form { fields, .. } => fields
            .iter()
            .any(|field| field.key == key && matches!(field.kind, FieldKind::Number)),
        _ => false,
    }
}

/// Does a normalised plugin chord (`mod+shift+k`) equal the pressed chord?
fn chord_matches(key: &str, pressed: lumen_input::Chord) -> bool {
    use lumen_input::ChordKey;
    let Some(normal) = normalize_chord(key) else {
        return false;
    };
    let parts: Vec<&str> = normal.split('+').collect();
    let Some((last, mods)) = parts.split_last() else {
        return false;
    };
    let wants = |name: &str| mods.contains(&name);
    let cmd = wants("mod") || wants("cmd") || wants("ctrl");
    let chord_key = match *last {
        "left" => ChordKey::Left,
        "right" => ChordKey::Right,
        "up" => ChordKey::Up,
        "down" => ChordKey::Down,
        "home" => ChordKey::Home,
        "end" => ChordKey::End,
        "pageup" => ChordKey::PageUp,
        "pagedown" => ChordKey::PageDown,
        "backspace" => ChordKey::Backspace,
        "delete" => ChordKey::Delete,
        "enter" => ChordKey::Enter,
        "comma" => ChordKey::Char(','),
        "period" => ChordKey::Char('.'),
        "slash" => ChordKey::Char('/'),
        "backquote" => ChordKey::Char('`'),
        name if name.starts_with('f') && name.len() > 1 => match name[1..].parse::<u8>() {
            Ok(n) => ChordKey::F(n),
            Err(_) => return false,
        },
        name if name.chars().count() == 1 => ChordKey::Char(name.chars().next().unwrap_or(' ')),
        _ => return false,
    };
    pressed.key == chord_key
        && pressed.mods.cmd == cmd
        && pressed.mods.shift == wants("shift")
        && pressed.mods.alt == wants("alt")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_input::{Chord, ChordKey, ChordMods};

    fn chord(key: ChordKey, shift: bool, alt: bool, cmd: bool) -> Chord {
        Chord {
            key,
            mods: ChordMods { shift, alt, cmd },
        }
    }

    #[test]
    fn plugin_chords_match_exactly() {
        assert!(chord_matches(
            "Mod+Shift+K",
            chord(ChordKey::Char('k'), true, false, true)
        ));
        assert!(!chord_matches(
            "Mod+Shift+K",
            chord(ChordKey::Char('k'), false, false, true)
        ));
        assert!(!chord_matches(
            "Mod+K",
            chord(ChordKey::Char('k'), false, true, true)
        ));
        assert!(chord_matches(
            "Alt+F5",
            chord(ChordKey::F(5), false, true, false)
        ));
        assert!(chord_matches(
            "Ctrl+Enter",
            chord(ChordKey::Enter, false, false, true)
        ));
        assert!(
            !chord_matches("K", chord(ChordKey::Char('k'), false, false, false)),
            "a chord needs a modifier"
        );
        assert!(!chord_matches(
            "Mod+Hyper+K",
            chord(ChordKey::Char('k'), false, false, true)
        ));
    }
}
