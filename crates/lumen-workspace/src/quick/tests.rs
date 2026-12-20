//! Quick-open index and ranking tests.

use super::*;
use crate::test_dir::TestDir;
use std::time::Instant;

fn temp_dir(tag: &str) -> TestDir {
    TestDir::new(tag)
}

fn write_file(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, content);
}

#[test]
fn fallback_index_finds_nested_files_and_ignored_dotfiles() {
    let root = temp_dir("fallback");
    write_file(&root, "src/main.rs", "fn main() {}");
    write_file(&root, "crates/provider/src/lib.rs", "");
    write_file(&root, "node_modules/pkg/index.js", "");
    write_file(&root, "target/debug/out", "");
    write_file(&root, ".git/config", "");
    write_file(&root, ".env", "SECRET=1");
    write_file(&root, ".env.local", "SECRET=2");
    write_file(&root, ".github/workflows/ci.yml", "");

    let index = build_index(&root);
    assert!(index.tracked.iter().any(|p| p == "src/main.rs"));
    assert!(
        index
            .tracked
            .iter()
            .any(|p| p == "crates/provider/src/lib.rs")
    );
    assert!(!index.tracked.iter().any(|p| p.starts_with("node_modules/")));
    assert!(!index.tracked.iter().any(|p| p.starts_with("target/")));
    assert!(!index.tracked.iter().any(|p| p.starts_with(".git/")));
    assert!(!index.tracked.iter().any(|p| p.starts_with("./")));
    assert!(index.ignored.iter().any(|p| p == ".env"));
    assert!(index.ignored.iter().any(|p| p == ".env.local"));
    assert!(
        index
            .ignored
            .iter()
            .any(|p| p == ".github/workflows/ci.yml")
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn ranking_prefers_filename_match_over_parent_path() {
    let index = QuickIndex {
        tracked: vec![
            "config/provider.rs".to_string(),
            "src/config.rs".to_string(),
            "docs/readme.md".to_string(),
        ],
        ignored: Vec::new(),
        truncated: false,
    };
    let ranked = rank(&index, "config", &[], 3);
    assert_eq!(ranked.first().map(String::as_str), Some("src/config.rs"));
}

#[test]
fn multi_segment_query_matches_in_order() {
    let index = QuickIndex {
        tracked: vec![
            "crates/other/src/lib.rs".to_string(),
            "crates/provider/src/lib.rs".to_string(),
        ],
        ignored: Vec::new(),
        truncated: false,
    };
    let ranked = rank(&index, "provider/sr", &[], 5);
    assert_eq!(
        ranked.first().map(String::as_str),
        Some("crates/provider/src/lib.rs")
    );
}

#[test]
fn limit_is_respected() {
    let index = QuickIndex {
        tracked: vec![
            "src/a.rs".to_string(),
            "src/b.rs".to_string(),
            "src/c.rs".to_string(),
        ],
        ignored: Vec::new(),
        truncated: false,
    };
    assert_eq!(rank(&index, "", &[], 2).len(), 2);
    assert_eq!(rank(&index, "src", &[], 1).len(), 1);
    assert!(rank(&index, "src", &[], 0).is_empty());
}

// Golden reference: the pre-optimisation implementation.
pub(super) fn legacy_fuzzy_score(path: &str, query: &str) -> Option<i32> {
    let path = legacy_normalize_path(path);
    let query = normalize_query(query);
    if query.is_empty() {
        return Some(0);
    }
    let path_lower = path.to_ascii_lowercase();
    let segments: Vec<&str> = path_lower.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return None;
    }
    let filename = segments.last().copied().unwrap_or_default();

    if !query.contains('/') {
        return legacy_score_single(&path_lower, filename, &query);
    }

    let query_segments: Vec<&str> = query.split('/').filter(|s| !s.is_empty()).collect();
    if query_segments.is_empty() {
        return Some(0);
    }
    let mut score = 0_i32;
    let mut cursor = 0_usize;
    let last_path_segment = segments.len().saturating_sub(1);
    for (qi, qseg) in query_segments.iter().enumerate() {
        let is_last = qi + 1 == query_segments.len();
        let mut found = None;
        for (pi, pseg) in segments.iter().enumerate().skip(cursor) {
            if let Some(s) = legacy_score_segment(pseg, qseg) {
                found = Some((pi, s));
                break;
            }
        }
        let (pi, s) = found?;
        cursor = pi + 1;
        score = score.saturating_add(s);
        if pi == last_path_segment {
            score = score.saturating_add(120);
        }
        if is_last && pi == last_path_segment {
            score = score.saturating_add(180);
        }
    }
    Some(score)
}
