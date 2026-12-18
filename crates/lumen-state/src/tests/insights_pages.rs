//! State tests: usage ledger and Stats page, Session history filters and actions, Artifacts
//! collection and preview, Skills discovery/toggles/creation, Account profiles, and page hosting.

use std::fs;

use lumen_core::session::fresh_session_id;
use lumen_core::timeutil::now_secs;

use super::support::*;
use crate::model::{Msg, Session, ToolNote};
use crate::stats::usage_path;
use crate::*;

fn session(id: &str, title: &str, updated: u64) -> Session {
    Session {
        id: id.to_owned(),
        parent_id: None,
        title: title.to_owned(),
        badge: "A".to_owned(),
        badge_color: 0,
        messages: vec![Msg::user("hello"), Msg::assistant("done")],
        updated,
        unread: false,
    }
}

fn write_usage(state: &State, entries: &[UsageEntry]) {
    let mut text = String::new();
    for entry in entries {
        if let Ok(line) = serde_json::to_string(entry) {
            text.push_str(&line);
            text.push('\n');
        }
    }
    let path = usage_path(&state.data_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = lumen_core::fsutil::write_private(&path, text);
}

#[test]
fn usage_ledger_feeds_stats_totals_models_ranges_and_csv() {
    let (mut state, dir) = fresh_state("stats-ledger");
    state.provider = "opengateway".into();
    state.model = "deepseek/deepseek-v4.1-flash-eco".into();
    state.record_usage_event(1_000, 200, 300, 0.25);
    state.model = "amazon/ergo-1.0-ultrafast".into();
    state.record_usage_event(400, 100, 0, 0.05);
    let ledger = usage_path(&state.data_dir);
    let text = fs::read_to_string(&ledger).expect("ledger written");
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains("\"cached_tokens\":300"));

    state.open_stats_page();
    assert_eq!(state.page(), Some(PageKind::Stats));
    let snapshot = state.stats_snapshot();
    assert_eq!(snapshot.turns, 2);
    assert_eq!(snapshot.input, 1_400);
    assert_eq!(snapshot.output, 300);
    assert_eq!(snapshot.cached, 300);
    assert_eq!(snapshot.total_tokens(), 2_000);
    assert!((snapshot.cost - 0.30).abs() < 1e-9);
    assert_eq!(snapshot.models.len(), 2);
    assert_eq!(snapshot.sessions.len(), 1);
    assert_eq!(snapshot.days.len(), 1);
    assert!(snapshot.days[0].date.starts_with("20"));

    // An old row drops out of the 7-day range and returns for 90 days.
    if let Some(first) = state.pages.stats.entries.first_mut() {
        first.ts = now_secs().saturating_sub(40 * 86_400);
    }
    state.set_stats_range(StatsRange::SevenDays);
    let week = state.stats_snapshot();
    assert_eq!(week.turns, 1);
    assert_eq!(week.input, 400);
    state.set_stats_range(StatsRange::NinetyDays);
    assert_eq!(state.stats_snapshot().turns, 2);
    state.set_stats_range(StatsRange::All);
    assert_eq!(state.stats_snapshot().turns, 2);

    let exported = state.export_stats_csv().expect("csv path");
    let csv = fs::read_to_string(&exported).expect("csv file");
    assert!(csv.starts_with("date,ts,session_id,workspace,provider,model,"));
    assert_eq!(csv.lines().count(), 3);
    assert!(csv.contains("deepseek/deepseek-v4.1-flash-eco"));
    drop(dir);
}

