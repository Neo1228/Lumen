#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod common;

use common::{
    TempDir, all_prefs, assert_golden, fixture_home, limits, normalized_meta, write_file,
};
use lumen_agent_history::{
    ScanLimits, Source, fork_recipe, load_transcript, resume_recipe, scan, scan_source,
};
use lumen_core::session::RoleKind;

#[test]
fn fixture_home_yields_all_enabled_sources_in_golden_order() {
    let home = fixture_home();
    let sessions = scan(&home, &all_prefs(), &limits());
    assert!(sessions.iter().all(|meta| meta.updated > 0));
    let mut rows: Vec<serde_json::Value> = sessions
        .iter()
        .map(|meta| normalized_meta(meta, &home))
        .collect();
    rows.sort_by(|a, b| {
        let key = |value: &serde_json::Value| {
            (
                value["source"].as_str().unwrap_or("").to_owned(),
                value["id"].as_str().unwrap_or("").to_owned(),
            )
        };
        key(a).cmp(&key(b))
    });
    assert_golden("sessions.json", &serde_json::Value::Array(rows));
    let sources: std::collections::BTreeSet<Source> =
        sessions.iter().map(|meta| meta.source).collect();
    for source in Source::ALL {
        assert!(sources.contains(&source), "missing source {source:?}");
    }
}

#[test]
fn opt_out_prefs_read_nothing() {
    let home = fixture_home();
    let prefs = lumen_agent_history::SourcePrefs::default();
    assert!(scan(&home, &prefs, &limits()).is_empty());
}

#[test]
fn claude_transcript_imports_text_tools_and_usage() {
    let home = fixture_home();
    let sessions = scan_source(&home, Source::Claude, &limits());
    assert_eq!(sessions.len(), 1);
    let meta = &sessions[0];
    assert_eq!(meta.title, "Cache eviction review");
    assert_eq!(meta.model, "claude-opus-4-5-20251101");
    assert_eq!(meta.message_count, 3);
    assert_eq!(meta.branch.as_deref(), Some("feature/cache"));
    let imported = load_transcript(meta, &limits()).expect("transcript loads");
    assert_eq!(imported.messages.len(), 3);
    assert_eq!(imported.messages[0].role, RoleKind::User);
    assert!(imported.messages[0].text.contains("cache eviction policy"));
    assert_eq!(imported.messages[1].role, RoleKind::Assistant);
    assert_eq!(imported.messages[1].tools.len(), 1);
    assert_eq!(imported.messages[1].tools[0].name, "Read");
    assert!(imported.messages[1].tokens > 0);
    assert_eq!(imported.messages[0].timestamp, 1_797_674_400);
    let session = imported.into_lumen_session("new-id", 123);
    assert_eq!(session.id, "new-id");
    assert_eq!(session.title, "Cache eviction review");
}

#[test]
fn codex_transcript_uses_session_index_title_and_messages() {
    let home = fixture_home();
    let sessions = scan_source(&home, Source::Codex, &limits());
    assert_eq!(sessions.len(), 1);
    let meta = &sessions[0];
    assert_eq!(meta.id, "22222222-2222-2222-2222-222222222222");
    assert_eq!(meta.title, "Token delta explanation");
    assert_eq!(meta.model, "gpt-5.4");
    assert_eq!(meta.message_count, 2);
    assert!(meta.tokens >= 2900);
    let imported = load_transcript(meta, &limits()).expect("transcript loads");
    let texts: Vec<&str> = imported.messages.iter().map(|m| m.text.as_str()).collect();
    assert!(texts.iter().any(|text| text.contains("token delta logic")));
    assert!(texts.iter().any(|text| text.contains("cumulative usage")));
}

