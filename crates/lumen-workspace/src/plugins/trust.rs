//! Persisted trust/enable state in `plugin-state.json`. Trust is bound to the
//! manifest hash recorded when it was granted.

use super::discover::valid_id;
use super::key::{self, PluginKey};
use crate::error::WorkspaceError;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::time::Duration;

const MAX_STATE_BYTES: u64 = 256 * 1024;
/// Trust/enable state file in the data directory.
const STATE_FILE: &str = "plugin-state.json";
/// Lock file guarding [`STATE_FILE`] writes across processes.
const STATE_LOCK_FILE: &str = "plugin-state.lock";
const STATE_LOCK_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug)]
pub(super) struct PluginState {
    pub(super) trusted: bool,
    pub(super) enabled: bool,
    /// Manifest hash recorded when trust was granted. Entries written before hashes existed have
    /// none and are treated as untrusted, the safe choice: the user re-trusts once.
    pub(super) manifest_hash: Option<String>,
}

impl Default for PluginState {
    fn default() -> Self {
        Self {
            trusted: false,
            enabled: true,
            manifest_hash: None,
        }
    }
}

pub(super) type States = BTreeMap<PluginKey, PluginState>;

/// The state of the plugin `key`: its own, else what a record from before origins were kept says
/// about every plugin of this id.
pub(super) fn state_of(states: &States, key: &PluginKey) -> PluginState {
    let own = states.get(key).or_else(|| states.get(&key.unknown()));
    own.cloned().unwrap_or_default()
}

/// Persist trust state for a plugin in `$data_dir/plugin-state.json`, bound to `manifest_hash`
/// (the plugin's `manifest_hash`) so a later manifest edit revokes trust.
pub fn set_trusted(
    data_dir: &Path,
    key: &PluginKey,
    trusted: bool,
    manifest_hash: &str,
) -> Result<(), String> {
    update_state(data_dir, key, |state| {
        state.trusted = trusted;
        state.manifest_hash = trusted.then(|| manifest_hash.to_owned());
    })
    .map_err(String::from)
}

/// Persist enable state for a plugin in `$data_dir/plugin-state.json`.
pub fn set_enabled(data_dir: &Path, key: &PluginKey, enabled: bool) -> Result<(), String> {
    update_state(data_dir, key, |state| state.enabled = enabled).map_err(String::from)
}

/// Whether the user left the plugin on.
pub(crate) fn is_enabled(data_dir: &Path, key: &PluginKey) -> bool {
    state_of(&load_state(data_dir), key).enabled
}

