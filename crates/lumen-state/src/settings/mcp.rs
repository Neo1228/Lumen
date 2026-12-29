//! MCP servers in Settings: list, add, edit, enable, disable and remove the servers of the user's
//! own `mcp.json` (the file the agent already reads), and show the trust state of the servers a
//! workspace brings along.
//!
//! A disabled server moves from `mcpServers` to `disabledMcpServers` in the same file. The loader
//! reads only `mcpServers`, so a disabled server is simply not started, and enabling it moves the
//! entry back unchanged. The file is always written in the `{"mcpServers": {..}}` form.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lumen_provider::{McpServerStats, McpToolChange};
use serde_json::{Map, Value};

use super::nav::{Confirm, SettingsField};
use crate::State;
use crate::status::StatusMessage;

const ENABLED_KEY: &str = "mcpServers";
const DISABLED_KEY: &str = "disabledMcpServers";
/// A user file larger than this is not edited from Settings.
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// The loader keeps at most this many servers.
const MAX_SERVERS: usize = 16;

/// How a server is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpTransport {
    Stdio,
    Http,
}

/// One server row of the Settings list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpEntry {
    pub name: String,
    pub transport: McpTransport,
    /// Command (stdio) or URL without credentials (http), for display.
    pub target: String,
    pub arg_count: usize,
    pub enabled: bool,
    /// The administrator policy does not let this server start.
    pub blocked: bool,
}

/// What is worth knowing about a server beyond its configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpNote {
    /// Tools, token cost and last call, once the server has been listed.
    pub stats: Option<McpServerStats>,
    /// The package an `npx`/`uvx` launch fetches without an exact version.
    pub unpinned: Option<String>,
}

/// Trust state of the workspace's own MCP files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMcpTrust {
    /// No `mcp.json` in the workspace.
    NoFile,
    Trusted,
    /// Present but not approved (or changed since it was).
    Pending {
        changed: bool,
    },
}

/// One entry of the bundled "Add an MCP server" catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McpCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub line: &'static str,
    pub url: &'static str,
    /// `coding`, `chat`, `monitoring`, `docs` or `more`.
    pub category: &'static str,
    /// Entries that need a token or site choice open the custom form prefilled.
    pub needs_custom: bool,
}

/// Built-in MCP server catalog (reference `MCP_SERVER_CATALOG`).
pub const MCP_CATALOG: &[McpCatalogEntry] = &[
    McpCatalogEntry {
        id: "github",
        name: "GitHub",
        line: "Issues, pull requests and code search",
        url: "https://api.githubcopilot.com/mcp/",
        category: "coding",
        needs_custom: true,
    },
    McpCatalogEntry {
        id: "linear",
        name: "Linear",
        line: "Read and update issues and projects",
        url: "https://mcp.linear.app/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "vercel",
        name: "Vercel",
        line: "Check deployments and read their logs",
        url: "https://mcp.vercel.com",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "sentry",
        name: "Sentry",
        line: "Look into errors and the events behind them",
        url: "https://mcp.sentry.dev/mcp",
        category: "monitoring",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "datadog",
        name: "Datadog",
        line: "Search logs, metrics and monitors",
        url: "https://mcp.datadoghq.com/v1/mcp",
        category: "monitoring",
        needs_custom: true,
    },
    McpCatalogEntry {
        id: "posthog",
        name: "PostHog",
        line: "Query product analytics and feature flags",
        url: "https://mcp.posthog.com/mcp",
        category: "monitoring",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "cloudflare",
        name: "Cloudflare",
        line: "Manage Workers, DNS and the rest of an account",
        url: "https://mcp.cloudflare.com/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "supabase",
        name: "Supabase",
        line: "Query databases and manage projects",
        url: "https://mcp.supabase.com/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "neon",
        name: "Neon",
        line: "Run SQL and manage Postgres branches",
        url: "https://mcp.neon.tech/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "netlify",
        name: "Netlify",
        line: "Deploy sites and check their builds",
        url: "https://mcp.netlify.com/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "gitlab",
        name: "GitLab",
        line: "Read and update issues and merge requests",
        url: "https://gitlab.com/api/v4/mcp",
        category: "coding",
        needs_custom: true,
    },
    McpCatalogEntry {
        id: "context7",
        name: "Context7",
        line: "Current docs and examples for code libraries",
        url: "https://mcp.context7.com/mcp",
        category: "coding",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "atlassian",
        name: "Atlassian",
        line: "Jira issues and Confluence pages",
        url: "https://mcp.atlassian.com/v2/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "notion",
        name: "Notion",
        line: "Search, read and edit pages",
        url: "https://mcp.notion.com/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "stripe",
        name: "Stripe",
        line: "Look up payments, customers and subscriptions",
        url: "https://mcp.stripe.com",
        category: "more",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "clickup",
        name: "ClickUp",
        line: "Manage tasks, lists and docs",
        url: "https://mcp.clickup.com/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "airtable",
        name: "Airtable",
        line: "Query and edit bases, tables and records",
        url: "https://mcp.airtable.com/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "todoist",
        name: "Todoist",
        line: "Add, sort and complete tasks",
        url: "https://ai.todoist.net/mcp",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "zapier",
        name: "Zapier",
        line: "Run actions in the apps you set up in Zapier",
        url: "https://mcp.zapier.com/api/v1/connect",
        category: "docs",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "granola",
        name: "Granola",
        line: "Search meeting notes and transcripts",
        url: "https://mcp.granola.ai/mcp",
        category: "more",
        needs_custom: false,
    },
    McpCatalogEntry {
        id: "intercom",
        name: "Intercom",
        line: "Search conversations, contacts and articles",
        url: "https://mcp.intercom.com/mcp",
        category: "more",
        needs_custom: true,
    },
];

