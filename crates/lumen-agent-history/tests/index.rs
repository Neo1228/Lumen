#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod common;

use common::{all_prefs, fixture_home, limits};
use lumen_agent_history::index::MAX_DOC_BYTES;
use lumen_agent_history::{
    ScanLimits, SearchIndex, Source, SourcePrefs, build_index, load_index, scan_source,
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

/// A home with one Claude session per `(id, day, text)`.
fn claude_home(tag: &str, sessions: &[(&str, u32, &str)]) -> TestDir {
    let home = TestDir::new(tag);
    let dir = home.path().join(".claude/projects/p");
    std::fs::create_dir_all(&dir).expect("dir");
    for (id, day, text) in sessions {
        let line = serde_json::json!({
            "type": "user", "sessionId": id, "cwd": "/w",
            "timestamp": format!("2026-12-{day:02}T10:00:00Z"),
            "message": {"role": "user", "content": text},
        });
        std::fs::write(dir.join(format!("{id}.jsonl")), format!("{line}\n")).expect("session");
    }
    home
}

fn claude_prefs() -> SourcePrefs {
    let mut prefs = SourcePrefs::default();
    prefs.set_enabled(Source::Claude, true);
    prefs
}

fn ids(index: &SearchIndex, query: &str) -> Vec<String> {
    let hits = index.search(query, 10);
    hits.into_iter().map(|hit| hit.session_id).collect()
}

#[test]
fn index_persists_and_is_private() {
    let home = fixture_home();
    let temp = TestDir::new("index-roundtrip");
    let index = build_index(&home, temp.path(), &all_prefs(), &limits());
    let loaded = load_index(temp.path());
    assert_eq!(loaded, index);
    assert_eq!(ids(&loaded, "eviction"), ids(&index, "eviction"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = lumen_agent_history::index_path(temp.path());
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let again = build_index(&home, temp.path(), &all_prefs(), &limits());
    assert_eq!(again.doc_count(), 7);
    assert!(!again.search("eviction", 5).is_empty());
}

#[test]
fn words_are_found_inside_longer_ones_in_every_script() {
    let home = claude_home(
        "index-cjk-home",
        &[
            ("ko", 10, "어제부터 빌드가 실패했습니다. 오류를 고쳐 주세요"),
            (
                "jamo",
                11,
                "\u{1109}\u{1165}\u{11af}\u{110c}\u{1165}\u{11bc}을 바꿨다",
            ),
            ("zh", 12, "请修复登录页面的错误信息"),
            ("ja", 13, "設定ファイルを読み込めません"),
            ("fr", 14, "\u{c9}CHEC du chargement"),
        ],
    );
    let temp = TestDir::new("index-cjk");
    let index = build_index(
        home.path(),
        temp.path(),
        &claude_prefs(),
        &ScanLimits::default(),
    );
    for (query, id) in [
        ("빌드", "ko"),
        ("오류", "ko"),
        ("실패했", "ko"),
        ("오류, 빌드", "ko"),
        ("설정", "jamo"),
        ("登录", "zh"),
        ("错误信息", "zh"),
        ("错", "zh"),
        ("ファイル", "ja"),
        ("\u{e9}chec", "fr"),
        ("CHARGE", "fr"),
    ] {
        assert_eq!(ids(&index, query), [id], "{query}");
    }
    assert!(ids(&index, "빌드 登录").is_empty(), "every word must occur");
    // Nothing a query holds is read as a pattern or as query syntax.
    for query in ["%", "_", "a", "\"", "* OR", "NEAR(", "'; DROP TABLE docs"] {
        assert!(ids(&index, query).is_empty(), "{query}");
    }
}

#[test]
fn the_end_of_a_long_session_is_found() {
    let filler = "단어 filler ".repeat(MAX_DOC_BYTES / 8);
    let text = format!("처음낱말 {filler} 마지막낱말");
    let home = claude_home("index-long-home", &[("long", 10, &text)]);
    let temp = TestDir::new("index-long");
    let index = build_index(
        home.path(),
        temp.path(),
        &claude_prefs(),
        &ScanLimits::default(),
    );
    assert_eq!(ids(&index, "처음낱말"), ["long"]);
    assert_eq!(ids(&index, "마지막낱말"), ["long"]);
    let size = std::fs::metadata(lumen_agent_history::index_path(temp.path())).expect("meta");
    assert!(size.len() < 4 * MAX_DOC_BYTES as u64, "{}", size.len());
}

#[test]
fn title_matches_come_first_then_the_newest() {
    let long = format!("{} cache", "other words ".repeat(40));
    let home = claude_home(
        "index-order-home",
        &[
            ("title", 10, "cache eviction"),
            ("older", 11, &long),
            ("newer", 12, &long),
        ],
    );
    let temp = TestDir::new("index-order");
    let index = build_index(
        home.path(),
        temp.path(),
        &claude_prefs(),
        &ScanLimits::default(),
    );
    assert_eq!(ids(&index, "cache"), ["title", "newer", "older"]);
    assert_eq!(index.search("cache", 1).len(), 1);
}

#[test]
fn a_refresh_follows_changes_and_erases_what_is_gone() {
    let first = [
        ("one", 10, "alphaword kept"),
        ("two", 11, "secretword gone"),
    ];
    let home = claude_home("index-refresh-home", &first);
    let temp = TestDir::new("index-refresh");
    let build =
        |prefs: &SourcePrefs| build_index(home.path(), temp.path(), prefs, &ScanLimits::default());
    assert_eq!(build(&claude_prefs()).doc_count(), 2);
    let dir = home.path().join(".claude/projects/p");
    std::fs::remove_file(dir.join("two.jsonl")).expect("remove");
    let changed = std::fs::read_to_string(dir.join("one.jsonl")).expect("read");
    let changed = changed
        .replace("alphaword", "betaword")
        .replace("12-10", "12-15");
    std::fs::write(dir.join("one.jsonl"), changed).expect("write");
    let index = build(&claude_prefs());
    assert_eq!(ids(&index, "betaword"), ["one"]);
    assert!(ids(&index, "alphaword").is_empty() && ids(&index, "secretword").is_empty());
    let raw = std::fs::read(lumen_agent_history::index_path(temp.path())).expect("raw");
    assert!(
        !raw.windows(10).any(|w| w == b"secretword"),
        "erased text stays in the file"
    );
    assert_eq!(build(&SourcePrefs::default()).doc_count(), 0);
}

#[test]
fn a_damaged_or_older_index_is_rebuilt() {
    let home = claude_home("index-damaged-home", &[("one", 10, "alphaword")]);
    let temp = TestDir::new("index-damaged");
    let path = lumen_agent_history::index_path(temp.path());
    std::fs::create_dir_all(path.parent().expect("dir")).expect("dir");
    let old = path.with_extension("json");
    std::fs::write(&old, "{}").expect("old");
    std::fs::write(
        &path,
        b"not a database, but longer than the header of one".repeat(9),
    )
    .expect("damaged");
    assert_eq!(load_index(temp.path()).doc_count(), 0);
    let index = build_index(
        home.path(),
        temp.path(),
        &claude_prefs(),
        &ScanLimits::default(),
    );
    assert_eq!(ids(&index, "alphaword"), ["one"]);
    assert!(!old.exists(), "the earlier index is removed");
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
