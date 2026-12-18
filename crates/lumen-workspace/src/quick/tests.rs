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
    };
    let ranked = rank(&index, "provider/sr", &[], 5);
    assert_eq!(
        ranked.first().map(String::as_str),
        Some("crates/provider/src/lib.rs")
    );
}

#[test]
fn recency_promotes_on_empty_and_equal_query() {
    let index = QuickIndex {
        tracked: vec![
            "src/a.rs".to_string(),
            "src/b.rs".to_string(),
            "other/c.rs".to_string(),
        ],
        ignored: Vec::new(),
    };
    let recent = vec!["src/b.rs".to_string(), "src/a.rs".to_string()];
    let empty = rank(&index, "", &recent, 3);
    assert_eq!(
        empty,
        vec![
            "src/b.rs".to_string(),
            "src/a.rs".to_string(),
            "other/c.rs".to_string()
        ]
    );
    let fuzzy = rank(&index, "src", &recent, 3);
    assert_eq!(fuzzy.first().map(String::as_str), Some("src/b.rs"));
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
    };
    assert_eq!(rank(&index, "", &[], 2).len(), 2);
    assert_eq!(rank(&index, "src", &[], 1).len(), 1);
    assert!(rank(&index, "src", &[], 0).is_empty());
}

#[test]
fn ignored_entry_ranks_after_tracked_unless_strong_filename_match() {
    let index = QuickIndex {
        tracked: vec!["src/env_config.rs".to_string()],
        ignored: vec![".env".to_string(), ".envrc".to_string()],
    };
    let ranked = rank(&index, "env", &[], 3);
    assert_eq!(ranked.first().map(String::as_str), Some(".env"));
    assert_eq!(ranked.get(1).map(String::as_str), Some("src/env_config.rs"));
    assert_eq!(ranked.last().map(String::as_str), Some(".envrc"));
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

fn legacy_score_single(path_lower: &str, filename: &str, query: &str) -> Option<i32> {
    let segments: Vec<&str> = path_lower.split('/').filter(|s| !s.is_empty()).collect();
    let length_penalty = i32::try_from(filename.chars().count()).unwrap_or(0) / 8;
    let clean_filename = filename.trim_start_matches('.');

    if clean_filename == query {
        return Some(1000 - length_penalty);
    }
    if clean_filename.starts_with(query) {
        return Some(820 - length_penalty);
    }
    if let Some(pos) = clean_filename.find(query) {
        let pos = i32::try_from(pos).unwrap_or(0);
        return Some(620 - pos.min(100) - length_penalty);
    }
    for segment in segments.iter().take(segments.len().saturating_sub(1)) {
        if segment.starts_with(query) {
            return Some(420);
        }
    }
    for segment in &segments {
        if segment.contains(query) {
            return Some(320);
        }
    }
    if path_lower.contains(query) {
        return Some(220);
    }
    if legacy_is_subsequence(filename, query) {
        return Some(160);
    }
    if legacy_is_subsequence(path_lower, query) {
        return Some(90);
    }
    None
}

fn legacy_score_segment(segment: &str, query: &str) -> Option<i32> {
    if segment == query {
        Some(500)
    } else if segment.starts_with(query) {
        Some(400)
    } else if segment.contains(query) {
        Some(320)
    } else if legacy_is_subsequence(segment, query) {
        Some(140)
    } else {
        None
    }
}

fn legacy_normalize_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches("./");
    path.trim_start_matches('/').to_string()
}

fn legacy_is_subsequence(haystack: &str, needle: &str) -> bool {
    let mut chars = haystack.chars();
    'outer: for want in needle.chars() {
        for got in chars.by_ref() {
            if got == want {
                continue 'outer;
            }
        }
        return false;
    }
    true
}

fn synthetic_index(count: usize) -> QuickIndex {
    let dirs = [
        "crates", "apps", "docs", "src", "tests", "provider", "render", "view",
    ];
    let tracked = (0..count)
        .map(|i| {
            format!(
                "{}/{}/{}/module_{i}_{}.rs",
                dirs[i % dirs.len()],
                dirs[(i / 8) % dirs.len()],
                dirs[(i / 64) % dirs.len()],
                i % 97
            )
        })
        .collect();
    QuickIndex {
        tracked,
        ignored: vec![".env".to_string(), ".github/workflows/ci.yml".to_string()],
    }
}