#[test]
fn gemini_json_and_jsonl_transcripts_parse() {
    let home = fixture_home();
    let sessions = scan_source(&home, Source::Gemini, &limits());
    assert_eq!(sessions.len(), 2);
    let json = sessions
        .iter()
        .find(|meta| meta.id == "33333333-3333-3333-3333-333333333333")
        .expect("json session");
    assert_eq!(json.model, "gemini-2.5-pro");
    assert_eq!(json.tokens, 1040);
    let imported = load_transcript(json, &limits()).expect("gemini json loads");
    assert_eq!(imported.messages.len(), 2);
    assert_eq!(
        imported.messages[1].text,
        "The pull request adds a cache index."
    );
    let jsonl = sessions
        .iter()
        .find(|meta| meta.id == "77777777-7777-7777-7777-777777777777")
        .expect("jsonl session");
    assert_eq!(jsonl.title, "Run the release checklist");
    assert_eq!(jsonl.tokens, 400);
    let imported = load_transcript(jsonl, &limits()).expect("gemini jsonl loads");
    assert_eq!(imported.messages.len(), 2);
    assert_eq!(imported.messages[1].text, "Checklist complete.");
}

#[test]
fn copilot_transcript_and_cumulative_tokens() {
    let home = fixture_home();
    let sessions = scan_source(&home, Source::Copilot, &limits());
    assert_eq!(sessions.len(), 1);
    let meta = &sessions[0];
    assert_eq!(meta.title, "Copilot cache cleanup");
    assert_eq!(meta.model, "claude-sonnet-4.5");
    assert_eq!(meta.message_count, 2);
    assert_eq!(meta.tokens, 2050);
    let imported = load_transcript(meta, &limits()).expect("copilot loads");
    assert_eq!(imported.messages.len(), 2);
    assert!(imported.messages[0].text.contains("stale cache entries"));
}

#[test]
fn cursor_transcript_unwraps_user_query() {
    let home = fixture_home();
    let sessions = scan_source(&home, Source::Cursor, &limits());
    assert_eq!(sessions.len(), 1);
    let meta = &sessions[0];
    assert_eq!(meta.id, "55555555-5555-5555-5555-555555555555");
    assert_eq!(meta.title, "Audit the session index bounds");
    assert_eq!(meta.model, "claude-sonnet-4.5");
    let imported = load_transcript(meta, &limits()).expect("cursor loads");
    assert_eq!(imported.messages.len(), 2);
    assert_eq!(imported.messages[0].text, "Audit the session index bounds");
}

#[test]
fn resume_recipes_match_cli_spellings() {
    let home = fixture_home();
    let sessions = scan(&home, &all_prefs(), &limits());
    for meta in &sessions {
        let recipe = resume_recipe(meta);
        let command = recipe.display_command();
        match meta.source {
            Source::Claude => assert_eq!(command, format!("claude --resume {}", meta.id)),
            Source::Codex => assert_eq!(command, format!("codex resume {}", meta.id)),
            Source::OpenCode => assert_eq!(command, format!("opencode --session {}", meta.id)),
            Source::Gemini => assert_eq!(command, format!("gemini --resume {}", meta.id)),
            Source::Copilot => assert_eq!(command, format!("copilot --resume={}", meta.id)),
            Source::Cursor => assert_eq!(command, format!("cursor-agent --resume {}", meta.id)),
        }
    }
    let claude = sessions
        .iter()
        .find(|meta| meta.source == Source::Claude)
        .expect("claude session");
    let fork = fork_recipe(claude).expect("claude fork recipe");
    assert!(fork.args.contains(&"--fork-session".to_owned()));
}

