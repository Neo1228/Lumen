//! Import of Agent Plugins 1.1 packages (`plugin.json`, `skills/`, `mcp.json`).
//!
//! The package is turned into a format-2 manifest in its staging copy, so it then installs, asks
//! for consent, updates and uninstalls like any other plugin. What Lumen cannot run (portable
//! hooks, a server's own working folder, headers, SSE) is left out and listed in the
//! description. A path that leaves the package is never taken over.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value, json};

use super::semver::Version;
use crate::plugins::manifest::read_manifest_file;
use crate::skills::{frontmatter_value, split_frontmatter};

type Res<T> = Result<T, String>;

const MANIFEST_SCHEMA: &str = "https://agent-plugins.org/schemas/1.1.0/plugin.schema.json";
const MCP_SCHEMA: &str = "https://agent-plugins.org/schemas/1.1.0/mcp.schema.json";
const MAX_JSON_BYTES: u64 = 128 * 1024;
const MAX_SKILLS: usize = 32;
const MAX_SERVERS: usize = 16;

/// The package root in `stage` (itself, or its only folder), when it holds an Agent Plugins
/// manifest and no Lumen manifest.
pub(super) fn find(stage: &Path) -> Option<PathBuf> {
    let is_package = |dir: &Path| {
        !dir.join("lumen-plugin.json").exists()
            && !dir.join("lumen-plugin.toml").exists()
            && read_manifest_file(&dir.join("plugin.json"), MAX_JSON_BYTES).is_ok_and(
                |(text, _)| {
                    serde_json::from_str::<Value>(&text).is_ok_and(|value| {
                        value["$schema"]
                            .as_str()
                            .is_some_and(|s| s.starts_with("https://agent-plugins.org/schemas/"))
                    })
                },
            )
    };
    if is_package(stage) {
        return Some(stage.to_path_buf());
    }
    let mut subs = fs::read_dir(stage)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    let only = subs.next()?.path();
    (subs.next().is_none() && is_package(&only)).then_some(only)
}

/// Write `lumen-plugin.json` into the package at `root`, which will be installed at
/// `<data_dir>/plugins/<id>`.
pub(super) fn convert(root: &Path, data_dir: &Path) -> Res<()> {
    let manifest = read_json(&root.join("plugin.json"))?;
    let manifest = manifest
        .as_object()
        .ok_or("plugin.json must be a JSON object")?;
    check_manifest(manifest)?;
    let name = manifest
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let id = plugin_id(name);
    let data_dir = std::path::absolute(data_dir).map_err(|err| err.to_string())?;
    let places = Places {
        root: data_dir.join("plugins").join(&id),
        data: data_dir.join("plugins-data").join(&id),
    };
    let mut left_out = Vec::new();
    let servers = servers(root, &places, &mut left_out);
    let skills = skills(root, &mut left_out);
    if root.join("hooks.json").exists() {
        left_out.push("hooks.json".to_owned());
    }

    let text = |key: &str| manifest.get(key).and_then(Value::as_str);
    let title = text("displayName")
        .filter(|title| !title.trim().is_empty())
        .unwrap_or(name);
    let version = text("version")
        .filter(|version| Version::parse(version).is_some())
        .unwrap_or("0.0.0");
    let mut description = one_line(text("description").unwrap_or_default(), 600);
    if !left_out.is_empty() {
        let list = one_line(&left_out.join(", "), 380);
        description = format!("{description} (Not imported: {list})")
            .trim_start()
            .to_owned();
    }
    let mut out = json!({
        "manifestVersion": 2,
        "id": id,
        "name": one_line(title, 64),
        "version": version,
        "description": description,
        "engines": {"lumen": ">=0.1.0"},
        "execution": if servers.is_empty() { "declarative" } else { "mcp" },
        "contributes": {"mcpServers": servers, "skills": skills},
    });
    for key in ["homepage", "repository"] {
        if let Some(url) = text(key).filter(|url| {
            url.starts_with("https://") && url.len() <= 512 && !url.contains(char::is_whitespace)
        }) {
            out[key] = url.into();
        }
    }
    if let Some(license) = text("license") {
        out["license"] = one_line(license, 64).into();
    }
    let body = serde_json::to_string_pretty(&out).map_err(|err| err.to_string())?;
    fs::write(root.join("lumen-plugin.json"), body)
        .map_err(|err| format!("cannot write the imported manifest: {err}"))
}

