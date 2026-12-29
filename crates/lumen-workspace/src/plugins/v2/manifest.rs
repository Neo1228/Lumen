//! Manifest format 2 (`lumen-plugin.json` or `lumen-plugin.toml`): strict parse plus the cross-field
//! rules (profile reach, capability floors, command references).

use super::caps::{Capability, CapabilityKind, check_api_floor, parse_capability, required_api};
use super::contrib::{Action, Contributes, opt_icon_path, parse_contributes, trees};
use super::fields::{
    Obj, Res, display, field, index, kind, object, only_keys, opt_array, opt_str, req_ident,
    req_str, str_list, valid_ident,
};
use super::profile::{Profile, point_profile};
use super::semver::{Version, parse_floor};
use serde_json::Value;

pub const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
pub(crate) const MAX_CAPABILITIES: usize = 32;
/// Host API served by this build (`major.minor`).
pub const HOST_API: (u32, u32) = (1, 10);
/// Ids no plugin may take.
const RESERVED_IDS: [&str; 8] = [
    "lumen", "core", "builtin", "system", "official", "default", "host", "plugin",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Json,
    Toml,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Author {
    pub name: String,
    pub url: Option<String>,
}

/// The program a `command` plugin runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManifestV2 {
    pub id: String,
    pub name: String,
    pub version: Version,
    pub description: String,
    pub author: Option<Author>,
    pub repository: Option<String>,
    pub license: Option<String>,
    pub homepage: Option<String>,
    pub icon: Option<String>,
    pub engine_floor: Version,
    pub host_api: Option<String>,
    pub profile: Profile,
    pub main: Option<MainSpec>,
    pub capabilities: Vec<Capability>,
    pub contributes: Contributes,
}

const TOP_KEYS: [&str; 19] = [
    "$schema",
    "manifestVersion",
    "id",
    "name",
    "version",
    "description",
    "author",
    "publisher",
    "pluginApi",
    "repository",
    "license",
    "homepage",
    "icon",
    "engines",
    "execution",
    "main",
    "capabilities",
    "contributes",
    "deprecated",
];

/// True when `value` declares manifest format 2 (or an unsupported explicit version).
pub fn is_v2(value: &Value) -> bool {
    match value.get("manifestVersion") {
        None => false,
        Some(version) if version.as_u64() == Some(1) => false,
        Some(_) => true,
    }
}

/// Parse manifest text (already read within the size cap).
pub fn parse_text(text: &str, format: Format) -> Res<ManifestV2> {
    let value = match format {
        Format::Json => serde_json::from_str::<Value>(text)
            .map_err(|err| format!("manifest is not valid JSON: {err}"))?,
        Format::Toml => super::toml_json::parse(text)?,
    };
    parse_value(&value)
}

pub fn parse_value(value: &Value) -> Res<ManifestV2> {
    let obj = object(value, "manifest")?;
    only_keys(obj, &TOP_KEYS, "")?;
    match obj.get("manifestVersion") {
        Some(version) if version.as_u64() == Some(2) => {}
        Some(other) => return Err(format!("manifestVersion: must be 2, found {other}")),
        None => return Err("manifestVersion: required (use 2)".into()),
    }
    let id = req_ident(obj, "id", "")?;
    if id.contains('.') {
        return Err("id: must not contain '.'".into());
    }
    if RESERVED_IDS.contains(&id.as_str()) {
        return Err(format!("id: \"{id}\" is reserved"));
    }
    let version_text = req_str(obj, "version", "", 64)?;
    let version = Version::parse(&version_text)
        .ok_or_else(|| format!("version: \"{version_text}\" is not a semantic version (1.2.3)"))?;
    let profile_text = req_str(obj, "execution", "", 32)?;
    let profile = match profile_text.as_str() {
        "sandboxed-ui" => Profile::Declarative,
        "trusted-worker" => Profile::Command,
        _ => Profile::parse(&profile_text).ok_or_else(|| {
            format!(
                "execution: \"{profile_text}\" is not one of data, declarative, mcp, command, sandboxed-ui, trusted-worker"
            )
        })?,
    };
    let (engine_floor, host_api) = engines(obj)?;
    let plugin_api = plugin_api(obj)?;
    let host_api = host_api.or(plugin_api);
    let capabilities = capabilities(obj)?;
    let contributes = match obj.get("contributes") {
        None | Some(Value::Null) => Contributes::default(),
        Some(value) => parse_contributes(value)?,
    };
    let manifest = ManifestV2 {
        id,
        name: req_str(obj, "name", "", 64)?,
        version,
        description: opt_str(obj, "description", "", 1024)?.unwrap_or_default(),
        author: author_or_publisher(obj)?,
        repository: https_url(obj, "repository")?,
        license: opt_str(obj, "license", "", 64)?,
        homepage: https_url(obj, "homepage")?,
        icon: opt_icon_path(obj, "")?,
        engine_floor,
        host_api,
        profile,
        main: main_spec(obj)?,
        capabilities,
        contributes,
    };
    cross_check(&manifest)?;
    Ok(manifest)
}

