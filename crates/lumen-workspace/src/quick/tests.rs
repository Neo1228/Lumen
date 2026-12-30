//! Quick-open index and ranking tests.

use super::*;
use lumen_common::testutil::TestDir;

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
