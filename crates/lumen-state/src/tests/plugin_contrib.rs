//! What plugins contribute that reaches the rest of the app: agents, skills, terminal profiles,
//! context-menu rows, and the app-facing host effects.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use super::support::*;
use crate::*;
use lumen_workspace::plugins::v2::bridge::Effect;
use serde_json::json;

fn install(state: &mut State, id: &str, contributes: serde_json::Value) -> PathBuf {
    let dir = state.data_dir.join("plugins").join(id);
    assert!(fs::create_dir_all(&dir).is_ok());
    let manifest = json!({
        "manifestVersion": 2, "id": id, "name": "Contrib", "version": "1.0.0",
        "execution": "declarative", "engines": {"lumen": ">=0.1.0"},
        "contributes": contributes,
    });
    assert!(fs::write(dir.join("lumen-plugin.json"), manifest.to_string()).is_ok());
    state.refresh_plugins();
    state.handle_command(&format!("/plugins trust {id}"));
    state.confirm_accept();
    settle(state);
    state.plugin_host_tick();
    dir
}

/// The host re-reads plugin state at most twice a second; wait that out, then tick.
fn resync(state: &mut State) {
    std::thread::sleep(Duration::from_millis(600));
    state.plugin_host_tick();
}

fn effect(plugin: &str, method: &str, params: serde_json::Value) -> Effect {
    Effect {
        plugin: plugin.to_owned(),
        method: method.to_owned(),
        params,
    }
}

