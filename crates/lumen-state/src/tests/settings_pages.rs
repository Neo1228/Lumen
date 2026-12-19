//! Settings navigation, search, text fields, preferences, MCP editor, doctor, privacy and pairing.

use std::fs;

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::*;

fn type_text(state: &mut State, text: &str) {
    state.handle_key(KeyInput::Text(text.to_owned()));
}

fn open_search(state: &mut State) {
    state.show_settings();
    state.settings_focus_field(SettingsField::Search);
}

#[test]
fn search_ranks_title_prefix_before_keyword_and_skips_missing_shortcuts() {
    let hits = search_settings("vim", false);
    assert_eq!(hits.first().map(|hit| hit.entry.anchor), Some("vim"));
    let hits = search_settings("korean", false);
    assert_eq!(hits.first().map(|hit| hit.entry.anchor), Some("language"));
    assert!(search_settings("   ", false).is_empty());
    assert!(search_settings("no such setting anywhere", false).is_empty());
    // Every word must match, in the title, a keyword or the pane name.
    let hits = search_settings("mcp trust", false);
    assert!(hits.iter().any(|hit| hit.entry.anchor == "mcp-workspace"));
    assert!(
        search_settings("shortcuts", false)
            .iter()
            .all(|hit| hit.entry.pane != SettingsPane::Shortcuts)
    );
    assert!(
        search_settings("shortcuts", true)
            .iter()
            .any(|hit| hit.entry.pane == SettingsPane::Shortcuts)
    );
}

#[test]
fn catalogue_anchors_are_unique_and_every_pane_has_entries() {
    let mut anchors: Vec<&str> = SETTINGS_ENTRIES.iter().map(|entry| entry.anchor).collect();
    anchors.sort_unstable();
    let before = anchors.len();
    anchors.dedup();
    assert_eq!(anchors.len(), before, "duplicate anchor");
    for pane in SettingsPane::ALL {
        assert!(
            SETTINGS_ENTRIES.iter().any(|entry| entry.pane == pane),
            "{pane:?} has no searchable entry"
        );
        assert_eq!(SettingsPane::parse(pane.slug()), Some(pane));
    }
}

#[test]
fn typing_in_the_search_field_filters_and_enter_opens_the_pane_and_row() {
    let (mut state, _dir) = fresh_state("settings-search");
    open_search(&mut state);
    assert!(
        state.wants_text_input(),
        "the field must take Space and Enter"
    );
    type_text(&mut state, "vi");
    type_text(&mut state, "m");
    assert_eq!(state.settings_ui().query(), "vim");
    assert!(state.draft.is_empty(), "text must not reach the composer");
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.settings_ui().pane(), SettingsPane::Editor);
    assert_eq!(state.settings_ui().pending_anchor(), Some("vim"));
    assert!(state.settings_ui().highlighted("vim"));
    // The view reports where the row sits; the next tick applies it and forgets the anchor.
    state.settings_ui().anchor_at(0.0);
    state.tick();
    assert_eq!(state.settings_ui().pending_anchor(), None);
}

#[test]
fn search_field_backspace_escape_and_arrows() {
    let (mut state, _dir) = fresh_state("settings-search-keys");
    open_search(&mut state);
    type_text(&mut state, "mode");
    let count = state.settings_ui().results().len();
    assert!(count >= 2, "{count}");
    state.handle_key(KeyInput::Down);
    assert_eq!(state.settings_ui().result_index(), 1);
    state.handle_key(KeyInput::Up);
    state.handle_key(KeyInput::Up);
    assert_eq!(state.settings_ui().result_index(), count - 1);
    state.handle_key(KeyInput::Backspace);
    assert_eq!(state.settings_ui().query(), "mod");
    assert_eq!(
        state.settings_ui().result_index(),
        0,
        "a new query restarts the highlight"
    );
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.settings_ui().query(), "");
    assert!(
        state.settings_ui().focus().is_some(),
        "first Escape only clears"
    );
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.settings_ui().focus(), None);
    assert_ne!(
        state.center_tab(),
        CenterTab::Settings,
        "Escape on an empty field leaves Settings (the page-level Escape)"
    );
}

