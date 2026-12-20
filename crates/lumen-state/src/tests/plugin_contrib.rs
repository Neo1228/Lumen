//! What plugins contribute that reaches the rest of the app: agents, skills, terminal profiles,
//! context-menu rows, and the app-facing host effects.

use std::fs;

use super::support::*;
use crate::*;
use lumen_workspace::plugins::v2::bridge::Effect;
use serde_json::json;

fn install(state: &mut State, id: &str, contributes: serde_json::Value) -> std::path::PathBuf {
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
    std::thread::sleep(std::time::Duration::from_millis(600));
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
    let prompt = crate::chat_context::compose_system_prompt("base", &state.cwd);
    assert!(prompt.contains("plugin-review: Review a diff"), "{prompt}");
    state.toggle_plugin_trusted("skillful");
    settle(&mut state);
    resync(&mut state);
    let prompt = crate::chat_context::compose_system_prompt("base", &state.cwd);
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