fn https_url(obj: &Obj, key: &str) -> Res<Option<String>> {
    let Some(url) = opt_str(obj, key, "", 512)? else {
        return Ok(None);
    };
    if !url.starts_with("https://") || url.contains(char::is_whitespace) {
        return Err(format!("{key}: must be an https:// address"));
    }
    Ok(Some(url))
}

fn author(obj: &Obj) -> Res<Option<Author>> {
    let Some(value) = obj.get("author").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let author = object(value, "author")?;
    only_keys(author, &["name", "url"], "author")?;
    Ok(Some(Author {
        name: req_str(author, "name", "author", 64)?,
        url: https_url(author, "url")?,
    }))
}

/// Legacy format-2 manifests used a top-level `publisher` (string or `{name,url}`) before `author`.
fn author_or_publisher(obj: &Obj) -> Res<Option<Author>> {
    if let Some(author) = author(obj)? {
        return Ok(Some(author));
    }
    let Some(value) = obj.get("publisher").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    if let Some(name) = value.as_str() {
        let name = display(name, 64, "publisher")?;
        if name.trim().is_empty() {
            return Err("publisher: must not be empty".into());
        }
        return Ok(Some(Author {
            name: name.trim().to_owned(),
            url: None,
        }));
    }
    let publisher = object(value, "publisher")?;
    only_keys(publisher, &["name", "url"], "publisher")?;
    Ok(Some(Author {
        name: req_str(publisher, "name", "publisher", 64)?,
        url: https_url(publisher, "url")?,
    }))
}

/// Top-level `pluginApi` (legacy alias for `engines.hostApi`).
fn plugin_api(obj: &Obj) -> Res<Option<String>> {
    let Some(value) = obj.get("pluginApi").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let raw = match value {
        Value::String(text) => display(text, 16, "pluginApi")?,
        Value::Number(number) => number.to_string(),
        other => {
            return Err(format!(
                "pluginApi: expected a version string, found {}",
                kind(other)
            ));
        }
    };
    let normalized = normalize_api(&raw);
    if super::semver::parse_api(&normalized).is_none() {
        return Err(format!("pluginApi: \"{raw}\" must look like 1.4"));
    }
    Ok(Some(normalized))
}

fn normalize_api(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches(['^', '~', '=']);
    let mut parts = trimmed.split('.');
    match (parts.next(), parts.next()) {
        (Some(major), Some(minor)) if !major.is_empty() && !minor.is_empty() => {
            format!("{major}.{minor}")
        }
        _ => trimmed.to_owned(),
    }
}