#[test]
fn caret_keys_and_tab_in_a_field_never_reach_the_composer() {
    let (mut state, _dir) = fresh_state("settings-caret");
    open_search(&mut state);
    let mode = state.mode;
    for key in [
        KeyInput::Left,
        KeyInput::Right,
        KeyInput::Home,
        KeyInput::End,
        KeyInput::Tab,
        KeyInput::Delete,
        KeyInput::Newline,
    ] {
        state.handle_key(key);
    }
    assert_eq!(state.mode, mode, "Tab must not cycle the harness mode");
    assert!(state.draft.is_empty());
}

#[test]
fn clicking_elsewhere_ends_text_entry() {
    let (mut state, _dir) = fresh_state("settings-blur");
    open_search(&mut state);
    state.on_focus_key(Some("settings.field.search"));
    assert!(state.settings_field_active());
    state.on_focus_key(Some("settings.theme.light"));
    assert!(!state.settings_field_active());
    assert!(!state.wants_text_input());
}

#[test]
fn paste_and_clear_chords_edit_the_field() {
    struct Pasted;
    impl Clipboard for Pasted {
        fn set_text(&self, _text: &str) -> bool {
            true
        }
        fn text(&self) -> Option<String> {
            Some("npx -y server\nsecond line".to_owned())
        }
    }
    let (mut state, _dir) = fresh_state("settings-paste");
    state.set_clipboard_backend(Box::new(Pasted));
    open_search(&mut state);
    let cmd = ChordMods {
        cmd: true,
        ..ChordMods::default()
    };
    assert!(state.handle_chord(Chord {
        key: ChordKey::Char('v'),
        mods: cmd
    }));
    assert_eq!(state.settings_ui().query(), "npx -y server");
    assert!(state.handle_chord(Chord {
        key: ChordKey::Backspace,
        mods: cmd
    }));
    assert_eq!(state.settings_ui().query(), "");
}

#[test]
fn selecting_a_pane_resets_query_scroll_and_form() {
    let (mut state, _dir) = fresh_state("settings-pane");
    state.show_settings();
    state.settings_set_query("theme");
    state.settings_scroll = 120.0;
    state.mcp_form_open(None);
    state.settings_select_pane(SettingsPane::Appearance);
    assert_eq!(state.settings_ui().query(), "");
    assert_eq!(state.settings_scroll, 0.0);
    assert!(state.settings_ui().mcp().form().is_none());
    assert_eq!(state.settings_ui().focus(), None);
    state.settings_back();
    assert_ne!(state.center_tab(), CenterTab::Settings);
}

#[test]
fn a_language_switch_rewrites_the_standing_ready_line() {
    let dir = fresh_dir("settings-ready-language");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_language(Lang::En);
    assert_eq!(state.status(), "Ready");
    state.set_language(Lang::Ko);
    assert_eq!(state.status(), i18n::tr("state.status.ready"));
    assert_ne!(state.status(), "Ready");
    state.set_language(Lang::En);
    assert_eq!(state.status(), "Ready");
}