fn mcp_catalog_entry(id: &str) -> Option<&'static McpCatalogEntry> {
    MCP_CATALOG.iter().find(|entry| entry.id == id)
}

/// The add/edit form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpForm {
    /// The server being edited; `None` adds a new one.
    pub editing: Option<String>,
}

#[derive(Debug, Default)]
pub struct McpUi {
    pub(crate) entries: Vec<McpEntry>,
    pub(crate) workspace: Vec<String>,
    pub(crate) trust: Option<WorkspaceMcpTrust>,
    pub(crate) warnings: Vec<String>,
    pub(crate) form: Option<McpForm>,
    /// Why the form was refused, shown under it.
    pub(crate) form_error: Option<String>,
    pub(crate) file_error: Option<String>,
    pub(crate) catalog_open: bool,
    pub(crate) catalog_view: String,
    pub(crate) auth: super::mcp_auth::McpAuthState,
    /// Per server name.
    notes: BTreeMap<String, McpNote>,
    /// Tools switched off until the user approves their new definition.
    changes: Vec<McpToolChange>,
    /// When the pane last read its data, in Unix seconds.
    read_at: i64,
}

impl McpUi {
    pub fn entries(&self) -> &[McpEntry] {
        &self.entries
    }

    pub fn note(&self, name: &str) -> Option<&McpNote> {
        self.notes.get(name)
    }

    pub fn changes(&self) -> &[McpToolChange] {
        &self.changes
    }

    /// When the pane last read its data, in Unix seconds.
    pub const fn read_at(&self) -> i64 {
        self.read_at
    }

    /// Names of the servers the workspace's own files define.
    pub fn workspace_servers(&self) -> &[String] {
        &self.workspace
    }

    pub fn trust(&self) -> WorkspaceMcpTrust {
        self.trust.unwrap_or(WorkspaceMcpTrust::NoFile)
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub const fn form(&self) -> Option<&McpForm> {
        self.form.as_ref()
    }

    pub fn form_error(&self) -> Option<&str> {
        self.form_error.as_deref()
    }

    /// Why the user file cannot be edited (unreadable or too large), if it cannot.
    pub fn file_error(&self) -> Option<&str> {
        self.file_error.as_deref()
    }

    pub const fn catalog_open(&self) -> bool {
        self.catalog_open
    }

    pub fn catalog_view(&self) -> &str {
        &self.catalog_view
    }
}

/// The two halves of the user's `mcp.json` plus whatever else the file held.
struct UserFile {
    root: Map<String, Value>,
}

impl UserFile {
    fn section(&self, key: &str) -> Map<String, Value> {
        self.root
            .get(key)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    }

