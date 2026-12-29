use super::error::McpError;
use crate::config::{lumen_data_dir, truncate_chars};
use lumen_common::trust::{self, Access, Kind, Pending};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Workspace-local directory holding a project's Lumen configuration.
const LUMEN_DIR: &str = ".lumen";
/// Legacy workspace directory read only when `.lumen` has no matching file.
const LEGACY_LUMEN_DIR: &str = ".hearth";
/// MCP configuration file name.
const MCP_FILE: &str = "mcp.json";

pub(crate) const MAX_SERVERS: usize = 16;

const MAX_SERVER_ARGS: usize = 64;

const MAX_SERVER_ENV: usize = 64;

const MAX_SERVER_NAME_CHARS: usize = 64;

const MAX_CONFIG_ENTRIES: usize = 128;

const MAX_CONFIG_BYTES: usize = 1_048_576;

const MAX_WARNINGS: usize = 16;
/// Longest single MCP warning text kept, in characters.
const MAX_WARNING_CHARS: usize = 240;
/// Longest offending MCP server name echoed in a warning, in characters.
const MAX_WARNING_NAME_CHARS: usize = 40;
/// Longest config path label shown in a warning, in characters.
const MAX_LABEL_CHARS: usize = 120;

#[derive(Clone, PartialEq, Eq)]
pub struct McpServerConfig {
    pub name: String,
    /// stdio executable. Empty for a streamable HTTP server (`url` is set).
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// Streamable HTTP endpoint (MCP 2025-03-26+). `None` means stdio.
    pub url: Option<String>,
    /// Extra HTTP headers (such as `Authorization`). Never logged.
    pub headers: BTreeMap<String, String>,
}

