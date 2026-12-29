//! Workspace search engine tests: walker, ripgrep, globs, gitignore, caps, cancellation, replace.

use std::fs;

use super::*;
use lumen_common::testutil::TestDir;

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
fn structural_search_reads_code_and_rewrites_only_the_listed_match() {
    let root = TestDir::new("search-structural");
    write(
        &root,
        "src/main.rs",
        "fn f() {\n    a.map(g).unwrap_or(false);\n    b.map(h).unwrap_or(false);\n}\n",
    );
    write(&root, "notes.md", "a.map(g).unwrap_or(false)\n");
    write(
        &root,
        "target/gen.rs",
        "fn f() { a.map(g).unwrap_or(false); }\n",
    );
    write(&root, ".gitignore", "target/\n");
    let cancel = AtomicBool::new(false);
    let mut options = SearchOptions::new("$A.map($F).unwrap_or(false)");
    options.structural = true;
    options.rewrite = Some("$A.is_some_and($F)".to_owned());
    let (done, files) = collect(&root, &options, SearchBackend::Auto, &cancel);
    assert_eq!(done.engine, SearchEngineKind::Structural);
    assert_eq!(
        lines_of(&files),
        [
            ("src/main.rs".to_owned(), 2, 5),
            ("src/main.rs".to_owned(), 3, 5)
        ]
    );
    let shown = &files[0].matches[1];
    let text = fs::read_to_string(root.join("src/main.rs")).expect("read");
    let query = StructuralQuery::new(&options).expect("query");
    let one = query
        .rewrite_match("src/main.rs", &text, shown)
        .expect("still there");
    assert!(one.contains("a.map(g).unwrap_or(false);\n    b.is_some_and(h);"));
    // The code changed since the row was listed: nothing is rewritten.
    let edited = text.replace("b.map(h)", "b.map(other)");
    assert_eq!(query.rewrite_match("src/main.rs", &edited, shown), None);
}

#[test]
fn a_structural_query_no_grammar_reads_is_reported() {
    let root = TestDir::new("search-structural-bad");
    let cancel = AtomicBool::new(false);
    let mut options = SearchOptions::new("fn (");
    options.structural = true;
    let (done, files) = collect(&root, &options, SearchBackend::Auto, &cancel);
    assert!(files.is_empty());
    assert!(
        done.error
            .is_some_and(|error| error.contains("does not parse"))
    );
}

#[test]
fn the_symbol_map_lists_declarations_and_leaves_out_skipped_and_secret_files() {
    let root = TestDir::new("symbol-map");
    write(
        &root,
        "src/a.rs",
        "struct A;\nimpl A {\n    fn go(&self) {}\n}\n",
    );
    write(&root, "src/b.py", "def run():\n    pass\n");
    write(&root, "vendor/c.rs", "fn hidden() {}\n");
    write(&root, "credentials.py", "def secret():\n    pass\n");
    let cancel = AtomicBool::new(false);
    let map = repo_map(&root, "", &["vendor"], 10, 4096, &cancel);
    assert_eq!(
        map.text,
        "src/a.rs\n struct A 1\n impl A 2\n  fn go 3\nsrc/b.py\n def run 1\n"
    );
    assert_eq!((map.files, map.truncated), (2, false));
    let one = repo_map(&root, "", &["vendor"], 1, 4096, &cancel);
    assert_eq!((one.files, one.truncated), (1, true));
    // A skipped folder asked for by name is mapped.
    let asked = repo_map(&root, "vendor", &["vendor"], 10, 4096, &cancel);
    assert_eq!(asked.text, "vendor/c.rs\n fn hidden 1\n");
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
fn walker_searches_marked_text_as_it_reads() {
    use lumen_common::text_encoding::{Encoding, encode};
    let root = TestDir::new("search-walk-marked");
    for (name, encoding) in [
        ("be.txt", Encoding::Utf16Be),
        ("bom.txt", Encoding::Utf8Bom),
        ("le.txt", Encoding::Utf16Le),
    ] {
        let _ = fs::write(
            root.join(name),
            encode("needle 😀\r\nno\r\nneedle\r\n", encoding),
        );
    }
    let _ = fs::write(root.join("nul.txt"), encode("needle\0", Encoding::Utf16Le));
    let cancel = AtomicBool::new(false);
    let mut options = SearchOptions::new("^needle");
    options.use_regex = true;
    let (_, files) = collect(&root, &options, SearchBackend::Walker, &cancel);
    let expected: Vec<(String, u32, u32)> = ["be.txt", "bom.txt", "le.txt"]
        .into_iter()
        .flat_map(|name| [(name.to_owned(), 1, 1), (name.to_owned(), 3, 1)])
        .collect();
    assert_eq!(lines_of(&files), expected);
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