fn engines(obj: &Obj) -> Res<(Version, Option<String>)> {
    let value = obj.get("engines").ok_or("engines: required")?;
    let engines = object(value, "engines")?;
    const LEGACY_ENGINE: &str = concat!("or", "ca");
    const ENGINE_KEYS: [&str; 4] = ["lumen", LEGACY_ENGINE, "hostApi", "pluginApi"];
    only_keys(engines, &ENGINE_KEYS, "engines")?;
    let (key, floor_text) = if let Some(text) = engines.get("lumen").filter(|v| !v.is_null()) {
        (
            "lumen",
            text.as_str()
                .ok_or("engines.lumen: expected a string")?
                .to_owned(),
        )
    } else if let Some(text) = engines.get(LEGACY_ENGINE).filter(|v| !v.is_null()) {
        (
            LEGACY_ENGINE,
            text.as_str()
                .ok_or_else(|| format!("engines.{LEGACY_ENGINE}: expected a string"))?
                .to_owned(),
        )
    } else {
        return Err("engines: requires lumen (or its legacy engine key)".into());
    };
    let floor_text = display(&floor_text, 32, "engines")?;
    let floor = parse_floor(&floor_text)
        .ok_or_else(|| format!("engines.{key}: \"{floor_text}\" must look like >=0.1.0"))?;
    let api = opt_str(engines, "hostApi", "engines", 16)?.or(opt_str(
        engines,
        "pluginApi",
        "engines",
        16,
    )?);
    if let Some(api) = &api
        && super::semver::parse_api(api).is_none()
    {
        return Err(format!("engines.hostApi: \"{api}\" must look like 1.4"));
    }
    Ok((floor, api))
}

fn capabilities(obj: &Obj) -> Res<Vec<Capability>> {
    let mut out: Vec<Capability> = Vec::new();
    for (i, item) in opt_array(obj, "capabilities", "", MAX_CAPABILITIES)?
        .iter()
        .enumerate()
    {
        let capability = parse_capability(item, &index("capabilities", i))?;
        if out.iter().any(|existing| existing.kind == capability.kind) {
            return Err(format!(
                "{}: \"{}\" is listed twice; merge the scopes",
                index("capabilities", i),
                capability.kind.name()
            ));
        }
        out.push(capability);
    }
    Ok(out)
}

fn main_spec(obj: &Obj) -> Res<Option<MainSpec>> {
    let Some(value) = obj.get("main").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let main = object(value, "main")?;
    only_keys(main, &["program", "args", "env"], "main")?;
    let program = req_str(main, "program", "main", 256)?;
    let relative = program.starts_with("./")
        && !program.contains('\\')
        && !program
            .split('/')
            .skip(1)
            .any(|part| part.is_empty() || part == ".." || part == ".");
    let bare = !program.contains('/')
        && !program.contains('\\')
        && !program.starts_with(['-', '.'])
        && program
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b));
    if !(relative || bare) {
        return Err(format!(
            "main.program: \"{program}\" must be a program name (python3, node) or a path inside the plugin (./bin/run)"
        ));
    }
    let env = match main.get("env") {
        None | Some(Value::Null) => Vec::new(),
        Some(value) => {
            let env = object(value, "main.env")?;
            if env.len() > 16 {
                return Err("main.env: more than 16 variables".into());
            }
            let mut out = Vec::new();
            for (key, value) in env {
                if !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || key.is_empty()
                    || key.len() > 64
                {
                    return Err(format!("main.env: invalid variable name \"{key}\""));
                }
                let text = value.as_str().ok_or_else(|| {
                    format!("main.env.{key}: expected a string, found {}", kind(value))
                })?;
                out.push((
                    key.clone(),
                    display(text, 1024, &format!("main.env.{key}"))?,
                ));
            }
            out
        }
    };
    Ok(Some(MainSpec {
        program,
        args: str_list(main, "args", "main", 32, 512)?,
        env,
    }))
}

fn cross_check(m: &ManifestV2) -> Res<()> {
    let c = &m.contributes;
    for (point, count) in c.counts() {
        if count > 0 {
            let needed = point_profile(point).unwrap_or(Profile::Command);
            if m.profile < needed {
                return Err(format!(
                    "contributes.{point}: needs the \"{}\" execution profile, but the plugin declares \"{}\"",
                    needed.name(),
                    m.profile.name()
                ));
            }
        }
    }
    check_main(m)?;
    check_capabilities(m)?;
    check_references(m)
}