fn read_json(path: &Path) -> Res<Value> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let (text, _) =
        read_manifest_file(path, MAX_JSON_BYTES).map_err(|err| format!("{name}: {err}"))?;
    serde_json::from_str(&text).map_err(|err| format!("{name} is not valid JSON: {err}"))
}

/// The fatal rules of the manifest. Unknown top-level fields are ignored.
fn check_manifest(manifest: &Map<String, Value>) -> Res<()> {
    if manifest.get("$schema").and_then(Value::as_str) != Some(MANIFEST_SCHEMA) {
        return Err(
            "plugin.json: unsupported Agent Plugins version (this build reads 1.1.0)".into(),
        );
    }
    let name = manifest
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if name.len() > 64
        || !edge(name.chars().next())
        || !edge(name.chars().last())
        || name.contains("--")
        || name.contains("..")
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.'))
    {
        return Err("plugin.json: name is missing or not a plugin name".into());
    }
    for key in [
        "version",
        "displayName",
        "description",
        "homepage",
        "repository",
        "license",
        "privacyPolicyUrl",
        "termsOfServiceUrl",
    ] {
        if manifest.get(key).is_some_and(|value| !value.is_string()) {
            return Err(format!("plugin.json: {key} must be a string"));
        }
    }
    if manifest.get("author").is_some_and(|author| {
        author.as_object().is_none_or(|author| {
            author.iter().any(|(key, value)| {
                !matches!(key.as_str(), "name" | "email" | "url") || !value.is_string()
            })
        })
    }) {
        return Err("plugin.json: author may hold only name, email and url strings".into());
    }
    if manifest.get("keywords").is_some_and(|words| {
        words
            .as_array()
            .is_none_or(|words| words.iter().any(|word| !word.is_string()))
    }) {
        return Err("plugin.json: keywords must be a list of strings".into());
    }
    if manifest.get("extensions").is_some_and(|v| !v.is_object()) {
        return Err("plugin.json: extensions must be an object".into());
    }
    Ok(())
}

/// A Lumen id: no `.`, and starting with a letter.
fn plugin_id(name: &str) -> String {
    let id = name.replace('.', "-");
    if id.starts_with(|c: char| c.is_ascii_lowercase()) {
        id
    } else {
        format!("p-{id}").chars().take(64).collect()
    }
}

fn one_line(text: &str, max: usize) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

/// Where the package and its data will live, for the placeholders.
struct Places {
    root: PathBuf,
    data: PathBuf,
}

impl Places {
    fn expand(&self, text: &str) -> String {
        text.replace("${PLUGIN_ROOT}", &self.root.to_string_lossy())
            .replace("${PLUGIN_DATA}", &self.data.to_string_lossy())
    }
}

/// Whether `relative` (`./…`) names something inside `root` once links are resolved.
fn inside(root: &Path, relative: &str) -> bool {
    let Some(rest) = relative.strip_prefix("./") else {
        return false;
    };
    if Path::new(rest)
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
        || rest.contains('\\')
    {
        return false;
    }
    match (
        lumen_common::paths::canonicalize(root),
        lumen_common::paths::canonicalize(root.join(rest)),
    ) {
        (Ok(root), Ok(path)) => path.starts_with(root),
        _ => false,
    }
}

fn servers(root: &Path, places: &Places, left_out: &mut Vec<String>) -> Vec<Value> {
    if !root.join("mcp.json").exists() {
        return Vec::new();
    }
    let config = read_json(&root.join("mcp.json")).ok().filter(|config| {
        config["$schema"] == MCP_SCHEMA && config.as_object().is_some_and(|c| c.len() == 2)
    });
    let Some(entries) = config.as_ref().and_then(|c| c["mcpServers"].as_object()) else {
        left_out.push("mcp.json (invalid)".to_owned());
        return Vec::new();
    };
    let mut out: Vec<Value> = Vec::new();
    for (name, entry) in entries {
        let id: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .take(64)
            .collect();
        match server(root, places, entry) {
            Ok(mut server)
                if out.len() < MAX_SERVERS
                    && !id.is_empty()
                    && !out.iter().any(|other| other["name"] == id.as_str()) =>
            {
                server["name"] = id.into();
                out.push(server);
            }
            Ok(_) => left_out.push(format!("server {name}: too many or duplicate name")),
            Err(why) => left_out.push(format!("server {name}: {why}")),
        }
    }
    out
}

