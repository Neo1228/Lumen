//! Capabilities: what a plugin may ask the user to grant, how a request is matched against a
//! grant, and the consent fingerprint that binds a grant to exactly one capability set.

use super::semver::parse_api;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// Capability names the host knows. Every kind is closed: an unknown name fails validation instead
/// of silently granting nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapabilityKind {
    WorkspaceRead,
    WorkspaceWrite,
    FsRead,
    FsWrite,
    NetFetch,
    ProcessSpawn,
    SecretsOwn,
    StorageOwn,
    SettingsOwn,
    NotificationsShow,
    TerminalSend,
    TerminalRead,
    AgentRead,
    AgentLaunch,
    AppearanceWrite,
    AutomationRead,
    AutomationWrite,
    HistoryRead,
}

/// Every kind, in the order the consent dialog lists them.
pub const ALL_KINDS: [CapabilityKind; 18] = [
    CapabilityKind::WorkspaceRead,
    CapabilityKind::WorkspaceWrite,
    CapabilityKind::FsRead,
    CapabilityKind::FsWrite,
    CapabilityKind::NetFetch,
    CapabilityKind::ProcessSpawn,
    CapabilityKind::SecretsOwn,
    CapabilityKind::StorageOwn,
    CapabilityKind::SettingsOwn,
    CapabilityKind::NotificationsShow,
    CapabilityKind::TerminalSend,
    CapabilityKind::TerminalRead,
    CapabilityKind::AgentRead,
    CapabilityKind::AgentLaunch,
    CapabilityKind::AppearanceWrite,
    CapabilityKind::AutomationRead,
    CapabilityKind::AutomationWrite,
    CapabilityKind::HistoryRead,
];

impl CapabilityKind {
    /// The wire / manifest name.
    pub fn name(self) -> &'static str {
        match self {
            Self::WorkspaceRead => "workspace:read",
            Self::WorkspaceWrite => "workspace:write",
            Self::FsRead => "fs:read",
            Self::FsWrite => "fs:write",
            Self::NetFetch => "net:fetch",
            Self::ProcessSpawn => "process:spawn",
            Self::SecretsOwn => "secrets:own",
            Self::StorageOwn => "storage:own",
            Self::SettingsOwn => "settings:own",
            Self::NotificationsShow => "notifications:show",
            Self::TerminalSend => "terminal:send",
            Self::TerminalRead => "terminal:read",
            Self::AgentRead => "agent:read",
            Self::AgentLaunch => "agent:launch",
            Self::AppearanceWrite => "appearance:write",
            Self::AutomationRead => "automation:read",
            Self::AutomationWrite => "automation:write",
            Self::HistoryRead => "history:read",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        ALL_KINDS.into_iter().find(|kind| kind.name() == name)
    }

    /// First host API version that serves this capability; `engines.hostApi` must cover it.
    pub fn since(self) -> (u32, u32) {
        match self {
            Self::WorkspaceRead
            | Self::StorageOwn
            | Self::SettingsOwn
            | Self::NotificationsShow
            | Self::TerminalSend => (1, 0),
            Self::SecretsOwn => (1, 1),
            Self::FsRead | Self::FsWrite => (1, 2),
            Self::NetFetch => (1, 3),
            Self::ProcessSpawn => (1, 4),
            Self::WorkspaceWrite | Self::TerminalRead => (1, 6),
            Self::AgentRead | Self::AgentLaunch | Self::AppearanceWrite => (1, 7),
            Self::AutomationRead | Self::AutomationWrite => (1, 8),
            Self::HistoryRead => (1, 9),
        }
    }

