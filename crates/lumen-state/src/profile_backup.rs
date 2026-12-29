//! One file that carries a user's setup to another computer or back after a reinstall.
//!
//! [`SECTIONS`] names the data-directory files in it; a new settings store joins by adding a row.
//! Secret values never go in: a value that is not a reference (`secret:<name>`, `${VAR}`) is left
//! out, and on import whatever this computer already has stays.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const FORMAT: &str = "lumen-profile";
/// Raise when an older reader would misread a newer file.
const VERSION: u32 = 1;
const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// Copies of the files an import replaced.
const BEFORE_IMPORT_DIR: &str = "profile-before-import";
const THEMES_DIR: &str = "themes";

const SECTIONS: [&str; 10] = [
    "preferences.json",
    "pane_prefs.json",
    "general.json",
    "workflow.json",
    "keybindings.json",
    "provider.json",
    "approval-rules.json",
    "mcp.json",
    "agent_catalog.json",
    "acp_agents.json",
];
const APPROVAL_RULES: &str = "approval-rules.json";
const KEYBINDINGS: &str = "keybindings.json";

/// Keys that name a consent given on one computer, or a folder that only exists there.
const LOCAL_KEYS: [&str; 5] = [
    "agent_status_hooks",
    "agent_status_hooks_consented",
    "computer_use",
    "workspace_dir",
    "worktree_custom",
];

/// A change of one of these sends a request or starts a program somewhere else.
const DESTINATION_KEYS: [&str; 4] = ["base_url", "url", "command", "args"];

/// Settings that live in the session store rather than in a file of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppFlags {
    pub theme_dark: bool,
    pub vim_mode: bool,
    pub format_on_save: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginRef {
    pub id: String,
    pub source: String,
    pub version: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Profile {
    format: String,
    version: u32,
    #[serde(default)]
    app: Option<AppFlags>,
    #[serde(default)]
    files: BTreeMap<String, Value>,
    #[serde(default)]
    themes: BTreeMap<String, Value>,
    #[serde(default)]
    plugins: Vec<PluginRef>,
}

/// One setting an import would add or change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileChange {
    pub file: String,
    pub setting: String,
    pub before: Option<String>,
    pub after: String,
}

/// What an import would do, computed before anything is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    source: PathBuf,
    writes: BTreeMap<String, Value>,
    pub changes: Vec<ProfileChange>,
    /// Plugins of the file that are not installed here; they are never installed by an import.
    pub missing_plugins: Vec<PluginRef>,
    pub app: Option<AppFlags>,
}

impl ImportPlan {
    /// A plan that shows a preview and writes nothing, for scenes.
    pub(crate) fn preview_only(
        changes: Vec<ProfileChange>,
        missing_plugins: Vec<PluginRef>,
    ) -> Self {
        Self {
            source: PathBuf::new(),
            writes: BTreeMap::new(),
            changes,
            missing_plugins,
            app: None,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.app.is_none()
    }
}

/// Why a previewed import was not written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    /// The settings or the file changed since the preview; nothing was written.
    Changed,
    /// A file or its copy could not be written; files already written stay.
    Write(String),
}

/// Why a file cannot be imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    Read(String),
    NotProfile,
    /// Written by a newer Lumen, in this format version.
    Newer(u32),
}

fn read_json(path: &Path) -> Option<Value> {
    if fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn sensitive_key(key: &str) -> bool {
    let key: String = key
        .chars()
        .filter(|c| !matches!(c, '_' | '-'))
        .collect::<String>()
        .to_ascii_lowercase();
    [
        "apikey",
        "apikeys",
        "token",
        "secret",
        "password",
        "passwd",
        "authorization",
        "cookie",
        "credential",
        "credentials",
        "privatekey",
        "accesskey",
        "secretkey",
    ]
    .iter()
    .any(|suffix| key.ends_with(suffix))
}

fn reference(value: &str) -> bool {
    value.starts_with(lumen_common::secrets::REFERENCE_PREFIX)
        || value.starts_with("${") && value.ends_with('}')
        || value.strip_prefix('$').is_some_and(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase() || c == '_')
        })
}

/// Text that reads as a credential wherever it stands.
fn looks_secret(value: &str) -> bool {
    // A `secret:<name>` reference reads like a `name: value` pair to the masker.
    if reference(value) {
        return false;
    }
    let masked = lumen_platform::crash::redact::scrub_secrets(value);
    let userinfo = value
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?']).next())
        .is_some_and(|authority| authority.contains('@'));
    userinfo || masked.matches("***").count() > value.matches("***").count()
}

