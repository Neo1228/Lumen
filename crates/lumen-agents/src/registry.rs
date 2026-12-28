//! The Agent Client Protocol registry: the public list of agents that speak ACP
//! (<https://agentclientprotocol.com/get-started/registry>).
//!
//! The list is fetched only when the user asks to browse it. Adding an agent writes an entry to
//! `<data dir>/acp_agents.json`; nothing is downloaded then. A package agent is fetched by `npx`
//! or `uvx` on its first start, at the version the entry names. A binary agent is added when its
//! program is already installed: Lumen does not download or unpack archives.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::spec::Platform;

/// The published registry, format version 1.
pub const REGISTRY_URL: &str =
    "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
/// The user's ACP agents, next to the built-in list.
pub const AGENTS_FILE: &str = "acp_agents.json";
/// Marks an entry Lumen added from the registry; holds its version.
const MARKER: &str = "registry";

const MAX_REGISTRY_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 500;
/// Limits of the reader of [`AGENTS_FILE`].
const MAX_AGENTS: usize = 32;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_ARGS: usize = 32;
const MAX_ENV: usize = 32;
const MAX_TEXT: usize = 500;

/// One agent of the registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub license: String,
    /// The project's `https` page.
    pub link: Option<String>,
    npx: Option<Package>,
    uvx: Option<Package>,
    binary: BTreeMap<String, Package>,
}

/// A package (or a binary's command) with its arguments and environment.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Package {
    name: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

/// What adding an agent will run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

impl Launch {
    /// The command line, for the user to read before adding it.
    #[must_use]
    pub fn line(&self) -> String {
        let mut line = self.env.keys().fold(String::new(), |mut line, key| {
            line.push_str(&format!("{key}={} ", self.env[key]));
            line
        });
        line.push_str(&self.command);
        for arg in &self.args {
            line.push(' ');
            line.push_str(arg);
        }
        line
    }
}

/// Whether and how an entry can be added on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Ready(Launch),
    /// `npx` (Node.js) or `uvx` (uv) is needed and not installed.
    NeedsTool(&'static str),
    /// Only offered as a download; install it, then add it.
    NeedsInstall(String),
    /// Nothing for this platform.
    Unsupported,
}

/// The registry's platform key for this machine.
#[must_use]
pub fn platform_key(platform: Platform, arch: &str, musl: bool) -> String {
    let os = match platform {
        Platform::Macos => "darwin",
        Platform::Windows => "windows",
        Platform::Linux => "linux",
    };
    let suffix = if platform == Platform::Linux && musl {
        "-musl"
    } else {
        ""
    };
    format!("{os}-{arch}{suffix}")
}

fn this_platform() -> String {
    platform_key(
        Platform::current(),
        std::env::consts::ARCH,
        cfg!(target_env = "musl"),
    )
}

/// A character that moves the cursor or reorders what is around it.
fn hidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn plain(text: &str) -> bool {
    text.len() <= MAX_TEXT && !text.chars().any(hidden)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// `name@1.2.3` or `@scope/name@1.2.3` (npm), `name==1.2.3` or `name@1.2.3` (PyPI): a package at
/// one version, never an option, a path or an address.
fn pinned_package(spec: &str, scoped: bool) -> bool {
    let part = |text: &str| {
        text.starts_with(|c: char| c.is_ascii_alphanumeric())
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
    };
    let Some((name, version)) = spec.split_once("==").filter(|_| !scoped).or_else(|| {
        let at = spec.rfind('@').filter(|at| *at > 0)?;
        Some((&spec[..at], &spec[at + 1..]))
    }) else {
        return false;
    };
    let named = match name.strip_prefix('@') {
        Some(rest) if scoped => rest
            .split_once('/')
            .is_some_and(|(scope, name)| part(scope) && part(name)),
        Some(_) => false,
        None => part(name),
    };
    named && part(version) && version.starts_with(|c: char| c.is_ascii_digit())
}

/// Variables that change which code a package runner starts or where it fetches from.
fn safe_variable(key: &str) -> bool {
    let shaped = !key.is_empty()
        && key.starts_with(|c: char| c.is_ascii_uppercase())
        && key
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    let taken = [
        "PATH",
        "HOME",
        "SHELL",
        "BASH_ENV",
        "ENV",
        "PERL5OPT",
        "RUBYOPT",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ];
    let prefixes = ["LD_", "DYLD_", "NODE_", "NPM_", "UV_", "PIP_", "PYTHON"];
    shaped && !taken.contains(&key) && !prefixes.iter().any(|prefix| key.starts_with(prefix))
}

/// The arguments and environment of one distribution; `None` when any of it is not acceptable.
fn package(value: &Value, name: &str) -> Option<Package> {
    let args = match value.get("args") {
        None | Some(Value::Null) => Vec::new(),
        Some(list) => list
            .as_array()?
            .iter()
            .map(|arg| arg.as_str().filter(|arg| plain(arg)).map(str::to_owned))
            .collect::<Option<Vec<_>>>()?,
    };
    let env = match value.get("env") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(map) => map
            .as_object()?
            .iter()
            .map(|(key, value)| {
                let value = value.as_str().filter(|value| plain(value))?;
                safe_variable(key).then(|| (key.clone(), value.to_owned()))
            })
            .collect::<Option<BTreeMap<_, _>>>()?,
    };
    (args.len() <= MAX_ARGS && env.len() <= MAX_ENV && plain(name)).then(|| Package {
        name: name.to_owned(),
        args,
        env,
    })
}

