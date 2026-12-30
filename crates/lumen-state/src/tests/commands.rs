//! State tests: slash commands, palettes, plugins and settings.

use std::fs;

use super::support::*;
use crate::slash::*;
use crate::*;

#[test]
fn slash_run_executes_command_and_persists() {
    let dir = fresh_dir("slashrun");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.ws.cwd = dir.to_path_buf();
    state.composer.draft = "/run echo lumen-ok".into();
    state.submit();
    settle(&mut state);
    let last = state
        .active_session()
        .and_then(|s| s.messages.last())
        .map(|m| m.text.clone())
        .unwrap_or_default();
    assert!(last.contains("lumen-ok"), "command output: {last}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn help_lists_every_routed_command() {
    // The router is driven by `SLASH_COMMANDS`, so help and routing cannot drift; the table
    // itself must stay well-formed: lowercase unique names, each usage starting with its name.
    let mut seen = HashSet::new();
    for cmd in SLASH_COMMANDS {
        assert!(cmd.usage.starts_with(cmd.names[0]), "usage {:?}", cmd.usage);
        for name in cmd.names {
            assert!(name.starts_with('/'), "{name}");
            assert_eq!(*name, name.to_ascii_lowercase(), "{name} must be lowercase");
            assert!(seen.insert(*name), "duplicate command {name}");
        }
    }
}

#[test]
fn side_command_forks_the_chat_and_asks_there() {
    let (mut state, dir) = fresh_state("slash-side");
    state.new_session();
    let main_id = state
        .active_session()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    state.handle_command("/side");
    assert!(state.active_session().is_some_and(|s| {
        s.id == main_id
            && s.messages
                .last()
                .is_some_and(|m| m.text.starts_with("Usage:"))
    }));
    state.handle_command("/btw why is the sky blue");
    let active = state.active_session().expect("fork is active");
    assert_ne!(active.id, main_id);
    assert_eq!(active.parent_id.as_deref(), Some(main_id.as_str()));
    assert!(active.title.starts_with("Side: why is the sky blue"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn automation_editor_saves_the_chosen_agent_and_a_missing_one_fails_the_run() {
    let (mut state, dir) = fresh_state("automation-agent");
    state.automation_editor_open_create();
    if let Some(draft) = state.automation_editor_draft_mut() {
        draft.name.set_text("Nightly");
        draft.prompt.set_text("Audit the dependencies");
        draft.workspace.set_text(&dir.to_string_lossy());
        draft.agent = "claude".to_owned();
    }
    state.automation_editor_save();
    let rows = state.automation_rows();
    assert_eq!(rows.len(), 1, "{}", state.status());
    assert_eq!(rows[0].agent, "claude");
    // The agent survives a reload from disk.
    let reloaded = lumen_workspace::automations::load(&state.host.data_dir);
    assert_eq!(
        reloaded.items.first().map(|a| a.agent.as_str()),
        Some("claude")
    );
    // A CLI that is not installed reports why instead of silently falling back to chat.
    state.automation_editor_open_edit(&rows[0].id);
    if let Some(draft) = state.automation_editor_draft_mut() {
        draft.agent = "not-an-agent".to_owned();
    }
    state.automation_editor_save();
    let id = rows[0].id.clone();
    let result = state.run_automation(&id);
    assert!(result.is_err(), "{result:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_due_automation_for_another_folder_leaves_the_window_alone() {
    let (mut state, dir) = fresh_state("automation-background");
    let other = dir.join("other");
    fs::create_dir_all(&other).expect("folder");
    state.new_session();
    let shown = state.active_session_id();
    let cwd = state.ws.cwd.clone();
    state.composer.draft = "half typed".to_owned();
    state.automation_editor_open_create();
    if let Some(draft) = state.automation_editor_draft_mut() {
        draft.name.set_text("Nightly");
        draft.prompt.set_text("Audit the dependencies");
        draft.workspace.set_text(&other.to_string_lossy());
    }
    state.automation_editor_save();
    let id = state.automation_rows()[0].id.clone();
    let result = state.run_automation(&id);
    assert_eq!(state.ws.cwd, cwd, "{result:?}");
    assert_eq!(state.active_session_id(), shown);
    assert_eq!(state.composer.draft, "half typed");
    // Whether or not a model can answer here, the outcome names the real reason.
    if let Err(reason) = result {
        assert!(!reason.contains("New session"), "{reason}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unknown_command_suggests_unambiguous_prefix() {
    assert_eq!(suggest_command("/dif"), Some("/diff"));
    assert_eq!(suggest_command("/ses"), Some("/sessions"));
    assert_eq!(suggest_command("/s"), None, "too short");
    assert_eq!(suggest_command("/mo"), None);
    assert_eq!(suggest_command("/zzz"), None);
    let (mut state, dir) = fresh_state("unknown-cmd");
    state.handle_command("/dif");
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| msg.text.clone())
        .unwrap_or_default();
    assert_eq!(last, "Unknown command /dif. Did you mean /diff?");
    state.handle_command("/bogus");
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| msg.text.clone())
        .unwrap_or_default();
    assert_eq!(last, "Unknown command /bogus. Try /help.");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn every_palette_entry_has_a_handler_and_vice_versa() {
    let source = include_str!("../palette/commands.rs");
    let start = source.find("const PALETTE_COMMANDS").unwrap_or_default();
    let end = source[start..]
        .find("\n];")
        .map_or(source.len(), |o| start + o);
    let ids: Vec<&str> = source[start..end]
        .lines()
        .filter_map(|line| line.trim().strip_prefix("id: \""))
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert!(!ids.is_empty());
    let handler_start = source
        .find("pub fn execute_palette_command")
        .unwrap_or_default();
    let handler_end = source[handler_start..]
        .find("\n    }\n")
        .map_or(source.len(), |o| handler_start + o);
    let handlers = &source[handler_start..handler_end];
    for id in &ids {
        assert!(
            handlers.contains(&format!("\"{id}\" =>")),
            "palette entry {id} has no handler"
        );
    }
    for line in handlers.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('"')
            && let Some((name, tail)) = rest.split_once('"')
            && tail.trim_start().starts_with("=>")
        {
            assert!(
                ids.contains(&name),
                "handler {name} is unreachable from the palette"
            );
        }
    }
}

#[test]
fn slash_command_help_has_no_plural_hacks_or_ascii_ellipses() {
    for cmd in SLASH_COMMANDS {
        assert!(!cmd.usage.contains("(s)"), "{}", cmd.usage);
        assert!(!cmd.usage.contains("..."), "{}", cmd.usage);
    }
    let help = help_text();
    assert!(!help.contains("(s)") && !help.contains("..."), "{help}");
    let (mut state, dir) = fresh_state("slash-wording");
    state.handle_command("/mcp");
    let status = state.status().to_owned();
    let texts: Vec<String> = state
        .active_session()
        .map(|s| s.messages.iter().map(|m| m.text.clone()).collect())
        .unwrap_or_default();
    for text in texts.iter().chain(std::iter::once(&status)) {
        assert!(!text.contains("(s)") && !text.contains("..."), "{text}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn plugin_trust_requires_a_discovered_plugin() {
    let (mut state, dir) = fresh_state("plugin-trust");
    state.handle_command("/plugins trust ghost");
    assert!(
        state.status.starts_with("Plugin error: no plugin 'ghost'"),
        "{}",
        state.status
    );
    assert!(
        !state.host.data_dir.join("plugin-state.json").exists(),
        "trusting an unknown id must not pre-trust a future plugin"
    );
    state.handle_command("/plugins trust");
    assert!(
        state.status.starts_with("Plugin error:"),
        "{}",
        state.status
    );
    state.handle_command("/plugins untrust ghost");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn changed_plugin_manifest_reports_status_and_stays_untrusted() {
    let (mut state, dir) = fresh_state("plugin-changed");
    let plugin_dir = dir.join("workspace/.lumen/plugins/tools");
    let _ = fs::create_dir_all(&plugin_dir);
    let manifest = plugin_dir.join("lumen-plugin.json");
    let _ = fs::write(&manifest, r#"{"name":"Tools","version":"1"}"#);
    state.refresh_plugins();
    state.handle_command("/plugins trust tools");
    settle(&mut state);
    assert!(
        state.ext.plugins.iter().all(|p| p.trusted),
        "{}",
        state.status
    );
    let _ = fs::write(&manifest, r#"{"name":"Tools","version":"2"}"#);
    state.refresh_plugins();
    assert!(state.ext.plugins.iter().all(|p| !p.trusted));
    assert_eq!(
        state.status,
        "Plugin changed since it was trusted; review and trust again"
    );
    let _ = fs::remove_dir_all(&dir);
}