#[test]
fn preferences_survive_a_restart_and_a_damaged_file_is_kept_aside() {
    let dir = fresh_dir("settings-prefs");
    let data = dir.join("data");
    {
        let mut state = State::new_with_data_dir(data.clone());
        state.set_language(Lang::Ko);
        state.set_notify_event(NotifyEvent::AgentComplete, false);
        state.set_indent_width(2);
        state.set_indent_width(3);
    }
    let state = State::new_with_data_dir(data.clone());
    let prefs = state.settings_ui().prefs();
    assert_eq!(prefs.lang, Lang::Ko);
    assert!(prefs.notifies(NotifyEvent::TurnComplete));
    assert!(!prefs.notifies(NotifyEvent::AgentComplete));
    assert!(!prefs.notifies_kind("agent"));
    assert!(prefs.notifies_kind("turn"));
    assert!(prefs.notifies_kind("anything-else"));
    assert_eq!(prefs.indent_width, 2, "an unsupported width is refused");
    drop(state);
    fs::write(data.join("preferences.json"), "{ not json").expect("damage");
    let state = State::new_with_data_dir(data.clone());
    assert_eq!(*state.settings_ui().prefs(), Prefs::default());
    let kept = fs::read_dir(&data)
        .expect("data dir")
        .flatten()
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains("preferences.json.")
        });
    assert!(kept, "the damaged file is preserved");
}

#[test]
fn terminal_shell_must_exist_and_blank_restores_the_default() {
    let (mut state, dir) = fresh_state("settings-shell");
    state.set_terminal_shell("/definitely/not/a/shell");
    assert!(
        state.status().contains("Shell not found"),
        "{}",
        state.status()
    );
    assert_eq!(state.settings_ui().prefs().terminal_shell, "");
    let script = dir.join("shell.sh");
    fs::write(&script, "#!/bin/sh\n").expect("script");
    state.set_terminal_shell(&script.to_string_lossy());
    assert_eq!(
        state.settings_ui().prefs().terminal_shell,
        script.to_string_lossy()
    );
    state.set_terminal_shell("  ");
    assert_eq!(state.settings_ui().prefs().terminal_shell, "");
}

#[test]
fn quoted_words_round_trip() {
    let words = vec![
        "plain".to_owned(),
        "with space".to_owned(),
        "q\"uote".to_owned(),
        String::new(),
    ];
    let line = words
        .iter()
        .map(|w| quote_word(w))
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(split_words(&line), Ok(words));
    assert_eq!(
        split_words("KEY='a b' -y  \"c d\""),
        Ok(vec![
            "KEY=a b".to_owned(),
            "-y".to_owned(),
            "c d".to_owned()
        ])
    );
    assert!(split_words("\"open").is_err());
}

fn fill_form(state: &mut State, name: &str, target: &str, args: &str, extra: &str) {
    state.settings_set_text(SettingsField::McpName, name);
    state.settings_set_text(SettingsField::McpTarget, target);
    state.settings_set_text(SettingsField::McpArgs, args);
    state.settings_set_text(SettingsField::McpExtra, extra);
}

fn user_config(state: &State) -> serde_json::Value {
    let text = fs::read_to_string(state.data_dir().join("mcp.json")).expect("mcp.json");
    serde_json::from_str(&text).expect("valid json")
}