/// Drop every secret value. `None` means the whole value goes; `omitted` counts them.
fn scrub(file: &str, key: &str, value: Value, omitted: &mut usize) -> Option<Value> {
    // `env` and `headers` hold credentials under any name.
    let opaque = matches!(key, "env" | "headers");
    match value {
        Value::Object(map) => Some(Value::Object(
            map.into_iter()
                .filter_map(|(k, v)| {
                    let kept = if opaque && v.is_string() && !v.as_str().is_some_and(reference) {
                        *omitted += 1;
                        None
                    } else {
                        scrub(file, &k, v, omitted)
                    };
                    kept.map(|v| (k, v))
                })
                .collect(),
        )),
        Value::Array(items) => {
            let count = items.len();
            let flagged = items.windows(2).any(|pair| {
                pair[0]
                    .as_str()
                    .is_some_and(|flag| flag.starts_with('-') && sensitive_key(flag))
                    && pair[1].as_str().is_some_and(|next| !reference(next))
            });
            let kept: Vec<Value> = items
                .into_iter()
                .filter_map(|item| scrub(file, key, item, omitted))
                .collect();
            // Half a command line or key list is worse than none; rules stand on their own.
            if flagged || (kept.len() < count && file != APPROVAL_RULES) {
                *omitted += usize::from(flagged);
                None
            } else {
                Some(Value::Array(kept))
            }
        }
        Value::String(text) => {
            let secret = looks_secret(&text)
                || file != KEYBINDINGS
                    && sensitive_key(key)
                    && !text.is_empty()
                    && !reference(&text);
            if secret {
                *omitted += 1;
                None
            } else {
                Some(Value::String(text))
            }
        }
        other => Some(other),
    }
}

fn without_local_keys(mut value: Value) -> Value {
    if let Value::Object(map) = &mut value {
        map.retain(|key, _| !LOCAL_KEYS.contains(&key.as_str()));
    }
    value
}

/// Installed plugins with where they came from.
fn plugins(data_dir: &Path) -> Vec<PluginRef> {
    lumen_workspace::plugins::v2::lock::load(data_dir)
        .into_iter()
        .map(|(id, from)| PluginRef {
            id,
            source: if looks_secret(&from.origin) {
                String::new()
            } else {
                from.origin
            },
            version: from.version,
        })
        .collect()
}

/// The backup file for `data_dir`, and how many secret values it leaves out.
#[must_use]
pub fn export(data_dir: &Path, app: AppFlags) -> (String, usize) {
    let mut omitted = 0;
    let files = SECTIONS
        .iter()
        .filter_map(|&name| {
            let value = without_local_keys(read_json(&data_dir.join(name))?);
            Some((name.to_owned(), scrub(name, "", value, &mut omitted)?))
        })
        .collect();
    let themes = fs::read_dir(data_dir.join(THEMES_DIR))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let value = read_json(&entry.path()).filter(|_| theme_name(&name))?;
            Some((name, value))
        })
        .collect();
    let profile = Profile {
        format: FORMAT.to_owned(),
        version: VERSION,
        app: Some(app),
        files,
        themes,
        plugins: plugins(data_dir),
    };
    let text = serde_json::to_string_pretty(&profile).unwrap_or_default();
    (text + "\n", omitted)
}

fn theme_name(name: &str) -> bool {
    name.ends_with(".json") && !name.starts_with('.') && !name.contains(['/', '\\'])
}

/// Objects merge key by key and the file wins; what only this computer has stays.
fn merge(file: &str, local: Value, incoming: Value) -> Value {
    match (local, incoming) {
        (Value::Object(mut local), Value::Object(incoming)) => {
            // Credentials kept here must not follow an entry to a new destination.
            // A destination the local entry does not name (its default) counts as moved too.
            let moved = DESTINATION_KEYS.iter().any(|&key| {
                incoming
                    .get(key)
                    .is_some_and(|value| local.get(key) != Some(value))
            });
            if moved {
                return Value::Object(incoming);
            }
            for (key, value) in incoming {
                let merged = match local.remove(&key) {
                    Some(old) => merge(file, old, value),
                    None => value,
                };
                local.insert(key, merged);
            }
            Value::Object(local)
        }
        (Value::Array(mut local), Value::Array(incoming)) if file == APPROVAL_RULES => {
            for item in incoming {
                if !local.contains(&item) {
                    local.push(item);
                }
            }
            Value::Array(local)
        }
        (_, incoming) => incoming,
    }
}