fn server(root: &Path, places: &Places, entry: &Value) -> Result<Value, &'static str> {
    let entry = entry.as_object().ok_or("not an object")?;
    let only = |allowed: &[&str]| entry.keys().all(|key| allowed.contains(&key.as_str()));
    let strings = |key: &str| -> Result<Vec<(String, String)>, &'static str> {
        let Some(value) = entry.get(key) else {
            return Ok(Vec::new());
        };
        value
            .as_object()
            .ok_or("not an object of strings")?
            .iter()
            .map(|(k, v)| Some((k.clone(), places.expand(v.as_str()?))))
            .collect::<Option<_>>()
            .ok_or("not an object of strings")
    };
    match entry.get("type").and_then(Value::as_str) {
        Some("stdio") => {
            if !only(&["type", "command", "args", "env", "cwd", "extensions"]) {
                return Err("unknown field");
            }
            let command = entry
                .get("command")
                .and_then(Value::as_str)
                .filter(|command| !command.is_empty())
                .ok_or("no command")?;
            if command.contains(['/', '\\']) && !inside(root, command) {
                return Err("command leaves the package");
            }
            // Servers start in the workspace; only the default folder can be stood in for.
            if entry.contains_key("cwd") && entry["cwd"] != "${PLUGIN_ROOT}" && entry["cwd"] != "./"
            {
                return Err("its own working folder is not supported");
            }
            let args = match entry.get("args") {
                None => Vec::new(),
                Some(value) => value
                    .as_array()
                    .and_then(|args| {
                        args.iter()
                            .map(|arg| Some(places.expand(arg.as_str()?)))
                            .collect::<Option<Vec<_>>>()
                    })
                    .ok_or("args must be strings")?,
            };
            let mut env: Map<String, Value> = strings("env")?
                .into_iter()
                .map(|(k, v)| (k, v.into()))
                .collect();
            env.insert("PLUGIN_ROOT".into(), places.expand("${PLUGIN_ROOT}").into());
            env.insert("PLUGIN_DATA".into(), places.expand("${PLUGIN_DATA}").into());
            Ok(json!({"command": command, "args": args, "env": env}))
        }
        Some("streamable-http") => {
            if !only(&["type", "url", "headers", "extensions"]) {
                return Err("unknown field");
            }
            if entry.contains_key("headers") {
                return Err("fixed headers are not supported");
            }
            let url = entry.get("url").and_then(Value::as_str).ok_or("no url")?;
            let authority = url
                .split_once("://")
                .map(|(_, rest)| rest.split(['/', '?']).next().unwrap_or_default())
                .ok_or("not an absolute URL")?;
            let host = authority
                .rsplit_once(':')
                .filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()))
                .map_or(authority, |(host, _)| host);
            let loopback = matches!(host, "localhost" | "127.0.0.1");
            if authority.contains('@')
                || url.contains('#')
                || !(url.starts_with("https://") || url.starts_with("http://") && loopback)
            {
                return Err("the URL must be https, without user information or fragment");
            }
            Ok(json!({"url": url}))
        }
        Some("sse") => Err("the SSE transport is not supported"),
        _ => Err("unknown type"),
    }
}

/// Each `skills/<dir>/SKILL.md` with a name and a description.
fn skills(root: &Path, left_out: &mut Vec<String>) -> Vec<Value> {
    let Ok(entries) = fs::read_dir(root.join("skills")) else {
        return Vec::new();
    };
    let mut dirs: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    dirs.sort_unstable();
    let mut out: Vec<Value> = Vec::new();
    for dir in dirs {
        let path = format!("skills/{dir}/SKILL.md");
        if !inside(root, &format!("./{path}")) {
            continue;
        }
        // Agent Skills: lowercase letters, digits and hyphens, named like its folder.
        let valid_name = !dir.is_empty()
            && dir.len() <= 62
            && dir
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let meta = read_manifest_file(&root.join(&path), MAX_JSON_BYTES)
            .ok()
            .map(|(text, _)| split_frontmatter(&text).0);
        let field = |key: &str| {
            meta.as_deref()
                .and_then(|meta| frontmatter_value(meta, key))
                .filter(|value| !value.trim().is_empty())
        };
        match (field("name"), field("description")) {
            (Some(name), Some(description))
                if valid_name && name == dir && out.len() < MAX_SKILLS =>
            {
                out.push(json!({
                    "id": format!("s-{dir}").replace("--", "-"),
                    "title": name,
                    "description": one_line(&description, 256),
                    "path": path,
                }));
            }
            _ => left_out.push(format!("skill {dir}")),
        }
    }
    out
}