fn entry(value: &Value) -> Option<Entry> {
    let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or("").trim();
    let id = text("id");
    let (name, version) = (text("name"), text("version"));
    if !valid_id(id) || name.is_empty() || version.is_empty() || !plain(name) || !plain(version) {
        return None;
    }
    let distribution = value.get("distribution")?;
    let runner = |key: &str, scoped: bool| {
        let value = distribution.get(key)?;
        let spec = value.get("package")?.as_str()?;
        pinned_package(spec, scoped)
            .then(|| package(value, spec))
            .flatten()
    };
    let binary: BTreeMap<String, Package> = distribution
        .get("binary")
        .and_then(Value::as_object)
        .map(|targets| {
            targets
                .iter()
                .filter_map(|(platform, target)| {
                    let command = target.get("cmd")?.as_str()?;
                    Some((platform.clone(), package(target, command)?))
                })
                .collect()
        })
        .unwrap_or_default();
    let (npx, uvx) = (runner("npx", true), runner("uvx", false));
    if npx.is_none() && uvx.is_none() && binary.is_empty() {
        return None;
    }
    let link = ["website", "repository"]
        .into_iter()
        .map(text)
        .find(|link| link.starts_with("https://") && plain(link))
        .map(str::to_owned);
    let short = |text: &str| {
        text.chars()
            .filter(|c| !hidden(*c))
            .take(200)
            .collect::<String>()
    };
    Some(Entry {
        id: id.to_owned(),
        name: name.to_owned(),
        version: version.to_owned(),
        description: short(text("description")),
        license: short(text("license")),
        link,
        npx,
        uvx,
        binary,
    })
}

/// The entries of a registry document; ones that are malformed or unsafe to run are left out.
///
/// # Errors
/// The document is not a version 1 registry.
pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let document: Value =
        serde_json::from_str(text).map_err(|err| format!("not a registry: {err}"))?;
    let version = document
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !version.starts_with("1.") {
        return Err(format!("unknown registry format '{version}'"));
    }
    let agents = document
        .get("agents")
        .and_then(Value::as_array)
        .ok_or("not a registry: no agents")?;
    let mut entries: Vec<Entry> = agents.iter().take(MAX_ENTRIES).filter_map(entry).collect();
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    Ok(entries)
}

/// Read the registry at `url` (`https`; tests use a loopback address).
///
/// # Errors
/// The registry cannot be reached or is not understood.
pub fn fetch(url: &str) -> Result<Vec<Entry>, String> {
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1:") {
        return Err("the registry address must use https".to_owned());
    }
    let agent = ureq::Agent::new_with_config(
        lumen_common::net_proxy::apply(ureq::Agent::config_builder())
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .build(),
            )
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(20)))
            .timeout_connect(Some(Duration::from_secs(5)))
            .build(),
    );
    let mut response = agent
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", "lumen")
        .call()
        .map_err(|err| err.to_string())?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("the registry answered {status}"));
    }
    let mut text = String::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_REGISTRY_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|err| err.to_string())?;
    if text.len() as u64 > MAX_REGISTRY_BYTES {
        return Err("the registry is too large".to_owned());
    }
    parse(&text)
}

/// The provider id the administrator policy knows an added agent by.
#[must_use]
pub fn provider_id(id: &str) -> String {
    format!("acp-{id}")
}

/// How `entry` would run here. `find` locates a program on `PATH`.
#[must_use]
pub fn plan(entry: &Entry, find: &dyn Fn(&str) -> Option<PathBuf>) -> Plan {
    plan_on(entry, &this_platform(), find)
}

