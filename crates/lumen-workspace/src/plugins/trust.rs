//! Persisted trust/enable state in `plugin-state.json`. Trust is bound to the
//! manifest hash recorded when it was granted.

use super::discover::valid_id;
use crate::error::WorkspaceError;
use serde_json::Value;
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

/// Persist trust state for a plugin id in `$data_dir/plugin-state.json`, bound to `manifest_hash`
/// (the plugin's `manifest_hash`) so a later manifest edit revokes trust.
pub fn set_trusted(
    data_dir: &Path,
    id: &str,
    trusted: bool,
    manifest_hash: &str,
) -> Result<(), String> {
    update_state(data_dir, id, |state| {
        state.trusted = trusted;
        state.manifest_hash = trusted.then(|| manifest_hash.to_owned());
    })
    .map_err(String::from)
}

/// Persist enable state for a plugin id in `$data_dir/plugin-state.json`.
pub fn set_enabled(data_dir: &Path, id: &str, enabled: bool) -> Result<(), String> {
    update_state(data_dir, id, |state| state.enabled = enabled).map_err(String::from)
}

pub(super) fn load_state(data_dir: &Path) -> BTreeMap<String, PluginState> {
    let mut states = BTreeMap::new();
    let path = data_dir.join(STATE_FILE);
    let Ok(file) = fs::File::open(&path) else {
        return states;
    };
    let mut raw = String::new();
    if file
        .take(MAX_STATE_BYTES.saturating_add(1))
        .read_to_string(&mut raw)
        .is_err()
        || raw.len() as u64 > MAX_STATE_BYTES
    {
        return states;
    }
    let Some(object) = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|value| value.as_object().cloned())
    else {
        // Keep the unreadable file aside: the next save would otherwise overwrite it silently.
        lumen_core::fsutil::preserve_corrupt(&path);
        return states;
    };
    for (id, entry) in object {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let trusted = entry
            .get("trusted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let enabled = entry
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let manifest_hash = entry
            .get("manifest_hash")
            .and_then(Value::as_str)
            .map(str::to_owned);
        states.insert(
            id,
            PluginState {
                trusted,
                enabled,
                manifest_hash,
            },
        );
    }
    states
}

fn write_state(
    data_dir: &Path,
    states: &BTreeMap<String, PluginState>,
) -> Result<(), WorkspaceError> {
    fs::create_dir_all(data_dir).map_err(|err| format!("create plugin state dir: {err}"))?;
    let mut object = serde_json::Map::new();
    for (id, state) in states {
        object.insert(
            id.clone(),
            serde_json::json!({
                "trusted": state.trusted,
                "enabled": state.enabled,
                "manifest_hash": state.manifest_hash,
            }),
        );
    }
    let body = serde_json::to_string_pretty(&Value::Object(object))
        .map_err(|err| format!("encode plugin state: {err}"))?;
    Ok(
        lumen_core::fsutil::write_atomic(&data_dir.join(STATE_FILE), body)
            .map_err(|err| format!("write plugin state: {err}"))?,
    )
}

fn update_state(
    data_dir: &Path,
    id: &str,
    apply: impl FnOnce(&mut PluginState),
) -> Result<(), WorkspaceError> {
    if !valid_id(id) {
        return Err(format!("invalid plugin id: {id}").into());
    }
    fs::create_dir_all(data_dir).map_err(|err| format!("create plugin state dir: {err}"))?;
    // Two windows (or a window and the CLI) can change plugins at once: without the lock the
    // later write would drop the earlier one's entry.
    let _lock =
        lumen_core::fsutil::FileLock::acquire(&data_dir.join(STATE_LOCK_FILE), STATE_LOCK_TIMEOUT)
            .ok_or_else(|| "plugin state is locked by another Lumen process".to_owned())?;
    let mut states = load_state(data_dir);
    let entry = states.entry(id.to_string()).or_default();
    apply(entry);
    write_state(data_dir, &states)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::discover::discover;
    use crate::plugins::test_support::{plugin_at, test_dir, trust_current, write_manifest};
    use crate::plugins::{hook_commands, mcp_servers, resolve_alias};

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

        assert!(set_enabled(&data, "tools", false).is_ok());
        let plugins = discover(&cwd, &data);
        let Some(plugin) = plugins.first() else {
            return;
        };
        assert!(plugin.trusted);
        assert!(!plugin.enabled);
        assert_eq!(resolve_alias(&plugins, "/go"), None);
        assert!(hook_commands(&plugins, "on_turn_complete").is_empty());
        assert!(mcp_servers(&plugins).is_empty());

        assert!(set_enabled(&data, "tools", true).is_ok());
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
    fn state_persists_and_preserves_other_fields() {
        let root = test_dir("persist");
        let data = root.join("data");
        write_manifest(
            &data.join("plugins"),
            "one",
            r#"{"name":"One","version":"1"}"#,
        );
        write_manifest(
            &data.join("plugins"),
            "two",
            r#"{"name":"Two","version":"1"}"#,
        );
        let cwd = root.join("repo");
        assert!(trust_current(&cwd, &data, "one"));
        assert!(set_enabled(&data, "one", false).is_ok());
        assert!(trust_current(&cwd, &data, "two"));
        let state_path = data.join("plugin-state.json");
        assert!(state_path.is_file());
        let plugins = discover(&cwd, &data);
        let Some(one) = plugin_at(&plugins, "one") else {
            return;
        };
        assert!(one.trusted);
        assert!(!one.enabled);
        let Some(two) = plugin_at(&plugins, "two") else {
            return;
        };
        assert!(two.trusted);
        assert!(two.enabled);
        assert!(set_enabled(&data, "one", true).is_ok());
        let plugins = discover(&cwd, &data);
        let Some(one) = plugin_at(&plugins, "one") else {
            return;
        };
        assert!(one.trusted);
        assert!(one.enabled);
        assert!(set_trusted(&data, "bad/id", true, "x").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn concurrent_updates_do_not_lose_entries() {
        let data = test_dir("concurrent-state");
        // Scoped threads borrow `data`; a panicking writer fails the scope.
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..12)
                .map(|index| {
                    let data = &data;
                    scope.spawn(move || set_enabled(data, &format!("plugin-{index}"), false))
                })
                .collect();
            for worker in workers {
                assert!(matches!(worker.join(), Ok(Ok(()))));
            }
        });
        let states = load_state(&data);
        assert_eq!(states.len(), 12, "every writer's entry survives");
        assert!(states.values().all(|state| !state.enabled));
        assert!(
            !data.join("plugin-state.lock").exists(),
            "lock file is released"
        );
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn corrupt_state_file_is_preserved_before_it_is_overwritten() {
        let data = test_dir("corrupt-state");
        let state_path = data.join("plugin-state.json");
        assert!(fs::write(&state_path, "{not json").is_ok());
        assert!(set_enabled(&data, "tools", false).is_ok());
        let kept = fs::read_to_string(lumen_core::fsutil::corrupt_copy_path(&state_path));
        assert_eq!(kept.unwrap_or_default(), "{not json");
        let _ = fs::remove_dir_all(&data);
    }
}