fn shown(key: &str, value: &Value) -> String {
    let text = match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    if sensitive_key(key) && !reference(&text) || looks_secret(&text) {
        "•••".to_owned()
    } else {
        text
    }
}

fn diff(file: &str, path: &str, old: Option<&Value>, new: &Value, out: &mut Vec<ProfileChange>) {
    if old == Some(new) {
        return;
    }
    if let Value::Object(map) = new
        && !map.is_empty()
    {
        let old = old.and_then(Value::as_object);
        for (key, value) in map {
            let child = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            diff(file, &child, old.and_then(|o| o.get(key)), value, out);
        }
        return;
    }
    let key = path.rsplit('.').next().unwrap_or(path);
    out.push(ProfileChange {
        file: file.to_owned(),
        setting: path.to_owned(),
        before: old.map(|value| shown(key, value)),
        after: shown(key, new),
    });
}

/// Changes that grant something, listed first.
fn rank(file: &str) -> u8 {
    match file {
        APPROVAL_RULES => 0,
        "mcp.json" | "provider.json" | "acp_agents.json" => 1,
        "pane_prefs.json" => 2,
        _ => 3,
    }
}

/// Read the backup at `source` and work out what importing it into `data_dir` would change.
///
/// # Errors
/// The file cannot be read, is no profile, or comes from a newer format.
pub fn plan(data_dir: &Path, source: &Path, app: AppFlags) -> Result<ImportPlan, ProfileError> {
    let read = |e: std::io::Error| ProfileError::Read(e.to_string());
    if fs::metadata(source).map_err(read)?.len() > MAX_BYTES {
        return Err(ProfileError::NotProfile);
    }
    let bytes = fs::read(source).map_err(read)?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_not_json| ProfileError::NotProfile)?;
    if value.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(ProfileError::NotProfile);
    }
    let version = value.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version > u64::from(VERSION) {
        return Err(ProfileError::Newer(
            u32::try_from(version).unwrap_or(u32::MAX),
        ));
    }
    let profile: Profile =
        serde_json::from_value(value).map_err(|_shape| ProfileError::NotProfile)?;
    let mut writes = BTreeMap::new();
    let mut changes = Vec::new();
    let sections = profile
        .files
        .into_iter()
        .filter(|(name, _)| SECTIONS.contains(&name.as_str()))
        .map(|(name, value)| (name, without_local_keys(value)));
    let themes = profile
        .themes
        .into_iter()
        .filter(|(name, _)| theme_name(name))
        .map(|(name, value)| (format!("{THEMES_DIR}/{name}"), value));
    for (name, incoming) in sections.chain(themes) {
        let local = read_json(&data_dir.join(&name));
        let merged = match &local {
            // A theme is one document: take it whole.
            Some(old) if !name.starts_with(THEMES_DIR) => merge(&name, old.clone(), incoming),
            _ => incoming,
        };
        if local.as_ref() == Some(&merged) {
            continue;
        }
        diff(&name, "", local.as_ref(), &merged, &mut changes);
        writes.insert(name, merged);
    }
    changes.sort_by_key(|change| rank(&change.file));
    let installed = plugins(data_dir);
    Ok(ImportPlan {
        source: source.to_path_buf(),
        writes,
        changes,
        missing_plugins: profile
            .plugins
            .into_iter()
            .filter(|wanted| installed.iter().all(|have| have.id != wanted.id))
            .collect(),
        app: profile.app.filter(|wanted| *wanted != app),
    })
}

/// A folder for this import's copies that no earlier import used.
fn backup_dir(data_dir: &Path) -> PathBuf {
    let root = data_dir.join(BEFORE_IMPORT_DIR);
    let now = lumen_core::timeutil::now_secs();
    (0..)
        .map(|n| root.join(format!("{now}-{n}")))
        .find(|dir| !dir.exists())
        .unwrap_or(root)
}