#[test]
fn history_filters_fork_exports_deletes_and_opens() {
    let (mut state, dir) = fresh_state("history-actions");
    let now = now_secs();
    let mut first = session("s1", "Alpha task", now);
    if let Some(msg) = first.messages.last_mut() {
        msg.error = true;
        msg.text = "Gateway failed".to_owned();
    }
    state.sessions = vec![first, session("s2", "Beta task", now - 10_000)];
    state.active = 0;
    write_usage(
        &state,
        &[
            UsageEntry {
                ts: now,
                session_id: "s1".into(),
                workspace: "/projects/atlas".into(),
                provider: "opengateway".into(),
                model: "m-one".into(),
                input_tokens: 10,
                ..UsageEntry::default()
            },
            UsageEntry {
                ts: now,
                session_id: "s2".into(),
                workspace: "/projects/orbit".into(),
                provider: "opengateway".into(),
                model: "m-two".into(),
                input_tokens: 20,
                ..UsageEntry::default()
            },
        ],
    );
    state.open_history_page();
    assert_eq!(state.page(), Some(PageKind::History));
    let rows = state.history_rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].workspace, "/projects/atlas");
    assert_eq!(rows[0].model, "m-one");
    assert!(rows[0].has_errors());

    state.history_toggle_errors();
    assert_eq!(state.history_rows().len(), 1);
    assert_eq!(state.history_rows()[0].session_id, "s1");
    state.history_toggle_errors();

    state.history_set_query("beta");
    assert_eq!(state.history_rows().len(), 1);
    assert_eq!(state.history_rows()[0].session_id, "s2");
    state.history_clear_query();

    state.history_cycle_workspace();
    assert_eq!(state.history_workspace_filter(), Some("/projects/atlas"));
    assert_eq!(state.history_rows().len(), 1);
    state.history_cycle_workspace();
    assert_eq!(state.history_workspace_filter(), Some("/projects/orbit"));
    state.history_cycle_workspace();
    assert_eq!(state.history_workspace_filter(), None);

    state.history_cycle_model();
    assert_eq!(state.history_model_filter(), Some("m-one"));
    state.history_clear_filters();
    assert_eq!(state.history_rows().len(), 2);

    let forked = state.history_fork("s1").expect("forked title");
    assert!(forked.contains("(fork)"));
    assert_eq!(state.sessions.len(), 3);
    assert_eq!(state.history_rows().len(), 3);

    state.history_select_all();
    assert_eq!(state.history_selected_count(), 3);
    assert_eq!(state.history_export_selected(), 3);
    wait_for(&mut state, |s| s.status().contains("Exported 3 sessions"));
    let exports = state.data_dir.join("exports");
    let exported: Vec<_> = fs::read_dir(&exports)
        .expect("exports dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(exported.iter().any(|name| name.contains("alpha-task")));

    assert!(!state.history_delete_selected_armed_state());
    assert!(
        !state.history_delete_selected_armed(),
        "first press arms only"
    );
    assert!(state.history_delete_selected_armed_state());
    assert!(
        state.history_delete_selected_armed(),
        "second press deletes"
    );
    // Deleting the last remaining session clears it and keeps the empty chat, as /delete does.
    assert_eq!(state.sessions.len(), 1);
    assert_eq!(state.history_selected_count(), 0);

    // Recreate two sessions and open one through the page.
    state.sessions = vec![
        session("s1", "Alpha task", now),
        session("s2", "Beta task", now),
    ];
    state.active = 0;
    state.open_history_page();
    state.history_open("s2");
    assert_eq!(state.page(), None);
    assert_eq!(state.active_session().map(|s| s.id.as_str()), Some("s2"));
    drop(dir);
}

#[test]
fn artifacts_collect_from_edit_events_with_preview_copy_and_filter() {
    let (mut state, dir) = fresh_state("artifacts-page");
    let workspace = state.cwd.clone();
    let file = workspace.join("src/app.rs");
    fs::create_dir_all(workspace.join("src")).expect("src dir");
    fs::write(&file, "fn main() {\n    println!(\"hi\");\n}\n").expect("file");
    let mut edited = session("s1", "Fix app", now_secs());
    let mut msg = Msg::assistant("Edited app.rs");
    msg.tools.push(ToolNote {
        name: "write_file".into(),
        detail: "write_file src/app.rs (30 bytes)".into(),
        status: "done".into(),
        result: String::new(),
    });
    msg.tools.push(ToolNote {
        name: "replace_in_file".into(),
        detail: "replace_in_file src/denied.rs".into(),
        status: "denied".into(),
        result: String::new(),
    });
    msg.tools.push(ToolNote {
        name: "read_file".into(),
        detail: "read_file src/app.rs".into(),
        status: "done".into(),
        result: String::new(),
    });
    edited.messages.push(msg);
    state.sessions = vec![edited];
    state.active = 0;
    write_usage(
        &state,
        &[UsageEntry {
            ts: now_secs(),
            session_id: "s1".into(),
            workspace: workspace.display().to_string(),
            model: "m-one".into(),
            ..UsageEntry::default()
        }],
    );
    state.open_artifacts_page();
    assert_eq!(state.page(), Some(PageKind::Artifacts));
    let artifacts = state.artifacts();
    assert_eq!(artifacts.len(), 1);
    assert_eq!(artifacts[0].path, "src/app.rs");
    assert_eq!(artifacts[0].action, "Written");
    let preview = state.artifacts_preview().expect("preview loaded");
    assert!(preview.text.contains("fn main()"));
    assert_eq!(preview.error, None);

    let copied = install_clipboard_double();
    assert!(state.artifacts_copy_path());
    assert!(state.artifacts_copy_content());
    let copied = copied.copied();
    assert_eq!(copied.first().map(String::as_str), Some("src/app.rs"));
    assert!(copied.get(1).is_some_and(|text| text.contains("fn main()")));

    assert_eq!(state.artifacts_filter_session(), None);
    state.artifacts_cycle_session();
    assert_eq!(state.artifacts_filter_session(), Some("s1"));
    state.artifacts_cycle_session();
    assert_eq!(state.artifacts_filter_session(), None);
    drop(dir);
}