#[test]
fn plugin_agents_join_the_catalog_and_leave_with_the_plugin() {
    let (mut state, dir) = fresh_state("plugin-agents");
    install(
        &mut state,
        "acmeagent",
        json!({"agents": [{"id": "bot", "name": "Acme Bot", "command": "/bin/sh", "args": ["-c", "true"]}]}),
    );
    let row = state
        .agent_clis()
        .iter()
        .find(|row| row.id == "plugin/acmeagent/bot")
        .cloned();
    let Some(row) = row else {
        panic!("no catalog row: {:?}", state.agent_clis().len())
    };
    assert_eq!(row.name, "Acme Bot");
    assert!(lumen_agents::spec("plugin/acmeagent/bot").is_some());
    // Withdrawing consent removes the row again.
    state.toggle_plugin_trusted("acmeagent");
    settle(&mut state);
    resync(&mut state);
    assert!(
        !state
            .agent_clis()
            .iter()
            .any(|row| row.id.starts_with("plugin/acmeagent/"))
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn plugin_skills_reach_the_skills_list_and_the_system_prompt() {
    let (mut state, dir) = fresh_state("plugin-skills");
    let plugin = state.data_dir.join("plugins").join("skillful");
    assert!(fs::create_dir_all(plugin.join("skills")).is_ok());
    assert!(fs::write(plugin.join("skills/review.md"), "# Review\nLook at it.").is_ok());
    install(
        &mut state,
        "skillful",
        json!({"skills": [{"id": "sk", "title": "plugin-review", "description": "Review a diff", "path": "skills/review.md"}]}),
    );
    state.skills_invalidate();
    state.skills_refresh();
    let found = state
        .skills_all()
        .into_iter()
        .find(|entry| entry.name == "plugin-review");
    assert!(
        found
            .as_ref()
            .is_some_and(|entry| entry.scope == SkillScope::Plugin),
        "{:?}",
        state.skills_all()
    );
    let prompt = chat_context::compose_system_prompt("base", &state.cwd);
    assert!(prompt.contains("plugin-review: Review a diff"), "{prompt}");
    state.toggle_plugin_trusted("skillful");
    settle(&mut state);
    resync(&mut state);
    let prompt = chat_context::compose_system_prompt("base", &state.cwd);
    assert!(!prompt.contains("plugin-review"), "{prompt}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn context_menu_rows_match_their_target_and_run_the_command() {
    let (mut state, dir) = fresh_state("plugin-context");
    install(
        &mut state,
        "menuer",
        json!({
            "commands": [{"id": "inspect", "title": "Inspect", "action": {"slash": "/help"}}],
            "contextMenus": [
                {"id": "f", "title": "Inspect file", "target": "file", "command": "inspect"},
                {"id": "t", "title": "Inspect terminal", "target": "terminal", "command": "inspect"}
            ]
        }),
    );
    let labels = |key: &str| -> Vec<String> {
        state
            .context_menu_entries(key)
            .into_iter()
            .map(|row| row.label)
            .collect()
    };
    assert!(labels("file.src/main.rs").contains(&"Contrib: Inspect file".to_owned()));
    assert!(!labels("file.src/main.rs").contains(&"Contrib: Inspect terminal".to_owned()));
    assert!(
        !labels("dir.src")
            .iter()
            .any(|label| label.starts_with("Contrib:"))
    );
    assert!(labels("terminal.body").contains(&"Contrib: Inspect terminal".to_owned()));
    let rows = state.context_menu_entries("file.a.txt");
    let row = rows.iter().find(|row| row.label.contains("Inspect file"));
    let Some(row) = row else {
        panic!("missing row")
    };
    state.new_session();
    state.run_menu_action(row.action.clone());
    let last = state
        .active_session()
        .and_then(|s| s.messages.last())
        .map(|m| m.text.clone())
        .unwrap_or_default();
    assert!(last.starts_with("Commands:"), "{last}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn terminal_profiles_open_from_the_new_tab_menu_and_the_palette() {
    let (mut state, dir) = fresh_state("plugin-terminal");
    install(
        &mut state,
        "termer",
        json!({"terminalProfiles": [{"id": "sh", "title": "Plain sh", "program": "/bin/sh", "args": ["-c", "sleep 5"]}]}),
    );
    assert!(
        state
            .context_menu_entries("tab.new")
            .iter()
            .any(|row| row.label.contains("Plain sh"))
    );
    assert!(
        state
            .filtered_palette_commands()
            .iter()
            .any(|command| command.id == "plugin:termer:@terminal/sh")
    );
    state.execute_palette_command("plugin:termer:@terminal/sh");
    assert!(state.term.session.is_some(), "{}", state.status);
    assert!(
        state
            .plugin_host
            .terminal_override
            .lock()
            .is_ok_and(|guard| guard.is_none()),
        "the override is consumed"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn terminal_create_and_workspace_open_effects() {
    let (mut state, dir) = fresh_state("plugin-effects");
    let sub = state.cwd.join("sub");
    assert!(fs::create_dir_all(&sub).is_ok());
    // Folders outside the workspace are refused for terminals.
    assert!(state.perform_plugin_app_effect(&effect("p", "terminal.create", json!({"cwd": "/"}))));
    assert!(state.term.session.is_none());
    assert!(state.perform_plugin_app_effect(&effect(
        "p",
        "terminal.create",
        json!({"cwd": sub.display().to_string()})
    )));
    assert!(state.term.session.is_some(), "{}", state.status);
    // workspace.open needs an absolute existing folder.
    let other = dir.join("other");
    assert!(fs::create_dir_all(&other).is_ok());
    assert!(state.perform_plugin_app_effect(&effect(
        "p",
        "workspace.open",
        json!({"path": "relative"})
    )));
    assert_ne!(
        fs::canonicalize(&state.cwd).ok(),
        fs::canonicalize(&other).ok()
    );
    assert!(state.perform_plugin_app_effect(&effect(
        "p",
        "workspace.open",
        json!({"path": other.display().to_string()})
    )));
    assert_eq!(
        fs::canonicalize(&state.cwd).ok(),
        fs::canonicalize(&other).ok()
    );
    assert!(!state.perform_plugin_app_effect(&effect("p", "editor.open", json!({}))));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn automation_effects_create_update_list_and_delete() {
    let (mut state, dir) = fresh_state("plugin-automation");
    let workspace = state.cwd.display().to_string();
    assert!(state.perform_plugin_app_effect(&effect(
        "p",
        "automation.create",
        json!({"name": "Nightly", "schedule": "daily@09:30", "prompt": "run the tests"})
    )));
    let listed = state.plugin_automation_snapshot();
    let first = listed.get(0).cloned().unwrap_or_default();
    assert_eq!(first["name"], "Nightly");
    assert_eq!(first["schedule"], "30 9 * * *");
    assert_eq!(first["workspace"], workspace.as_str());
    let id = first["id"].as_str().unwrap_or_default().to_owned();
    assert!(state.perform_plugin_app_effect(&effect(
        "p",
        "automation.update",
        json!({"id": id, "prompt": "run everything"})
    )));
    assert_eq!(
        state.plugin_automation_snapshot()[0]["prompt"],
        "run everything"
    );
    assert_eq!(state.plugin_automation_snapshot()[0]["name"], "Nightly");
    // A workspace outside the open folder is refused.
    assert!(state.perform_plugin_app_effect(&effect(
        "p",
        "automation.create",
        json!({"name": "Bad", "schedule": "@daily", "prompt": "x", "workspace": "/"})
    )));
    assert_eq!(
        state.plugin_automation_snapshot().as_array().map(Vec::len),
        Some(1)
    );
    assert!(state.perform_plugin_app_effect(&effect("p", "automation.delete", json!({"id": id}))));
    assert_eq!(
        state.plugin_automation_snapshot().as_array().map(Vec::len),
        Some(0)
    );
    let rows = state.plugin_audit_tail("p", 20);
    assert!(
        rows.iter()
            .any(|row| row.method == "automation.create" && row.outcome == "allowed")
    );
    assert!(rows.iter().any(|row| row.outcome == "error"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn plugin_form_fields_take_full_text_editing_in_the_dock() {
    use lumen_input::KeyInput;
    let (mut state, dir) = fresh_state("plugin-fields");
    install(
        &mut state,
        "former",
        json!({
            "commands": [{"id": "show", "title": "Show", "action": {"panel": "p"}}],
            "panels": [{"id": "p", "title": "Form", "tree": {"type": "form", "submitLabel": "Go", "command": "show",
                "fields": [{"key": "name", "label": "Name", "type": "text"}, {"key": "n", "label": "N", "type": "number"}]}}]
        }),
    );
    state.run_plugin_command("former", "show", serde_json::Value::Null);
    let view = state.plugin_dock_view();
    let Some(view) = view else {
        panic!("no dock view: {}", state.status)
    };
    let surface = view.surface;
    state.begin_plugin_form_edit(&surface, "name", "ab");
    let text = |state: &State| {
        state
            .plugin_form_editing()
            .map(|(_, field)| field.text().to_owned())
            .unwrap_or_default()
    };
    let press = |state: &mut State, key: KeyInput| assert!(state.plugin_page_key(&key));
    // Caret moves, insertion happens at the caret.
    press(&mut state, KeyInput::Left);
    press(&mut state, KeyInput::Text("X".into()));
    assert_eq!(text(&state), "aXb");
    press(&mut state, KeyInput::Home);
    press(&mut state, KeyInput::Delete);
    assert_eq!(text(&state), "Xb");
    // Pasted text arrives as text, multi-byte characters keep the caret on a boundary.
    press(&mut state, KeyInput::End);
    press(&mut state, KeyInput::Text("é한".into()));
    press(&mut state, KeyInput::Left);
    press(&mut state, KeyInput::Backspace);
    assert_eq!(text(&state), "Xb한");
    // Select all then type replaces everything; undo restores it.
    press(&mut state, KeyInput::SelectAll);
    press(&mut state, KeyInput::Text("z".into()));
    assert_eq!(text(&state), "z");
    press(&mut state, KeyInput::Undo);
    assert_eq!(text(&state), "Xb한");
    // Escape cancels without storing.
    press(&mut state, KeyInput::Escape);
    assert!(state.plugin_form_editing().is_none());
    assert!(state.plugin_form_value(&surface, "name", None).is_none());
    // Enter commits.
    state.begin_plugin_form_edit(&surface, "name", "");
    press(&mut state, KeyInput::Text("done".into()));
    press(&mut state, KeyInput::Enter);
    assert_eq!(
        state.plugin_form_value(&surface, "name", None),
        Some(json!("done"))
    );
    // A number field stores a number; a press elsewhere commits what was typed.
    state.begin_plugin_form_edit(&surface, "n", "");
    press(&mut state, KeyInput::Text("42".into()));
    state.plugin_pointer_down(Some("composer"));
    assert_eq!(
        state.plugin_form_value(&surface, "n", None),
        Some(json!(42))
    );
    assert!(
        !state.plugin_page_key(&KeyInput::Text("q".into())),
        "no edit, no capture"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_gallery_lists_catalog_plugins_marks_installed_ones_and_reports_bad_catalogs() {
    use lumen_workspace::plugins::v2::catalog::{public_key_hex, sign_index};
    let (mut state, dir) = fresh_state("plugin-gallery");
    install(&mut state, "hello", json!({}));
    let index = json!({"catalogVersion": 1, "id": "t", "name": "Local set", "plugins": [
        {"id": "hello", "name": "Hello", "version": "1.0.0", "description": "Says hi", "author": "Acme",
         "capabilities": ["net:fetch"], "source": {"kind": "archive", "url": "https://dl.test/h.zip", "sha256": "a".repeat(64)}},
        {"id": "newer", "name": "Newer", "version": "2.0.0", "description": "Counts builds", "author": "Beta",
         "source": {"kind": "git", "url": "https://git.acme.dev/n", "commit": "0123456789abcdef"}}
    ]});
    let seed = [3u8; 32];
    let file = dir.join("catalog.json");
    assert!(
        fs::write(
            &file,
            sign_index(&index, seed).unwrap_or_default().to_string()
        )
        .is_ok()
    );
    let path = file.display().to_string();
    state.handle_command(&format!(
        "/plugins catalog add Local {path} {}",
        public_key_hex(seed)
    ));
    // A second catalog pinned to the wrong key reports why it was refused.
    state.handle_command(&format!(
        "/plugins catalog add Forged {path} {}",
        public_key_hex([4u8; 32])
    ));
    for _ in 0..100 {
        state.plugin_host_tick();
        if !state.plugin_gallery("").loading {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let gallery = state.plugin_gallery("");
    assert_eq!(gallery.sources.len(), 2);
    let forged = gallery.sources.iter().find(|s| s.name == "Forged");
    assert!(
        forged.is_some_and(|s| s.error.as_deref().is_some_and(|e| e.contains("signature"))),
        "{:?}",
        gallery.sources
    );
    let local = gallery.sources.iter().find(|s| s.name == "Local");
    assert!(local.is_some_and(|s| s.trust.as_deref().is_some_and(|t| t.starts_with("signed"))));
    assert_eq!(gallery.rows.len(), 2);
    let hello = gallery.rows.iter().find(|r| r.id == "hello");
    assert_eq!(hello.map(|r| r.action), Some(GalleryAction::Installed));
    let newer = gallery.rows.iter().find(|r| r.id == "newer");
    assert_eq!(newer.map(|r| r.action), Some(GalleryAction::Install));
    assert!(newer.is_some_and(|r| r.signed && r.origin.starts_with("git ")));
    assert_eq!(state.plugin_gallery("counts").rows.len(), 1);
    assert!(state.plugin_gallery("zzz").rows.is_empty());
    state.handle_command("/plugins catalog remove Forged");
    state.handle_command("/plugins catalog remove Local");
    assert!(state.plugin_gallery("").sources.is_empty());
    let _ = fs::remove_dir_all(&dir);
}
