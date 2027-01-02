//! Format-2 plugins in the app: palette, consent dialog, slash actions, status items, settings,
//! live panels and a real (shell script) plugin process.

// The tests using these run on Unix only.
#![cfg_attr(
    not(unix),
    allow(unused_imports, dead_code, reason = "not used on this platform")
)]

use lumen_workspace::hook_gate::take_unanswered_in;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::support::*;
use crate::*;
use serde_json::json;

fn write_plugin(state: &State, id: &str, manifest: &serde_json::Value) -> PathBuf {
    let dir = state.host.data_dir.join("plugins").join(id);
    assert!(fs::create_dir_all(&dir).is_ok());
    assert!(fs::write(dir.join("lumen-plugin.json"), manifest.to_string()).is_ok());
    dir
}

fn declarative(id: &str) -> serde_json::Value {
    json!({
        "manifestVersion": 2, "id": id, "name": "Helper", "version": "1.0.0", "execution": "declarative",
        "engines": {"lumen": ">=0.1.0"},
        "contributes": {
            "commands": [
                {"id": "help-me", "title": "Show help", "slash": "helpme", "action": {"slash": "/help"}},
                {"id": "hidden", "title": "Hidden", "palette": false, "action": {"slash": "/help"}},
                {"id": "open", "title": "Open panel", "action": {"panel": "home"}}
            ],
            "panels": [{"id": "home", "title": "Home", "tree": {"type": "stack", "children": [
                {"type": "heading", "text": "Hi", "level": 1},
                {"type": "button", "label": "Help", "command": "help-me"}
            ]}}],
            "statusBarItems": [{"id": "s", "text": "ok", "tone": "success", "command": "help-me"}]
        }
    })
}

fn palette_ids(state: &State) -> Vec<String> {
    state
        .filtered_palette_commands()
        .iter()
        .map(|command| command.id.to_owned())
        .collect()
}

