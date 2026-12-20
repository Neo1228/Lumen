//! The 17 contribution points: typed records and their strict parsers. Parsing checks shape and
//! limits only; cross-references (a keybinding's command, an execution profile's reach) are checked
//! by the manifest validator, and files the entries name are checked by directory validation.

use super::fields::{
    Obj, Res, display, field, index, object, only_keys, opt_array, opt_bool, opt_enum, opt_f64,
    opt_path, opt_str, req_ident, req_path, req_str, str_list,
};
use super::ui_tree::{UiNode, parse_tree};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const HOOK_EVENTS: [&str; 5] = [
    "on_agent_complete",
    "on_turn_complete",
    "on_git_output",
    "on_worktree_checkpoint",
    "on_worktree_created",
];
pub const PUSH_EVENTS: [&str; 4] = [
    "workspace.changed",
    "agent.status.changed",
    "appearance.changed",
    "settings.changed",
];
pub const ICONS: [&str; 28] = [
    "activity",
    "bar-chart",
    "bell",
    "blocks",
    "book",
    "bot",
    "bug",
    "calendar",
    "cloud",
    "code",
    "database",
    "file-text",
    "flag",
    "folder",
    "gauge",
    "globe",
    "hammer",
    "layers",
    "lightbulb",
    "package",
    "plug",
    "puzzle",
    "rocket",
    "star",
    "terminal",
    "wrench",
    "zap",
    "refresh",
];
pub const MENU_TARGETS: [&str; 6] = ["file", "folder", "editor", "terminal", "git-change", "tab"];

/// Per-point entry caps.
pub const LIMITS: [(&str, usize); 17] = [
    ("commands", 128),
    ("keybindings", 128),
    ("themes", 32),
    ("terminalThemes", 32),
    ("terminalProfiles", 16),
    ("quickCommands", 64),
    ("agents", 16),
    ("mcpServers", 16),
    ("settings", 64),
    ("panels", 16),
    ("pages", 16),
    ("statusBarItems", 8),
    ("skills", 32),
    ("contextMenus", 32),
    ("languagePacks", 16),
    ("hooks", 8),
    ("events", 4),
];