    /// Consent copy shown verbatim; describes only what the host enforces.
    pub fn description(self) -> &'static str {
        match self {
            Self::WorkspaceRead => {
                "Read the open workspace (folder name, branch, terminals) and be told when it changes"
            }
            Self::WorkspaceWrite => {
                "Open files, focus terminals and run Lumen commands in your workspace"
            }
            Self::FsRead => "Read files in the folders listed below",
            Self::FsWrite => "Create, change and delete files in the folders listed below",
            Self::NetFetch => {
                "Make web requests to the hosts listed below (never to private or local addresses)"
            }
            Self::ProcessSpawn => "Run the programs listed below on your computer, without a shell",
            Self::SecretsOwn => "Store and read secrets in the plugin's own private file",
            Self::StorageOwn => "Store data in the plugin's own storage folder",
            Self::SettingsOwn => "Read and change the plugin's own settings",
            Self::NotificationsShow => "Show desktop notifications labeled with the plugin name",
            Self::TerminalSend => "Open terminals and type and run commands in them",
            Self::TerminalRead => "Read the output of your terminals",
            Self::AgentRead => "List your agents and be told when an agent's status changes",
            Self::AgentLaunch => "Start and resume agents in your workspace",
            Self::AppearanceWrite => "Publish and select application, editor and terminal colors",
            Self::AutomationRead => "Read your automations: names, prompts, agents and schedules",
            Self::AutomationWrite => {
                "Create, change and delete automations that start agents on a schedule"
            }
            Self::HistoryRead => {
                "Read the list of your past agent sessions (titles, agent, times and counts; never the conversation)"
            }
        }
    }

    /// A short title for the consent list.
    pub fn title(self) -> &'static str {
        match self {
            Self::WorkspaceRead => "Read workspace",
            Self::WorkspaceWrite => "Control workspace",
            Self::FsRead => "Read files",
            Self::FsWrite => "Write files",
            Self::NetFetch => "Network access",
            Self::ProcessSpawn => "Run programs",
            Self::SecretsOwn => "Own secrets",
            Self::StorageOwn => "Own storage",
            Self::SettingsOwn => "Own settings",
            Self::NotificationsShow => "Notifications",
            Self::TerminalSend => "Send to terminals",
            Self::TerminalRead => "Read terminals",
            Self::AgentRead => "Read agents",
            Self::AgentLaunch => "Launch agents",
            Self::AppearanceWrite => "Change appearance",
            Self::AutomationRead => "Read automations",
            Self::AutomationWrite => "Change automations",
            Self::HistoryRead => "Read session history",
        }
    }

    /// Whether the capability reaches outside the plugin's own folders; the consent dialog marks these.
    pub fn is_sensitive(self) -> bool {
        matches!(
            self,
            Self::FsWrite
                | Self::NetFetch
                | Self::ProcessSpawn
                | Self::TerminalSend
                | Self::AgentLaunch
                | Self::AutomationWrite
                | Self::WorkspaceWrite
        )
    }

    fn needs_scope(self) -> bool {
        matches!(
            self,
            Self::FsRead | Self::FsWrite | Self::NetFetch | Self::ProcessSpawn
        )
    }
}

/// A folder a plugin's file access is limited to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FsRoot {
    /// The workspace folder the plugin runs in.
    Workspace,
    /// The plugin's own data folder.
    PluginData,
    /// The plugin's installed files (read only).
    PluginDir,
}

impl FsRoot {
    pub fn name(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::PluginData => "plugin-data",
            Self::PluginDir => "plugin-dir",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "workspace" => Some(Self::Workspace),
            "plugin-data" => Some(Self::PluginData),
            "plugin-dir" => Some(Self::PluginDir),
            _ => None,
        }
    }
}

