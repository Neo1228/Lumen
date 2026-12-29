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

    let before = state.chats.sessions.len();
    assert!(state.import_agent_session(0));
    assert_eq!(state.chats.sessions.len(), before + 1);
    let active = state.active_session().expect("active session");
    assert_eq!(active.title, "Review the cache policy");
    assert_eq!(active.messages.len(), 2);
    assert_eq!(active.messages[0].role, lumen_core::session::RoleKind::User);
    assert!(active.messages[1].text.contains("least recently used"));

    let prefs_file = state.host.data_dir.join("agent-history.json");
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
fn history_page_cli_mode_lists_filters_and_searches_sessions() {
    let (mut state, dir) = fresh_state("history-cli");
    let home = dir.join("home");
    write_fixture_home(&home);
    state.agent_history_test_home(home);
    state.set_agent_history_source(Source::Claude, true);

    state.set_history_cli_mode(true);
    assert_eq!(state.history_cli_enabled_sources(), vec![Source::Claude]);
    let rows = state.history_cli_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Review the cache policy");

    // Typed text searches the CLI sessions, not the chats.
    state.history_set_query("evicts");
    assert_eq!(state.history_query(), "evicts");
    let rows = state.history_cli_rows();
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].preview.is_empty());
    state.history_set_query("missingterm");
    assert!(state.history_cli_rows().is_empty());
    state.history_clear_query();

    state.history_cli_cycle_source();
    assert_eq!(state.history_cli_source(), Some(Source::Claude));
    state.history_cli_cycle_source();
    assert_eq!(state.history_cli_source(), None);
    state.set_history_cli_mode(false);
    assert_eq!(state.history_query(), "");
}