#[test]
fn skills_scan_toggle_persist_create_and_block_disabled_command() {
    let (mut state, dir) = fresh_state("skills-page");
    let workspace = state.cwd.clone();
    let skill = workspace.join(".lumen/skills/deploy/SKILL.md");
    fs::create_dir_all(skill.parent().unwrap_or(&workspace)).expect("skill dir");
    fs::write(
        &skill,
        "---\nname: deploy\ndescription: Ship the release\n---\nBody\n",
    )
    .expect("skill");
    let command = workspace.join(".claude/commands/audit.md");
    fs::create_dir_all(command.parent().unwrap_or(&workspace)).expect("command dir");
    fs::write(
        &command,
        "---\ndescription: Audit changed files\nargument-hint: <path>\n---\nAudit $ARGUMENTS\n",
    )
    .expect("command");

    state.open_skills_page();
    assert_eq!(state.page(), Some(PageKind::Skills));
    let visible = state.skills_visible();
    assert!(
        visible
            .iter()
            .any(|entry| entry.name == "deploy" && entry.kind == SkillKind::Skill)
    );
    assert!(
        visible
            .iter()
            .any(|entry| entry.name == "audit" && entry.kind == SkillKind::Command)
    );
    let (enabled, total) = state.skills_count_enabled();
    assert_eq!(enabled, total);

    let command_path = visible
        .iter()
        .find(|entry| entry.name == "audit")
        .map(|entry| entry.path.to_string_lossy().into_owned())
        .expect("audit path");
    state.skills_toggle_path(&command_path);
    assert!(state.command_is_disabled("audit"));
    assert!(state.command_is_disabled("/audit"));
    let saved = fs::read_to_string(state.data_dir.join("skills-state.json")).expect("state file");
    assert!(saved.contains("audit.md"));
    // The slash router refuses a disabled custom command.
    let before = state
        .active_session()
        .map(|s| s.messages.len())
        .unwrap_or(0);
    state.handle_command("/audit src");
    let after = state
        .active_session()
        .map(|s| s.messages.len())
        .unwrap_or(0);
    assert!(after > before);
    assert!(
        state
            .active_session()
            .and_then(|s| s.messages.last())
            .is_some_and(|m| m.text.contains("disabled on the Skills page"))
    );

    state.skills_toggle_path(&command_path);
    assert!(!state.command_is_disabled("audit"));

    let new_skill = state.skills_new(SkillKind::Skill).expect("new skill file");
    let text = fs::read_to_string(&new_skill).expect("template");
    assert!(text.contains("name: new-skill"));
    assert!(new_skill.starts_with(workspace.join(".lumen/skills")));
    let new_command = state
        .skills_new(SkillKind::Command)
        .expect("new command file");
    assert!(new_command.ends_with("new-command.md"));
    assert!(
        fs::read_to_string(&new_command)
            .unwrap_or_default()
            .contains("argument-hint:")
    );

    state.skills_cycle_filter();
    assert_eq!(state.skills_filter(), SkillFilter::Skills);
    assert!(
        state
            .skills_visible()
            .iter()
            .all(|entry| entry.kind == SkillKind::Skill)
    );
    state.skills_set_query("deploy");
    assert!(
        state
            .skills_visible()
            .iter()
            .any(|entry| entry.name == "deploy")
    );
    drop(dir);
}

