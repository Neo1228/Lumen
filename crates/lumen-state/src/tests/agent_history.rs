//! External agent session history, usage overview, import and resume state.

use std::fs;
use std::time::{Duration, Instant};

use lumen_agent_history::Source;

use super::support::*;

fn settle(state: &mut crate::State) {
    state.settle_background_jobs(Duration::from_secs(30));
}

/// Many transcripts, so reading them is real work.
fn write_large_home(home: &std::path::Path) {
    let projects = home.join(".claude/projects/-tmp-repo");
    fs::create_dir_all(&projects).expect("projects dir");
    let filler = "cache policy ".repeat(400);
    for n in 0..300 {
        let id = format!("22222222-2222-2222-2222-{n:012}");
        let body = format!(
            "{{\"type\":\"user\",\"sessionId\":\"{id}\",\"cwd\":\"/tmp/repo\",\"timestamp\":\"2026-12-19T10:00:00Z\",\"message\":{{\"role\":\"user\",\"content\":\"{filler}\"}}}}\n"
        );
        fs::write(projects.join(format!("{id}.jsonl")), body).expect("transcript");
    }
}

#[test]
fn opening_the_usage_pane_never_waits_for_the_scan() {
    let (mut state, dir) = fresh_state("agent-history-slow");
    let home = dir.join("home");
    write_large_home(&home);
    state.agent_history_test_home(home);
    state.set_agent_history_source(Source::Claude, true);
    settle(&mut state);
    let count = state.agent_history_sessions().len();
    let data_dir = state.host.data_dir.clone();
    drop(state);

    let mut state = crate::State::new_with_data_dir(data_dir);
    state.agent_history_test_home(dir.join("home"));
    lumen_core::jobs::set_worker_start_delay(Duration::from_millis(500));
    let started = Instant::now();
    state.open_agent_history();
    state.set_agent_history_query("cache".to_owned());
    state.tick();
    let took = started.elapsed();
    let busy = state.agent_history_busy();
    // A refresh asked for during the scan is kept for after it.
    state.agent_history_refresh();
    lumen_core::jobs::set_worker_start_delay(Duration::ZERO);
    assert!(took < Duration::from_millis(50), "{took:?}");
    assert!(busy);
    assert!(!state.agent_history_notice().is_empty(), "busy is visible");
    settle(&mut state);
    assert!(!state.agent_history_busy());
    assert_eq!(state.agent_history_sessions().len(), count);
    assert!(!state.agent_history_hits().is_empty());
}

#[test]
fn an_older_search_answer_never_replaces_a_newer_query() {
    let (mut state, dir) = fresh_state("agent-history-order");
    let home = dir.join("home");
    write_fixture_home(&home);
    state.agent_history_test_home(home);
    state.set_agent_history_source(Source::Claude, true);
    settle(&mut state);
    lumen_core::jobs::set_worker_start_delay(Duration::from_millis(100));
    state.set_agent_history_query("evicts".to_owned());
    state.set_agent_history_query("missingterm".to_owned());
    lumen_core::jobs::set_worker_start_delay(Duration::ZERO);
    settle(&mut state);
    assert!(state.agent_history_hits().is_empty());
}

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
    settle(&mut state);
    assert_eq!(state.agent_history_sessions().len(), 1);
    let meta = &state.agent_history_sessions()[0];
    assert_eq!(meta.title, "Review the cache policy");
    assert_eq!(meta.model, "claude-sonnet-4-5-20250929");
    assert!(state.agent_history_prefs().allows(Source::Claude));
    assert_eq!(state.agent_history_usage().events, 1);

    state.set_agent_history_query("evicts".to_owned());
    settle(&mut state);
    assert_eq!(state.agent_history_hits().len(), 1);
    assert_eq!(state.agent_history_hits()[0].source, Source::Claude);
    state.set_agent_history_query("missingterm".to_owned());
    settle(&mut state);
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
    settle(&mut state);

    state.set_history_cli_mode(true);
    assert_eq!(state.history_cli_enabled_sources(), vec![Source::Claude]);
    let rows = state.history_cli_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Review the cache policy");

    // Typed text searches the CLI sessions, not the chats.
    state.history_set_query("evicts");
    settle(&mut state);
    assert_eq!(state.history_query(), "evicts");
    let rows = state.history_cli_rows();
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].preview.is_empty());
    state.history_set_query("missingterm");
    settle(&mut state);
    assert!(state.history_cli_rows().is_empty());
    state.history_clear_query();

    state.history_cli_cycle_source();
    assert_eq!(state.history_cli_source(), Some(Source::Claude));
    state.history_cli_cycle_source();
    assert_eq!(state.history_cli_source(), None);
    state.set_history_cli_mode(false);
    assert_eq!(state.history_query(), "");
}