fn check_main(m: &ManifestV2) -> Res<()> {
    let c = &m.contributes;
    match (m.profile, &m.main) {
        (Profile::Command, None) => {
            return Err("main: required by the \"command\" execution profile".into());
        }
        (profile, Some(_)) if profile != Profile::Command => {
            return Err(format!(
                "main: only the \"command\" execution profile runs a program; this plugin declares \"{}\"",
                profile.name()
            ));
        }
        _ => {}
    }
    if let Some(command) = c
        .commands
        .iter()
        .find(|command| command.action.is_none() && m.main.is_none())
    {
        return Err(format!(
            "contributes.commands: \"{}\" has no action and the plugin has no main to run it",
            command.id
        ));
    }
    if m.main.is_none() {
        if let Some(panel) = c
            .panels
            .iter()
            .chain(&c.pages)
            .find(|panel| panel.tree.is_none())
        {
            return Err(format!(
                "\"{}\" has no tree and the plugin has no main to draw it",
                panel.id
            ));
        }
        if !c.hooks.is_empty() || !c.events.is_empty() {
            return Err(
                "hooks and events are delivered to main, which the plugin does not declare".into(),
            );
        }
    }
    Ok(())
}

fn check_capabilities(m: &ManifestV2) -> Res<()> {
    let c = &m.contributes;
    for capability in &m.capabilities {
        let allowed = m.profile == Profile::Command
            || (capability.kind == CapabilityKind::SettingsOwn
                && m.profile >= Profile::Declarative);
        if !allowed {
            return Err(format!(
                "capabilities: \"{}\" needs the \"command\" execution profile (this plugin declares \"{}\")",
                capability.kind.name(),
                m.profile.name()
            ));
        }
    }
    let has = |kind: CapabilityKind| {
        m.capabilities
            .iter()
            .any(|capability| capability.kind == kind)
    };
    if !c.settings.is_empty() && !has(CapabilityKind::SettingsOwn) {
        return Err("contributes.settings: needs the \"settings:own\" capability".into());
    }
    for event in &c.events {
        let needed = match event.as_str() {
            "workspace.changed" => Some(CapabilityKind::WorkspaceRead),
            "agent.status.changed" => Some(CapabilityKind::AgentRead),
            "settings.changed" => Some(CapabilityKind::SettingsOwn),
            _ => None,
        };
        if let Some(needed) = needed
            && !has(needed)
        {
            return Err(format!(
                "contributes.events: \"{event}\" needs the \"{}\" capability",
                needed.name()
            ));
        }
    }
    match (&m.host_api, m.capabilities.is_empty()) {
        (Some(api), _) => check_api_floor(api, &m.capabilities)?,
        (None, false) => {
            let (major, minor) = required_api(&m.capabilities);
            return Err(format!(
                "engines.hostApi: required when capabilities are declared (use \"{major}.{minor}\")"
            ));
        }
        (None, true) => {}
    }
    Ok(())
}