#[test]
fn mcp_server_can_be_added_edited_disabled_enabled_and_removed() {
    let (mut state, _dir) = fresh_state("settings-mcp");
    state.show_settings_pane(SettingsPane::Mcp);
    assert!(state.settings_ui().mcp().entries().is_empty());

    state.mcp_form_open(None);
    assert_eq!(state.settings_ui().focus(), Some(SettingsField::McpName));
    fill_form(
        &mut state,
        "files",
        "npx",
        "-y \"@scope/server\" /tmp",
        "TOKEN=abc",
    );
    state.mcp_form_submit();
    assert!(
        state.settings_ui().mcp().form().is_none(),
        "{:?}",
        state.settings_ui().mcp().form_error()
    );
    let entries = state.settings_ui().mcp().entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "files");
    assert_eq!(entries[0].arg_count, 3);
    assert!(entries[0].enabled);
    let json = user_config(&state);
    assert_eq!(json["mcpServers"]["files"]["command"], "npx");
    assert_eq!(json["mcpServers"]["files"]["env"]["TOKEN"], "abc");
    // The agent's own loader sees exactly what Settings wrote.
    let loaded = lumen_provider::load_mcp_config_from_paths(&[state.data_dir().join("mcp.json")]);
    assert_eq!(loaded.servers.len(), 1);
    assert_eq!(loaded.servers[0].args, ["-y", "@scope/server", "/tmp"]);

    state.mcp_set_enabled("files", false);
    assert!(!state.settings_ui().mcp().entries()[0].enabled);
    let loaded = lumen_provider::load_mcp_config_from_paths(&[state.data_dir().join("mcp.json")]);
    assert!(loaded.servers.is_empty(), "a disabled server is not loaded");
    assert!(user_config(&state)["disabledMcpServers"]["files"].is_object());

    // Editing keeps the disabled state and survives a rename.
    state.mcp_form_open(Some("files"));
    assert_eq!(
        state.settings_ui().text(SettingsField::McpArgs),
        "-y @scope/server /tmp"
    );
    fill_form(
        &mut state,
        "docs",
        "https://example.com/mcp",
        "",
        "Authorization=Bearer",
    );
    state.mcp_form_submit();
    let entries = state.settings_ui().mcp().entries();
    assert_eq!(
        entries.len(),
        1,
        "{:?}",
        state.settings_ui().mcp().form_error()
    );
    assert_eq!(entries[0].name, "docs");
    assert_eq!(entries[0].transport, McpTransport::Http);
    assert!(!entries[0].enabled);

    state.mcp_set_enabled("docs", true);
    assert!(state.settings_ui().mcp().entries()[0].enabled);
    let loaded = lumen_provider::load_mcp_config_from_paths(&[state.data_dir().join("mcp.json")]);
    assert_eq!(loaded.servers.len(), 1);

    state.mcp_remove("docs");
    assert_eq!(
        state.settings_ui().mcp().entries().len(),
        1,
        "first press only arms"
    );
    assert!(
        state
            .settings_ui()
            .confirm_armed(&Confirm::McpRemove("docs".into()))
    );
    state.mcp_remove("docs");
    assert!(state.settings_ui().mcp().entries().is_empty());
}

#[test]
fn mcp_form_refuses_bad_input_and_shows_urls_without_credentials() {
    let (mut state, _dir) = fresh_state("settings-mcp-bad");
    state.mcp_form_open(None);
    fill_form(&mut state, "", "npx", "", "");
    state.mcp_form_submit();
    assert_eq!(
        state.settings_ui().mcp().form_error(),
        Some("Name the server")
    );
    fill_form(&mut state, "a", "", "", "");
    state.mcp_form_submit();
    assert!(state.settings_ui().mcp().form_error().is_some());
    fill_form(&mut state, "a", "npx", "", "NOEQUALS");
    state.mcp_form_submit();
    assert!(
        state
            .settings_ui()
            .mcp()
            .form_error()
            .is_some_and(|e| e.contains("KEY=VALUE")),
        "{:?}",
        state.settings_ui().mcp().form_error()
    );
    fill_form(&mut state, "a", "npx", "\"unclosed", "");
    state.mcp_form_submit();
    assert!(
        state
            .settings_ui()
            .mcp()
            .form_error()
            .is_some_and(|e| e.contains("quote"))
    );
    assert!(
        !state.data_dir().join("mcp.json").exists(),
        "nothing was written"
    );

    fill_form(
        &mut state,
        "remote",
        "https://user:secret@example.com/mcp",
        "",
        "",
    );
    state.mcp_form_submit();
    let entry = &state.settings_ui().mcp().entries()[0];
    assert_eq!(
        entry.target, "https://example.com/mcp",
        "credentials stay out of the list"
    );
    state.mcp_form_open(None);
    fill_form(&mut state, "remote", "npx", "", "");
    state.mcp_form_submit();
    assert!(
        state
            .settings_ui()
            .mcp()
            .form_error()
            .is_some_and(|e| e.contains("already exists"))
    );
}