#[test]
fn consent_dialog_gates_everything_a_plugin_adds() {
    let (mut state, dir) = fresh_state("plugin-consent");
    write_plugin(&state, "helper", &declarative("helper"));
    state.refresh_plugins();
    assert!(
        !palette_ids(&state)
            .iter()
            .any(|id| id.starts_with("plugin:")),
        "no consent, no palette entry"
    );
    assert!(state.plugin_status_items().is_empty());
    state.handle_command("/helpme");
    assert!(
        state.status.contains("Unknown command") || !state.status.contains("Commands:"),
        "{}",
        state.status
    );
    // Trusting opens the consent dialog; nothing is granted until Allow.
    state.toggle_plugin_trusted("helper");
    let confirm = state.app.overlay_dialogs.confirm.clone();
    let Some(confirm) = confirm else {
        panic!("no consent dialog")
    };
    assert!(matches!(&confirm.kind, ConfirmKind::PluginConsent { id } if id == "helper"));
    assert!(
        confirm.title.contains("Helper") && confirm.body.contains("Declarative"),
        "{confirm:?}"
    );
    assert!(!state.host.data_dir.join("plugin-consent.json").exists());
    state.confirm_accept();
    settle(&mut state);
    assert!(
        state.ext.plugins.iter().all(|plugin| plugin.trusted),
        "{}",
        state.status
    );
    assert!(palette_ids(&state).contains(&"plugin:helper:help-me".to_owned()));
    assert!(
        !palette_ids(&state).contains(&"plugin:helper:hidden".to_owned()),
        "palette: false hides an entry"
    );
    assert_eq!(state.plugin_status_items().len(), 1);
    // Withdrawing consent takes it all away again.
    state.toggle_plugin_trusted("helper");
    settle(&mut state);
    assert!(state.plugin_status_items().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn install_from_a_folder_through_the_slash_command() {
    let (mut state, dir) = fresh_state("plugin-install");
    let src = dir.join("src-plugin");
    assert!(fs::create_dir_all(&src).is_ok());
    assert!(
        fs::write(
            src.join("lumen-plugin.json"),
            declarative("from-folder").to_string()
        )
        .is_ok()
    );
    state.handle_command(&format!("/plugins install {}", src.display()));
    settle(&mut state);
    assert!(
        state
            .host
            .data_dir
            .join("plugins")
            .join("from-folder")
            .is_dir(),
        "{}",
        state.status
    );
    assert!(
        state
            .ext
            .plugins
            .iter()
            .any(|plugin| plugin.id == "from-folder" && !plugin.trusted)
    );
    assert!(state.plugin_is_installed("from-folder"));
    state.handle_command("/plugins install ext::sh -c id");
    assert!(
        state.status.contains("not a git URL") || state.status.contains("usable"),
        "{}",
        state.status
    );
    state.handle_command("/plugins uninstall from-folder");
    settle(&mut state);
    assert!(
        !state
            .host
            .data_dir
            .join("plugins")
            .join("from-folder")
            .exists()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_command_plugin_runs_as_a_real_process() {
    if cfg!(target_os = "linux")
        && lumen_workspace::plugins::v2::sandbox::detect().mechanism
            != lumen_workspace::plugins::v2::sandbox::Mechanism::None
    {
        return;
    }
    let (mut state, dir) = fresh_state("plugin-process");
    // A plugin that is a shell script speaking just enough JSON-RPC: it answers every request with
    // the id it was given, and echoes `commands/run` as `{"ran": true}`.
    let script = "#!/bin/sh\nwhile IFS= read -r line; do\n  id=$(printf '%s' \"$line\" | sed -n 's/.*\"id\":\\([0-9][0-9]*\\).*/\\1/p')\n  case \"$line\" in\n    *'\"method\":\"initialize\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{}}\\n' \"$id\" ;;\n    *'\"method\":\"commands/run\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{\"ran\":true}}\\n' \"$id\" ;;\n    *'\"method\":\"shutdown\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":null}\\n' \"$id\" ;;\n    *'\"method\":\"exit\"'*) exit 0 ;;\n  esac\ndone\n";
    let manifest = json!({
        "manifestVersion": 2, "id": "scripted", "name": "Scripted", "version": "1.0.0", "execution": "command",
        "engines": {"lumen": ">=0.1.0"}, "main": {"program": "./run.sh"},
        "contributes": {"commands": [{"id": "go", "title": "Go"}]}
    });
    let plugin_dir = write_plugin(&state, "scripted", &manifest);
    assert!(fs::write(plugin_dir.join("run.sh"), script).is_ok());
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert!(
            fs::set_permissions(plugin_dir.join("run.sh"), fs::Permissions::from_mode(0o755))
                .is_ok()
        );
    }
    state.refresh_plugins();
    state.toggle_plugin_trusted("scripted");
    let confirm = state.app.overlay_dialogs.confirm.clone().expect("dialog");
    assert!(
        confirm
            .warning
            .as_deref()
            .is_some_and(|w| w.contains("runs a program")),
        "{confirm:?}"
    );
    state.confirm_accept();
    settle(&mut state);
    assert!(state.ext.plugins.iter().all(|plugin| plugin.trusted));
    state.plugin_host_tick();
    let mut done = false;
    for _ in 0..100 {
        state.plugin_host_tick();
        let status = state.plugin_runtime_status("scripted");
        if status.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    state.run_plugin_command("scripted", "go", serde_json::Value::Null);
    for _ in 0..100 {
        state.plugin_host_tick();
        if state.status.contains("scripted go: done") {
            done = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(done, "{}", state.status);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn every_capability_profile_and_point_has_english_and_korean_text() {
    use lumen_workspace::plugins::v2::caps::ALL_KINDS;
    use lumen_workspace::plugins::v2::profile::{ALL_PROFILES, POINT_PROFILES};
    let mut ids: Vec<String> = Vec::new();
    for kind in ALL_KINDS {
        let key = kind.name().replace(':', "_");
        ids.push(format!("plugins.cap.{key}.title"));
        ids.push(format!("plugins.cap.{key}.desc"));
    }
    ids.extend(ALL_PROFILES.map(|profile| format!("plugins.profile.{}", profile.name())));
    ids.extend(
        POINT_PROFILES
            .iter()
            .map(|(point, _)| format!("plugins.point.{}", point.to_lowercase())),
    );
    for id in ids {
        let message = lumen_i18n::lookup(&id);
        assert!(
            message.is_some_and(|m| !m.source.is_empty() && !m.template(Language::Ko).is_empty()),
            "{id} is missing from the catalog"
        );
    }
}

#[test]
fn catalog_text_matches_the_engine_copy() {
    // The engine keeps English copy for the CLI; the catalog must say the same thing in English.
    use lumen_workspace::plugins::v2::caps::ALL_KINDS;
    for kind in ALL_KINDS {
        let id = format!("plugins.cap.{}.desc", kind.name().replace(':', "_"));
        assert_eq!(
            lumen_i18n::lookup(&id).map(|m| m.source),
            Some(kind.description()),
            "{id}"
        );
        let id = format!("plugins.cap.{}.title", kind.name().replace(':', "_"));
        assert_eq!(
            lumen_i18n::lookup(&id).map(|m| m.source),
            Some(kind.title()),
            "{id}"
        );
    }
}

/// Answers every request and appends each `hook` line to `heard` in its data folder.
#[cfg(unix)]
const HOOKS_TO_FILE: &str = r#"#!/bin/sh
mkdir -p "$LUMEN_PLUGIN_DATA"
while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
case "$line" in
*'"method":"hook"'*) printf '%s\n' "$line" >> "$LUMEN_PLUGIN_DATA/heard" ;;
*'"method":"exit"'*) exit 0 ;;
*) printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
esac
done
"#;

#[cfg(unix)]
#[test]
fn a_new_worktree_is_told_to_the_plugins_that_declared_it() {
    let (mut state, dir) = fresh_state("plugin-worktree");
    let repo = dir.join("repo");
    assert!(fs::create_dir_all(&repo).is_ok());
    assert!(fs::write(repo.join("a.txt"), "a").is_ok());
    lumen_common::testutil::init_repo(&repo);
    lumen_common::testutil::git(&repo, &["add", "-A"]);
    lumen_common::testutil::git(&repo, &["commit", "-q", "-m", "init"]);
    let told = dir.join("told");
    let manifest = json!({
        "name": "Told", "version": "1", "permissions": ["hooks"],
        "hooks": {"on_worktree_created": [format!("cat > '{}'", told.display())]}
    });
    write_plugin(&state, "told", &manifest);
    // A plugin with a process of its own hears about it through the app's runtime.
    let manifest = json!({
        "manifestVersion": 2, "id": "process", "name": "Process", "version": "1.0.0",
        "execution": "command", "engines": {"lumen": ">=0.1.0"}, "main": {"program": "./run.sh"},
        "contributes": {"hooks": [{"event": "on_worktree_created"}]}
    });
    let program = write_plugin(&state, "process", &manifest).join("run.sh");
    assert!(fs::write(&program, HOOKS_TO_FILE).is_ok());
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert!(fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).is_ok());
    }
    let store =
        lumen_workspace::plugins::v2::store::PluginStore::new(&state.host.data_dir, "process");
    let heard = store.dir().join("heard");
    // The sandbox lets a plugin write into its data folder, not make it.
    assert!(fs::create_dir_all(store.dir()).is_ok());
    state.set_workspace(&repo);
    state.refresh_plugins();
    state.toggle_plugin_trusted("told");
    settle(&mut state);
    state.toggle_plugin_trusted("process");
    state.confirm_accept();
    settle(&mut state);
    wait_for(&mut state, |state| {
        state.plugin_runtime_status("process").is_some()
    });
    assert!(
        state.ext.plugins.iter().all(|plugin| plugin.trusted),
        "{}",
        state.status
    );
    state.handle_command("/worktree new login login");
    settle(&mut state);
    wait_for(&mut state, |_| {
        fs::read_to_string(&told).is_ok_and(|text| text.ends_with('}'))
    });
    let text = fs::read_to_string(&told).unwrap_or_default();
    let payload: serde_json::Value = serde_json::from_str(&text).expect("payload");
    assert_eq!(payload["event"], "on_worktree_created");
    assert_eq!(payload["branch"], "login");
    let made = PathBuf::from(payload["workspace"].as_str().unwrap_or_default());
    assert!(made.join("a.txt").is_file(), "{text}");
    let lines = |heard: &Path| {
        let text = fs::read_to_string(heard).unwrap_or_default();
        text.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    wait_for(&mut state, |_| lines(&heard).len() == 1);
    assert!(lines(&heard)[0].contains(r#""branch":"login""#));
    // The worktree of an automation run is told in the same way.
    let added = lumen_workspace::automations::add_with_options(
        &mut state.automation.automations,
        "Fresh",
        "@daily",
        &repo.to_string_lossy(),
        "ship it",
        "",
        true,
    );
    // Whether an agent can start here does not matter: the worktree was made.
    let _ = state.run_automation(&added.expect("automation").id);
    wait_for(&mut state, |_| lines(&heard).len() == 2);
    assert!(
        lines(&heard)[1].contains(r#""branch":"automation/fresh"#),
        "{:?}",
        lines(&heard)
    );
}

#[cfg(unix)]
#[test]
fn the_consent_dialog_says_that_a_plugin_can_stop_tool_calls() {
    let (mut state, _dir) = fresh_state("plugin-judge");
    let mut manifest = json!({
        "manifestVersion": 2, "id": "judge", "name": "Judge", "version": "1.0.0",
        "execution": "command", "engines": {"lumen": ">=0.1.0"}, "main": {"program": "./gone"},
        "contributes": {"hooks": [{"event": "on_turn_complete"}]}
    });
    write_plugin(&state, "judge", &manifest);
    let allow = |state: &mut State| {
        state.refresh_plugins();
        state.handle_command("/plugins trust judge");
        let body = state
            .app
            .overlay_dialogs
            .confirm
            .as_ref()
            .map(|confirm| confirm.body.clone())
            .unwrap_or_default();
        state.confirm_accept();
        settle(state);
        body
    };
    let judged = |state: &State| {
        let set =
            lumen_workspace::tool_pipeline::GateSet::load(&state.host.data_dir, &state.ws.cwd, &[]);
        let pipeline =
            lumen_workspace::tool_pipeline::Pipeline::new(Arc::new(set), "lumen", Arc::default());
        pipeline.admit(&lumen_workspace::tool_pipeline::ToolCall {
            agent: "lumen",
            subagent: false,
            name: "run_command",
            args: &json!({"command": "ls"}),
            paths: &[],
            root: &state.ws.cwd,
        })
    };
    use lumen_workspace::hook_gate::Verdict;
    assert!(!allow(&mut state).contains("Stop tool calls"));
    // An update that starts to judge calls asks again, in plain words.
    manifest["contributes"]["hooks"] = json!([{"event": "on_pre_tool_use", "onError": "deny"}]);
    write_plugin(&state, "judge", &manifest);
    state.refresh_plugins();
    assert!(state.ext.plugins[0].changed);
    let body = allow(&mut state);
    assert!(
        body.contains("! Stop tool calls: Sees every tool call")
            && body.contains("Without an answer from it, the call is refused.")
            && !body.contains("Permissions: none"),
        "{body}"
    );
    let detail = state.plugin_detail("judge").expect("detail");
    assert!(
        detail
            .capabilities
            .iter()
            .any(|row| row.title == "Stop tool calls" && row.granted)
    );
    assert!(matches!(judged(&state), Verdict::Deny(_)));
    // With `pass` the call goes on when the plugin answers something else, and the status line
    // says so.
    let (program, script, text) = if cfg!(windows) {
        let text = "import json, sys\nfor line in sys.stdin:\n    asked = json.loads(line)\n    \
                    if 'id' in asked:\n        print(json.dumps({'jsonrpc': '2.0', 'id': \
                    asked['id'], 'result': {}}), flush=True)\n";
        ("python", "judge.py", text)
    } else {
        let text = r#"while read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
[ -z "$id" ] || printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
done
"#;
        ("sh", "judge.sh", text)
    };
    manifest["main"] = json!({"program": program, "args": [script]});
    let dir = write_plugin(&state, "judge", &manifest);
    assert!(fs::write(dir.join(script), text).is_ok());
    manifest["contributes"]["hooks"] = json!([{"event": "on_pre_tool_use"}]);
    write_plugin(&state, "judge", &manifest);
    assert!(!allow(&mut state).contains("the call is refused"));
    assert_eq!(judged(&state), Verdict::Allow);
    state.tick();
    assert!(
        state.status.contains("Plugin judge gave no answer"),
        "{}",
        state.status
    );
    // The inbox names it once, however many calls go on and also after it was read.
    let entries = |state: &State| {
        let named = |entry: &&InboxEntry| entry.title.contains("Plugin judge");
        state.attention.inbox.iter().filter(named).count()
    };
    assert_eq!(entries(&state), 1);
    let body = &state.attention.inbox[0].body;
    assert!(body.contains("neither"), "{body}");
    state.mark_all_inbox_read();
    assert_eq!(judged(&state), Verdict::Allow);
    state.tick();
    assert_eq!(entries(&state), 1);
    // What another process passed over is found in the data folder.
    let left = r#"{"plugin":"other","cause":"late","reason":"took\u001b[2J too long"}"#;
    assert!(fs::write(state.host.data_dir.join("plugin-notices.jsonl"), left).is_ok());
    assert!(state.poll_left_gate_notices());
    let entry = &state.attention.inbox[0];
    assert!(entry.title.contains("Plugin other") && entry.body.ends_with("took [2J too long"));
    // A weaker sandbox is another matter than a call that was not judged.
    let left = r#"{"plugin":"other","cause":"weaker_sandbox","reason":"not limited"}"#;
    assert!(fs::write(state.host.data_dir.join("plugin-notices.jsonl"), left).is_ok());
    assert!(state.poll_left_gate_notices());
    let entry = &state.attention.inbox[0];
    assert!(entry.title.contains("weaker sandbox") && entry.body.ends_with("not limited"));
    // A record nobody can read refuses calls and says so.
    let record = ["plugin-consent.json", "plugin-consent.backup.json"]
        .map(|name| state.host.data_dir.join(name));
    let kept = record
        .each_ref()
        .map(|path| fs::read(path).expect("record"));
    assert!(record.iter().all(|path| fs::write(path, "{").is_ok()));
    assert!(matches!(judged(&state), Verdict::Deny(_)));
    state.tick();
    assert!(state.attention.inbox[0].title.contains("damaged"));
    for (path, bytes) in record.iter().zip(kept) {
        assert!(fs::write(path, bytes).is_ok());
    }
    // Withdrawing the consent by command ends its say.
    state.handle_command("/plugins untrust judge");
    settle(&mut state);
    assert!(!state.ext.plugins[0].trusted);
    assert_eq!(judged(&state), Verdict::Allow);
    assert_eq!(take_unanswered_in(&state.host.data_dir), []);
}