#[test]
fn opencode_sqlite_v1_is_scanned_and_read_only() {
    let temp = TempDir::new("opencode");
    let home = temp.path();
    let db_path = home.join(".local/share/opencode/opencode.db");
    std::fs::create_dir_all(db_path.parent().expect("parent")).expect("dir");
    {
        let conn = rusqlite::Connection::open(&db_path).expect("db opens");
        conn.execute_batch(
            "CREATE TABLE session (id TEXT PRIMARY KEY, title TEXT, directory TEXT, model TEXT, \
             parent_id TEXT, time_created INTEGER, time_updated INTEGER, tokens_input INTEGER, \
             tokens_output INTEGER, tokens_reasoning INTEGER, tokens_cache_read INTEGER, \
             tokens_cache_write INTEGER, cost REAL);
             CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
             CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, session_id TEXT, time_created INTEGER, data TEXT);",
        )
        .expect("schema");
        conn.execute(
            "INSERT INTO session VALUES ('ses_v1', 'Cache design', '/tmp/fixture-repo', \
             '{\"id\":\"claude-sonnet-4-5\"}', NULL, 1797670000000, 1797670500000, 1000, 200, 0, 300, 50, 0.25)",
            [],
        )
        .expect("session row");
        conn.execute(
            "INSERT INTO message VALUES ('m1', 'ses_v1', 1797670000000, '{\"role\":\"user\"}')",
            [],
        )
        .expect("message row");
        conn.execute(
            "INSERT INTO part VALUES ('p1', 'm1', 'ses_v1', 1797670000000, '{\"type\":\"text\",\"text\":\"Design the cache index\"}')",
            [],
        )
        .expect("part row");
        conn.execute(
            "INSERT INTO message VALUES ('m2', 'ses_v1', 1797670100000, '{\"role\":\"assistant\"}')",
            [],
        )
        .expect("message row");
        conn.execute(
            "INSERT INTO part VALUES ('p2', 'm2', 'ses_v1', 1797670100000, '{\"type\":\"text\",\"text\":\"Use a bounded postings map.\"}')",
            [],
        )
        .expect("part row");
    }
    let before = std::fs::metadata(&db_path).expect("meta").len();
    let sessions = scan_source(home, Source::OpenCode, &limits());
    assert_eq!(sessions.len(), 1);
    let meta = &sessions[0];
    assert_eq!(meta.id, "ses_v1");
    assert_eq!(meta.title, "Cache design");
    assert_eq!(meta.model, "claude-sonnet-4-5");
    assert_eq!(meta.tokens, 1550);
    assert_eq!(meta.message_count, 2);
    let imported = load_transcript(meta, &limits()).expect("opencode loads");
    assert_eq!(imported.messages.len(), 2);
    assert_eq!(imported.messages[1].text, "Use a bounded postings map.");
    assert_eq!(std::fs::metadata(&db_path).expect("meta").len(), before);
}

#[test]
fn codex_state_sqlite_threads_backfill_meta() {
    let temp = TempDir::new("codex-sqlite");
    let home = temp.path();
    let db_path = home.join(".codex/state_5.sqlite");
    std::fs::create_dir_all(db_path.parent().expect("parent")).expect("dir");
    {
        let conn = rusqlite::Connection::open(&db_path).expect("db opens");
        conn.execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL, \
             created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, source TEXT NOT NULL, \
             model_provider TEXT NOT NULL, cwd TEXT NOT NULL, title TEXT);",
        )
        .expect("schema");
        conn.execute(
            "INSERT INTO threads VALUES ('99999999-9999-9999-9999-999999999999', \
             '/nonexistent/rollout.jsonl', 1797670000000, 1797671000000, 'cli', 'openai', \
             '/tmp/fixture-repo', 'SQLite thread title')",
            [],
        )
        .expect("thread row");
    }
    write_file(
        home,
        ".codex/session_index.jsonl",
        b"{\"id\":\"99999999-9999-9999-9999-999999999999\",\"thread_name\":\"Indexed name\"}\n",
    );
    let sessions = scan_source(home, Source::Codex, &limits());
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, "99999999-9999-9999-9999-999999999999");
    assert_eq!(sessions[0].title, "Indexed name");
    assert_eq!(
        sessions[0].cwd.as_deref(),
        Some(std::path::Path::new("/tmp/fixture-repo"))
    );
    assert_eq!(
        sessions[0].sqlite_key.as_deref(),
        Some("99999999-9999-9999-9999-999999999999")
    );
    assert_eq!(sessions[0].updated, 1_797_671_000);
}

#[test]
fn limits_bound_discovery() {
    let home = fixture_home();
    let small = ScanLimits {
        max_sessions: 1,
        ..ScanLimits::default()
    };
    for source in Source::ALL {
        assert!(scan_source(&home, source, &small).len() <= 1);
    }
}