/// What a scoped capability reaches.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    None,
    Roots(Vec<FsRoot>),
    Hosts(Vec<String>),
    Programs(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Capability {
    pub kind: CapabilityKind,
    pub scope: Scope,
}

const MAX_SCOPE_ENTRIES: usize = 16;
const MAX_SCOPE_ENTRY_CHARS: usize = 128;

impl Capability {
    /// Canonical single-line form, stable across manifest formatting. Used as the grant key.
    pub fn canonical(&self) -> String {
        let mut object = Map::new();
        object.insert("kind".into(), json!(self.kind.name()));
        match &self.scope {
            Scope::None => {}
            Scope::Roots(roots) => {
                object.insert(
                    "roots".into(),
                    json!(roots.iter().map(|r| r.name()).collect::<Vec<_>>()),
                );
            }
            Scope::Hosts(hosts) => {
                object.insert("hosts".into(), json!(hosts));
            }
            Scope::Programs(programs) => {
                object.insert("programs".into(), json!(programs));
            }
        }
        // serde_json maps are key-sorted (BTreeMap) without `preserve_order`.
        Value::Object(object).to_string()
    }

    /// The scope as consent-list text (`workspace, plugin-data`).
    pub fn scope_text(&self) -> String {
        match &self.scope {
            Scope::None => String::new(),
            Scope::Roots(roots) => roots
                .iter()
                .map(|root| root.name())
                .collect::<Vec<_>>()
                .join(", "),
            Scope::Hosts(items) | Scope::Programs(items) => items.join(", "),
        }
    }
}

/// Parse one `capabilities[i]` entry: `"storage:own"` or `{"kind": ..., "roots"|"hosts"|"programs": [...]}`.
pub fn parse_capability(value: &Value, at: &str) -> Result<Capability, String> {
    let (name, object) = match value {
        Value::String(name) => (name.as_str(), None),
        Value::Object(object) => {
            let name = object
                .get("kind")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{at}.kind: required"))?;
            (name, Some(object))
        }
        _ => return Err(format!("{at}: expected a capability name or an object")),
    };
    let kind = CapabilityKind::parse(name).ok_or_else(|| {
        format!(
            "{at}: unknown capability \"{name}\" (known: {})",
            ALL_KINDS.map(CapabilityKind::name).join(", ")
        )
    })?;
    if let Some(object) = object
        && let Some(key) = object
            .keys()
            .find(|key| !matches!(key.as_str(), "kind" | "roots" | "hosts" | "programs"))
    {
        return Err(format!("{at}.{key}: unknown field"));
    }
    let scope = match kind {
        CapabilityKind::FsRead | CapabilityKind::FsWrite => {
            let items = scope_list(object, "roots", kind, at)?;
            let mut roots = BTreeSet::new();
            for item in items {
                let root = FsRoot::parse(&item).ok_or_else(|| {
                    format!(
                        "{at}.roots: unknown root \"{item}\" (workspace, plugin-data, plugin-dir)"
                    )
                })?;
                if kind == CapabilityKind::FsWrite && root == FsRoot::PluginDir {
                    return Err(format!("{at}.roots: the plugin's own files are read only"));
                }
                roots.insert(root);
            }
            Scope::Roots(roots.into_iter().collect())
        }
        CapabilityKind::NetFetch => {
            let items = scope_list(object, "hosts", kind, at)?;
            let mut hosts = BTreeSet::new();
            for item in items {
                hosts.insert(validate_host_pattern(&item, at)?);
            }
            Scope::Hosts(hosts.into_iter().collect())
        }
        CapabilityKind::ProcessSpawn => {
            let items = scope_list(object, "programs", kind, at)?;
            let mut programs = BTreeSet::new();
            for item in items {
                programs.insert(validate_program(&item, at)?);
            }
            Scope::Programs(programs.into_iter().collect())
        }
        _ => {
            if let Some(object) = object
                && object.len() > 1
            {
                return Err(format!("{at}: \"{name}\" takes no scope"));
            }
            Scope::None
        }
    };
    Ok(Capability { kind, scope })
}

fn scope_list(
    object: Option<&Map<String, Value>>,
    key: &str,
    kind: CapabilityKind,
    at: &str,
) -> Result<Vec<String>, String> {
    debug_assert!(kind.needs_scope());
    let list = object
        .and_then(|object| object.get(key))
        .ok_or_else(|| format!("{at}.{key}: required for \"{}\"", kind.name()))?;
    let Value::Array(list) = list else {
        return Err(format!("{at}.{key}: expected an array"));
    };
    if list.is_empty() || list.len() > MAX_SCOPE_ENTRIES {
        return Err(format!(
            "{at}.{key}: 1-{MAX_SCOPE_ENTRIES} entries required"
        ));
    }
    let mut out = Vec::new();
    for (index, item) in list.iter().enumerate() {
        let text = item
            .as_str()
            .ok_or_else(|| format!("{at}.{key}[{index}]: expected a string"))?
            .trim();
        if text.is_empty()
            || text.chars().count() > MAX_SCOPE_ENTRY_CHARS
            || text.chars().any(char::is_control)
        {
            return Err(format!(
                "{at}.{key}[{index}]: must be 1-{MAX_SCOPE_ENTRY_CHARS} printable characters"
            ));
        }
        out.push(text.to_owned());
    }
    Ok(out)
}

/// `api.acme.dev` or `*.acme.dev`; no schemes, ports, paths, bare `*` or IP literals.
pub fn validate_host_pattern(text: &str, at: &str) -> Result<String, String> {
    let host = text.to_ascii_lowercase();
    let body = host.strip_prefix("*.").unwrap_or(&host);
    let labels: Vec<&str> = body.split('.').collect();
    let valid = labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && !labels
            .iter()
            .all(|label| label.bytes().all(|b| b.is_ascii_digit()));
    if !valid {
        return Err(format!(
            "{at}.hosts: \"{text}\" is not a host name (use api.acme.dev or *.acme.dev; no scheme, port, path or IP address)"
        ));
    }
    Ok(host)
}

fn validate_program(text: &str, at: &str) -> Result<String, String> {
    let bare = !text.contains('/') && !text.contains('\\');
    let ok = if bare {
        !text.starts_with('-')
            && !text.starts_with('.')
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
    } else {
        // A script the plugin ships: `./bin/tool`, relative, inside the plugin directory.
        text.starts_with("./")
            && !text.contains('\\')
            && !text
                .split('/')
                .skip(1)
                .any(|part| part == ".." || part.is_empty())
            && text.len() > 2
    };
    if !ok {
        return Err(format!(
            "{at}.programs: \"{text}\" must be a bare program name (git) or a relative path inside the plugin (./bin/tool)"
        ));
    }
    Ok(text.to_owned())
}

/// Does `host` match a grant pattern (`*.acme.dev` matches `a.acme.dev`, not `acme.dev`)?
pub fn host_matches(pattern: &str, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    match pattern.strip_prefix("*.") {
        Some(suffix) => host.len() > suffix.len() + 1 && host.ends_with(&format!(".{suffix}")),
        None => host == pattern,
    }
}

/// Stable digest of a capability set: order, duplicates and manifest formatting do not change it.
pub fn fingerprint(capabilities: &[Capability]) -> String {
    let set: BTreeSet<String> = capabilities.iter().map(Capability::canonical).collect();
    let mut hasher = Sha256::new();
    for item in set {
        hasher.update(item.as_bytes());
        hasher.update([0]);
    }
    lumen_core::hash::hex_encode(&hasher.finalize())
}

/// The newest host API version any capability in the set needs.
pub fn required_api(capabilities: &[Capability]) -> (u32, u32) {
    capabilities
        .iter()
        .map(|c| c.kind.since())
        .max()
        .unwrap_or((1, 0))
}

/// Check a manifest's `engines.hostApi` string against the capabilities it asks for.
pub fn check_api_floor(declared: &str, capabilities: &[Capability]) -> Result<(), String> {
    let floor = parse_api(declared)
        .ok_or_else(|| format!("engines.hostApi: \"{declared}\" is not major.minor"))?;
    let needed = required_api(capabilities);
    if floor < needed {
        return Err(format!(
            "engines.hostApi: \"{declared}\" is older than the capabilities need; use \"{}.{}\" or newer",
            needed.0, needed.1
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Capability, String> {
        serde_json::from_str::<Value>(text)
            .map_err(|err| err.to_string())
            .and_then(|value| parse_capability(&value, "capabilities[0]"))
    }

    #[test]
    fn plain_and_scoped_capabilities_parse() {
        assert_eq!(
            parse(r#""storage:own""#).map(|c| c.kind),
            Ok(CapabilityKind::StorageOwn)
        );
        let net = parse(r#"{"kind":"net:fetch","hosts":["API.Acme.dev","*.cdn.acme.dev"]}"#);
        assert_eq!(
            net.map(|c| c.scope),
            Ok(Scope::Hosts(vec![
                "*.cdn.acme.dev".into(),
                "api.acme.dev".into()
            ]))
        );
        let fs = parse(r#"{"kind":"fs:read","roots":["workspace","plugin-data","workspace"]}"#);
        assert_eq!(
            fs.map(|c| c.scope),
            Ok(Scope::Roots(vec![FsRoot::Workspace, FsRoot::PluginData]))
        );
    }

    #[test]
    fn bad_capabilities_are_refused() {
        for bad in [
            r#""fs:read""#,
            r#""net:fetch""#,
            r#""teleport""#,
            r#"{"kind":"fs:write","roots":["plugin-dir"]}"#,
            r#"{"kind":"fs:read","roots":["/etc"]}"#,
            r#"{"kind":"net:fetch","hosts":["*"]}"#,
            r#"{"kind":"net:fetch","hosts":["https://acme.dev"]}"#,
            r#"{"kind":"net:fetch","hosts":["127.0.0.1"]}"#,
            r#"{"kind":"net:fetch","hosts":["acme.dev:8080"]}"#,
            r#"{"kind":"process:spawn","programs":["../evil"]}"#,
            r#"{"kind":"process:spawn","programs":["-rf"]}"#,
            r#"{"kind":"process:spawn","programs":["./a/../../x"]}"#,
            r#"{"kind":"storage:own","hosts":["a.com"]}"#,
            r#"{"kind":"storage:own","extra":1}"#,
            "5",
        ] {
            assert!(parse(bad).is_err(), "{bad} must fail");
        }
        assert!(parse(r#"{"kind":"process:spawn","programs":["git","./bin/tool"]}"#).is_ok());
    }

    #[test]
    fn host_patterns_match_subdomains_only() {
        assert!(host_matches("*.acme.dev", "a.acme.dev"));
        assert!(host_matches("*.acme.dev", "a.b.acme.dev"));
        assert!(!host_matches("*.acme.dev", "acme.dev"));
        assert!(!host_matches("*.acme.dev", "evilacme.dev"));
        assert!(host_matches("acme.dev", "ACME.dev"));
        assert!(!host_matches("acme.dev", "a.acme.dev"));
    }

    #[test]
    fn fingerprint_ignores_order_and_duplicates() {
        let a = parse(r#""storage:own""#).ok();
        let b = parse(r#"{"kind":"net:fetch","hosts":["a.com","b.com"]}"#).ok();
        let c = parse(r#"{"kind":"net:fetch","hosts":["b.com","a.com"]}"#).ok();
        let (Some(a), Some(b), Some(c)) = (a, b, c) else {
            return;
        };
        assert_eq!(
            fingerprint(&[a.clone(), b.clone()]),
            fingerprint(&[c.clone(), a.clone(), a.clone()])
        );
        assert_ne!(fingerprint(std::slice::from_ref(&a)), fingerprint(&[a, b]));
        assert_eq!(c.scope_text(), "a.com, b.com");
    }

    #[test]
    fn api_floor_covers_capabilities() {
        let net = parse(r#"{"kind":"net:fetch","hosts":["a.com"]}"#).ok();
        let Some(net) = net else { return };
        assert!(check_api_floor("1.3", std::slice::from_ref(&net)).is_ok());
        assert!(check_api_floor("1.2", std::slice::from_ref(&net)).is_err());
        assert!(check_api_floor("one", &[net]).is_err());
    }
}
