//! State tests: usage ledger and Stats page, Session history filters and actions, Artifacts
//! collection and preview, Skills discovery/toggles/creation, Account profiles, and page hosting.

use std::fs;

use lumen_core::session::fresh_session_id;
use lumen_core::timeutil::now_secs;

use super::support::*;
use crate::model::{Msg, Session};
use crate::stats::usage_path;
use crate::*;

fn session(id: &str, title: &str, updated: u64) -> Session {
    Session {
        extra: Default::default(),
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

#[test]
fn usage_ledger_feeds_stats_totals_models_ranges_and_csv() {
    let (mut state, dir) = fresh_state("stats-ledger");
    state.models.provider = "opengateway".into();
    state.models.model = "deepseek/deepseek-v4.1-flash-eco".into();
    state.record_usage_event("s", 1_000, 200, 300, 0.25);
    state.models.model = "amazon/ergo-1.0-ultrafast".into();
    state.record_usage_event("s", 400, 100, 0, 0.05);
    let ledger = usage_path(&state.host.data_dir);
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
    assert_eq!(config_path, state.host.data_dir.join("provider.json"));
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
    let sessions =
        fs::read_to_string(state.host.data_dir.join("sessions.json")).unwrap_or_default();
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
    if let Some(session) = state.chats.sessions.first_mut() {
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
        .chats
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
fn history_fork_uses_fresh_ids_and_keeps_source() {
    let (mut state, dir) = fresh_state("history-fork-ids");
    state.chats.sessions = vec![session("s1", "Source", now_secs())];
    state.chats.set_serial(7);
    let forked = state.history_fork("s1").expect("fork");
    assert!(forked.starts_with("Source"));
    let new_id = state
        .chats
        .sessions
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert!(new_id.starts_with("s8-"), "{new_id}");
    assert_ne!(new_id, fresh_session_id(8));
    assert_eq!(state.chats.sessions[0].parent_id.as_deref(), Some("s1"));
    assert_eq!(state.chats.sessions.len(), 2);
    assert_eq!(state.active_session().map(|s| s.id.as_str()), Some("s1"));
    drop(dir);
}