#[test]
fn account_profiles_keep_keys_private_mirror_config_and_note_limits() {
    let (mut state, dir) = fresh_state("accounts-profiles");
    let saved = state
        .accounts_save_profile(
            None,
            "Work",
            "https://gw.internal/v1/",
            "sk-canary-1, sk-canary-2",
            "m/fast",
            "m/fast=Fast, m/smart=Smart",
        )
        .expect("profile id");
    assert_eq!(saved, "work");
    let rows = state.accounts_view();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].keys, 2);
    assert_eq!(rows[0].base_host, "gw.internal");
    let config_path = state.accounts_path();
    assert_eq!(config_path, state.data_dir.join("provider.json"));
    let config = fs::read_to_string(&config_path).expect("provider config");
    assert!(config.contains("sk-canary-1"));
    assert!(config.contains("\"active\": \"work\""));
    assert!(config.contains("\"opengateway\""));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&config_path)
            .map(|meta| meta.permissions().mode() & 0o777)
            .unwrap_or(0);
        assert_eq!(mode, 0o600, "provider config stays owner-only");
    }
    state.save();
    let sessions = fs::read_to_string(state.data_dir.join("sessions.json")).unwrap_or_default();
    assert!(
        !sessions.contains("sk-canary"),
        "keys never enter sessions.json"
    );

    assert_eq!(state.account_active_name(), "Work");
    let _fast = state
        .accounts_save_profile(
            None,
            "Fast lane",
            "https://fast.internal/v1",
            "sk-fast",
            "",
            "",
        )
        .expect("second profile");
    state.accounts_select("fast-lane");
    assert_eq!(state.account_active_name(), "Fast lane");
    let config = fs::read_to_string(&config_path).expect("provider config");
    assert!(config.contains("sk-fast"));
    assert!(config.contains("fast.internal"));
    let parsed: serde_json::Value = serde_json::from_str(&config).unwrap_or_default();
    let mirror = parsed
        .get("opengateway")
        .and_then(|value| value.get("api_keys"))
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        mirror,
        vec![serde_json::json!("sk-fast")],
        "mirror carries the active profile only"
    );
    assert!(
        parsed
            .get("profiles")
            .is_some_and(|p| p.get("work").is_some())
    );
    state.accounts_cycle_profile();
    assert_eq!(state.account_active_name(), "Work");
    state.accounts_remove("fast-lane");
    assert_eq!(state.accounts_profile_count(), 1);

    // Settings fields feed the same save path.
    state.show_settings_pane(SettingsPane::Agent);
    state.settings_set_text(SettingsField::AccountName, "Night");
    state.settings_set_text(SettingsField::AccountBaseUrl, "https://night.internal/v1");
    state.settings_set_text(SettingsField::AccountKeys, "sk-night");
    state.settings_set_text(SettingsField::AccountModel, "m/smart");
    state.accounts_save_form();
    assert!(state.accounts_view().iter().any(|row| row.name == "Night"));

    let notes = state.accounts_limit_note();
    assert!(notes.is_none());
    if let Some(session) = state.sessions.first_mut() {
        session.messages.push(Msg::assistant(
            "OpenGateway is rate-limited. Wait a little.",
        ));
        if let Some(msg) = session.messages.last_mut() {
            msg.error = true;
        }
    }
    let note = state.accounts_limit_note().expect("rate note");
    assert_eq!(note.kind, "Rate limit");
    if let Some(msg) = state
        .sessions
        .first_mut()
        .and_then(|s| s.messages.last_mut())
    {
        msg.text = "OpenGateway hit its usage limit. Check billing.".to_owned();
    }
    let note = state.accounts_limit_note().expect("quota note");
    assert_eq!(note.kind, "Quota");
    drop(dir);
}

#[test]
fn pages_open_scroll_clamp_and_close_on_escape() {
    let (mut state, dir) = fresh_state("pages-host");
    for kind in PageKind::ALL {
        state.open_page(kind);
        assert_eq!(state.page(), Some(kind));
        state.report_page_extent(900.0, 300.0);
        assert_eq!(state.open_page_max_scroll(), 600.0);
        state.scroll_page(-250.0);
        assert_eq!(state.page_scroll(), 250.0);
        state.scroll_page(-10_000.0);
        assert_eq!(state.page_scroll(), 600.0);
        state.scroll_page(10_000.0);
        assert_eq!(state.page_scroll(), 0.0);
        state.handle_key(lumen_input::KeyInput::Escape);
        assert_eq!(state.page(), None);
    }
    drop(dir);
}

#[test]
fn history_fork_uses_fresh_ids_and_keeps_source() {
    let (mut state, dir) = fresh_state("history-fork-ids");
    state.sessions = vec![session("s1", "Source", now_secs())];
    state.counter = 7;
    let forked = state.history_fork("s1").expect("fork");
    assert!(forked.starts_with("Source"));
    let new_id = state
        .sessions
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert!(new_id.starts_with("s8-"), "{new_id}");
    assert_ne!(new_id, fresh_session_id(8));
    assert_eq!(state.sessions[0].parent_id.as_deref(), Some("s1"));
    assert_eq!(state.sessions.len(), 2);
    assert_eq!(state.active_session().map(|s| s.id.as_str()), Some("s1"));
    drop(dir);
}