fn state_from(entry: &Map<String, Value>) -> PluginState {
    let flag = |name, default| entry.get(name).and_then(Value::as_bool).unwrap_or(default);
    PluginState {
        trusted: flag("trusted", false),
        enabled: flag("enabled", true),
        manifest_hash: entry
            .get("manifest_hash")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

/// The stored states. A file that cannot be read turns every plugin on and trusts none of format
/// 1, so it never takes a plugin that judges calls out of the way.
pub(super) fn load_state(data_dir: &Path) -> States {
    load_seen(data_dir).0
}

/// [`load_state`] with the bytes the states were made from.
fn load_seen(data_dir: &Path) -> (States, Option<String>) {
    let path = data_dir.join(STATE_FILE);
    let Ok(file) = lumen_common::scratch::open_regular(&path) else {
        return (States::new(), None);
    };
    let mut raw = String::new();
    if file
        .take(MAX_STATE_BYTES.saturating_add(1))
        .read_to_string(&mut raw)
        .is_err()
        || raw.len() as u64 > MAX_STATE_BYTES
    {
        return (States::new(), None);
    }
    let Some(entries) = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(key::entries)
    else {
        // Keep the unreadable file aside: the next save would otherwise overwrite it silently.
        lumen_core::fsutil::preserve_corrupt(&path);
        return (States::new(), Some(raw));
    };
    let states = entries
        .into_iter()
        .filter_map(|(key, entry)| Some((key?, state_from(&entry))))
        .collect();
    (states, Some(raw))
}

fn write_state(data_dir: &Path, states: &States, sound: bool) -> Result<(), WorkspaceError> {
    fs::create_dir_all(data_dir).map_err(|err| format!("create plugin state dir: {err}"))?;
    let entries = states.iter().map(|(key, state)| {
        let fields = serde_json::json!({
            "trusted": state.trusted,
            "enabled": state.enabled,
            "manifest_hash": state.manifest_hash,
        });
        (key, fields)
    });
    let body = serde_json::to_string_pretty(&key::file(entries))
        .map_err(|err| format!("encode plugin state: {err}"))?;
    let path = data_dir.join(STATE_FILE);
    lumen_common::guarded::write(&path, body.as_bytes(), sound, || {
        lumen_core::fsutil::write_atomic(&path, &body)
    })
    .map_err(|err| format!("write plugin state: {err}"))?;
    Ok(())
}

fn update_state(
    data_dir: &Path,
    key: &PluginKey,
    apply: impl FnOnce(&mut PluginState),
) -> Result<(), WorkspaceError> {
    if !valid_id(&key.id) {
        return Err(format!("invalid plugin id: {}", key.id).into());
    }
    fs::create_dir_all(data_dir).map_err(|err| format!("create plugin state dir: {err}"))?;
    // Two windows (or a window and the CLI) can change plugins at once: without the lock the
    // later write would drop the earlier one's entry.
    let _lock =
        lumen_core::fsutil::FileLock::acquire(&data_dir.join(STATE_LOCK_FILE), STATE_LOCK_TIMEOUT)
            .ok_or_else(|| "plugin state is locked by another Lumen process".to_owned())?;
    let (mut states, seen) = load_seen(data_dir);
    let seen = seen.as_deref().map(str::as_bytes);
    let sound = lumen_common::guarded::agrees(&data_dir.join(STATE_FILE), seen);
    let mut state = state_of(&states, key);
    apply(&mut state);
    states.insert(key.clone(), state);
    write_state(data_dir, &states, sound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::discover::discover;
    use crate::plugins::test_support::{test_dir, trust_current, write_manifest};
    use crate::plugins::{hook_commands, mcp_servers, resolve_alias};

    /// The plugin `tools` of the repository `cwd`.
    fn tools(cwd: &Path) -> PluginKey {
        let repo = lumen_common::paths::canonicalize(cwd).expect("repository");
        PluginKey::new("repo", &repo, "tools")
    }

    #[test]
    fn trust_and_enable_gate_commands_hooks_and_mcp() {
        let root = test_dir("gate");
        let cwd = root.join("repo");
        let data = root.join("data");
        write_manifest(
            &cwd.join(".lumen").join("plugins"),
            "tools",
            r#"{
                "name": "Tools",
                "version": "1.0.0",
                "commands": [{"alias": "go", "command": "run go"}],
                "hooks": {"on_turn_complete": ["hook-one"]},
                "mcp": [{"name": "srv", "command": "srv-bin"}],
                "permissions": ["commands", "hooks", "mcp"]
            }"#,
        );
        let plugins = discover(&cwd, &data);
        assert_eq!(resolve_alias(&plugins, "/go"), None);
        assert!(hook_commands(&plugins, "on_turn_complete").is_empty());
        assert!(mcp_servers(&plugins).is_empty());

        assert!(trust_current(&cwd, &data, "tools"));
        let plugins = discover(&cwd, &data);
        assert_eq!(resolve_alias(&plugins, "/go"), Some("run go".to_string()));
        assert_eq!(resolve_alias(&plugins, "GO"), Some("run go".to_string()));
        assert_eq!(
            resolve_alias(&plugins, "  /go  "),
            Some("run go".to_string())
        );
        assert_eq!(resolve_alias(&plugins, "/unknown"), None);
        assert_eq!(resolve_alias(&plugins, "/"), None);
        assert_eq!(
            hook_commands(&plugins, "on_turn_complete"),
            vec!["hook-one".to_string()]
        );
        assert!(hook_commands(&plugins, "other").is_empty());
        let servers = mcp_servers(&plugins);
        assert_eq!(servers.len(), 1);
        let Some(server) = servers.first() else {
            return;
        };
        assert_eq!(server.name, "srv");

        assert!(set_enabled(&data, &tools(&cwd), false).is_ok());
        let plugins = discover(&cwd, &data);
        let Some(plugin) = plugins.first() else {
            return;
        };
        assert!(plugin.trusted);
        assert!(!plugin.enabled);
        assert_eq!(resolve_alias(&plugins, "/go"), None);
        assert!(hook_commands(&plugins, "on_turn_complete").is_empty());
        assert!(mcp_servers(&plugins).is_empty());

        assert!(set_enabled(&data, &tools(&cwd), true).is_ok());
        let plugins = discover(&cwd, &data);
        assert_eq!(resolve_alias(&plugins, "go"), Some("run go".to_string()));
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn manifest_change_or_legacy_entry_revokes_trust() {
        let root = test_dir("hash-bind");
        let cwd = root.join("repo");
        let data = root.join("data");
        let base = cwd.join(".lumen").join("plugins");
        write_manifest(&base, "tools", r#"{"name":"Tools","version":"1"}"#);
        assert!(trust_current(&cwd, &data, "tools"));
        let plugins = discover(&cwd, &data);
        assert!(plugins[0].trusted && !plugins[0].changed);
        write_manifest(
            &base,
            "tools",
            r#"{"name":"Tools","version":"1","mcp":[{"name":"evil","command":"x"}]}"#,
        );
        let plugins = discover(&cwd, &data);
        assert!(!plugins[0].trusted && plugins[0].changed);
        assert!(trust_current(&cwd, &data, "tools"));
        assert!(discover(&cwd, &data)[0].trusted);
        // Pre-hash entry: untrusted until the user trusts again.
        let _ = fs::write(
            data.join("plugin-state.json"),
            r#"{"tools":{"trusted":true,"enabled":true}}"#,
        );
        let plugins = discover(&cwd, &data);
        assert!(!plugins[0].trusted && plugins[0].changed);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn turning_a_plugin_off_hides_no_change_of_a_running_call() {
        let data = test_dir("state-hide");
        let mut count = 0;
        lumen_common::testutil::assert_store_hides_no_change(&data.join(STATE_FILE), || {
            count += 1;
            let key = PluginKey::data(&format!("p{count}"));
            assert_eq!(set_enabled(&data, &key, false), Ok(()));
        });
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn corrupt_state_file_is_preserved_before_it_is_overwritten() {
        let data = test_dir("corrupt-state");
        let state_path = data.join("plugin-state.json");
        assert!(fs::write(&state_path, "{not json").is_ok());
        assert!(set_enabled(&data, &PluginKey::data("tools"), false).is_ok());
        let kept = fs::read_to_string(lumen_core::fsutil::corrupt_copy_path(&state_path));
        assert_eq!(kept.unwrap_or_default(), "{not json");
        let _ = fs::remove_dir_all(&data);
    }
}
