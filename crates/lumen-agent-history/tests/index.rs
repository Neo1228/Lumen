#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod common;

use common::{all_prefs, fixture_home, limits};
use lumen_agent_history::{
    ScanLimits, Source, SourcePrefs, build_index, load_index, save_index, scan_source,
};
use lumen_common::testutil::TestDir;
use lumen_core::session::{Msg, RoleKind};

#[test]
fn index_searches_titles_and_message_text() {
    let home = fixture_home();
    let temp = TestDir::new("index");
    let index = build_index(&home, temp.path(), &all_prefs(), &limits());
    assert_eq!(index.doc_count(), 7);
    let hits = index.search("eviction", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source, Source::Claude);
    let hits = index.search("token delta", 10);
    assert!(hits.iter().any(|hit| hit.source == Source::Codex));
    let hits = index.search("checklist", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source, Source::Gemini);
    let hits = index.search("stale cache", 10);
    assert!(hits.iter().any(|hit| hit.source == Source::Copilot));
    let hits = index.search("index bounds", 10);
    assert!(hits.iter().any(|hit| hit.source == Source::Cursor));
    assert!(index.search("nonexistentterm", 10).is_empty());
    assert!(index.search("", 10).is_empty());
}

#[test]
fn index_round_trips_and_is_private() {
    let home = fixture_home();
    let temp = TestDir::new("index-roundtrip");
    let index = build_index(&home, temp.path(), &all_prefs(), &limits());
    save_index(temp.path(), &index).expect("index saves");
    let loaded = load_index(temp.path());
    assert_eq!(loaded, index);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = lumen_agent_history::index_path(temp.path());
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let again = build_index(&home, temp.path(), &all_prefs(), &limits());
    assert_eq!(again.doc_count(), index.doc_count());
    assert!(!again.search("eviction", 5).is_empty());
}

#[test]
fn index_respects_opt_in_and_bounds_tokens() {
    let home = fixture_home();
    let temp = TestDir::new("index-prefs");
    let mut prefs = SourcePrefs::default();
    prefs.set_enabled(Source::Claude, true);
    let index = build_index(&home, temp.path(), &prefs, &limits());
    assert_eq!(index.doc_count(), 1);
    let doc = &index.docs[0];
    assert!(doc.tokens.len() <= lumen_agent_history::index::MAX_TOKENS_PER_DOC);
    assert!(
        doc.tokens
            .iter()
            .all(|token| token.chars().count() <= lumen_agent_history::index::MAX_TOKEN_CHARS)
    );
    // Long token is capped, short token dropped.
    let tokens = lumen_agent_history::index::tokenize("a abcdefghijklmnopqrstuvwxyz0123456789");
    assert_eq!(tokens, vec!["abcdefghijklmnopqrstuvwxyz012345".to_owned()]);
}

#[test]
fn search_hit_ordering_prefers_higher_hits_then_newer() {
    let temp = TestDir::new("index-order");
    let home = TestDir::new("index-order-home");
    std::fs::create_dir_all(home.path().join(".claude/projects/p")).expect("dir");
    let older = r#"{"type":"user","sessionId":"old","cwd":"/w","timestamp":"2026-12-18T10:00:00Z","message":{"role":"user","content":"cache cache old"}}"#;
    let newer = r#"{"type":"user","sessionId":"new","cwd":"/w","timestamp":"2026-12-19T10:00:00Z","message":{"role":"user","content":"cache new"}}"#;
    std::fs::write(
        home.path().join(".claude/projects/p/old.jsonl"),
        format!("{older}\n"),
    )
    .expect("old");
    std::fs::write(
        home.path().join(".claude/projects/p/new.jsonl"),
        format!("{newer}\n"),
    )
    .expect("new");
    let mut prefs = SourcePrefs::default();
    prefs.set_enabled(Source::Claude, true);
    let index = build_index(home.path(), temp.path(), &prefs, &ScanLimits::default());
    let hits = index.search("cache", 10);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].session_id, "old");
    assert!(hits[0].score >= hits[1].score);
}

#[test]
fn discarded_transcript_does_not_break_index() {
    let home = fixture_home();
    let sessions = scan_source(&home, Source::Claude, &limits());
    assert!(!sessions.is_empty());
    let imported = lumen_agent_history::load_transcript(&sessions[0], &limits()).expect("loads");
    assert!(!imported.messages.is_empty());
    let msgs: Vec<&Msg> = imported.messages.iter().collect();
    assert!(msgs.iter().any(|msg| msg.role == RoleKind::User));
}