impl std::fmt::Debug for McpServerConfig {
    /// Values of `env`, `headers` and `args` (tokens live there) and URL credentials are never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpServerConfig")
            .field("name", &self.name)
            .field("command", &self.command)
            .field("args", &self.args.len())
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .field("url", &self.url.as_deref().map(without_userinfo))
            .field("headers", &self.headers.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// `url` without a `user:password@` part, for display.
pub(super) fn without_userinfo(url: &str) -> String {
    match url.split_once("//") {
        Some((scheme, rest)) => {
            let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            match rest[..authority_end].rsplit_once('@') {
                Some((_, host)) => format!("{scheme}//{host}{}", &rest[authority_end..]),
                None => url.to_owned(),
            }
        }
        None => url.to_owned(),
    }
}

impl McpServerConfig {
    /// What the administrator policy judges.
    pub(crate) fn launch(&self) -> lumen_common::admin_policy::McpLaunch<'_> {
        lumen_common::admin_policy::McpLaunch {
            name: &self.name,
            command: &self.command,
            args: &self.args,
            url: self.url.as_deref(),
            env: &self.env,
        }
    }

    /// True when this server is reached over streamable HTTP rather than a child process.
    pub(crate) fn is_http(&self) -> bool {
        self.url.is_some()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpConfig {
    pub servers: Vec<McpServerConfig>,
    pub warnings: Vec<String>,
}

pub(super) fn push_warning(warnings: &mut Vec<String>, warning: String) {
    if warnings.len() >= MAX_WARNINGS {
        return;
    }
    warnings.push(truncate_chars(&warning, MAX_WARNING_CHARS));
}

fn push_unique_path(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths.iter().any(|existing| existing == &path) {
        paths.push(path);
    }
}

/// Candidate config paths in precedence order. Local workspace config wins
/// over the shared Lumen home config.
pub(crate) fn discover_mcp_config_paths_with(
    cwd: &Path,
    lumen_home: Option<&Path>,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    push_unique_path(&mut paths, cwd.join(LUMEN_DIR).join(MCP_FILE));
    push_unique_path(&mut paths, workspace_mcp_file(cwd));
    push_unique_path(&mut paths, cwd.join(MCP_FILE));
    if let Some(home) = lumen_home {
        push_unique_path(&mut paths, home.join(MCP_FILE));
    } else {
        push_unique_path(&mut paths, lumen_data_dir().join(MCP_FILE));
    }
    paths
}

pub fn parse_mcp_config(content: &str) -> McpConfig {
    let value: Value = match serde_json::from_str(content) {
        Ok(value) => value,
        Err(err) => {
            let mut config = McpConfig::default();
            push_warning(&mut config.warnings, format!("invalid JSON: {err}"));
            return config;
        }
    };
    parse_mcp_config_value(&value)
}

pub(crate) fn parse_mcp_config_value(root: &Value) -> McpConfig {
    let mut config = McpConfig::default();
    let Some(root_obj) = root.as_object() else {
        push_warning(
            &mut config.warnings,
            "config root must be an object".to_string(),
        );
        return config;
    };
    let map = if let Some(servers) = root_obj.get("mcpServers") {
        match servers.as_object() {
            Some(map) => map,
            None => {
                push_warning(
                    &mut config.warnings,
                    "mcpServers must be an object".to_string(),
                );
                return config;
            }
        }
    } else {
        root_obj
    };

    let mut seen = BTreeSet::new();
    let mut examined = 0usize;
    let mut warned_limit = false;
    for (raw_name, entry) in map {
        examined += 1;
        if examined > MAX_CONFIG_ENTRIES {
            push_warning(
                &mut config.warnings,
                format!("more than {MAX_CONFIG_ENTRIES} MCP entries; extra entries ignored"),
            );
            break;
        }
        let name = raw_name.trim();
        if name.is_empty() {
            push_warning(
                &mut config.warnings,
                "empty MCP server name ignored".to_string(),
            );
            continue;
        }
        if name.chars().count() > MAX_SERVER_NAME_CHARS {
            push_warning(
                &mut config.warnings,
                format!(
                    "MCP server name longer than {MAX_SERVER_NAME_CHARS} chars ignored: {}",
                    truncate_chars(name, MAX_WARNING_NAME_CHARS)
                ),
            );
            continue;
        }
        if seen.contains(name) {
            push_warning(
                &mut config.warnings,
                format!("duplicate MCP server '{name}' ignored"),
            );
            continue;
        }
        if config.servers.len() >= MAX_SERVERS {
            if !warned_limit {
                push_warning(
                    &mut config.warnings,
                    format!("more than {MAX_SERVERS} MCP servers; extra entries ignored"),
                );
                warned_limit = true;
            }
            continue;
        }
        match parse_server_entry(name, entry) {
            Ok(server) => {
                seen.insert(name.to_string());
                config.servers.push(server);
            }
            Err(reason) => push_warning(
                &mut config.warnings,
                format!(
                    "MCP server '{}' ignored: {reason}",
                    truncate_chars(name, MAX_SERVER_NAME_CHARS)
                ),
            ),
        }
    }
    config
}

fn parse_headers(value: Option<&Value>) -> Result<BTreeMap<String, String>, McpError> {
    match value {
        None | Some(Value::Null) => Ok(BTreeMap::new()),
        Some(Value::Object(map)) => {
            if map.len() > MAX_SERVER_ENV {
                return Err(format!("headers exceeds {MAX_SERVER_ENV} entries").into());
            }
            let mut headers = BTreeMap::new();
            for (key, value) in map {
                let key = key.trim();
                if key.is_empty()
                    || !key
                        .bytes()
                        .all(|byte| byte.is_ascii_graphic() && byte != b':')
                {
                    return Err(McpError::Message(
                        "header names must be visible ASCII without ':'".to_string(),
                    ));
                }
                let Some(value) = value.as_str() else {
                    return Err(McpError::Message(
                        "header values must be strings".to_string(),
                    ));
                };
                if value.contains(['\r', '\n', '\0']) {
                    return Err(McpError::Message(
                        "header values contain a line break or NUL".to_string(),
                    ));
                }
                headers.insert(key.to_string(), value.to_string());
            }
            Ok(headers)
        }
        Some(_) => Err(McpError::Message("headers must be an object".to_string())),
    }
}

fn parse_server_entry(name: &str, value: &Value) -> Result<McpServerConfig, McpError> {
    let Some(obj) = value.as_object() else {
        return Err(McpError::Message("entry is not an object".to_string()));
    };
    // Streamable HTTP server: { "url": "https://...", "headers": {...} }.
    if let Some(url) = obj.get("url").and_then(Value::as_str).map(str::trim) {
        if url.is_empty() {
            return Err(McpError::Message("url is empty".to_string()));
        }
        if let Some(problem) = lumen_common::url_policy::transport_problem(url, "MCP server url")
            && !lumen_common::url_policy::insecure_allowed()
        {
            return Err(McpError::Message(problem));
        }
        if obj.get("command").is_some() {
            return Err(McpError::Message(
                "entry has both url and command".to_string(),
            ));
        }
        return Ok(McpServerConfig {
            name: name.to_string(),
            command: String::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
            url: Some(url.to_string()),
            headers: parse_headers(obj.get("headers"))?,
        });
    }
    let Some(command) = obj
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|command| !command.is_empty())
    else {
        return Err(McpError::Message(
            "missing non-empty command or url".to_string(),
        ));
    };
    if command.contains('\0') {
        return Err(McpError::Message("command contains NUL".to_string()));
    }
    let args = match obj.get("args") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            if items.len() > MAX_SERVER_ARGS {
                return Err(format!("args exceeds {MAX_SERVER_ARGS} entries").into());
            }
            let mut args = Vec::with_capacity(items.len());
            for item in items {
                let Some(arg) = item.as_str() else {
                    return Err(McpError::Message(
                        "args must contain only strings".to_string(),
                    ));
                };
                if arg.contains('\0') {
                    return Err(McpError::Message("args contain NUL".to_string()));
                }
                args.push(arg.to_string());
            }
            args
        }
        Some(_) => return Err(McpError::Message("args must be an array".to_string())),
    };
    let env = match obj.get("env") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(Value::Object(map)) => {
            if map.len() > MAX_SERVER_ENV {
                return Err(format!("env exceeds {MAX_SERVER_ENV} entries").into());
            }
            let mut env = BTreeMap::new();
            for (key, value) in map {
                if key.is_empty() || key.contains(['\0', '=']) {
                    return Err(McpError::Message(
                        "env keys must be non-empty and contain no NUL or '='".to_string(),
                    ));
                }
                let Some(value) = value.as_str() else {
                    return Err(McpError::Message("env values must be strings".to_string()));
                };
                if value.contains('\0') {
                    return Err(McpError::Message("env values contain NUL".to_string()));
                }
                env.insert(key.clone(), value.to_string());
            }
            env
        }
        Some(_) => return Err(McpError::Message("env must be an object".to_string())),
    };
    Ok(McpServerConfig {
        name: name.to_string(),
        command: command.to_string(),
        args,
        env,
        url: None,
        headers: BTreeMap::new(),
    })
}