#[test]
fn mcp_bare_file_is_lifted_without_losing_servers() {
    let (mut state, _dir) = fresh_state("settings-mcp-bare");
    fs::create_dir_all(state.data_dir()).expect("data dir");
    fs::write(
        state.data_dir().join("mcp.json"),
        r#"{"old": {"command": "oldcmd"}}"#,
    )
    .expect("bare file");
    state.show_settings_pane(SettingsPane::Mcp);
    assert_eq!(state.settings_ui().mcp().entries().len(), 1);
    state.mcp_set_enabled("old", false);
    state.mcp_set_enabled("old", true);
    let json = user_config(&state);
    assert_eq!(json["mcpServers"]["old"]["command"], "oldcmd");
    assert!(json.get("old").is_none());
}

#[test]
fn workspace_mcp_trust_is_shown_and_changed_from_settings() {
    let (mut state, _dir) = fresh_state("settings-mcp-trust");
    state.show_settings_pane(SettingsPane::Mcp);
    assert_eq!(state.settings_ui().mcp().trust(), WorkspaceMcpTrust::NoFile);
    fs::create_dir_all(state.cwd.join(".lumen")).expect("dir");
    fs::write(
        state.cwd.join(".lumen/mcp.json"),
        r#"{"mcpServers": {"repo": {"command": "echo"}}}"#,
    )
    .expect("workspace mcp");
    state.settings_select_pane(SettingsPane::Mcp);
    assert_eq!(
        state.settings_ui().mcp().trust(),
        WorkspaceMcpTrust::Pending { changed: false }
    );
    assert_eq!(state.settings_ui().mcp().workspace_servers(), ["repo"]);
    state.mcp_trust_workspace();
    assert_eq!(
        state.settings_ui().mcp().trust(),
        WorkspaceMcpTrust::Trusted
    );
    state.mcp_untrust_workspace();
    assert_eq!(
        state.settings_ui().mcp().trust(),
        WorkspaceMcpTrust::Pending { changed: false }
    );
}

#[test]
fn doctor_script_and_parser_agree() {
    let output = "git|/usr/bin/git|git version 2.50\ngh||\nrust-analyzer|/x/ra|rust-analyzer 1.0\nlldb-dap||\nssh|/usr/bin/ssh|OpenSSH_10\nshell|/bin/zsh|zsh 5.9\nbogus|x|y\ngarbage\n";
    let probes = settings::parse_doctor(output);
    let names: Vec<&str> = probes.iter().map(|p| p.name).collect();
    assert_eq!(
        names,
        ["git", "gh", "rust-analyzer", "lldb-dap", "ssh", "shell"]
    );
    assert!(probes[0].found() && !probes[1].found());
    assert_eq!(probes[0].version, "git version 2.50");
    assert_eq!(probes[5].purpose, "terminal shell");
}

#[test]
fn doctor_runs_off_the_ui_thread_and_keeps_its_results() {
    let (mut state, _dir) = fresh_state("settings-doctor");
    state.show_settings_pane(SettingsPane::Advanced);
    assert!(
        !state.settings_ui().doctor().ran(),
        "opening the pane runs nothing"
    );
    let probe = |_: &Path, shell: &str| {
        vec![ToolProbe {
            name: "git",
            purpose: "version control, worktrees",
            path: Some(format!("/usr/bin/git via {shell}")),
            version: "git version 2.50".to_owned(),
        }]
    };
    state.run_doctor_with(probe);
    assert!(state.settings_ui().doctor().running());
    assert!(wait_until(|| {
        state.tick();
        state.settings_ui().doctor().ran()
    }));
    assert!(!state.settings_ui().doctor().running());
    let results = state.settings_ui().doctor().results();
    assert_eq!(results.len(), 1);
    assert!(results[0].found());
}

