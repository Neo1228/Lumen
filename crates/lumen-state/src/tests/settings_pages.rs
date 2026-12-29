//! Settings navigation, search, text fields, preferences, MCP editor, doctor, privacy and pairing.

use std::fs;
use std::path::{Path, PathBuf};

use super::support::*;
use crate::i18n::{Language, catalog};
use crate::*;

#[test]
fn voice_models_are_used_and_deleted_from_disk_not_from_flags() {
    let (mut state, dir) = fresh_state("voice-model-delete");
    // Nothing is installed, so "use" has no effect and no model is reported ready.
    state.voice_model_use(2);
    assert!(!state.voice_model_installed(2));
    assert!(!state.voice_model_in_use(2));
    // An installed file of the published size can be used, then deleted.
    let path = state.voice_model_path(2).expect("model path");
    fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    let file = fs::File::create(&path).expect("file");
    file.set_len(1_624_555_275).expect("sparse model");
    assert!(state.voice_model_installed(2));
    state.voice_model_use(2);
    assert!(state.voice_model_in_use(2));
    assert_eq!(
        state.settings_ui().prefs().dictation_whisper_model,
        path.to_string_lossy()
    );
    // Deleting takes a second press.
    state.voice_model_delete(2);
    assert!(path.exists());
    state.voice_model_delete(2);
    assert!(!path.exists());
    assert!(!state.voice_model_in_use(2));
    assert_eq!(state.settings_ui().prefs().dictation_whisper_model, "");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unknown_task_provider_does_not_toggle_jira() {
    let (mut state, _dir) = fresh_state("task-provider-unknown");
    let before = state.pane_prefs().task_show_jira;
    state.set_task_provider_shown("not-a-provider", !before);
    assert_eq!(state.pane_prefs().task_show_jira, before);
    state.set_task_provider_shown("jira", !before);
    assert_eq!(state.pane_prefs().task_show_jira, !before);
}

#[test]
fn search_ranks_title_prefix_before_keyword_and_skips_missing_shortcuts() {
    let hits = search_settings("vim", false);
    assert_eq!(hits.first().map(|hit| hit.entry.anchor), Some("vim"));
    let hits = search_settings("korean", false);
    assert_eq!(hits.first().map(|hit| hit.entry.anchor), Some("language"));
    assert!(
        hits.iter()
            .any(|hit| hit.entry.anchor == "dictation-language")
    );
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
        "https://user:secret@mcp.internal/mcp",
        "",
        "",
    );
    state.mcp_form_submit();
    let entry = &state.settings_ui().mcp().entries()[0];
    assert_eq!(
        entry.target, "https://mcp.internal/mcp",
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

    state.ws.recent_files.push("a.rs".into());
    state.clear_recent_history();
    state.clear_recent_history();
    assert!(state.ws.recent_files.is_empty());

    // An expired arming must not confirm even when no frame polled the expiry.
    state.new_session();
    let before = state.sessions().len();
    state.store.clock.freeze();
    state.clear_session_history();
    state.store.clock.advance(Duration::from_secs(7));
    state.clear_session_history();
    assert_eq!(
        state.sessions().len(),
        before,
        "expired arming needs a fresh press"
    );
    state.clear_session_history();
    assert_eq!(state.sessions().len(), 1);
}

#[test]
fn a_scene_keeps_its_row_highlight_however_long_it_takes_to_render() {
    for (scene, stays) in [(false, false), (true, true)] {
        let (mut state, _dir) = fresh_state("settings-highlight");
        state.store.clock.freeze();
        if scene {
            state.begin_scene();
        }
        state.show_settings_anchor(SettingsPane::Advanced, "flag-pet");
        state.store.clock.advance(Duration::from_secs(60));
        state.tick();
        assert_eq!(
            state.settings_ui().highlighted("flag-pet"),
            stays,
            "scene: {scene}"
        );
    }
}

#[test]
fn every_missing_tailnet_step_has_its_own_message() {
    use crate::{TailnetDiagnosis as Diagnosis, tailnet_diagnosis_text};
    for found in [
        Diagnosis::NotInstalled,
        Diagnosis::Unreachable,
        Diagnosis::SignedOut,
        Diagnosis::NeedsApproval,
        Diagnosis::Stopped,
        Diagnosis::Starting,
        Diagnosis::KeyExpired,
        Diagnosis::NoMagicDns,
        Diagnosis::HttpsDisabled,
        Diagnosis::Funneled,
        Diagnosis::PortTaken {
            target: "there".into(),
        },
    ] {
        let text = tailnet_diagnosis_text(&found).expect("a missing step");
        assert!(!text.starts_with("platform_cli."), "{found:?}: {text}");
    }
}

#[test]
fn forgetting_workspace_trust_deletes_every_grant() {
    let (mut state, _dir) = fresh_state("settings-forget");
    fs::create_dir_all(state.ws.cwd.join(".lumen")).expect("dir");
    fs::write(
        state.ws.cwd.join(".lumen/hooks.json"),
        r#"{"on_turn_complete": ["true"]}"#,
    )
    .expect("hooks");
    trust_workspace_hooks(&state, &state.ws.cwd.clone());
    assert!(state.data_dir().join("workspace-trust.json").exists());
    state.forget_workspace_trust();
    assert!(state.data_dir().join("workspace-trust.json").exists());
    state.forget_workspace_trust();
    assert!(!state.data_dir().join("workspace-trust.json").exists());
    assert!(lumen_workspace::hooks::pending_trust(state.data_dir(), &state.ws.cwd).is_some());
}

#[test]
fn companion_network_mode_uses_https_with_fingerprint_and_ca() {
    let (mut state, _dir) = fresh_state("settings-mobile-tls");
    state.app.settings_ui.mobile.port = 0;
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

/// Every `.rs` file below the workspace's `crates/*/src` and `apps/*/src`.
fn workspace_sources() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut pending: Vec<PathBuf> = ["crates", "apps"]
        .iter()
        .filter_map(|dir| fs::read_dir(root.join(dir)).ok())
        .flat_map(|members| members.filter_map(Result::ok).map(|m| m.path().join("src")))
        .collect();
    let mut files = Vec::new();
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            let entries = fs::read_dir(&path).into_iter().flatten();
            pending.extend(entries.filter_map(Result::ok).map(|entry| entry.path()));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files
}

#[test]
fn every_settings_cross_reference_names_a_real_pane() {
    // Text outside the catalog (CLI, agent tools, lower crates) spells the pane out.
    let mut seen = 0_usize;
    for file in workspace_sources() {
        let text = fs::read_to_string(&file).unwrap_or_default();
        for line in text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
        {
            for arrow in [" > ", " -> ", " → ", " › "] {
                let marker = format!("Settings{arrow}");
                for (at, _) in line.match_indices(&marker) {
                    let before = &line[..at];
                    // The operating system's own Settings apps.
                    if before.ends_with("System ") || before.ends_with("Windows ") {
                        continue;
                    }
                    if before.ends_with("Xcode ") {
                        continue;
                    }
                    let rest = line[at + marker.len()..].replace("&amp;", "&");
                    assert!(
                        SettingsPane::ALL
                            .iter()
                            .any(|pane| rest.starts_with(pane.title())),
                        "{}: no settings pane matches {marker}{rest}",
                        file.display()
                    );
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 0, "the scan found no cross-reference at all");
}

#[test]
fn catalog_pane_references_render_the_pane_title_in_every_language() {
    let mut seen = 0_usize;
    for message in catalog() {
        for language in Language::ALL {
            let template = message.template(language);
            let Some((_, rest)) = template.split_once("{settings_") else {
                continue;
            };
            let slug = rest.split('}').next().unwrap_or_default();
            assert!(
                SettingsPane::ALL.iter().any(|pane| pane.slug() == slug),
                "{}: {{settings_{slug}}} names no pane",
                message.id
            );
            seen += 1;
        }
    }
    assert!(seen > 0);
}
