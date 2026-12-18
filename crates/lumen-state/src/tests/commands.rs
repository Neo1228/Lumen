//! State tests: slash commands, palettes, plugins and settings.

use std::fs;

use super::support::*;
use crate::slash::*;
use crate::types::*;
use crate::*;
use lumen_input::KeyInput;
use lumen_provider::{Effort, HarnessMode};

#[test]
fn slash_run_executes_command_and_persists() {
    let dir = fresh_dir("slashrun");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.cwd = dir.to_path_buf();
    state.draft = "/run printf lumen-ok".into();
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
fn shortcuts_and_commands_update_state() {
    let dir = fresh_dir("keys");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let before = state.sessions.len();
    state.handle_key(KeyInput::NewSession);
    assert_eq!(state.sessions.len(), before + 1);
    state.handle_key(KeyInput::Text("hello".into()));
    state.handle_key(KeyInput::Newline);
    state.handle_key(KeyInput::Text("world".into()));
    assert_eq!(state.draft, "hello\nworld");
    state.handle_key(KeyInput::ToggleSidebar);
    assert!(!state.sidebar_open);
    state.handle_key(KeyInput::CommandPalette);
    assert_eq!(state.picker, PickerKind::Commands);
    state.draft = "/model deepseek".into();
    state.submit();
    assert!(state.model.contains("deepseek"), "model={}", state.model);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn picker_swallows_hidden_composer_typing() {
    let dir = fresh_dir("picker-keys");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.draft = "keep me".into();
    state.picker = PickerKind::Commands;
    state.handle_key(KeyInput::Text("echo".into()));
    state.handle_key(KeyInput::Backspace);
    assert_eq!(state.draft, "keep me");
    assert_eq!(state.picker, PickerKind::Commands);
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.picker, PickerKind::None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn palette_filters_models_and_commands() {
    let dir = fresh_dir("palette-filter");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_picker(PickerKind::Commands);
    let total = state.picker_count();
    assert!(total >= 30, "palette too small: {total}");
    state.handle_key(KeyInput::Text("theme".into()));
    let filtered = state.filtered_palette_commands();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, "theme");
    let before = state.theme_dark;
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.theme_dark, !before);
    assert_eq!(state.picker, PickerKind::None);
    state.set_picker(PickerKind::Models);
    let all_models = state.filtered_models();
    if let Some(model) = all_models.first() {
        let needle = model
            .label
            .split_whitespace()
            .next()
            .unwrap_or(&model.id)
            .to_owned();
        state.handle_key(KeyInput::Text(needle.to_lowercase()));
        assert!(!state.filtered_models().is_empty());
        assert!(state.picker_count() >= 1);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dap_command_lists_adapters_and_reports_spawn_failures() {
    let dir = fresh_dir("dap-cmd");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_command("/dap");
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| msg.text.clone())
        .unwrap_or_default();
    assert!(last.contains("DAP adapters"), "last={last}");
    state.handle_command("/dap definitely-not-a-real-dap-adapter /bin/true");
    assert!(
        state.status.contains("DAP spawn failed"),
        "status={}",
        state.status
    );
    state.handle_command("/dap stop");
    assert!(state.dap.session.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn plugin_alias_without_slash_resolves_to_command() {
    let (mut state, dir) = fresh_state("alias-slash");
    let plugin_dir = dir.join("workspace/.lumen/plugins/tools");
    let _ = fs::create_dir_all(&plugin_dir);
    let _ = fs::write(
        plugin_dir.join("lumen-plugin.json"),
        r#"{"id":"tools","name":"Tools","version":"1.0.0","commands":[{"alias":"helpme","command":"help","description":"help"}]}"#,
    );
    state.refresh_plugins();
    let hash = state.plugin_manifest_hash("tools");
    let _ = lumen_workspace::plugins::set_trusted(&state.data_dir, "tools", true, &hash);
    state.refresh_plugins();
    state.handle_command("/helpme");
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| msg.text.clone())
        .unwrap_or_default();
    assert!(!last.contains("Unknown command"), "last={last}");
    assert!(last.starts_with("Commands:"), "last={last}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn workspace_custom_slash_command_routes_as_a_prompt() {
    let (mut state, dir) = fresh_state("custom-command");
    let commands = dir.join("workspace/.claude/commands");
    let _ = fs::create_dir_all(&commands);
    let _ = fs::write(commands.join("review.md"), "Review $ARGUMENTS carefully.\n");
    state.new_session();
    state.handle_command("/review src/lib.rs");
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|message| message.text.clone())
        .unwrap_or_default();
    assert!(
        last.contains("No model selected"),
        "the command was routed as a chat prompt, not rejected: {last}"
    );
    assert!(!last.contains("Unknown command"), "{last}");
}

#[test]
fn slash_commands_are_case_insensitive() {
    let (mut state, dir) = fresh_state("slash-case");
    state.handle_command("/HELP");
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| msg.text.clone())
        .unwrap_or_default();
    assert!(last.starts_with("Commands:"), "last={last}");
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
    let source = include_str!("../palette.rs");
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
fn slash_model_mode_effort_theme_route_update_and_persist() {
    let (mut state, dir) = fresh_state("slash-config");
    let model = state
        .providers
        .models()
        .iter()
        .find(|m| m.efforts.contains(&Effort::Low))
        .map(|m| (m.provider.clone(), m.id.clone()))
        .expect("a model with low effort");
    state.handle_command(&format!("/model {}/{}", model.0, model.1));
    assert_eq!((state.provider.clone(), state.model.clone()), model);
    state.handle_command("/model definitely-not-a-model");
    assert!(last_system_text(&state).contains("No model matching"));
    assert_eq!(state.model, model.1, "failed lookup keeps the selection");

    state.handle_command("/effort low");
    assert_eq!(state.effort, Effort::Low);
    state.handle_command("/effort");
    assert!(
        last_system_text(&state)
            .to_lowercase()
            .starts_with("effort: low"),
        "bare /effort reports the current effort: {}",
        last_system_text(&state)
    );
    state.handle_command("/effort bogus");
    assert!(last_system_text(&state).contains("Unknown effort"));
    assert_eq!(state.effort, Effort::Low);

    state.handle_command("/mode plan");
    assert_eq!(state.mode, HarnessMode::Plan);
    state.handle_command("/mode");
    assert!(
        last_system_text(&state)
            .to_lowercase()
            .starts_with("mode: plan"),
        "bare /mode reports the current mode: {}",
        last_system_text(&state)
    );
    state.handle_command("/mode nonsense");
    assert!(last_system_text(&state).contains("Usage: /mode"));
    assert_eq!(state.mode, HarnessMode::Plan);

    state.handle_command("/theme light");
    assert!(!state.theme_dark);
    state.handle_command("/theme dark");
    assert!(state.theme_dark);
    state.handle_command("/theme sepia");
    assert!(state.status.contains("Usage: /theme"));
    state.handle_command("/theme light");

    let reloaded = reload(&dir);
    assert_eq!(reloaded.model, model.1);
    assert_eq!(reloaded.effort, Effort::Low);
    assert_eq!(reloaded.mode, HarnessMode::Plan);
    assert!(!reloaded.theme_dark);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn slash_workspace_commands_route_with_sane_messages() {
    let (mut state, dir) = fresh_state("slash-workspace");
    let file = dir.join("workspace").join("notes.txt");
    let _ = fs::write(&file, "alpha\nbeta\n");

    state.handle_command("/open");
    assert!(last_system_text(&state).contains("Usage: /open"));
    state.handle_command(&format!("/open {}", file.display()));
    assert!(
        wait_until(|| {
            state.tick();
            state.viewer.is_some()
        }),
        "/open loads the viewer"
    );
    state.handle_command("/close");
    assert!(state.viewer.is_none());

    state.handle_command("/files");
    assert!(state.inspector_open);
    assert!(state.viewer.is_none());

    state.handle_command("/grep");
    assert!(state.status.contains("Usage: /grep"));

    // The temp workspace may sit inside a repository (git succeeds, possibly with an empty
    // diff) or outside one (git fails and the reply says so): the worker must finish either way.
    state.handle_command("/diff");
    settle(&mut state);
    assert!(!state.has_running_tasks(), "/diff worker finished");

    state.handle_command("/terminal");
    assert_eq!(state.center_tab(), CenterTab::Terminal);
    state.handle_command("/terminal close");
    assert!(state.term.session.is_none());
    assert_ne!(state.center_tab(), CenterTab::Terminal);

    state.handle_command("/split on");
    assert!(state.dock().is_split());
    state.handle_command("/split off");
    assert!(!state.dock().is_split());
    state.handle_command("/split nonsense");
    assert!(state.status.contains("Usage: /split"));

    state.handle_command("/settings");
    assert_eq!(state.center_tab(), CenterTab::Settings);
    state.handle_command("/settings close");
    assert_ne!(state.center_tab(), CenterTab::Settings);

    state.handle_command("/inbox");
    assert_eq!(state.center_tab(), CenterTab::Inbox);
    state.handle_command("/inbox bogus");
    assert!(last_system_text(&state).contains("Usage: /inbox"));
    state.handle_command("/chat");
    assert_eq!(state.center_tab(), CenterTab::Chat);

    state.handle_command("/mcp");
    assert!(!last_system_text(&state).trim().is_empty());
    state.handle_command("/plugins");
    assert!(!last_system_text(&state).trim().is_empty());
    state.handle_command("/worktree");
    assert!(!last_system_text(&state).trim().is_empty());
    let _ = fs::remove_dir_all(&dir);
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
        !state.data_dir.join("plugin-state.json").exists(),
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
    assert!(state.plugins.iter().all(|p| p.trusted), "{}", state.status);
    let _ = fs::write(&manifest, r#"{"name":"Tools","version":"2"}"#);
    state.refresh_plugins();
    assert!(state.plugins.iter().all(|p| !p.trusted));
    assert_eq!(
        state.status,
        "Plugin changed since it was trusted; review and trust again"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn picker_backspace_removes_a_whole_grapheme() {
    let (mut state, dir) = fresh_state("picker-backspace");
    state.set_picker(PickerKind::Models);
    state.picker_query = "ab e\u{301}\u{1f469}\u{200d}\u{1f4bb}".into();
    state.handle_key(KeyInput::Backspace);
    assert_eq!(state.picker_query, "ab e\u{301}");
    state.handle_key(KeyInput::Backspace);
    assert_eq!(state.picker_query, "ab ");
    let _ = fs::remove_dir_all(&dir);
}
