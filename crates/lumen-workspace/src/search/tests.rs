//! Workspace search engine tests: walker, ripgrep, globs, gitignore, caps, cancellation, replace.

use std::fs;

use super::*;
use crate::test_dir::TestDir;

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, body);
}

fn collect(
    root: &Path,
    options: &SearchOptions,
    backend: SearchBackend,
    cancel: &AtomicBool,
) -> (SearchDone, Vec<SearchFileResult>) {
    let mut files: Vec<SearchFileResult> = Vec::new();
    let mut done = None;
    let mut emit = |event: SearchEvent| match event {
        SearchEvent::Matches { path, matches } => {
            if let Some(existing) = files.iter_mut().find(|f| f.path == path) {
                existing.matches.extend(matches);
            } else {
                files.push(SearchFileResult { path, matches });
            }
        }
        SearchEvent::Done(d) => done = Some(d),
    };
    let finished = run_search(root, options, backend, cancel, &mut emit);
    assert_eq!(done, Some(finished.clone()));
    sorted(&mut files);
    (finished, files)
}

fn lines_of(files: &[SearchFileResult]) -> Vec<(String, u32, u32)> {
    let mut out = Vec::new();
    for file in files {
        for m in &file.matches {
            out.push((file.path.clone(), m.line, m.column));
        }
    }
    out
}

#[test]
fn walker_finds_literal_matches_with_lines_and_columns() {
    let root = TestDir::new("search-walk");
    write(
        &root,
        "src/main.rs",
        "fn alpha() {}\nlet needle = 1;\nneedle again\n",
    );
    write(&root, "README.md", "no hits here\n");
    let cancel = AtomicBool::new(false);
    let options = SearchOptions::new("needle");
    let (done, files) = collect(&root, &options, SearchBackend::Walker, &cancel);
    assert_eq!(done.engine, SearchEngineKind::Walker);
    assert!(!done.truncated);
    assert_eq!(
        lines_of(&files),
        vec![
            ("src/main.rs".to_owned(), 2, 5),
            ("src/main.rs".to_owned(), 3, 1),
        ]
    );
    assert_eq!(files[0].matches[0].line_content, "let needle = 1;");
    assert_eq!(files[0].matches[0].match_length, 6);
    assert_eq!(files[0].matches[0].display_column, 5);
    assert_eq!(files[0].matches[0].display_length, 6);
}

#[test]
fn invalid_regex_reports_error_instead_of_panicking() {
    let root = TestDir::new("search-bad-regex");
    write(&root, "a.txt", "x\n");
    let cancel = AtomicBool::new(false);
    for backend in [SearchBackend::Walker, SearchBackend::Ripgrep] {
        let mut options = SearchOptions::new("(unclosed");
        options.use_regex = true;
        let (done, files) = collect(&root, &options, backend, &cancel);
        assert!(files.is_empty());
        assert!(done.error.is_some(), "{backend:?}");
    }
}

#[test]
fn gitignore_keeps_ignored_files_and_secrets_out() {
    let root = TestDir::new("search-ignore");
    write(&root, ".gitignore", "*.log\nbuild/\nnested/\n!keep.log\n");
    write(&root, "keep.log", "needle\n");
    write(&root, "drop.log", "needle\n");
    write(&root, "build/out.js", "needle\n");
    write(&root, "nested/deep.txt", "needle\n");
    write(&root, "src/main.rs", "needle\n");
    write(&root, ".env", "needle=secret\n");
    write(&root, "keys/id_rsa", "needle\n");
    write(&root, "blob.bin", "needle\0binary");
    let cancel = AtomicBool::new(false);
    for backend in [SearchBackend::Walker, SearchBackend::Auto] {
        let options = SearchOptions::new("needle");
        let (_, files) = collect(&root, &options, backend, &cancel);
        let mut paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(paths, vec!["keep.log", "src/main.rs"], "{backend:?}");
    }
}
