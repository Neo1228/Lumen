//! Format-2 plugins in the app: palette, consent dialog, slash actions, status items, settings,
//! live panels and a real (shell script) plugin process.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use super::support::*;
use crate::*;
use serde_json::json;

fn write_plugin(state: &State, id: &str, manifest: &serde_json::Value) -> PathBuf {
    let dir = state.data_dir.join("plugins").join(id);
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
    let confirm = state.overlay_dialogs.confirm.clone();
    let Some(confirm) = confirm else {
        panic!("no consent dialog")
    };
    assert!(matches!(&confirm.kind, ConfirmKind::PluginConsent { id } if id == "helper"));
    assert!(
        confirm.title.contains("Helper") && confirm.body.contains("Declarative"),
        "{confirm:?}"
    );
    assert!(!state.data_dir.join("plugin-consent.json").exists());
    state.confirm_accept();
    settle(&mut state);
    assert!(
        state.plugins.iter().all(|plugin| plugin.trusted),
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
fn plugin_commands_run_slash_actions_and_open_panels() {
    let (mut state, dir) = fresh_state("plugin-run");
    write_plugin(&state, "helper", &declarative("helper"));
    state.refresh_plugins();
    state.handle_command("/plugins trust helper");
    state.confirm_accept();
    settle(&mut state);
    state.new_session();
    state.execute_palette_command("plugin:helper:help-me");
    let last = state
        .active_session()
        .and_then(|s| s.messages.last())
        .map(|m| m.text.clone())
        .unwrap_or_default();
    assert!(last.starts_with("Commands:"), "{last}");
    state.handle_command("/helpme");
    assert!(
        state
            .active_session()
            .and_then(|s| s.messages.last())
            .is_some_and(|m| m.text.starts_with("Commands:"))
    );
    state.execute_palette_command("plugin:helper:open");
    assert_eq!(state.inspector_tab(), InspectorTab::Plugins);
    let view = state.plugin_dock_view();
    assert!(
        view.as_ref()
            .is_some_and(|v| v.title == "Home" && v.tree.is_some()),
        "{view:?}"
    );
    let surface = view.map(|v| v.surface).expect("dock surface");
    state.plugin_ui_press_on(&surface, "help-me", serde_json::Value::Null);
    // A page still opens over the main card.
    state.open_plugin_surface("helper", true, "nope");
    assert_ne!(state.page(), Some(PageKind::Plugin));
    // Unknown plugin or command ids are refused, not run.
    state.execute_palette_command("plugin:ghost:help-me");
    assert!(state.status.contains("not available"), "{}", state.status);
    state.execute_palette_command("plugin:helper:nope");
    assert!(state.status.contains("no command"), "{}", state.status);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn plugin_settings_validate_and_cycle() {
    let (mut state, dir) = fresh_state("plugin-settings");
    let manifest = json!({
        "manifestVersion": 2, "id": "setter", "name": "Setter", "version": "1.0.0", "execution": "declarative",
        "engines": {"lumen": ">=0.1.0", "hostApi": "1.0"}, "capabilities": ["settings:own"],
        "contributes": {"settings": [
            {"key": "mode", "title": "Mode", "type": "string", "enum": ["a", "b", "c"], "default": "a"},
            {"key": "loud", "title": "Loud", "type": "boolean"},
            {"key": "count", "title": "Count", "type": "integer", "minimum": 1, "maximum": 5, "default": 2}
        ]}
    });
    write_plugin(&state, "setter", &manifest);
    state.refresh_plugins();
    let values = |state: &State| {
        state
            .plugin_settings("setter")
            .into_iter()
            .map(|(s, v)| (s.key, v))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        values(&state),
        vec![
            ("mode".into(), Some(json!("a"))),
            ("loud".into(), None),
            ("count".into(), Some(json!(2)))
        ]
    );
    state.cycle_plugin_setting("setter", "mode");
    state.cycle_plugin_setting("setter", "loud");
    state.set_plugin_setting("setter", "count", json!(9));
    assert!(state.status.contains("does not fit"), "{}", state.status);
    state.begin_plugin_setting_edit("setter", "count");
    state.settings_set_text(SettingsField::PluginValue, "4");
    state.plugin_commit_edit();
    assert_eq!(
        values(&state),
        vec![
            ("mode".into(), Some(json!("b"))),
            ("loud".into(), Some(json!(true))),
            ("count".into(), Some(json!(4)))
        ]
    );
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
        state.data_dir.join("plugins").join("from-folder").is_dir(),
        "{}",
        state.status
    );
    assert!(
        state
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
    assert!(!state.data_dir.join("plugins").join("from-folder").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn plugin_themes_are_mirrored_into_the_theme_folder_and_removed_with_the_plugin() {
    let (mut state, dir) = fresh_state("plugin-themes");
    let manifest = json!({
        "manifestVersion": 2, "id": "dusk-pack", "name": "Dusk", "version": "1.0.0", "execution": "data",
        "engines": {"lumen": ">=0.1.0"}, "contributes": {"themes": [{"id": "dusk", "title": "Dusk", "path": "dusk.json"}]}
    });
    let plugin_dir = write_plugin(&state, "dusk-pack", &manifest);
    assert!(
        fs::write(
            plugin_dir.join("dusk.json"),
            r##"{"name": "Dusk", "dark": true, "colors": {"background": "#101018"}}"##
        )
        .is_ok()
    );
    state.refresh_plugins();
    plugin_host::sync_theme_files_for_tests(&state.data_dir, &state.plugins);
    let mirrored = state
        .data_dir
        .join("themes")
        .join("plugin-dusk-pack-dusk.json");
    assert!(mirrored.is_file());
    assert!(fs::remove_dir_all(&plugin_dir).is_ok());
    state.refresh_plugins();
    plugin_host::sync_theme_files_for_tests(&state.data_dir, &state.plugins);
    assert!(!mirrored.exists(), "the mirror goes with the plugin");
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_command_plugin_runs_as_a_real_process() {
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
    let confirm = state.overlay_dialogs.confirm.clone().expect("dialog");
    assert!(
        confirm
            .warning
            .as_deref()
            .is_some_and(|w| w.contains("runs a program")),
        "{confirm:?}"
    );
    state.confirm_accept();
    settle(&mut state);
    assert!(state.plugins.iter().all(|plugin| plugin.trusted));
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
        let message = i18n::lookup(&id);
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
            i18n::lookup(&id).map(|m| m.source),
            Some(kind.description()),
            "{id}"
        );
        let id = format!("plugins.cap.{}.title", kind.name().replace(':', "_"));
        assert_eq!(
            i18n::lookup(&id).map(|m| m.source),
            Some(kind.title()),
            "{id}"
        );
    }
}

#[test]
fn the_consent_dialog_speaks_the_current_language() {
    let (mut state, dir) = fresh_state("plugin-consent-ko");
    let manifest = json!({
        "manifestVersion": 2, "id": "korean", "name": "Korean", "version": "1.0.0", "execution": "command",
        "engines": {"lumen": ">=0.1.0", "hostApi": "1.4"}, "main": {"program": "node"},
        "capabilities": ["storage:own", {"kind": "process:spawn", "programs": ["git"]}]
    });
    write_plugin(&state, "korean", &manifest);
    state.refresh_plugins();
    state.set_language(Lang::Ko);
    state.toggle_plugin_trusted("korean");
    let confirm = state.overlay_dialogs.confirm.clone().expect("dialog");
    assert!(confirm.title.contains("허용"), "{}", confirm.title);
    assert!(
        confirm.body.contains("프로그램 실행") && confirm.body.contains("[git]"),
        "{}",
        confirm.body
    );
    assert!(
        confirm
            .warning
            .as_deref()
            .is_some_and(|w| w.contains("사용자 권한") || w.contains("샌드박스")),
        "{confirm:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}