#[test]
fn doctor_script_finds_the_shell_and_prints_one_line_per_tool() {
    // Run the real script through a plain `sh -c` (no login profile): fast and independent of
    // which tools this machine has; only the shape of the output is checked.
    let script = settings::doctor_script_for_test("/bin/sh");
    let out = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .output()
        .expect("sh runs");
    let probes = settings::parse_doctor(&String::from_utf8_lossy(&out.stdout));
    let names: Vec<&str> = probes.iter().map(|p| p.name).collect();
    assert_eq!(
        names,
        ["git", "gh", "rust-analyzer", "lldb-dap", "ssh", "shell"]
    );
    let shell = probes.last().expect("shell probe");
    assert_eq!(shell.path.as_deref(), Some("/bin/sh"));
}

#[test]
fn repository_facts_read_hooks_trust_and_worktreeinclude() {
    let (mut state, _dir) = fresh_state("settings-repo");
    fs::create_dir_all(state.cwd.join(".lumen")).expect("dir");
    fs::write(
        state.cwd.join(".lumen/hooks.json"),
        r#"{"on_turn_complete": ["true"]}"#,
    )
    .expect("hooks");
    fs::write(
        state.cwd.join(".worktreeinclude"),
        "# c\n.env\n\nnode_modules\n",
    )
    .expect("include");
    state.show_settings_pane(SettingsPane::Repository);
    let git = state.settings_ui().git();
    assert_eq!(git.hooks(), WorkspaceMcpTrust::Pending { changed: false });
    assert_eq!(git.include_entries(), Some(2));
    state.hooks_trust_workspace();
    assert_eq!(
        state.settings_ui().git().hooks(),
        WorkspaceMcpTrust::Trusted
    );
    state.hooks_untrust_workspace();
    assert_eq!(
        state.settings_ui().git().hooks(),
        WorkspaceMcpTrust::Pending { changed: false }
    );
    assert!(wait_until(|| {
        state.tick();
        state.settings_ui().git().loaded()
    }));
}

#[test]
fn destructive_privacy_actions_need_a_second_press() {
    let (mut state, _dir) = fresh_state("settings-privacy");
    state.new_session();
    state.new_session();
    assert!(state.sessions().len() >= 3);
    state.clear_session_history();
    assert!(state.sessions().len() >= 3, "armed, nothing deleted yet");
    assert!(state.settings_ui().confirm_armed(&Confirm::ClearHistory));
    state.clear_session_history();
    assert_eq!(state.sessions().len(), 1);
    assert!(state.sessions()[0].messages.is_empty());

    state.push_inbox("t", "b", "turn", "");
    state.clear_notification_inbox();
    assert!(!state.inbox().is_empty());
    state.settings_cancel_confirm();
    state.clear_notification_inbox();
    assert!(!state.inbox().is_empty(), "cancelling disarms");
    state.clear_notification_inbox();
    assert!(state.inbox().is_empty());

    state.recent_files.push("a.rs".into());
    state.clear_recent_history();
    state.clear_recent_history();
    assert!(state.recent_files.is_empty());
}

#[test]
fn an_armed_confirmation_expires() {
    let (mut state, _dir) = fresh_state("settings-confirm-expiry");
    state.clear_notification_inbox();
    assert!(state.settings_ui().confirm_armed(&Confirm::ClearInbox));
    state.store.clock.freeze();
    state.store.clock.advance(Duration::from_secs(7));
    assert!(state.poll_settings_ui());
    assert!(!state.settings_ui().confirm_armed(&Confirm::ClearInbox));
}

#[test]
fn forgetting_workspace_trust_deletes_every_grant() {
    let (mut state, _dir) = fresh_state("settings-forget");
    fs::create_dir_all(state.cwd.join(".lumen")).expect("dir");
    fs::write(
        state.cwd.join(".lumen/hooks.json"),
        r#"{"on_turn_complete": ["true"]}"#,
    )
    .expect("hooks");
    trust_workspace_hooks(&state, &state.cwd.clone());
    assert!(state.data_dir().join("workspace-trust.json").exists());
    state.forget_workspace_trust();
    assert!(state.data_dir().join("workspace-trust.json").exists());
    state.forget_workspace_trust();
    assert!(!state.data_dir().join("workspace-trust.json").exists());
    assert!(lumen_workspace::hooks::pending_trust(state.data_dir(), &state.cwd).is_some());
}