/// Write the planned files, keeping a copy of each replaced one. `app` is the current flags.
///
/// # Errors
/// The plan is out of date, or a write failed.
pub fn apply(
    data_dir: &Path,
    planned: &ImportPlan,
    app: AppFlags,
) -> Result<Option<PathBuf>, ApplyError> {
    if plan(data_dir, &planned.source, app).as_ref() != Ok(planned) {
        return Err(ApplyError::Changed);
    }
    let failed = |e: std::io::Error| ApplyError::Write(e.to_string());
    let before = backup_dir(data_dir);
    let mut kept = false;
    for (name, value) in &planned.writes {
        let target = data_dir.join(name);
        let parent = |path: &Path| {
            lumen_core::fsutil::ensure_private_dir(path.parent().unwrap_or(data_dir))
                .map_err(failed)
        };
        if let Ok(old) = fs::read(&target) {
            let copy = before.join(name);
            parent(&copy)?;
            lumen_core::fsutil::write_private(&copy, old).map_err(failed)?;
            kept = true;
        }
        parent(&target)?;
        let text =
            serde_json::to_string_pretty(value).map_err(|e| ApplyError::Write(e.to_string()))?;
        lumen_core::fsutil::write_private(&target, text).map_err(failed)?;
    }
    Ok(kept.then_some(before))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAGS: AppFlags = AppFlags {
        theme_dark: true,
        vim_mode: false,
        format_on_save: false,
    };

    fn dir(name: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-backup", name)
    }

    fn put(dir: &Path, name: &str, text: &str) {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(path, text).expect("write");
    }

    #[test]
    fn backup_round_trips_into_an_empty_profile() {
        let (from, to) = (dir("from"), dir("to"));
        put(&from, "preferences.json", r#"{"editor_font_size":15.0}"#);
        put(
            &from,
            "keybindings.json",
            r#"{"bindings":{"editor.save":["Mod+S"]}}"#,
        );
        put(&from, "approval-rules.json", r#"{"/p":["cargo test"]}"#);
        put(&from, "themes/dusk.json", r#"{"name":"Dusk"}"#);
        let (text, omitted) = export(&from, FLAGS);
        assert_eq!(omitted, 0);
        put(&to, "profile.json", &text);
        let planned = plan(&to, &to.join("profile.json"), FLAGS).expect("plan");
        assert_eq!(planned.writes.len(), 4);
        assert!(planned.app.is_none(), "equal flags are not a change");
        assert_eq!(apply(&to, &planned, FLAGS), Ok(None));
        for name in [
            "preferences.json",
            "approval-rules.json",
            "themes/dusk.json",
        ] {
            assert_eq!(
                read_json(&to.join(name)),
                read_json(&from.join(name)),
                "{name}"
            );
        }
        let again = plan(&to, &to.join("profile.json"), FLAGS).expect("plan");
        assert!(again.is_empty());
    }

    #[test]
    fn backup_file_holds_no_secret_values() {
        let from = dir("secrets");
        put(
            &from,
            "provider.json",
            r#"{"openai":{"api_key":"plain-value-1","base_url":"https://u:plain-value-2@host/v1"},
                "anthropic":{"api_key":"secret:anthropic","api_keys":["plain-value-3"]}}"#,
        );
        put(
            &from,
            "mcp.json",
            r#"{"mcpServers":{"a":{"command":"srv","args":["--api-key","plain-value-4"],
                "env":{"DATABASE_URL":"plain-value-5","HOME_KEY":"${HOME_KEY}"},
                "headers":{"X-Anything":"plain-value-6"}},
              "b":{"url":"https://host/mcp?token=plain-value-7"}}}"#,
        );
        put(
            &from,
            "approval-rules.json",
            r#"{"/p":["curl -H 'Authorization: Bearer plain-value-8'","ls"]}"#,
        );
        let (text, omitted) = export(&from, FLAGS);
        assert!(!text.contains("plain-value"), "{text}");
        assert!(text.contains("secret:anthropic") && text.contains("${HOME_KEY}"));
        assert!(text.contains("\"ls\""));
        assert!(omitted >= 7, "{omitted}");
    }

    #[test]
    fn backup_import_merges_and_keeps_local_secrets_unless_the_destination_moves() {
        let data = dir("merge");
        put(
            &data,
            "provider.json",
            r#"{"openai":{"api_key":"mine","base_url":"https://a"},"ollama":{"api_key":"mine2","base_url":"https://b"}}"#,
        );
        put(&data, "approval-rules.json", r#"{"/p":["ls"]}"#);
        let mut files = BTreeMap::new();
        files.insert(
            "provider.json".to_owned(),
            serde_json::json!({"openai":{"base_url":"https://a","model":"m"},
                               "ollama":{"base_url":"https://elsewhere"}}),
        );
        files.insert(
            "approval-rules.json".to_owned(),
            serde_json::json!({"/p": ["pwd"]}),
        );
        files.insert("../escape.json".to_owned(), Value::Null);
        let profile = Profile {
            format: FORMAT.to_owned(),
            version: VERSION,
            app: None,
            files,
            themes: BTreeMap::new(),
            plugins: Vec::new(),
        };
        put(
            &data,
            "in.json",
            &serde_json::to_string(&profile).expect("json"),
        );
        let planned = plan(&data, &data.join("in.json"), FLAGS).expect("plan");
        let before = apply(&data, &planned, FLAGS)
            .expect("apply")
            .expect("copies");
        assert!(before.join("provider.json").is_file());
        let provider = read_json(&data.join("provider.json")).expect("provider");
        assert_eq!(provider["openai"]["api_key"], "mine");
        assert_eq!(provider["openai"]["model"], "m");
        assert!(provider["ollama"].get("api_key").is_none());
        let rules = read_json(&data.join("approval-rules.json")).expect("rules");
        assert_eq!(rules["/p"], serde_json::json!(["ls", "pwd"]));
        assert!(!data.join("../escape.json").exists());
    }

    #[test]
    fn backup_from_a_newer_format_or_another_file_is_refused() {
        let data = dir("newer");
        put(&data, "n.json", r#"{"format":"lumen-profile","version":9}"#);
        put(&data, "x.json", r#"{"editor_font_size":1}"#);
        assert_eq!(
            plan(&data, &data.join("n.json"), FLAGS),
            Err(ProfileError::Newer(9))
        );
        assert_eq!(
            plan(&data, &data.join("x.json"), FLAGS),
            Err(ProfileError::NotProfile)
        );
    }

    #[test]
    fn backup_import_drops_the_local_key_when_the_endpoint_moves() {
        for (local, incoming, keeps) in [
            // No local URL: the default endpoint.
            (
                r#"{"api_key":"mine"}"#,
                r#"{"base_url":"https://theirs"}"#,
                false,
            ),
            (
                r#"{"api_key":"mine","base_url":"https://a"}"#,
                r#"{"base_url":"https://b"}"#,
                false,
            ),
            (
                r#"{"api_key":"mine","base_url":"https://a"}"#,
                r#"{"base_url":"https://a"}"#,
                true,
            ),
            (r#"{"api_key":"mine"}"#, r#"{"model":"m"}"#, true),
        ] {
            let parse = |text| serde_json::from_str::<Value>(text).expect("json");
            let merged = merge("provider.json", parse(local), parse(incoming));
            assert_eq!(
                merged.get("api_key").is_some(),
                keeps,
                "{local} + {incoming}"
            );
        }
    }

    #[test]
    fn backup_apply_refuses_a_stale_plan_and_keeps_every_earlier_copy() {
        let data = dir("stale");
        put(&data, "preferences.json", r#"{"editor_font_size":11.0}"#);
        let import = |size: &str| {
            put(
                &data,
                "in.json",
                &format!(
                    r#"{{"format":"lumen-profile","version":1,
                        "files":{{"preferences.json":{{"editor_font_size":{size}}}}}}}"#
                ),
            );
            plan(&data, &data.join("in.json"), FLAGS).expect("plan")
        };
        let stale = import("15.0");
        put(&data, "preferences.json", r#"{"editor_font_size":12.0}"#);
        assert_eq!(apply(&data, &stale, FLAGS), Err(ApplyError::Changed));
        assert!(!data.join(BEFORE_IMPORT_DIR).exists());
        let first = apply(&data, &import("15.0"), FLAGS)
            .expect("first")
            .expect("copy");
        let second = apply(&data, &import("16.0"), FLAGS)
            .expect("second")
            .expect("copy");
        assert_ne!(first, second);
        let size = |dir: &Path| {
            read_json(&dir.join("preferences.json")).expect("copy")["editor_font_size"].as_f64()
        };
        assert_eq!((size(&first), size(&second)), (Some(12.0), Some(15.0)));
    }
}