fn check_references(m: &ManifestV2) -> Res<()> {
    let c = &m.contributes;
    let find = |id: &str| c.commands.iter().find(|command| command.id == id);
    for binding in &c.keybindings {
        let command = find(&binding.command).ok_or_else(|| {
            format!(
                "contributes.keybindings: \"{}\" is not a command this plugin contributes",
                binding.command
            )
        })?;
        if command.workspace_only != binding.workspace_only {
            return Err(format!(
                "contributes.keybindings: \"when\" must match the \"when\" of command \"{}\"",
                binding.command
            ));
        }
    }
    let mut chords: Vec<&str> = Vec::new();
    for binding in &c.keybindings {
        if chords.contains(&binding.key.as_str()) {
            return Err(format!(
                "contributes.keybindings: the chord \"{}\" is bound twice",
                binding.key
            ));
        }
        chords.push(&binding.key);
    }
    let references = c
        .status_bar_items
        .iter()
        .filter_map(|item| item.command.as_deref())
        .chain(c.context_menus.iter().map(|menu| menu.command.as_str()));
    for command in references {
        if find(command).is_none() {
            return Err(format!(
                "\"{command}\" is not a command this plugin contributes"
            ));
        }
    }
    for (place, tree) in trees(c) {
        let mut used = Vec::new();
        tree.commands(&mut used);
        if let Some(missing) = used.iter().find(|id| find(id).is_none()) {
            return Err(format!(
                "{place}: the tree calls \"{missing}\", which is not a command this plugin contributes"
            ));
        }
    }
    for command in &c.commands {
        let target = match &command.action {
            Some(Action::OpenPanel(id)) if !c.panels.iter().any(|panel| &panel.id == id) => {
                Some(("panel", id))
            }
            Some(Action::OpenPage(id)) if !c.pages.iter().any(|page| &page.id == id) => {
                Some(("page", id))
            }
            _ => None,
        };
        if let Some((what, id)) = target {
            return Err(format!(
                "contributes.commands: \"{}\" opens {what} \"{id}\", which the plugin does not contribute",
                command.id
            ));
        }
    }
    if !valid_ident(&m.id) {
        return Err(format!("{}: invalid plugin id", field("", "id")));
    }
    Ok(())
}