fn read_config_file(path: &Path) -> Result<String, McpError> {
    let metadata = fs::metadata(path).map_err(|err| format!("could not stat config: {err}"))?;
    if !metadata.is_file() {
        return Err(McpError::Message("config path is not a file".to_string()));
    }
    if metadata.len() > MAX_CONFIG_BYTES as u64 {
        return Err(format!("config exceeds {MAX_CONFIG_BYTES} bytes").into());
    }
    Ok(fs::read_to_string(path).map_err(|err| format!("could not read config: {err}"))?)
}

/// Fold per-file configs (in precedence order) into one, warning about duplicates and the server cap.
fn merge_sources(sources: Vec<(String, McpConfig)>) -> McpConfig {
    let mut merged = McpConfig::default();
    let mut seen = BTreeSet::new();
    let mut warned_limit = false;
    for (label, parsed) in sources {
        for warning in parsed.warnings {
            push_warning(&mut merged.warnings, format!("{label}: {warning}"));
        }
        for server in parsed.servers {
            if seen.contains(&server.name) {
                push_warning(
                    &mut merged.warnings,
                    format!("{label}: duplicate MCP server '{}' ignored", server.name),
                );
                continue;
            }
            if merged.servers.len() >= MAX_SERVERS {
                if !warned_limit {
                    push_warning(
                        &mut merged.warnings,
                        format!(
                            "more than {MAX_SERVERS} MCP servers across configs; extra ignored"
                        ),
                    );
                    warned_limit = true;
                }
                continue;
            }
            seen.insert(server.name.clone());
            merged.servers.push(server);
        }
    }
    merged
}

fn label_of(path: &Path) -> String {
    truncate_chars(&path.display().to_string(), MAX_LABEL_CHARS)
}

/// Load configs from explicit paths, trusting all of them: the caller chose these files.
pub fn load_mcp_config_from_paths(paths: &[PathBuf]) -> McpConfig {
    let mut sources = Vec::new();
    let mut warnings = McpConfig::default();
    for path in paths.iter().filter(|path| path.is_file()) {
        match read_config_file(path) {
            Ok(content) => sources.push((label_of(path), parse_mcp_config(&content))),
            Err(err) => push_warning(&mut warnings.warnings, format!("{}: {err}", label_of(path))),
        }
    }
    let mut merged = merge_sources(sources);
    warnings.warnings.append(&mut merged.warnings);
    merged.warnings = warnings.warnings;
    merged
}

/// The two config files a repository can carry. They name programs Lumen would start, so they are
/// used only after the user trusted them (see [`pending_workspace_mcp`]).
fn workspace_mcp_file(cwd: &Path) -> PathBuf {
    let current = cwd.join(LUMEN_DIR).join(MCP_FILE);
    if current.exists() {
        return current;
    }
    let legacy = cwd.join(LEGACY_LUMEN_DIR).join(MCP_FILE);
    if legacy.exists() { legacy } else { current }
}