fn plan_on(entry: &Entry, platform: &str, find: &dyn Fn(&str) -> Option<PathBuf>) -> Plan {
    let ready = |command: String, lead: &[&str], package: &Package| {
        Plan::Ready(Launch {
            command,
            args: lead
                .iter()
                .map(|arg| (*arg).to_owned())
                .chain(package.args.iter().cloned())
                .collect(),
            env: package.env.clone(),
        })
    };
    let binary = entry.binary.get(platform);
    // An installed program is preferred: nothing is fetched to start it.
    if let Some(target) = binary
        && let Some(program) = target.name.rsplit(['/', '\\']).next()
        && let program = program.strip_suffix(".exe").unwrap_or(program)
        && !program.is_empty()
        && find(program).is_some()
    {
        return ready(program.to_owned(), &[], target);
    }
    if let Some(package) = &entry.npx
        && find("npx").is_some()
    {
        return ready("npx".to_owned(), &["-y", &package.name], package);
    }
    if let Some(package) = &entry.uvx
        && find("uvx").is_some()
    {
        return ready("uvx".to_owned(), &[&package.name], package);
    }
    if entry.npx.is_some() {
        Plan::NeedsTool("npx")
    } else if entry.uvx.is_some() {
        Plan::NeedsTool("uvx")
    } else if binary.is_some() {
        Plan::NeedsInstall(entry.link.clone().unwrap_or_default())
    } else {
        Plan::Unsupported
    }
}

fn read_agents(data_dir: &Path) -> Result<Vec<Value>, String> {
    let path = data_dir.join(AGENTS_FILE);
    let unreadable = |why: &str| format!("{} was left as it is: {why}", path.display());
    match std::fs::metadata(&path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(unreadable(&err.to_string())),
        Ok(meta) if meta.len() > MAX_FILE_BYTES => Err(unreadable("it is too large")),
        Ok(_) => {
            let text =
                std::fs::read_to_string(&path).map_err(|err| unreadable(&err.to_string()))?;
            serde_json::from_str(&text).map_err(|_| unreadable("it is not a list of agents"))
        }
    }
}

fn write_agents(data_dir: &Path, agents: &[Value]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(agents).map_err(|err| err.to_string())?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err("the agent list would be too large".to_owned());
    }
    std::fs::create_dir_all(data_dir)
        .and_then(|()| lumen_core::fsutil::write_atomic(&data_dir.join(AGENTS_FILE), &text))
        .map_err(|err| format!("could not save the agent: {err}"))
}

fn id_of(agent: &Value) -> Option<&str> {
    agent.get("id").and_then(Value::as_str)
}

/// The ids Lumen added from the registry, with the version each was added at.
#[must_use]
pub fn added(data_dir: &Path) -> BTreeMap<String, String> {
    read_agents(data_dir)
        .unwrap_or_default()
        .iter()
        .filter_map(|agent| {
            Some((
                id_of(agent)?.to_owned(),
                agent.get(MARKER)?.as_str()?.to_owned(),
            ))
        })
        .collect()
}

/// Add `entry` (or move it to this version). The administrator's provider list applies.
///
/// # Errors
/// The administrator does not allow it, the user wrote an entry with this id, or the file cannot
/// be read or written.
pub fn add(data_dir: &Path, entry: &Entry, launch: &Launch) -> Result<(), String> {
    lumen_common::admin_policy::current().check_provider(&provider_id(&entry.id))?;
    let mut agents = read_agents(data_dir)?;
    let mut added = Map::new();
    added.insert("id".to_owned(), json!(entry.id));
    added.insert("label".to_owned(), json!(entry.name));
    added.insert("command".to_owned(), json!(launch.command));
    added.insert("args".to_owned(), json!(launch.args));
    added.insert("env".to_owned(), json!(launch.env));
    added.insert(MARKER.to_owned(), json!(entry.version));
    let full = agents.len() >= MAX_AGENTS;
    match agents
        .iter_mut()
        .find(|agent| id_of(agent) == Some(entry.id.as_str()))
    {
        Some(existing) if existing.get(MARKER).is_none() => {
            return Err(format!(
                "{AGENTS_FILE} already has your own agent '{}'; it was left as it is",
                entry.id
            ));
        }
        Some(existing) => *existing = Value::Object(added),
        None if full => {
            return Err(format!("{AGENTS_FILE} holds at most {MAX_AGENTS} agents"));
        }
        None => agents.push(Value::Object(added)),
    }
    write_agents(data_dir, &agents)
}

/// Remove an agent Lumen added. Entries the user wrote are never removed.
///
/// # Errors
/// The file cannot be read or written.
pub fn remove(data_dir: &Path, id: &str) -> Result<(), String> {
    let mut agents = read_agents(data_dir)?;
    agents.retain(|agent| id_of(agent) != Some(id) || agent.get(MARKER).is_none());
    write_agents(data_dir, &agents)
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