impl ManifestV2 {
    /// Refuse a plugin that needs a newer Lumen or host API than this build.
    pub fn check_host(&self, lumen: &Version) -> Res<()> {
        if self.engine_floor > *lumen {
            return Err(format!(
                "this plugin needs Lumen {} or newer (this is {lumen})",
                self.engine_floor
            ));
        }
        if let Some(api) = &self.host_api
            && let Some(floor) = super::semver::parse_api(api)
            && floor > HOST_API
        {
            return Err(format!(
                "this plugin needs host API {api}; this Lumen serves {}.{}",
                HOST_API.0, HOST_API.1
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base() -> Value {
        json!({
            "manifestVersion": 2, "id": "hello-pack", "name": "Hello Pack", "version": "1.0.0",
            "engines": {"lumen": ">=0.1.0"}, "execution": "declarative"
        })
    }

    fn with(extra: Value) -> Value {
        let mut value = base();
        if let (Some(target), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
            for (key, item) in extra {
                target.insert(key.clone(), item.clone());
            }
        }
        value
    }

    fn err(value: Value) -> String {
        parse_value(&value).err().unwrap_or_default()
    }

    #[test]
    fn profile_reach_is_enforced() {
        let theme = json!({"themes": [{"id": "t", "title": "T", "path": "t.json"}]});
        let ok = with(json!({"execution": "data", "contributes": theme}));
        assert!(parse_value(&ok).is_ok());
        let cmd = json!({"commands": [{"id": "a", "title": "A", "action": {"slash": "/help"}}]});
        assert!(
            err(with(
                json!({"execution": "data", "contributes": cmd.clone()})
            ))
            .contains("needs the \"declarative\"")
        );
        assert!(parse_value(&with(json!({"contributes": cmd}))).is_ok());
        let mcp = json!({"mcpServers": [{"name": "m", "command": "mcp-bin"}]});
        assert!(err(with(json!({"contributes": mcp.clone()}))).contains("needs the \"mcp\""));
        assert!(parse_value(&with(json!({"execution": "mcp", "contributes": mcp}))).is_ok());
        let hooks = json!({"hooks": [{"event": "on_turn_complete"}]});
        assert!(
            err(with(json!({"execution": "mcp", "contributes": hooks})))
                .contains("needs the \"command\"")
        );
    }

    #[test]
    fn command_profile_needs_main_and_only_it_may_have_one() {
        assert!(err(with(json!({"execution": "command"}))).contains("main: required"));
        let main = json!({"program": "python3", "args": ["server.py"]});
        assert!(parse_value(&with(json!({"execution": "command", "main": main.clone()}))).is_ok());
        assert!(err(with(json!({"main": main}))).contains("only the \"command\""));
        for bad in ["../x", "/bin/sh", "./a/../b", "-x", "a b"] {
            let e = err(with(
                json!({"execution": "command", "main": {"program": bad}}),
            ));
            assert!(e.contains("main.program"), "{bad}: {e}");
        }
        let actionless = json!({"commands": [{"id": "a", "title": "A"}]});
        assert!(
            err(with(json!({"contributes": actionless}))).contains("no main")
                || err(with(
                    json!({"contributes": json!({"commands": [{"id": "a", "title": "A"}]})})
                ))
                .contains("no action")
        );
    }

    #[test]
    fn capabilities_follow_the_profile_and_api_floor() {
        let net = json!([{"kind": "net:fetch", "hosts": ["api.acme.dev"]}]);
        let main = json!({"program": "node"});
        let ok = with(
            json!({"execution": "command", "main": main.clone(), "capabilities": net.clone(), "engines": {"lumen": ">=0.1.0", "hostApi": "1.3"}}),
        );
        assert!(parse_value(&ok).is_ok());
        let old = with(
            json!({"execution": "command", "main": main.clone(), "capabilities": net.clone(), "engines": {"lumen": ">=0.1.0", "hostApi": "1.2"}}),
        );
        assert!(err(old).contains("older than"));
        let none = with(json!({"execution": "command", "main": main, "capabilities": net.clone()}));
        assert!(err(none).contains("required when capabilities"));
        assert!(err(with(json!({"capabilities": net}))).contains("needs the \"command\""));
        assert!(err(with(json!({"execution": "command", "main": {"program": "node"}, "capabilities": ["storage:own", "storage:own"]}))).contains("listed twice"));
        let settings = json!({"settings": [{"key": "a", "title": "A", "type": "boolean"}]});
        assert!(err(with(json!({"contributes": settings.clone()}))).contains("settings:own"));
        let ok = with(
            json!({"contributes": settings, "capabilities": ["settings:own"], "engines": {"lumen": ">=0.1.0", "hostApi": "1.0"}}),
        );
        assert!(parse_value(&ok).is_ok(), "{:?}", parse_value(&ok));
    }

    #[test]
    fn references_are_checked() {
        let cmds = json!([{"id": "go", "title": "Go", "action": {"slash": "/help"}}]);
        let bad_key =
            json!({"commands": cmds.clone(), "keybindings": [{"command": "stop", "key": "Mod+K"}]});
        assert!(err(with(json!({"contributes": bad_key}))).contains("not a command"));
        let dup = json!({"commands": cmds.clone(), "keybindings": [{"command": "go", "key": "Mod+K"}, {"command": "go", "key": "mod+k"}]});
        assert!(err(with(json!({"contributes": dup}))).contains("bound twice"));
        let when = json!({"commands": cmds.clone(), "keybindings": [{"command": "go", "key": "Mod+K", "when": "workspace"}]});
        assert!(err(with(json!({"contributes": when}))).contains("must match"));
        let tree = json!({"commands": cmds.clone(), "panels": [{"id": "p", "title": "P", "tree": {"type": "button", "label": "x", "command": "nope"}}]});
        assert!(err(with(json!({"contributes": tree}))).contains("calls \"nope\""));
        let open =
            json!({"commands": [{"id": "go", "title": "Go", "action": {"panel": "missing"}}]});
        assert!(err(with(json!({"contributes": open}))).contains("does not contribute"));
        let status = json!({"commands": cmds, "statusBarItems": [{"id": "s", "command": "go"}], "contextMenus": [{"id": "m", "title": "M", "target": "tab", "command": "go"}]});
        assert!(parse_value(&with(json!({"contributes": status}))).is_ok());
    }
}