#[test]
fn data_size_is_measured_off_the_ui_thread() {
    let (mut state, _dir) = fresh_state("settings-size");
    fs::create_dir_all(state.data_dir().join("nested")).expect("dir");
    fs::write(state.data_dir().join("nested/blob"), vec![0u8; 4096]).expect("blob");
    state.show_settings_pane(SettingsPane::Privacy);
    assert!(wait_until(|| {
        state.tick();
        state.settings_ui().privacy().bytes().is_some()
    }));
    assert!(state.settings_ui().privacy().bytes().unwrap_or(0) >= 4096);
    assert!(!state.settings_ui().privacy().truncated());
}

#[test]
fn muting_the_workspace_and_the_test_notification() {
    let (mut state, _dir) = fresh_state("settings-notify");
    assert!(!state.workspace_muted());
    state.set_workspace_muted(true);
    assert!(state.workspace_muted());
    assert_eq!(state.muted_workspace_paths().len(), 1);
    let path = state.muted_workspace_paths()[0].clone();
    state.unmute_workspace_path(&path);
    assert!(!state.workspace_muted());
    let before = state.inbox().len();
    state.send_test_notification();
    assert_eq!(state.inbox().len(), before + 1);
    assert_eq!(state.inbox()[0].title, "Test notification");
}

#[test]
fn companion_starts_shows_a_code_lists_and_revokes_devices() {
    let (mut state, _dir) = fresh_state("settings-mobile");
    state.settings_ui.mobile.port = 0;
    let device = format!(
        r#"{{"devices":[{{"id":"d1","name":"Phone","token_hash":"{}","created_unix":1,"last_seen_unix":2}}]}}"#,
        "a".repeat(64)
    );
    fs::create_dir_all(state.data_dir()).expect("data dir");
    fs::write(state.data_dir().join("companion.json"), device).expect("devices");
    state.show_settings_pane(SettingsPane::Mobile);
    assert_eq!(
        state.settings_ui().mobile().devices().len(),
        1,
        "listed while stopped"
    );
    assert!(!state.settings_ui().mobile().running());

    state.mobile_start(false);
    assert!(
        state.settings_ui().mobile().running(),
        "{:?}",
        state.settings_ui().mobile().error()
    );
    let code = state.settings_ui().mobile().code().map(str::to_owned);
    assert!(
        code.as_deref()
            .is_some_and(|c| c.len() >= 6 && c.chars().all(|ch| ch.is_ascii_digit()))
    );
    assert!(
        state
            .settings_ui()
            .mobile()
            .pair_url()
            .is_some_and(|u| u.starts_with("http://") && u.ends_with("/pair"))
    );
    assert_eq!(state.settings_ui().mobile().tls_mode(), Some(TlsMode::Http));
    assert!(state.settings_ui().mobile().tls_fingerprint().is_none());
    assert_eq!(state.settings_ui().mobile().devices().len(), 1);
    let now = state.store.clock.now();
    assert_eq!(state.settings_ui().mobile().minutes_left(now), Some(10));

    state.mobile_new_code();
    assert_ne!(state.settings_ui().mobile().code().map(str::to_owned), code);
    state.mobile_revoke("d1");
    assert!(state.settings_ui().mobile().devices().is_empty());
    state.mobile_stop();
    assert!(!state.settings_ui().mobile().running());
    assert!(state.settings_ui().mobile().code().is_none());
}