fn workspace_files(cwd: &Path) -> Vec<PathBuf> {
    vec![workspace_mcp_file(cwd), cwd.join("mcp.json")]
}

/// The workspace MCP config waiting for a decision: new, or changed since it was trusted.
pub fn pending_workspace_mcp(cwd: &Path) -> Option<Pending> {
    pending_workspace_mcp_in(&lumen_data_dir(), cwd)
}

/// [`pending_workspace_mcp`] against an explicit data directory.
pub fn pending_workspace_mcp_in(data_dir: &Path, cwd: &Path) -> Option<Pending> {
    match trust::read(data_dir, cwd, Kind::Mcp, &workspace_files(cwd)) {
        Ok(Access::Pending(pending)) => Some(pending),
        _ => None,
    }
}

/// Trust the pending workspace MCP config, storing the grant under `data_dir`.
pub fn trust_workspace_mcp_in(data_dir: &Path, pending: &Pending) -> Result<(), McpError> {
    Ok(trust::grant(
        data_dir,
        pending,
        &workspace_files(&pending.workspace),
    )?)
}

/// Revoke the workspace MCP trust stored under `data_dir`.
pub fn untrust_workspace_mcp_in(data_dir: &Path, cwd: &Path) -> Result<(), McpError> {
    Ok(trust::revoke(data_dir, cwd, Kind::Mcp)?)
}

impl McpConfig {
    /// Servers from the workspace (only when trusted) and from `$LUMEN_HOME/mcp.json`
    /// (the user's own file, always trusted). An untrusted workspace file adds a warning that names
    /// what it would start, and nothing else: no process is spawned for it.
    pub fn load(cwd: &Path) -> Self {
        Self::load_in(&lumen_data_dir(), cwd)
    }

    pub(crate) fn load_in(data_dir: &Path, cwd: &Path) -> Self {
        Self::load_gated(data_dir, cwd, lumen_common::safe_mode::active())
    }

    fn load_gated(data_dir: &Path, cwd: &Path, safe_mode: bool) -> Self {
        if safe_mode {
            return Self::default();
        }
        let mut sources = Vec::new();
        let mut notes = Vec::new();
        match trust::read(data_dir, cwd, Kind::Mcp, &workspace_files(cwd)) {
            Ok(Access::NoConfig) => {}
            Ok(Access::Trusted(files)) => {
                for (path, text) in files {
                    sources.push((label_of(&path), parse_mcp_config(&text)));
                }
            }
            Ok(Access::Pending(pending)) => {
                let would_start: usize = pending
                    .files
                    .iter()
                    .map(|(_, text)| parse_mcp_config(text).servers.len())
                    .sum();
                notes.push(format!(
                    "workspace MCP config {} not started: {} not trusted yet ({would_start} server{}); review and trust it to enable",
                    pending
                        .files
                        .first()
                        .map_or_else(String::new, |(path, _)| label_of(path)),
                    if pending.changed { "it changed since you trusted it, so it is" } else { "it is" },
                    if would_start == 1 { "" } else { "s" },
                ));
            }
            Err(err) => notes.push(format!("workspace MCP config ignored: {err}")),
        }
        let home = lumen_home_config(data_dir);
        if home.is_file() {
            match read_config_file(&home) {
                Ok(text) => sources.push((label_of(&home), parse_mcp_config(&text))),
                Err(err) => notes.push(format!("{}: {err}", label_of(&home))),
            }
        }
        let mut config = merge_sources(sources);
        for note in notes.into_iter().rev() {
            config
                .warnings
                .insert(0, truncate_chars(&note, MAX_WARNING_CHARS));
        }
        config.warnings.truncate(MAX_WARNINGS);
        config
    }
}

fn lumen_home_config(data_dir: &Path) -> PathBuf {
    data_dir.join("mcp.json")
}

#[cfg(test)]
mod safe_mode_tests {
    use super::McpConfig;

    #[test]
    fn safe_mode_loads_no_mcp_servers() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-safe-mcp", "servers");
        std::fs::write(
            dir.join("mcp.json"),
            r#"{"mcpServers":{"a":{"command":"a"}}}"#,
        )
        .expect("write config");
        assert_eq!(McpConfig::load_gated(&dir, &dir, false).servers.len(), 1);
        assert!(McpConfig::load_gated(&dir, &dir, true).servers.is_empty());
    }
}
