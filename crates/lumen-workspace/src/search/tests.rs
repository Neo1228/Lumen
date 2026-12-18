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
fn auto_backend_matches_walker_results() {
    let root = TestDir::new("search-auto");
    write(&root, "a.txt", "alpha needle\nbeta\nneedle twice needle\n");
    write(&root, "sub/b.txt", "needle\n");
    let cancel = AtomicBool::new(false);
    let options = SearchOptions::new("needle");
    let (walk_done, walk) = collect(&root, &options, SearchBackend::Walker, &cancel);
    let (auto_done, auto) = collect(&root, &options, SearchBackend::Auto, &cancel);
    assert!(!walk_done.truncated && !auto_done.truncated);
    assert_eq!(walk_done.error, None);
    assert_eq!(auto_done.error, None);
    assert_eq!(lines_of(&walk), lines_of(&auto));
    assert_eq!(walk, auto, "both backends produce identical match shapes");
}

#[test]
fn case_whole_word_and_regex_options_shape_matches() {
    let root = TestDir::new("search-options");
    write(&root, "a.rs", "Cat catalog cat\nfn run(x) {}\n");
    let cancel = AtomicBool::new(false);
    for backend in [SearchBackend::Walker, SearchBackend::Auto] {
        let mut options = SearchOptions::new("cat");
        options.case_sensitive = true;
        options.whole_word = true;
        let (_, files) = collect(&root, &options, backend, &cancel);
        assert_eq!(
            lines_of(&files),
            vec![("a.rs".to_owned(), 1, 13)],
            "{backend:?}"
        );

        let mut folded = SearchOptions::new("cat");
        folded.whole_word = true;
        let (_, files) = collect(&root, &folded, backend, &cancel);
        assert_eq!(
            lines_of(&files),
            vec![("a.rs".to_owned(), 1, 1), ("a.rs".to_owned(), 1, 13)],
            "{backend:?}"
        );

        let mut regex = SearchOptions::new(r"fn\s+(\w+)\(");
        regex.use_regex = true;
        let (_, files) = collect(&root, &regex, backend, &cancel);
        assert_eq!(files.len(), 1, "{backend:?}");
        assert_eq!(files[0].matches[0].line, 2);
        assert_eq!(&files[0].matches[0].line_content[..7], "fn run(");
    }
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
fn include_exclude_globs_filter_files_and_folders() {
    let root = TestDir::new("search-globs");
    write(&root, "src/app.ts", "needle\n");
    write(&root, "src/app.js", "needle\n");
    write(&root, "src/gen/out.ts", "needle\n");
    write(&root, "docs/readme.md", "needle\n");
    let cancel = AtomicBool::new(false);
    for backend in [SearchBackend::Walker, SearchBackend::Auto] {
        let mut options = SearchOptions::new("needle");
        options.include_pattern = "*.ts".to_owned();
        options.exclude_pattern = "src/gen/**".to_owned();
        let (_, files) = collect(&root, &options, backend, &cancel);
        assert_eq!(
            files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            vec!["src/app.ts"],
            "{backend:?}"
        );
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

#[test]
fn nested_gitignore_applies_to_its_directory() {
    let root = TestDir::new("search-nested-ignore");
    write(&root, ".gitignore", "*.tmp\n");
    write(&root, "src/.gitignore", "secret.rs\n");
    write(&root, "src/secret.rs", "needle\n");
    write(&root, "src/ok.rs", "needle\n");
    write(&root, "src/x.tmp", "needle\n");
    let cancel = AtomicBool::new(false);
    let (_, files) = collect(
        &root,
        &SearchOptions::new("needle"),
        SearchBackend::Walker,
        &cancel,
    );
    assert_eq!(
        files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        vec!["src/ok.rs"]
    );
}

#[test]
fn cap_stops_scan_and_marks_truncation_only_when_more_exist() {
    let root = TestDir::new("search-cap");
    write(&root, "a.txt", "needle needle needle\nneedle needle\n");
    let cancel = AtomicBool::new(false);
    let mut options = SearchOptions::new("needle");
    options.max_results = 2;
    for backend in [SearchBackend::Walker, SearchBackend::Auto] {
        let (done, files) = collect(&root, &options, backend, &cancel);
        assert!(done.truncated, "{backend:?}");
        assert_eq!(files.iter().map(|f| f.matches.len()).sum::<usize>(), 2);
    }
    let exact = TestDir::new("search-cap-exact");
    write(&exact, "a.txt", "needle\nneedle\n");
    let (done, files) = collect(&exact, &options, SearchBackend::Walker, &cancel);
    assert!(!done.truncated, "exactly the cap is not truncated");
    assert_eq!(files[0].matches.len(), 2);
}

#[test]
fn cancellation_stops_a_scan_early() {
    let root = TestDir::new("search-cancel");
    let mut body = String::new();
    for index in 0..2000 {
        body.push_str(&format!("line {index} needle\n"));
    }
    write(&root, "big.txt", &body);
    let cancel = AtomicBool::new(true);
    let (done, files) = collect(
        &root,
        &SearchOptions::new("needle"),
        SearchBackend::Walker,
        &cancel,
    );
    assert!(files.is_empty());
    assert!(!done.truncated);
}

#[test]
fn long_lines_clip_around_the_match_and_unicode_columns_are_chars() {
    let root = TestDir::new("search-clip");
    let prefix = "가".repeat(300);
    let suffix = "나".repeat(300);
    let line = format!("{prefix}needle{suffix}");
    write(&root, "u.txt", &line);
    let cancel = AtomicBool::new(false);
    let (_, files) = collect(
        &root,
        &SearchOptions::new("needle"),
        SearchBackend::Walker,
        &cancel,
    );
    let m = &files[0].matches[0];
    assert_eq!(m.column, 301);
    assert_eq!(m.match_length, 6);
    assert!(m.line_content.starts_with('…'));
    assert!(m.line_content.ends_with('…'));
    assert!(m.line_content.chars().count() <= MAX_LINE_CHARS + 2);
    let slice: String = m
        .line_content
        .chars()
        .skip((m.display_column - 1) as usize)
        .take(m.display_length as usize)
        .collect();
    assert_eq!(slice, "needle");
}

#[test]
fn replace_all_and_single_match_use_regex_groups_and_char_columns() {
    let options = SearchOptions::new(r"(\w+)\.old");
    let mut regex = options.clone();
    regex.use_regex = true;
    let (text, count) = replace_all_in_text("a.old b.old", &regex, "$1.new").expect("replace");
    assert_eq!(count, 2);
    assert_eq!(text, "a.new b.new");

    let literal = SearchOptions::new("needle");
    let (replaced, hit) = replace_match_in_text("aa needle bb needle\n", &literal, 1, 4, 6, "X")
        .expect("single replace");
    assert!(hit);
    assert_eq!(replaced, "aa X bb needle\n");
    let x_literal = SearchOptions::new("X");
    let (again, hit) = replace_match_in_text(&replaced, &x_literal, 1, 4, 1, "Y").expect("replace");
    assert!(hit);
    assert_eq!(again, "aa Y bb needle\n");
    let (miss, hit) = replace_match_in_text(&replaced, &literal, 2, 1, 6, "Z").expect("miss");
    assert!(!hit);
    assert_eq!(miss, replaced);

    let unicode = SearchOptions::new("needle");
    let line = format!("{}needle", "가".repeat(5));
    let (out, hit) = replace_match_in_text(&line, &unicode, 1, 6, 6, "X").expect("unicode replace");
    assert!(hit);
    assert_eq!(out, format!("{}X", "가".repeat(5)));
}

#[test]
fn pattern_lists_split_braces() {
    assert_eq!(pattern_count("*.rs, src/{a,b}.ts"), 2);
}