    fn set_section(&mut self, key: &str, section: Map<String, Value>) {
        if section.is_empty() && key == DISABLED_KEY {
            self.root.remove(key);
        } else {
            self.root.insert(key.to_owned(), Value::Object(section));
        }
    }
}

/// `entry` (built from the form) on top of the keys of `old` that the form does not edit.
fn keep_unowned_keys(old: Option<&Value>, entry: Value) -> Value {
    let (Some(Value::Object(old)), Value::Object(new)) = (old, &entry) else {
        return entry;
    };
    let mut merged = old.clone();
    // A change between a URL and a command also drops what named the old transport.
    if old.contains_key("url") != new.contains_key("url") {
        merged.remove("type");
        merged.remove("transport");
    }
    for owned in ["url", "headers", "command", "args", "env"] {
        merged.remove(owned);
    }
    merged.extend(new.clone());
    Value::Object(merged)
}

/// Split a command line the way a shell would for quotes only: whitespace separates, `"..."` and
/// `'...'` group, a backslash escapes the next character outside single quotes.
pub fn split_words(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next() {
                Some(next @ ('"' | '\\')) => current.push(next),
                Some(next) => {
                    current.push('\\');
                    current.push(next);
                }
                None => current.push('\\'),
            },
            (Some(_), c) => current.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, '\\') => {
                started = true;
                current.push(chars.next().unwrap_or('\\'));
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            (None, c) => {
                started = true;
                current.push(c);
            }
        }
    }
    if quote.is_some() {
        return Err("unclosed quote".to_owned());
    }
    if started {
        words.push(current);
    }
    Ok(words)
}