fn legacy_rank(index: &QuickIndex, query: &str, limit: usize) -> Vec<String> {
    let q = normalize_query(query);
    let mut scored: Vec<(i32, bool, &str)> = Vec::new();
    for (list, ignored) in [(&index.tracked, false), (&index.ignored, true)] {
        for path in list {
            if let Some(score) = legacy_fuzzy_score(path, &q) {
                scored.push((score, ignored, path.as_str()));
            }
        }
    }
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(b.2))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|e| e.2.to_string())
        .collect()
}

fn best_of<F: FnMut() -> usize>(mut run: F) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..7 {
        let started = Instant::now();
        for _ in 0..50 {
            std::hint::black_box(run());
        }
        best = best.min(started.elapsed().as_secs_f64() * 1e6 / 50.0);
    }
    best
}

/// `cargo test -p lumen-workspace --release quick_rank_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark"]
fn quick_rank_bench() {
    let index = synthetic_index(4000);
    let recent = vec!["src/a.rs".to_string()];
    for query in ["m", "module_1", "zzq", "prov/sr", "mdl9"] {
        let new = best_of(|| rank(&index, query, &recent, 24).len());
        let old = best_of(|| legacy_rank(&index, query, 24).len());
        println!(
            "rank query={query:<9} legacy {old:>8.1} us  now {new:>8.1} us  ({:.1}x)",
            old / new
        );
    }
}

#[test]
fn fuzzy_score_matches_legacy_implementation() {
    let paths = [
        "src/main.rs",
        "./src\\Main.RS",
        "/abs/Path/To/file.txt",
        ".env",
        ".github/workflows/ci.yml",
        "docs/한글/문서.md",
        "a//b///c",
        "",
        "/",
        "crates/provider/src/lib.rs",
    ];
    let queries = [
        "",
        " ",
        "/",
        "m",
        "main",
        ".env",
        "src/",
        "src/ma",
        "provider/sr",
        "p/s/l",
        "문",
        "한글/문",
        "CI",
        "ml",
        "zz",
        "a/c",
        "./src",
        "workflows/ci",
        "  x ",
    ];
    for path in paths {
        for query in queries {
            assert_eq!(
                fuzzy_score(path, query),
                legacy_fuzzy_score(path, query),
                "path={path:?} query={query:?}"
            );
        }
    }
}

#[test]
fn rank_matches_full_sort_reference() {
    let index = synthetic_index(600);
    let recent = vec![
        index.tracked[17].clone(),
        index.tracked[400].clone(),
        ".env".to_string(),
    ];
    for query in [
        "m", "mod", "module_1", "zzq", "prov/sr", "mdl9", "CRATES/", ".env", "./src\\a",
    ] {
        for limit in [1, 5, 24, 5000] {
            let mut reference: Vec<(i32, bool, &str)> = Vec::new();
            let q = normalize_query(query);
            let recent_pos: std::collections::HashMap<&str, usize> = recent
                .iter()
                .enumerate()
                .map(|(i, e)| (e.as_str(), i))
                .collect();
            for (list, ignored) in [(&index.tracked, false), (&index.ignored, true)] {
                for path in list {
                    if let Some(mut score) = legacy_fuzzy_score(path, &q) {
                        if ignored {
                            score = score.saturating_sub(120);
                        }
                        if let Some(pos) = recent_pos.get(path.as_str()) {
                            score = score.saturating_add(recency_bonus(*pos));
                        }
                        reference.push((score, ignored, path.as_str()));
                    }
                }
            }
            reference.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(b.2))
            });
            let expected: Vec<String> = if q.is_empty() {
                rank(&index, query, &recent, limit)
            } else {
                reference
                    .into_iter()
                    .take(limit)
                    .map(|e| e.2.to_string())
                    .collect()
            };
            assert_eq!(
                rank(&index, query, &recent, limit),
                expected,
                "{query} {limit}"
            );
        }
    }
}