#[test]
fn companion_start_failure_is_reported_not_swallowed() {
    let (mut state, _dir) = fresh_state("settings-mobile-fail");
    state.settings_ui.mobile.port = 0;
    state.mobile_start(false);
    let taken = state
        .settings_ui()
        .mobile()
        .pair_url()
        .and_then(|url| url.split(':').nth(2).map(str::to_owned))
        .and_then(|rest| rest.split('/').next().and_then(|p| p.parse::<u16>().ok()))
        .expect("bound port");
    let (mut other, _other_dir) = fresh_state("settings-mobile-fail-2");
    other.settings_ui.mobile.port = taken;
    other.mobile_start(false);
    assert!(!other.settings_ui().mobile().running());
    assert!(other.settings_ui().mobile().error().is_some());
    assert!(
        other.status().contains("did not start"),
        "{}",
        other.status()
    );
}

#[test]
fn companion_network_mode_uses_https_with_fingerprint_and_ca() {
    let (mut state, _dir) = fresh_state("settings-mobile-tls");
    state.settings_ui.mobile.port = 0;
    state.mobile_start(true);
    let mobile = state.settings_ui().mobile();
    assert!(mobile.running(), "{:?}", mobile.error());
    assert_eq!(mobile.tls_mode(), Some(TlsMode::Https));
    let fingerprint = mobile.tls_fingerprint().unwrap_or_default().to_owned();
    assert_eq!(fingerprint.len(), 64);
    assert!(fingerprint.chars().all(|ch| ch.is_ascii_hexdigit()));
    assert!(
        mobile
            .pair_url()
            .is_some_and(|url| url.starts_with("https://") && url.ends_with("/pair"))
    );
    let qr = mobile.qr_url().unwrap_or_default();
    assert!(qr.contains("?fp="), "{qr}");
    assert!(qr.ends_with(&fingerprint), "{qr}");
    assert!(
        mobile
            .ca_url()
            .is_some_and(|url| url.starts_with("https://") && url.ends_with("/tls/ca.pem"))
    );
    // Certificate files live owner-only under the data dir.
    let tls_dir = state.data_dir().join("companion-tls");
    for name in ["ca.pem", "ca-key.pem", "cert.pem", "key.pem", "meta.json"] {
        assert!(tls_dir.join(name).exists(), "{name}");
    }
    state.mobile_stop();
}

#[test]
fn search_tolerates_typos_groups_by_pane_and_reports_the_tier() {
    use crate::SettingsMatch;
    // One edit in a word of four letters or more still finds it.
    let hits = search_settings("termnal", false);
    assert!(
        hits.iter()
            .any(|hit| hit.entry.pane == SettingsPane::Terminal),
        "typo finds terminal"
    );
    // A title match outranks a section or keyword match.
    let hits = search_settings("language", false);
    assert_eq!(
        hits.first().map(|hit| hit.matched),
        Some(SettingsMatch::Title)
    );
    // Hits of one pane sit together.
    let hits = search_settings("font", false);
    let mut seen: Vec<SettingsPane> = Vec::new();
    for hit in &hits {
        if seen.last() != Some(&hit.entry.pane) {
            assert!(
                !seen.contains(&hit.entry.pane),
                "pane groups are contiguous"
            );
            seen.push(hit.entry.pane);
        }
    }
    // Short words get no typo tolerance.
    assert!(search_settings("zq", false).is_empty());
}

#[test]
fn arrows_walk_panes_and_typing_starts_a_search() {
    let (mut state, _dir) = fresh_state("settings-arrows");
    state.show_settings();
    state.settings_select_pane(SettingsPane::General);
    state.handle_key(KeyInput::Down);
    assert_ne!(
        state.settings_ui().pane(),
        SettingsPane::General,
        "Down moves to the next pane"
    );
    state.handle_key(KeyInput::Up);
    assert_eq!(state.settings_ui().pane(), SettingsPane::General);
    type_text(&mut state, "vim");
    assert_eq!(state.settings_ui().focus(), Some(SettingsField::Search));
    assert_eq!(state.settings_ui().query(), "vim");
}
