//! Plugins outside the app's own runtime: a copy that is started for one job and ended after it.
//! The host API that needs the running app is refused there; storage, files and `net.fetch` work as
//! granted.

use super::host::{AppBridge, HostError, HostResult, NetClient, NoNet};
use super::runtime::PluginRuntime;
use crate::plugins::{Plugin, discover, hook_commands};
use serde_json::Value;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// How long a plugin that was told something may work on it before it is ended: the limit a
/// notification hook has.
const NOTICE_TIME: Duration = Duration::from_secs(3);

static NET: OnceLock<Arc<dyn NetClient>> = OnceLock::new();

/// Set the network client of these copies, once per process. Without it `net.fetch` fails.
pub fn install_net(net: Arc<dyn NetClient>) {
    let _ = NET.set(net);
}

#[derive(Debug)]
struct NoApp;

impl AppBridge for NoApp {
    fn call(&self, _plugin: &str, method: &str, _params: &Value) -> HostResult {
        Err(HostError::failed(format!(
            "{method} needs the app; this copy of the plugin runs without it"
        )))
    }
}

/// A runtime of its own for `plugins`; a plugin starts on first use.
pub(crate) fn runtime(
    data_dir: &Path,
    plugins: &[Plugin],
    workspace: Option<&Path>,
) -> PluginRuntime {
    let net = NET.get().map_or_else(|| Arc::new(NoNet) as _, Arc::clone);
    let runtime = PluginRuntime::new(data_dir, Arc::new(NoApp), net);
    runtime.register(plugins, workspace);
    runtime
}

/// Tell the plugins of the repository `repo` that its worktree `path` was made on `branch`.
/// Returns what went wrong.
pub fn worktree_created(data_dir: &Path, repo: &Path, path: &Path, branch: &str) -> Vec<String> {
    let event = crate::hooks::SETUP_EVENT;
    let payload = serde_json::json!({
        "event": event,
        "workspace": path.to_string_lossy(),
        "repository": repo.to_string_lossy(),
        "branch": branch,
    });
    announce(data_dir, repo, path, event, &payload)
}

/// Tell the active plugins of `workspace` about `event`, from a process that keeps no plugins
/// running. Commands of format-1 plugins run in `cwd`. Returns one line per command that failed.
#[must_use]
pub fn announce(
    data_dir: &Path,
    workspace: &Path,
    cwd: &Path,
    event: &str,
    payload: &Value,
) -> Vec<String> {
    let plugins = discover(workspace, data_dir);
    let commands = hook_commands(&plugins, event);
    let failures = crate::hooks::run_commands(cwd, event, &payload.to_string(), &commands)
        .iter()
        .filter(|outcome| !outcome.ok)
        .map(crate::hooks::HookOutcome::failure_line)
        .collect();
    let runtime = runtime(data_dir, &plugins, Some(workspace));
    runtime.fire_hook(event, payload);
    runtime.stop_within(NOTICE_TIME);
    failures
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::plugins::set_trusted;
    use crate::plugins::v2::consent;
    use lumen_common::testutil::TestDir;
    use serde_json::json;
    use std::fs;

    /// Answers every request and appends each `hook` line to `told` in its data folder.
    const SCRIPT: &str = r#"#!/bin/sh
mkdir -p "$LUMEN_PLUGIN_DATA"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"hook"'*) printf '%s\n' "$line" >> "$LUMEN_PLUGIN_DATA/told" ;;
    *'"method":"exit"'*) exit 0 ;;
    *) printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
  esac
done
"#;

    fn write(dir: &Path, name: &str, text: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        assert!(fs::create_dir_all(dir).is_ok());
        assert!(fs::write(dir.join(name), text).is_ok());
        assert!(fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o755)).is_ok());
    }

    #[test]
    fn a_process_without_plugins_running_still_tells_those_that_declared_the_event() {
        let root = TestDir::new("announce");
        let (repo, data, tree) = (root.join("repo"), root.join("data"), root.join("tree"));
        assert!(fs::create_dir_all(&tree).is_ok() && fs::create_dir_all(&repo).is_ok());
        let first = json!({
            "name": "First", "version": "1", "permissions": ["hooks"],
            "hooks": {"on_worktree_created": ["cat > told", "exit 3"]}
        });
        write(
            &data.join("plugins/first"),
            "lumen-plugin.json",
            &first.to_string(),
        );
        let second = json!({
            "manifestVersion": 2, "id": "second", "name": "Second", "version": "1.0.0",
            "execution": "command", "engines": {"lumen": ">=0.1.0"},
            "main": {"program": "./run.sh"},
            "contributes": {"hooks": [{"event": "on_worktree_created"}]}
        });
        let dir = data.join("plugins/second");
        write(&dir, "lumen-plugin.json", &second.to_string());
        write(&dir, "run.sh", SCRIPT);
        let payload = json!({"workspace": "w"});
        let tell = || announce(&data, &repo, &tree, "on_worktree_created", &payload);
        let told = || {
            let own = crate::plugins::v2::store::PluginStore::new(&data, "second");
            (
                fs::read_to_string(tree.join("told")).unwrap_or_default(),
                fs::read_to_string(own.dir().join("told")).unwrap_or_default(),
            )
        };
        assert!(tell().is_empty());
        assert_eq!(told(), Default::default(), "nothing runs before consent");
        for plugin in discover(&repo, &data) {
            let done = if plugin.v2.is_some() {
                consent::grant_plugin(&data, &plugin)
            } else {
                set_trusted(&data, &plugin.key(), true, &plugin.manifest_hash)
            };
            assert_eq!(done, Ok(()));
        }
        let failures = tell();
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].contains("exit 3"), "{failures:?}");
        let (first, second) = told();
        assert_eq!(first, payload.to_string());
        assert_eq!(second.lines().count(), 1, "{second}");
        assert!(
            second.contains("on_worktree_created") && second.contains(r#""workspace":"w""#),
            "{second}"
        );
    }
}