/// The inverse of [`split_words`] for one word: quoted when it needs to be.
pub fn quote_word(word: &str) -> String {
    if !word.is_empty()
        && !word
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'))
    {
        return word.to_owned();
    }
    format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `https://user:pass@host/x` as `https://host/x`.
fn without_credentials(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("//") else {
        return url.to_owned();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rsplit_once('@') {
        Some((_, host)) => format!("{scheme}//{host}{}", &rest[end..]),
        None => url.to_owned(),
    }
}

fn not_allowed(name: &str, value: &Value) -> bool {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let args: Vec<String> = value
        .get("args")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let env = value
        .get("env")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .collect();
    lumen_common::admin_policy::current()
        .check_mcp(lumen_common::admin_policy::McpLaunch {
            name,
            command: text("command").unwrap_or_default(),
            args: &args,
            url: text("url"),
            env: &env,
        })
        .is_err()
}

fn entry_of(name: &str, value: &Value, enabled: bool) -> McpEntry {
    let obj = value.as_object();
    let url = obj.and_then(|o| o.get("url")).and_then(Value::as_str);
    match url {
        Some(url) => McpEntry {
            name: name.to_owned(),
            transport: McpTransport::Http,
            target: without_credentials(url),
            arg_count: 0,
            enabled,
            blocked: not_allowed(name, value),
        },
        None => McpEntry {
            name: name.to_owned(),
            transport: McpTransport::Stdio,
            target: obj
                .and_then(|o| o.get("command"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            arg_count: obj
                .and_then(|o| o.get("args"))
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            enabled,
            blocked: not_allowed(name, value),
        },
    }
}

impl State {
    /// The user's own MCP file (the one the agent reads from the data directory).
    pub(crate) fn mcp_user_path(&self) -> PathBuf {
        self.host.data_dir.join(lumen_core::paths::MCP_FILE)
    }

    fn mcp_read_user(&self) -> Result<UserFile, String> {
        let path = self.mcp_user_path();
        let Ok(meta) = std::fs::metadata(&path) else {
            return Ok(UserFile { root: Map::new() });
        };
        if meta.len() > MAX_FILE_BYTES {
            return Err(crate::i18n::tr_with(
                "korean.msg.is_too_large_to_edit_here",
                &[("path", &path.display())],
            ));
        }
        let text = std::fs::read_to_string(&path).map_err(|err| {
            crate::i18n::tr_with(
                "korean.msg.could_not_read",
                &[("path", &path.display()), ("err", &err)],
            )
        })?;
        if text.trim().is_empty() {
            return Ok(UserFile { root: Map::new() });
        }
        let value: Value = serde_json::from_str(&text).map_err(|err| {
            crate::i18n::tr_with(
                "korean.msg.is_not_valid_json",
                &[("path", &path.display()), ("err", &err)],
            )
        })?;
        let Value::Object(mut root) = value else {
            return Err(crate::i18n::tr_with(
                "korean.msg.must_be_a_json_object",
                &[("path", &path.display())],
            ));
        };
        if !root.contains_key(ENABLED_KEY) {
            // The bare form `{"name": {..}}`: lift the servers under the wrapper key.
            let disabled = root.remove(DISABLED_KEY);
            let servers = std::mem::take(&mut root);
            root.insert(ENABLED_KEY.to_owned(), Value::Object(servers));
            if let Some(disabled) = disabled {
                root.insert(DISABLED_KEY.to_owned(), disabled);
            }
        }
        Ok(UserFile { root })
    }

    fn mcp_write_user(&self, file: &UserFile) -> Result<(), String> {
        let path = self.mcp_user_path();
        let text = serde_json::to_string_pretty(&Value::Object(file.root.clone()))
            .map_err(|err| err.to_string())?;
        std::fs::create_dir_all(&self.host.data_dir).map_err(|err| err.to_string())?;
        lumen_core::fsutil::write_private(&path, text).map_err(|err| {
            crate::i18n::tr_with(
                "korean.msg.could_not_write",
                &[("path", &path.display()), ("err", &err)],
            )
        })
    }

    /// Re-read the user file and the workspace's files for the Settings list.
    pub(crate) fn mcp_reload(&mut self) {
        let mut ui = std::mem::take(&mut self.app.settings_ui.mcp);
        ui.entries.clear();
        ui.file_error = None;
        match self.mcp_read_user() {
            Ok(file) => {
                for (name, value) in file.section(ENABLED_KEY) {
                    ui.entries.push(entry_of(&name, &value, true));
                }
                for (name, value) in file.section(DISABLED_KEY) {
                    ui.entries.push(entry_of(&name, &value, false));
                }
                ui.entries.sort_by(|a, b| a.name.cmp(&b.name));
            }
            Err(err) => ui.file_error = Some(crate::error_text::localize(&err)),
        }
        let paths = [
            self.ws
                .cwd
                .join(lumen_core::paths::LUMEN_DIR)
                .join(lumen_core::paths::MCP_FILE),
            self.ws.cwd.join(lumen_core::paths::MCP_FILE),
        ];
        let present: Vec<PathBuf> = paths.into_iter().filter(|path| path.is_file()).collect();
        let config = lumen_provider::load_mcp_config_from_paths(&present);
        ui.workspace = config.servers.iter().map(|s| s.name.clone()).collect();
        ui.warnings = config.warnings;
        self.mcp_read_notes(&mut ui, config.servers);
        ui.trust = Some(if present.is_empty() {
            WorkspaceMcpTrust::NoFile
        } else {
            match lumen_provider::pending_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd) {
                Some(pending) => WorkspaceMcpTrust::Pending {
                    changed: pending.changed,
                },
                None => WorkspaceMcpTrust::Trusted,
            }
        });
        self.app.settings_ui.mcp = ui;
        self.mcp_auth_refresh();
    }

    /// Token cost, last call and launch warnings of every configured server, and the tools that
    /// wait for approval.
    fn mcp_read_notes(&self, ui: &mut McpUi, workspace: Vec<lumen_provider::McpServerConfig>) {
        let mut servers = workspace;
        if let Ok(file) = self.mcp_read_user() {
            let mut sections = file.section(ENABLED_KEY);
            sections.extend(file.section(DISABLED_KEY));
            let mut wrapper = Map::new();
            wrapper.insert(ENABLED_KEY.to_owned(), Value::Object(sections));
            // The user's own server wins a shared name, so it is read last.
            servers.extend(
                lumen_provider::parse_mcp_config(&Value::Object(wrapper).to_string()).servers,
            );
        }
        ui.notes = servers
            .iter()
            .map(|config| {
                let note = McpNote {
                    stats: lumen_provider::mcp_server_stats(
                        &self.host.data_dir,
                        &self.ws.cwd,
                        config,
                    ),
                    unpinned: lumen_provider::unpinned_mcp_package(&config.command, &config.args),
                };
                (config.name.clone(), note)
            })
            .collect();
        match lumen_provider::mcp_tool_changes(&self.host.data_dir) {
            Ok(changes) => ui.changes = changes,
            Err(err) => {
                ui.changes.clear();
                ui.warnings
                    .insert(0, crate::error_text::localize(&err.to_string()));
            }
        }
        ui.read_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            });
    }

    /// Approve the new definition of a changed tool: the one shown, identified by `hash`.
    pub fn mcp_approve_tool(&mut self, server_id: &str, tool: &str, hash: &str) {
        let result = lumen_provider::approve_mcp_tool(&self.host.data_dir, server_id, tool, hash);
        self.mcp_reload();
        match result {
            Ok(()) => self.settings_note(crate::i18n::tr_args(
                "settings_a.mcp.approved_note",
                &[(
                    "tool",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&tool)),
                )],
            )),
            Err(err) => self.mcp_fail(crate::error_text::localize(&err.to_string())),
        }
    }

    /// The enabled HTTP servers of the user's file: name, address and whether a key header is set.
    pub(super) fn mcp_http_servers(&self) -> Vec<(String, String, bool)> {
        let Ok(file) = self.mcp_read_user() else {
            return Vec::new();
        };
        file.section(ENABLED_KEY)
            .into_iter()
            .filter_map(|(name, value)| {
                let url = value.get("url")?.as_str()?.to_owned();
                let has_key =
                    value
                        .get("headers")
                        .and_then(Value::as_object)
                        .is_some_and(|headers| {
                            headers
                                .keys()
                                .any(|key| key.eq_ignore_ascii_case("authorization"))
                        });
                Some((name, url, has_key))
            })
            .collect()
    }

    fn mcp_fail(&mut self, message: impl Into<String>) {
        self.status = StatusMessage::error(message.into());
    }

    /// Open the bundled catalog dialog that adds a server in one step.
    pub fn mcp_catalog_open(&mut self) {
        self.app.settings_ui.mcp.catalog_open = true;
        self.app.settings_ui.mcp.catalog_view = "all".to_owned();
        self.settings_set_text(SettingsField::McpCatalogSearch, "");
        self.settings_focus_field(SettingsField::McpCatalogSearch);
    }

    pub fn mcp_catalog_close(&mut self) {
        self.app.settings_ui.mcp.catalog_open = false;
        self.app.settings_ui.mcp.catalog_view = "all".to_owned();
        self.settings_set_text(SettingsField::McpCatalogSearch, "");
        self.settings_blur();
    }

    pub fn mcp_catalog_select_view(&mut self, view: &str) {
        self.app.settings_ui.mcp.catalog_view = view.to_owned();
        self.settings_set_text(SettingsField::McpCatalogSearch, "");
    }

    /// Add the catalog entry `id`. Token/site entries open the custom form prefilled instead.
    pub fn mcp_catalog_add(&mut self, id: &str) {
        let Some(entry) = mcp_catalog_entry(id) else {
            return;
        };
        self.mcp_catalog_close();
        self.mcp_form_open(None);
        self.settings_set_text(SettingsField::McpName, entry.id);
        self.settings_set_text(SettingsField::McpTarget, entry.url);
        self.settings_set_text(SettingsField::McpArgs, "");
        let extra = if entry.needs_custom && entry.id == "github" {
            "Authorization=Bearer"
        } else {
            ""
        };
        self.settings_set_text(SettingsField::McpExtra, extra);
        if entry.needs_custom {
            self.settings_focus_field(SettingsField::McpTarget);
            return;
        }
        self.mcp_form_submit();
    }

    /// Open the form to add a server, or to edit `name`.
    pub fn mcp_form_open(&mut self, editing: Option<&str>) {
        let mut name = String::new();
        let mut target = String::new();
        let mut args = String::new();
        let mut extra = String::new();
        if let Some(editing) = editing {
            let file = match self.mcp_read_user() {
                Ok(file) => file,
                Err(err) => return self.mcp_fail(err),
            };
            let mut found = file.section(ENABLED_KEY);
            if !found.contains_key(editing) {
                found = file.section(DISABLED_KEY);
            }
            let Some(value) = found.get(editing).and_then(Value::as_object) else {
                return self.mcp_fail(crate::i18n::tr_args(
                    "state.msg.no_mcp_server_named_name",
                    &[(
                        "name",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&editing)),
                    )],
                ));
            };
            editing.clone_into(&mut name);
            if let Some(url) = value.get("url").and_then(Value::as_str) {
                url.clone_into(&mut target);
                extra = join_pairs(value.get("headers"), "=");
            } else {
                value
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .clone_into(&mut target);
                args = value
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(quote_word)
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                extra = join_pairs(value.get("env"), "=");
            }
        }
        self.settings_set_text(SettingsField::McpName, &name);
        self.settings_set_text(SettingsField::McpTarget, &target);
        self.settings_set_text(SettingsField::McpArgs, &args);
        self.settings_set_text(SettingsField::McpExtra, &extra);
        self.app.settings_ui.mcp.form = Some(McpForm {
            editing: editing.map(str::to_owned),
        });
        self.app.settings_ui.mcp.form_error = None;
        self.settings_focus_field(if editing.is_some() {
            SettingsField::McpTarget
        } else {
            SettingsField::McpName
        });
    }

    pub fn mcp_form_close(&mut self) {
        self.app.settings_ui.mcp.form = None;
        self.app.settings_ui.mcp.form_error = None;
        self.settings_blur();
    }

    /// Validate the form and write the server into the user file.
    pub fn mcp_form_submit(&mut self) {
        let Some(form) = self.app.settings_ui.mcp.form.clone() else {
            return;
        };
        match self.mcp_apply_form(&form) {
            Ok(name) => {
                self.mcp_form_close();
                self.mcp_reload();
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    "state.msg.mcp_server_name_saved_it_starts_when_a_tool_needs_it",
                    &[(
                        "name",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                    )],
                ));
            }
            Err(err) => {
                self.app.settings_ui.mcp.form_error = Some(crate::error_text::localize(&err))
            }
        }
    }

    fn mcp_apply_form(&self, form: &McpForm) -> Result<String, String> {
        let ui = &self.app.settings_ui;
        let name = ui.text(SettingsField::McpName).trim().to_owned();
        let target = ui.text(SettingsField::McpTarget).trim().to_owned();
        if name.is_empty() {
            return Err(crate::i18n::tr("korean.msg.name_the_server"));
        }
        if target.is_empty() {
            return Err(crate::i18n::tr(
                "korean.msg.enter_a_command_or_an_https_url",
            ));
        }
        let extra = split_words(ui.text(SettingsField::McpExtra)).map_err(|err| {
            crate::i18n::tr_with("korean.msg.environment_or_headers", &[("err", &err)])
        })?;
        let pairs = |what: &str| -> Result<Map<String, Value>, String> {
            let mut map = Map::new();
            for word in &extra {
                let Some((key, value)) = word.split_once('=') else {
                    return Err(crate::i18n::tr_with(
                        "korean.msg.write_key_value_got",
                        &[("what", &what), ("word", &word)],
                    ));
                };
                map.insert(key.to_owned(), Value::String(value.to_owned()));
            }
            Ok(map)
        };
        let entry = if target.starts_with("http://") || target.starts_with("https://") {
            let mut obj = Map::new();
            obj.insert("url".to_owned(), Value::String(target));
            let headers = pairs("Headers")?;
            if !headers.is_empty() {
                obj.insert("headers".to_owned(), Value::Object(headers));
            }
            Value::Object(obj)
        } else {
            let args = split_words(ui.text(SettingsField::McpArgs))
                .map_err(|err| format!("Arguments: {err}"))?;
            let mut obj = Map::new();
            obj.insert("command".to_owned(), Value::String(target));
            if !args.is_empty() {
                obj.insert(
                    "args".to_owned(),
                    Value::Array(args.into_iter().map(Value::String).collect()),
                );
            }
            let env = pairs("Environment")?;
            if !env.is_empty() {
                obj.insert("env".to_owned(), Value::Object(env));
            }
            Value::Object(obj)
        };
        let mut file = self.mcp_read_user()?;
        let mut enabled = file.section(ENABLED_KEY);
        let mut disabled = file.section(DISABLED_KEY);
        let entry = match form.editing.as_deref() {
            Some(old) => keep_unowned_keys(enabled.get(old).or_else(|| disabled.get(old)), entry),
            None => entry,
        };
        // The loader's own validation decides what is acceptable (transport policy, sizes).
        let mut probe = Map::new();
        probe.insert(name.clone(), entry.clone());
        let mut wrapper = Map::new();
        wrapper.insert(ENABLED_KEY.to_owned(), Value::Object(probe));
        let parsed = lumen_provider::parse_mcp_config(&Value::Object(wrapper).to_string());
        if parsed.servers.len() != 1 {
            return Err(parsed.warnings.first().cloned().unwrap_or_else(|| {
                crate::i18n::tr("korean.msg.the_server_definition_was_not_accepted")
            }));
        }
        let renamed = form.editing.as_deref().is_some_and(|old| old != name);
        let was_disabled = form
            .editing
            .as_deref()
            .is_some_and(|old| disabled.contains_key(old));
        if (form.editing.is_none() || renamed)
            && (enabled.contains_key(&name) || disabled.contains_key(&name))
        {
            return Err(crate::i18n::tr_with(
                "korean.msg.a_server_named_already_exists",
                &[("name", &name)],
            ));
        }
        if let Some(old) = form.editing.as_deref() {
            enabled.remove(old);
            disabled.remove(old);
        }
        if was_disabled {
            disabled.insert(name.clone(), entry);
        } else {
            if enabled.len() >= MAX_SERVERS {
                return Err(crate::i18n::tr_with(
                    "korean.msg.at_most_servers_are_loaded",
                    &[("MAX_SERVERS", &MAX_SERVERS)],
                ));
            }
            enabled.insert(name.clone(), entry);
        }
        file.set_section(ENABLED_KEY, enabled);
        file.set_section(DISABLED_KEY, disabled);
        self.mcp_write_user(&file)?;
        Ok(name)
    }

    /// Enable or disable `name` by moving it between the two sections.
    pub fn mcp_set_enabled(&mut self, name: &str, enable: bool) {
        let result = (|| -> Result<(), String> {
            let mut file = self.mcp_read_user()?;
            let mut enabled = file.section(ENABLED_KEY);
            let mut disabled = file.section(DISABLED_KEY);
            let (from, to) = if enable {
                (&mut disabled, &mut enabled)
            } else {
                (&mut enabled, &mut disabled)
            };
            let Some(value) = from.remove(name) else {
                return Ok(());
            };
            if enable && to.len() >= MAX_SERVERS {
                return Err(crate::i18n::tr_with(
                    "korean.msg.at_most_servers_are_loaded",
                    &[("MAX_SERVERS", &MAX_SERVERS)],
                ));
            }
            to.insert(name.to_owned(), value);
            file.set_section(ENABLED_KEY, enabled);
            file.set_section(DISABLED_KEY, disabled);
            self.mcp_write_user(&file)
        })();
        match result {
            Ok(()) => {
                self.mcp_reload();
                self.settings_note(if enable {
                    crate::i18n::tr_args(
                        "state.msg.mcp_server_name_enabled",
                        &[(
                            "name",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                        )],
                    )
                } else {
                    crate::i18n::tr_args(
                        "state.msg.mcp_server_name_disabled",
                        &[(
                            "name",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                        )],
                    )
                });
            }
            Err(err) => self.mcp_fail(err),
        }
    }

    /// Remove `name` (asks for a second press).
    pub fn mcp_remove(&mut self, name: &str) {
        if !self.settings_confirm(Confirm::McpRemove(name.to_owned())) {
            return;
        }
        self.mcp_remove_confirmed(name);
    }

    /// Remove `name` after the user confirmed it.
    pub(crate) fn mcp_remove_confirmed(&mut self, name: &str) {
        // The server's token leaves with it.
        self.mcp_sign_out(name);
        let result = (|| -> Result<(), String> {
            let mut file = self.mcp_read_user()?;
            let mut enabled = file.section(ENABLED_KEY);
            let mut disabled = file.section(DISABLED_KEY);
            enabled.remove(name);
            disabled.remove(name);
            file.set_section(ENABLED_KEY, enabled);
            file.set_section(DISABLED_KEY, disabled);
            self.mcp_write_user(&file)
        })();
        match result {
            Ok(()) => {
                self.mcp_reload();
                self.settings_note(crate::i18n::tr_args(
                    "state.msg.mcp_server_name_removed",
                    &[(
                        "name",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                    )],
                ));
            }
            Err(err) => self.mcp_fail(err),
        }
    }

    /// Copy (or move) the workspace's `mcpServers` into the user's own `mcp.json`.
    fn mcp_stash_workspace_servers(&mut self, remove_from_workspace: bool) {
        let result = (|| -> Result<usize, String> {
            let paths = [
                self.ws
                    .cwd
                    .join(lumen_core::paths::LUMEN_DIR)
                    .join(lumen_core::paths::MCP_FILE),
                self.ws.cwd.join(lumen_core::paths::MCP_FILE),
            ];
            let Some(path) = paths.into_iter().find(|path| path.is_file()) else {
                return Ok(0);
            };
            let text = std::fs::read_to_string(&path).map_err(|err| {
                crate::i18n::tr_with(
                    "korean.msg.could_not_read",
                    &[("path", &path.display()), ("err", &err)],
                )
            })?;
            let mut root: Value = serde_json::from_str(&text).map_err(|err| {
                crate::i18n::tr_with(
                    "korean.msg.is_not_valid_json",
                    &[("path", &path.display()), ("err", &err)],
                )
            })?;
            let Value::Object(ref mut root_map) = root else {
                return Err(crate::i18n::tr_with(
                    "korean.msg.must_be_a_json_object",
                    &[("path", &path.display())],
                ));
            };
            let servers = root_map
                .get(ENABLED_KEY)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if servers.is_empty() {
                return Ok(0);
            }
            let mut file = self.mcp_read_user()?;
            let mut enabled = file.section(ENABLED_KEY);
            let disabled = file.section(DISABLED_KEY);
            let mut added = Vec::new();
            for (name, value) in &servers {
                if enabled.contains_key(name) || disabled.contains_key(name) {
                    continue;
                }
                if enabled.len() >= MAX_SERVERS {
                    return Err(crate::i18n::tr_with(
                        "korean.msg.at_most_servers_are_loaded",
                        &[("MAX_SERVERS", &MAX_SERVERS)],
                    ));
                }
                enabled.insert(name.clone(), value.clone());
                added.push(name.clone());
            }
            file.set_section(ENABLED_KEY, enabled);
            file.set_section(DISABLED_KEY, disabled);
            self.mcp_write_user(&file)?;
            if remove_from_workspace && !added.is_empty() {
                if let Some(map) = root_map.get_mut(ENABLED_KEY).and_then(Value::as_object_mut) {
                    for name in &added {
                        map.remove(name);
                    }
                }
                let out = serde_json::to_string_pretty(&Value::Object(root_map.clone()))
                    .map_err(|err| err.to_string())?;
                lumen_core::fsutil::write_private(&path, out).map_err(|err| {
                    crate::i18n::tr_with(
                        "korean.msg.could_not_write",
                        &[("path", &path.display()), ("err", &err)],
                    )
                })?;
            }
            Ok(added.len())
        })();
        match result {
            Ok(0) => self.settings_note(crate::i18n::tr("settings_a.mcp.copy_none")),
            Ok(n) => {
                self.mcp_reload();
                self.settings_note(crate::i18n::tr_args(
                    if remove_from_workspace {
                        "settings_a.mcp.moved_note"
                    } else {
                        "settings_a.mcp.copied_note"
                    },
                    &[("n", crate::i18n::Arg::Usize(n))],
                ));
            }
            Err(err) => self.mcp_fail(err),
        }
    }

    pub fn mcp_copy_workspace_servers(&mut self) {
        self.mcp_stash_workspace_servers(false);
    }

    pub fn mcp_move_workspace_servers(&mut self) {
        self.mcp_stash_workspace_servers(true);
    }

    /// Approve the workspace's MCP files as they are now.
    pub fn mcp_trust_workspace(&mut self) {
        match lumen_provider::pending_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd) {
            None => self.settings_note(crate::i18n::tr(
                "state.msg.there_is_no_workspace_mcp_configuration_to_trust",
            )),
            Some(pending) => {
                match lumen_provider::trust_workspace_mcp_in(&self.host.data_dir, &pending) {
                    Ok(()) => {
                        self.ext.forget_mcp_announcement();
                        self.mcp_reload();
                        self.settings_note(crate::i18n::tr("state.msg.workspace_mcp_servers_trusted_they_start_when_a_tool_needs_them"));
                    }
                    Err(err) => self.mcp_fail(crate::i18n::tr_args(
                        "state.msg.could_not_trust_the_mcp_servers_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    )),
                }
            }
        }
    }

    pub fn mcp_untrust_workspace(&mut self) {
        match lumen_provider::untrust_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd) {
            Ok(()) => {
                self.ext.forget_mcp_announcement();
                self.mcp_reload();
                self.settings_note(crate::i18n::tr(
                    "state.msg.workspace_mcp_servers_are_no_longer_trusted",
                ));
            }
            Err(err) => self.mcp_fail(crate::i18n::tr_args(
                "state.msg.could_not_withdraw_trust_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            )),
        }
    }
}

fn join_pairs(value: Option<&Value>, sep: &str) -> String {
    value
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| {
                    value
                        .as_str()
                        .map(|value| quote_word(&format!("{key}{sep}{value}")))
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    #[test]
    fn editing_keeps_the_keys_the_form_does_not_own() {
        let old = serde_json::json!({
            "command": "run", "args": ["a"], "env": {"K": "1"}, "timeout": 9, "type": "stdio"
        });
        let edited = keep_unowned_keys(Some(&old), serde_json::json!({ "command": "other" }));
        assert_eq!(
            edited,
            serde_json::json!({ "command": "other", "timeout": 9, "type": "stdio" })
        );
        let moved = keep_unowned_keys(
            Some(&old),
            serde_json::json!({ "url": "https://mcp.internal" }),
        );
        assert_eq!(
            moved,
            serde_json::json!({ "url": "https://mcp.internal", "timeout": 9 })
        );
    }
}