fn limit(point: &str) -> usize {
    LIMITS
        .iter()
        .find(|(name, _)| *name == point)
        .map_or(16, |(_, max)| *max)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Run a Lumen slash command line.
    Slash(String),
    OpenPanel(String),
    OpenPage(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub id: String,
    pub title: String,
    pub description: String,
    pub workspace_only: bool,
    /// Slash alias (`/alias`), lowercase.
    pub slash: Option<String>,
    pub palette: bool,
    /// `None`: the command is delivered to the plugin's process.
    pub action: Option<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keybinding {
    pub command: String,
    pub key: String,
    pub workspace_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub id: String,
    pub title: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguagePack {
    pub locale: String,
    pub path: String,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalProfile {
    pub id: String,
    pub title: String,
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickCommand {
    pub id: String,
    pub title: String,
    pub text: String,
    pub enter: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentEntry {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    pub url: Option<String>,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl McpServer {
    /// The form existing MCP resolution works with.
    pub fn to_legacy(&self) -> crate::plugins::PluginMcpServer {
        crate::plugins::PluginMcpServer {
            name: self.name.clone(),
            command: self.command.clone().unwrap_or_default(),
            args: self.args.clone(),
            env: self.env.clone(),
            url: self.url.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettingType {
    String {
        multiline: bool,
        max_length: Option<usize>,
    },
    Number {
        min: Option<f64>,
        max: Option<f64>,
        integer: bool,
    },
    Boolean,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub key: String,
    pub title: String,
    pub description: String,
    pub ty: SettingType,
    pub default: Option<Value>,
    pub options: Vec<(Value, String)>,
    pub placeholder: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub id: String,
    pub title: String,
    pub icon: String,
    /// Static tree; `None` means the plugin's process draws it through `ui.render`.
    pub tree: Option<UiNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusItem {
    pub id: String,
    pub text: String,
    pub icon: Option<String>,
    pub tone: String,
    pub tooltip: String,
    pub right: bool,
    pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    pub id: String,
    pub title: String,
    pub description: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextMenu {
    pub id: String,
    pub title: String,
    pub target: String,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    pub event: String,
    pub deny_on_error: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contributes {
    pub commands: Vec<Command>,
    pub keybindings: Vec<Keybinding>,
    pub themes: Vec<FileEntry>,
    pub terminal_themes: Vec<FileEntry>,
    pub terminal_profiles: Vec<TerminalProfile>,
    pub quick_commands: Vec<QuickCommand>,
    pub agents: Vec<AgentEntry>,
    pub mcp_servers: Vec<McpServer>,
    pub settings: Vec<Setting>,
    pub panels: Vec<Panel>,
    pub pages: Vec<Panel>,
    pub status_bar_items: Vec<StatusItem>,
    pub skills: Vec<Skill>,
    pub context_menus: Vec<ContextMenu>,
    pub language_packs: Vec<LanguagePack>,
    pub hooks: Vec<Hook>,
    pub events: Vec<String>,
}

impl Contributes {
    /// Entry count per point, in `POINT_PROFILES` order; used for the consent summary and `plugin list`.
    pub fn counts(&self) -> Vec<(&'static str, usize)> {
        vec![
            ("themes", self.themes.len()),
            ("terminalThemes", self.terminal_themes.len()),
            ("languagePacks", self.language_packs.len()),
            ("commands", self.commands.len()),
            ("keybindings", self.keybindings.len()),
            ("terminalProfiles", self.terminal_profiles.len()),
            ("quickCommands", self.quick_commands.len()),
            ("agents", self.agents.len()),
            ("settings", self.settings.len()),
            ("panels", self.panels.len()),
            ("pages", self.pages.len()),
            ("statusBarItems", self.status_bar_items.len()),
            ("skills", self.skills.len()),
            ("contextMenus", self.context_menus.len()),
            ("mcpServers", self.mcp_servers.len()),
            ("hooks", self.hooks.len()),
            ("events", self.events.len()),
        ]
    }
}

const POINTS: [&str; 20] = [
    "commands",
    "keybindings",
    "themes",
    "terminalThemes",
    "terminalProfiles",
    "quickCommands",
    "agents",
    "mcpServers",
    "settings",
    "panels",
    "pages",
    "statusBarItems",
    "skills",
    "contextMenus",
    "languagePacks",
    "hooks",
    "events",
    "taskSources",
    "connections",
    "sidebarCards",
];

/// Parse `contributes`.
#[allow(
    clippy::field_reassign_with_default,
    reason = "fields are filled one fallible step at a time"
)]
pub fn parse_contributes(value: &Value) -> Res<Contributes> {
    let obj = object(value, "contributes")?;
    only_keys(obj, &POINTS, "contributes")?;
    for reserved in super::profile::RESERVED_POINTS {
        if let Some(entries) = obj.get(reserved)
            && entries.as_array().is_none_or(|array| !array.is_empty())
        {
            return Err(format!(
                "contributes.{reserved}: reserved for a later format; it must be empty"
            ));
        }
    }
    let at = |point: &str| field("contributes", point);
    let mut out = Contributes::default();
    out.commands = each(obj, "commands", &at("commands"), command)?;
    out.keybindings = each(obj, "keybindings", &at("keybindings"), keybinding)?;
    out.themes = each(obj, "themes", &at("themes"), file_entry)?;
    out.terminal_themes = each(obj, "terminalThemes", &at("terminalThemes"), file_entry)?;
    out.terminal_profiles = each(
        obj,
        "terminalProfiles",
        &at("terminalProfiles"),
        terminal_profile,
    )?;
    out.quick_commands = each(obj, "quickCommands", &at("quickCommands"), quick_command)?;
    out.agents = each(obj, "agents", &at("agents"), agent)?;
    out.mcp_servers = each(obj, "mcpServers", &at("mcpServers"), mcp_server)?;
    out.settings = each(obj, "settings", &at("settings"), setting)?;
    out.panels = each(obj, "panels", &at("panels"), |o, a| panel(o, a, false))?;
    out.pages = each(obj, "pages", &at("pages"), |o, a| panel(o, a, true))?;
    out.status_bar_items = each(obj, "statusBarItems", &at("statusBarItems"), status_item)?;
    out.skills = each(obj, "skills", &at("skills"), skill)?;
    out.context_menus = each(obj, "contextMenus", &at("contextMenus"), context_menu)?;
    out.language_packs = each(obj, "languagePacks", &at("languagePacks"), language_pack)?;
    out.hooks = each(obj, "hooks", &at("hooks"), hook)?;
    out.events = events(obj)?;
    unique(&out.commands, |c| c.id.clone(), "commands", "id")?;
    unique(&out.themes, |c| c.id.clone(), "themes", "id")?;
    unique(
        &out.terminal_themes,
        |c| c.id.clone(),
        "terminalThemes",
        "id",
    )?;
    unique(
        &out.terminal_profiles,
        |c| c.id.clone(),
        "terminalProfiles",
        "id",
    )?;
    unique(&out.quick_commands, |c| c.id.clone(), "quickCommands", "id")?;
    unique(&out.agents, |c| c.id.clone(), "agents", "id")?;
    unique(&out.mcp_servers, |c| c.name.clone(), "mcpServers", "name")?;
    unique(&out.settings, |c| c.key.clone(), "settings", "key")?;
    unique(&out.panels, |c| c.id.clone(), "panels", "id")?;
    unique(&out.pages, |c| c.id.clone(), "pages", "id")?;
    unique(
        &out.status_bar_items,
        |c| c.id.clone(),
        "statusBarItems",
        "id",
    )?;
    unique(&out.skills, |c| c.id.clone(), "skills", "id")?;
    unique(&out.context_menus, |c| c.id.clone(), "contextMenus", "id")?;
    unique(
        &out.language_packs,
        |c| c.locale.to_ascii_lowercase(),
        "languagePacks",
        "locale",
    )?;
    unique(&out.hooks, |c| c.event.clone(), "hooks", "event")?;
    let slashes: Vec<&String> = out
        .commands
        .iter()
        .filter_map(|c| c.slash.as_ref())
        .collect();
    if let Some(dup) = slashes
        .iter()
        .find(|slash| slashes.iter().filter(|other| other == slash).count() > 1)
    {
        return Err(format!(
            "contributes.commands: the slash alias \"{dup}\" is used twice"
        ));
    }
    Ok(out)
}

fn each<T>(obj: &Obj, point: &str, at: &str, parse: impl Fn(&Obj, &str) -> Res<T>) -> Res<Vec<T>> {
    let mut out = Vec::new();
    for (i, item) in opt_array(obj, point, "contributes", limit(point))?
        .iter()
        .enumerate()
    {
        let item_at = index(at, i);
        out.push(parse(object(item, &item_at)?, &item_at)?);
    }
    Ok(out)
}

fn unique<T>(items: &[T], key: impl Fn(&T) -> String, point: &str, name: &str) -> Res<()> {
    let mut seen = BTreeSet::new();
    for item in items {
        let key = key(item);
        if !seen.insert(key.clone()) {
            return Err(format!(
                "contributes.{point}: the {name} \"{key}\" is used twice"
            ));
        }
    }
    Ok(())
}

fn icon(obj: &Obj, at: &str) -> Res<Option<String>> {
    opt_enum(obj, "icon", at, &ICONS)
}

fn command(obj: &Obj, at: &str) -> Res<Command> {
    only_keys(
        obj,
        &[
            "id",
            "title",
            "description",
            "when",
            "slash",
            "palette",
            "action",
        ],
        at,
    )?;
    let slash = opt_str(obj, "slash", at, 64)?
        .map(|alias| alias.trim_start_matches('/').to_ascii_lowercase());
    if let Some(alias) = &slash
        && (alias.is_empty()
            || !alias
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
    {
        return Err(format!(
            "{}: \"{alias}\" must be lowercase letters, digits and '-'",
            field(at, "slash")
        ));
    }
    let action = match obj.get("action") {
        None | Some(Value::Null) => None,
        Some(value) => Some(action(value, &field(at, "action"))?),
    };
    Ok(Command {
        id: req_ident(obj, "id", at)?,
        title: req_str(obj, "title", at, 128)?,
        description: opt_str(obj, "description", at, 256)?.unwrap_or_default(),
        workspace_only: opt_enum(obj, "when", at, &["global", "workspace"])?.as_deref()
            == Some("workspace"),
        slash,
        palette: opt_bool(obj, "palette", at)?.unwrap_or(true),
        action,
    })
}

fn action(value: &Value, at: &str) -> Res<Action> {
    let obj = object(value, at)?;
    only_keys(obj, &["slash", "panel", "page"], at)?;
    if obj.len() != 1 {
        return Err(format!("{at}: give exactly one of slash, panel, page"));
    }
    if obj.contains_key("slash") {
        let line = req_str(obj, "slash", at, 512)?;
        if !line.starts_with('/') {
            return Err(format!(
                "{}: a slash command line must start with '/'",
                field(at, "slash")
            ));
        }
        return Ok(Action::Slash(line));
    }
    if obj.contains_key("panel") {
        return Ok(Action::OpenPanel(req_ident(obj, "panel", at)?));
    }
    Ok(Action::OpenPage(req_ident(obj, "page", at)?))
}

const KEY_NAMES: [&str; 18] = [
    "enter",
    "escape",
    "tab",
    "space",
    "backspace",
    "delete",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "comma",
    "period",
    "slash",
    "backquote",
];

/// `Mod+Shift+K`: modifiers (`Mod`, `Ctrl`, `Alt`, `Shift`, `Cmd`) joined by `+`, then one key. At
/// least one non-Shift modifier is required so a plugin cannot capture plain typing.
pub fn normalize_chord(text: &str) -> Option<String> {
    let parts: Vec<String> = text
        .split('+')
        .map(|part| part.trim().to_ascii_lowercase())
        .collect();
    let (key, mods) = parts.split_last()?;
    let mut seen = BTreeSet::new();
    for modifier in mods {
        let name = match modifier.as_str() {
            "mod" => "mod",
            "ctrl" | "control" => "ctrl",
            "alt" | "option" => "alt",
            "shift" => "shift",
            "cmd" | "meta" | "super" => "cmd",
            _ => return None,
        };
        if !seen.insert(name) {
            return None;
        }
    }
    if !seen.iter().any(|name| *name != "shift") {
        return None;
    }
    let key_ok = (key.len() == 1
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"[]-=;'\\".contains(&b)))
        || KEY_NAMES.contains(&key.as_str())
        || (key.len() >= 2
            && key.starts_with('f')
            && key[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)));
    if !key_ok {
        return None;
    }
    let order = ["mod", "ctrl", "cmd", "alt", "shift"];
    let mut chord: Vec<&str> = order
        .into_iter()
        .filter(|name| seen.contains(name))
        .collect();
    chord.push(key);
    Some(chord.join("+"))
}

fn keybinding(obj: &Obj, at: &str) -> Res<Keybinding> {
    only_keys(obj, &["command", "key", "when"], at)?;
    let raw = req_str(obj, "key", at, 64)?;
    let key = normalize_chord(&raw).ok_or_else(|| {
        format!(
            "{}: \"{raw}\" is not a chord such as Mod+Shift+K (needs Mod, Ctrl, Alt or Cmd)",
            field(at, "key")
        )
    })?;
    Ok(Keybinding {
        command: req_ident(obj, "command", at)?,
        key,
        workspace_only: opt_enum(obj, "when", at, &["global", "workspace"])?.as_deref()
            == Some("workspace"),
    })
}

fn file_entry(obj: &Obj, at: &str) -> Res<FileEntry> {
    only_keys(obj, &["id", "title", "path"], at)?;
    Ok(FileEntry {
        id: req_ident(obj, "id", at)?,
        title: req_str(obj, "title", at, 128)?,
        path: req_path(obj, "path", at)?,
    })
}

fn language_pack(obj: &Obj, at: &str) -> Res<LanguagePack> {
    only_keys(obj, &["locale", "path", "displayName"], at)?;
    let locale = req_str(obj, "locale", at, 35)?;
    let ok = locale.split('-').all(|part| {
        !part.is_empty() && part.len() <= 8 && part.bytes().all(|b| b.is_ascii_alphanumeric())
    }) && locale.split('-').next().is_some_and(|lang| {
        (2..=3).contains(&lang.len()) && lang.bytes().all(|b| b.is_ascii_alphabetic())
    });
    if !ok {
        return Err(format!(
            "{}: \"{locale}\" is not a BCP 47 locale (ko, pt-BR, zh-Hant)",
            field(at, "locale")
        ));
    }
    Ok(LanguagePack {
        display_name: opt_str(obj, "displayName", at, 64)?.unwrap_or_else(|| locale.clone()),
        path: req_path(obj, "path", at)?,
        locale,
    })
}

fn env_map(obj: &Obj, at: &str) -> Res<Vec<(String, String)>> {
    let path = field(at, "env");
    let map = match obj.get("env") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(value) => object(value, &path)?,
    };
    if map.len() > 32 {
        return Err(format!("{path}: more than 32 variables"));
    }
    let mut out = Vec::new();
    for (key, value) in map {
        let valid = !key.is_empty()
            && key.len() <= 64
            && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && !key.starts_with(|c: char| c.is_ascii_digit());
        if !valid {
            return Err(format!("{path}: invalid variable name \"{key}\""));
        }
        let text = value
            .as_str()
            .ok_or_else(|| format!("{}: expected a string", field(&path, key)))?;
        out.push((key.clone(), display(text, 1024, &field(&path, key))?));
    }
    Ok(out)
}

fn terminal_profile(obj: &Obj, at: &str) -> Res<TerminalProfile> {
    only_keys(obj, &["id", "title", "program", "args", "env"], at)?;
    Ok(TerminalProfile {
        id: req_ident(obj, "id", at)?,
        title: req_str(obj, "title", at, 128)?,
        program: program(obj, "program", at)?,
        args: str_list(obj, "args", at, 32, 512)?,
        env: env_map(obj, at)?,
    })
}

/// A program for a profile, agent or MCP server: a bare name, an absolute path, or `./relative`.
fn program(obj: &Obj, key: &str, at: &str) -> Res<String> {
    let text = req_str(obj, key, at, 512)?;
    if text.starts_with('-') || text.contains("..") && text.contains('/') {
        return Err(format!(
            "{}: \"{text}\" is not a program name or path",
            field(at, key)
        ));
    }
    Ok(text)
}

fn quick_command(obj: &Obj, at: &str) -> Res<QuickCommand> {
    only_keys(obj, &["id", "title", "text", "enter"], at)?;
    Ok(QuickCommand {
        id: req_ident(obj, "id", at)?,
        title: req_str(obj, "title", at, 128)?,
        text: req_str(obj, "text", at, 1024)?,
        enter: opt_bool(obj, "enter", at)?.unwrap_or(false),
    })
}

fn agent(obj: &Obj, at: &str) -> Res<AgentEntry> {
    only_keys(
        obj,
        &["id", "name", "command", "args", "env", "description"],
        at,
    )?;
    Ok(AgentEntry {
        id: req_ident(obj, "id", at)?,
        name: req_str(obj, "name", at, 64)?,
        command: program(obj, "command", at)?,
        args: str_list(obj, "args", at, 32, 512)?,
        env: env_map(obj, at)?,
        description: opt_str(obj, "description", at, 256)?.unwrap_or_default(),
    })
}

fn mcp_server(obj: &Obj, at: &str) -> Res<McpServer> {
    only_keys(obj, &["name", "url", "command", "args", "env"], at)?;
    let name = req_str(obj, "name", at, 64)?;
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(format!(
            "{}: letters, digits, '-' and '_' only",
            field(at, "name")
        ));
    }
    let url = opt_str(obj, "url", at, 512)?;
    let command = obj
        .get("command")
        .map(|_| program(obj, "command", at))
        .transpose()?;
    if url.is_some() == command.is_some() {
        return Err(format!("{at}: give either url or command"));
    }
    if let Some(url) = &url
        && !(url.starts_with("https://")
            || url.starts_with("http://localhost")
            || url.starts_with("http://127.0.0.1"))
    {
        return Err(format!("{}: must be an https:// address", field(at, "url")));
    }
    Ok(McpServer {
        name,
        url,
        command,
        args: str_list(obj, "args", at, 64, 1024)?,
        env: env_map(obj, at)?,
    })
}

fn setting(obj: &Obj, at: &str) -> Res<Setting> {
    only_keys(
        obj,
        &[
            "key",
            "title",
            "description",
            "type",
            "default",
            "enum",
            "enumLabels",
            "minimum",
            "maximum",
            "maxLength",
            "multiline",
            "placeholder",
        ],
        at,
    )?;
    let ty = opt_enum(obj, "type", at, &["string", "number", "integer", "boolean"])?
        .ok_or_else(|| format!("{}: required", field(at, "type")))?;
    let ty = match ty.as_str() {
        "boolean" => SettingType::Boolean,
        "string" => SettingType::String {
            multiline: opt_bool(obj, "multiline", at)?.unwrap_or(false),
            max_length: opt_f64(obj, "maxLength", at)?.map(|n| n.clamp(1.0, 65_536.0) as usize),
        },
        other => SettingType::Number {
            min: opt_f64(obj, "minimum", at)?,
            max: opt_f64(obj, "maximum", at)?,
            integer: other == "integer",
        },
    };
    let default = obj.get("default").cloned().filter(|value| !value.is_null());
    let options = setting_options(obj, at, &ty)?;
    if let Some(default) = &default
        && !setting_value_ok(&ty, &options, default)
    {
        return Err(format!(
            "{}: does not fit the setting's type or limits",
            field(at, "default")
        ));
    }
    Ok(Setting {
        key: req_ident(obj, "key", at)?,
        title: req_str(obj, "title", at, 128)?,
        description: opt_str(obj, "description", at, 512)?.unwrap_or_default(),
        placeholder: opt_str(obj, "placeholder", at, 128)?.unwrap_or_default(),
        ty,
        default,
        options,
    })
}

fn setting_options(obj: &Obj, at: &str, ty: &SettingType) -> Res<Vec<(Value, String)>> {
    let values = opt_array(obj, "enum", at, 64)?;
    let labels = str_list(obj, "enumLabels", at, 64, 128)?;
    if !labels.is_empty() && labels.len() != values.len() {
        return Err(format!(
            "{}: needs one label per enum value",
            field(at, "enumLabels")
        ));
    }
    let mut out = Vec::new();
    for (i, value) in values.iter().enumerate() {
        let fits = match ty {
            SettingType::String { .. } => value.is_string(),
            SettingType::Number { .. } => value.is_number(),
            SettingType::Boolean => false,
        };
        if !fits {
            return Err(format!(
                "{}: does not fit the setting's type",
                index(&field(at, "enum"), i)
            ));
        }
        let label = labels.get(i).cloned().unwrap_or_else(|| {
            value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned)
        });
        out.push((value.clone(), label));
    }
    Ok(out)
}

/// Does `value` satisfy a setting's type, enum and limits? Also used when a setting is written.
pub fn setting_value_ok(ty: &SettingType, options: &[(Value, String)], value: &Value) -> bool {
    if !options.is_empty() && !options.iter().any(|(allowed, _)| allowed == value) {
        return false;
    }
    match (ty, value) {
        (SettingType::Boolean, Value::Bool(_)) => true,
        (SettingType::String { max_length, .. }, Value::String(text)) => {
            max_length.is_none_or(|max| text.chars().count() <= max)
                && text.chars().count() <= 65_536
        }
        (SettingType::Number { min, max, integer }, Value::Number(number)) => {
            number.as_f64().is_some_and(|n| {
                n.is_finite()
                    && min.is_none_or(|m| n >= m)
                    && max.is_none_or(|m| n <= m)
                    && (!integer || n.fract() == 0.0)
            })
        }
        _ => false,
    }
}

fn panel(obj: &Obj, at: &str, page: bool) -> Res<Panel> {
    let _ = page;
    only_keys(obj, &["id", "title", "icon", "tree"], at)?;
    let tree = match obj.get("tree") {
        None | Some(Value::Null) => None,
        Some(value) => Some(parse_tree(value, &field(at, "tree"))?),
    };
    Ok(Panel {
        id: req_ident(obj, "id", at)?,
        title: req_str(obj, "title", at, 64)?,
        icon: icon(obj, at)?.unwrap_or_else(|| "puzzle".into()),
        tree,
    })
}

fn status_item(obj: &Obj, at: &str) -> Res<StatusItem> {
    only_keys(
        obj,
        &[
            "id",
            "text",
            "icon",
            "tone",
            "tooltip",
            "alignment",
            "command",
        ],
        at,
    )?;
    Ok(StatusItem {
        id: req_ident(obj, "id", at)?,
        text: opt_str(obj, "text", at, 48)?.unwrap_or_default(),
        icon: icon(obj, at)?,
        tone: opt_enum(
            obj,
            "tone",
            at,
            &["neutral", "accent", "success", "warning", "danger"],
        )?
        .unwrap_or_else(|| "neutral".into()),
        tooltip: opt_str(obj, "tooltip", at, 128)?.unwrap_or_default(),
        right: opt_enum(obj, "alignment", at, &["left", "right"])?.as_deref() != Some("left"),
        command: obj
            .get("command")
            .map(|_| req_ident(obj, "command", at))
            .transpose()?,
    })
}

fn skill(obj: &Obj, at: &str) -> Res<Skill> {
    only_keys(obj, &["id", "title", "description", "path"], at)?;
    let path = req_path(obj, "path", at)?;
    if !path.ends_with(".md") {
        return Err(format!("{}: a skill is a Markdown file", field(at, "path")));
    }
    Ok(Skill {
        id: req_ident(obj, "id", at)?,
        title: req_str(obj, "title", at, 128)?,
        description: opt_str(obj, "description", at, 256)?.unwrap_or_default(),
        path,
    })
}

fn context_menu(obj: &Obj, at: &str) -> Res<ContextMenu> {
    only_keys(obj, &["id", "title", "target", "command"], at)?;
    let target = opt_enum(obj, "target", at, &MENU_TARGETS)?
        .ok_or_else(|| format!("{}: required", field(at, "target")))?;
    Ok(ContextMenu {
        id: req_ident(obj, "id", at)?,
        title: req_str(obj, "title", at, 64)?,
        target,
        command: req_ident(obj, "command", at)?,
    })
}

fn hook(obj: &Obj, at: &str) -> Res<Hook> {
    only_keys(obj, &["event", "onError"], at)?;
    let event = opt_enum(obj, "event", at, &HOOK_EVENTS)?
        .ok_or_else(|| format!("{}: required", field(at, "event")))?;
    Ok(Hook {
        event,
        deny_on_error: opt_enum(obj, "onError", at, &["pass", "deny"])?.as_deref() == Some("deny"),
    })
}

fn events(obj: &Obj) -> Res<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for (i, item) in opt_array(obj, "events", "contributes", limit("events"))?
        .iter()
        .enumerate()
    {
        let at = index("contributes.events", i);
        let entry = object(item, &at)?;
        only_keys(entry, &["on"], &at)?;
        let on = opt_enum(entry, "on", &at, &PUSH_EVENTS)?
            .ok_or_else(|| format!("{}: required", field(&at, "on")))?;
        if out.contains(&on) {
            return Err(format!("{}: \"{on}\" is listed twice", field(&at, "on")));
        }
        out.push(on);
    }
    Ok(out)
}

/// Optional icon path (manifest-level).
pub fn opt_icon_path(obj: &Obj, at: &str) -> Res<Option<String>> {
    opt_path(obj, "icon", at)
}

/// All trees (static panel and page trees) with the id they belong to, for command cross-checks.
pub fn trees(contributes: &Contributes) -> BTreeMap<String, &UiNode> {
    let mut out = BTreeMap::new();
    for panel in &contributes.panels {
        if let Some(tree) = &panel.tree {
            out.insert(format!("panel:{}", panel.id), tree);
        }
    }
    for page in &contributes.pages {
        if let Some(tree) = &page.tree {
            out.insert(format!("page:{}", page.id), tree);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn contributes(value: Value) -> Res<Contributes> {
        parse_contributes(&value)
    }

    #[test]
    fn every_point_parses() {
        let c = contributes(json!({
            "commands": [{"id": "say", "title": "Say", "slash": "/Say", "action": {"slash": "/help"}}],
            "keybindings": [{"command": "say", "key": "mod+shift+k"}],
            "themes": [{"id": "dusk", "title": "Dusk", "path": "themes/dusk.json"}],
            "terminalThemes": [{"id": "t", "title": "T", "path": "t.json"}],
            "terminalProfiles": [{"id": "fish", "title": "Fish", "program": "fish", "args": ["-l"], "env": {"A": "b"}}],
            "quickCommands": [{"id": "st", "title": "Status", "text": "git status", "enter": true}],
            "agents": [{"id": "x", "name": "X", "command": "x-agent", "args": ["--auto"]}],
            "mcpServers": [{"name": "docs", "command": "docs-mcp"}, {"name": "web", "url": "https://mcp.acme.dev/mcp"}],
            "settings": [{"key": "mode", "title": "Mode", "type": "string", "enum": ["a", "b"], "default": "a"}],
            "panels": [{"id": "p", "title": "P", "icon": "bot", "tree": {"type": "text", "text": "hi"}}],
            "pages": [{"id": "g", "title": "G"}],
            "statusBarItems": [{"id": "s", "text": "3", "tone": "warning", "alignment": "left", "command": "say"}],
            "skills": [{"id": "sk", "title": "Skill", "path": "skills/a.md"}],
            "contextMenus": [{"id": "cm", "title": "Do", "target": "file", "command": "say"}],
            "languagePacks": [{"locale": "pt-BR", "path": "l/pt.json", "displayName": "Portugues"}],
            "hooks": [{"event": "on_turn_complete", "onError": "deny"}],
            "events": [{"on": "workspace.changed"}],
            "taskSources": []
        }));
        let Ok(c) = c else { panic!("{c:?}") };
        assert_eq!(c.counts().len(), 17);
        assert!(c.counts().iter().all(|(_, n)| *n > 0), "{:?}", c.counts());
        assert_eq!(c.commands[0].slash.as_deref(), Some("say"));
        assert_eq!(c.keybindings[0].key, "mod+shift+k");
        assert!(c.hooks[0].deny_on_error);
    }

    #[test]
    fn bad_contributions_are_refused() {
        let cases = [
            (
                json!({"commands": [{"id": "a", "title": "A"}, {"id": "a", "title": "B"}]}),
                "used twice",
            ),
            (
                json!({"commands": [{"id": "a", "title": "A", "action": {"slash": "help"}}]}),
                "must start with '/'",
            ),
            (
                json!({"commands": [{"id": "a", "title": "A", "action": {"slash": "/x", "panel": "p"}}]}),
                "exactly one",
            ),
            (
                json!({"keybindings": [{"command": "a", "key": "K"}]}),
                "not a chord",
            ),
            (
                json!({"keybindings": [{"command": "a", "key": "Shift+K"}]}),
                "not a chord",
            ),
            (
                json!({"themes": [{"id": "a", "title": "A", "path": "../x.json"}]}),
                "relative path",
            ),
            (
                json!({"themes": [{"id": "a", "title": "A", "path": "C:/x.json"}]}),
                "relative path",
            ),
            (
                json!({"themes": [{"id": "a", "title": "A", "path": "themes/CON.json"}]}),
                "relative path",
            ),
            (json!({"hooks": [{"event": "on_nothing"}]}), "not one of"),
            (
                json!({"mcpServers": [{"name": "a"}]}),
                "either url or command",
            ),
            (
                json!({"mcpServers": [{"name": "a", "url": "http://evil.acme.dev"}]}),
                "https",
            ),
            (
                json!({"settings": [{"key": "a", "title": "A", "type": "integer", "default": 1.5}]}),
                "does not fit",
            ),
            (
                json!({"settings": [{"key": "a", "title": "A", "type": "string", "enum": [1]}]}),
                "does not fit",
            ),
            (
                json!({"panels": [{"id": "a", "title": "A", "icon": "skull"}]}),
                "not one of",
            ),
            (
                json!({"languagePacks": [{"locale": "x", "path": "a.json"}]}),
                "BCP 47",
            ),
            (
                json!({"languagePacks": [{"locale": "ko", "path": "a.json"}, {"locale": "KO", "path": "b.json"}]}),
                "used twice",
            ),
            (json!({"sidebarCards": [{}]}), "reserved"),
            (json!({"unknownPoint": []}), "unknown field"),
            (
                json!({"skills": [{"id": "a", "title": "A", "path": "a.txt"}]}),
                "Markdown",
            ),
        ];
        for (value, expect) in cases {
            let err = contributes(value.clone()).err().unwrap_or_default();
            assert!(err.contains(expect), "{value}: {err}");
        }
    }

    #[test]
    fn limits_apply_per_point() {
        let many: Vec<Value> = (0..9).map(|i| json!({"id": format!("s{i}")})).collect();
        let err = contributes(json!({"statusBarItems": many}))
            .err()
            .unwrap_or_default();
        assert!(err.contains("at most 8"), "{err}");
    }

    #[test]
    fn chords_normalise() {
        assert_eq!(
            normalize_chord("Shift+Mod+K").as_deref(),
            Some("mod+shift+k")
        );
        assert_eq!(normalize_chord("Alt+F5").as_deref(), Some("alt+f5"));
        assert_eq!(
            normalize_chord("Ctrl+Mod+Enter").as_deref(),
            Some("mod+ctrl+enter")
        );
        for bad in [
            "",
            "K",
            "Mod",
            "Mod+",
            "Mod+Mod+K",
            "Mod+F13",
            "Mod+Hyper+K",
            "Mod+KK",
        ] {
            assert!(normalize_chord(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn setting_values_respect_limits() {
        let ty = SettingType::Number {
            min: Some(1.0),
            max: Some(5.0),
            integer: true,
        };
        assert!(setting_value_ok(&ty, &[], &json!(3)));
        assert!(!setting_value_ok(&ty, &[], &json!(3.5)));
        assert!(!setting_value_ok(&ty, &[], &json!(9)));
        assert!(!setting_value_ok(&ty, &[], &json!("3")));
        let text = SettingType::String {
            multiline: false,
            max_length: Some(3),
        };
        assert!(setting_value_ok(&text, &[], &json!("abc")));
        assert!(!setting_value_ok(&text, &[], &json!("abcd")));
        assert!(!setting_value_ok(
            &text,
            &[(json!("x"), "X".into())],
            &json!("abc")
        ));
    }
}
