//! External agent session history, usage overview, import and resume state.

use std::fs;

use lumen_agent_history::Source;

use super::support::*;

fn write_fixture_home(home: &std::path::Path) {
    let projects = home.join(".claude/projects/-tmp-repo");
    fs::create_dir_all(&projects).expect("projects dir");
    let body = concat!(
        "{\"type\":\"user\",\"sessionId\":\"11111111-1111-1111-1111-111111111111\",\"cwd\":\"/tmp/repo\",\"timestamp\":\"2026-12-19T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"Review the cache policy\"}}\n",
        "{\"type\":\"assistant\",\"sessionId\":\"11111111-1111-1111-1111-111111111111\",\"cwd\":\"/tmp/repo\",\"timestamp\":\"2026-12-19T10:00:05Z\",\"requestId\":\"req_1\",\"message\":{\"id\":\"msg_1\",\"role\":\"assistant\",\"model\":\"claude-sonnet-4-5-20250929\",\"content\":[{\"type\":\"text\",\"text\":\"The cache evicts least recently used entries.\"}],\"usage\":{\"input_tokens\":100,\"output_tokens\":50,\"cache_read_input_tokens\":20}}}\n"
    );
    fs::write(
        projects.join("11111111-1111-1111-1111-111111111111.jsonl"),
        body,
    )
    .expect("transcript");
}

#[test]
fn enabling_source_scans_searches_copies_imports_and_persists_prefs() {
    let (mut state, dir) = fresh_state("agent-history");
    let clipboard = install_clipboard_double();
    let home = dir.join("home");
    write_fixture_home(&home);
    state.agent_history_test_home(home);
    assert!(state.agent_history_sessions().is_empty());

    state.set_agent_history_source(Source::Claude, true);
    assert_eq!(state.agent_history_sessions().len(), 1);
    let meta = &state.agent_history_sessions()[0];
    assert_eq!(meta.title, "Review the cache policy");
    assert_eq!(meta.model, "claude-sonnet-4-5-20250929");
    assert!(state.agent_history_prefs().allows(Source::Claude));
    assert_eq!(state.agent_history_usage().events, 1);

    state.set_agent_history_query("evicts".to_owned());
    assert_eq!(state.agent_history_hits().len(), 1);
    assert_eq!(state.agent_history_hits()[0].source, Source::Claude);
    state.set_agent_history_query("missingterm".to_owned());
    assert!(state.agent_history_hits().is_empty());

    assert!(state.copy_agent_session_resume(0));
    let copied = clipboard.copied();
    assert_eq!(
        copied.last().map(String::as_str),
        Some("claude --resume 11111111-1111-1111-1111-111111111111")
    );

    let before = state.sessions.len();
    assert!(state.import_agent_session(0));
    assert_eq!(state.sessions.len(), before + 1);
    let active = state.active_session().expect("active session");
    assert_eq!(active.title, "Review the cache policy");
    assert_eq!(active.messages.len(), 2);
    assert_eq!(active.messages[0].role, lumen_core::session::RoleKind::User);
    assert!(active.messages[1].text.contains("least recently used"));

    let prefs_file = state.data_dir.join("agent-history.json");
    let saved = fs::read_to_string(&prefs_file).expect("prefs written");
    assert!(saved.contains("claude"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&prefs_file)
            .expect("meta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn disabling_source_drops_rows_and_usage() {
    let (mut state, dir) = fresh_state("agent-history-off");
    let home = dir.join("home");
    write_fixture_home(&home);
    state.agent_history_test_home(home);
    state.set_agent_history_source(Source::Claude, true);
    assert_eq!(state.agent_history_sessions().len(), 1);
    state.set_agent_history_source(Source::Claude, false);
    assert!(state.agent_history_sessions().is_empty());
    assert_eq!(state.agent_history_usage().events, 0);
    assert!(!state.import_agent_session(0));
    assert!(!state.copy_agent_session_resume(0));
}

#[test]
fn rate_polling_defaults_off_and_chip_is_empty_without_readings() {
    let (mut state, dir) = fresh_state("agent-history-limits");
    state.agent_history_test_home(dir.join("home"));
    state.open_agent_history();
    assert!(!state.agent_history_prefs().rate_limit_polling);
    state.refresh_agent_limits();
    assert!(state.agent_history_limits().is_empty());
    assert!(state.agent_history_chip().is_none());
}

#[test]
fn cached_rate_limits_restore_and_feed_the_status_chip() {
    let (mut state, _dir) = fresh_state("agent-history-cache");
    let cache_dir = state.data_dir.join("usage-cache");
    fs::create_dir_all(&cache_dir).expect("cache dir");
    let body = r#"[{"provider":"claude","plan":"max","windows":[{"id":"five_hour","name":"5h","used_percent":82.0,"window_minutes":300,"resets_at":1797778800}],"updated_at":100,"status":"ok","error":null,"failure_kind":null,"retry_at":null,"source":"oauth","credits":null}]"#;
    fs::write(cache_dir.join("rate-limits.json"), body).expect("cache file");
    state.open_agent_history();
    assert_eq!(state.agent_history_limits().len(), 1);
    let chip = state.agent_history_chip().expect("chip data");
    assert_eq!(chip.provider, "claude");
    assert_eq!(chip.plan.as_deref(), Some("max"));
    assert_eq!(chip.text, "82%");
    assert!(chip.warning);
    assert_eq!(chip.soonest_reset, Some(1_797_778_800));
}
