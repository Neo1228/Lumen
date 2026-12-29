//! Workspace search panel against temporary trees: flags, globs, gitignore, streaming, caps,
//! click-open, replace preview/apply/undo and the key path.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen_input::KeyInput;

use super::{SearchField, SearchPhase, SearchRow};
use crate::State;
use crate::git::InspectorTab;

const CEILING: Duration = Duration::from_secs(30);

struct Scratch {
    root: lumen_common::testutil::TestDir,
    workspace: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Self {
        let root = lumen_common::testutil::TestDir::with_prefix("lumen-search-panel", tag);
        let workspace = root.join("workspace");
        let _ = fs::create_dir_all(&workspace);
        Self { root, workspace }
    }

    fn write(&self, rel: &str, body: &str) {
        let path = self.workspace.join(rel);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, body);
    }
}

fn state_for(tag: &str) -> (State, Scratch) {
    let scratch = Scratch::new(tag);
    let mut state = State::new_with_data_dir(scratch.root.join("data"));
    state.set_workspace(&scratch.workspace);
    (state, scratch)
}

fn wait_for(state: &mut State, mut done: impl FnMut(&State) -> bool) {
    let end = Instant::now() + CEILING;
    loop {
        state.tick();
        if done(state) {
            return;
        }
        assert!(
            Instant::now() < end,
            "timed out waiting for the search panel: phase={:?} running={} replacing={} results={} status={}",
            state.search().phase,
            state.search().is_running(),
            state.search().is_replacing(),
            state.search().file_count(),
            state.status
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn settle(state: &mut State) {
    wait_for(state, |state| {
        !state.search().is_running() && !state.search().is_replacing()
    });
}

fn run_query(state: &mut State, query: &str) {
    state.search_panel_query(query);
    settle(state);
}

fn lines_of(state: &State) -> Vec<(String, u32, u32)> {
    let mut out = Vec::new();
    for row in state.search_rows() {
        if let SearchRow::Match { path, m } = row {
            out.push((path.to_string(), m.line, m.column));
        }
    }
    out
}

#[test]
fn query_flags_and_globs_filter_the_results() {
    let (mut state, scratch) = state_for("flags");
    scratch.write("src/main.rs", "needle\nNeedle\nnettle\nneedle_two\n");
    scratch.write("docs/note.md", "needle\n");
    state.toggle_search_panel();
    assert_eq!(state.inspector_tab(), InspectorTab::Search);
    assert_eq!(state.search_focused_field(), Some(SearchField::Query));

    run_query(&mut state, "needle");
    assert_eq!(state.search().match_count(), 4);
    assert_eq!(state.search().file_count(), 2);

    state.search_toggle_case();
    settle(&mut state);
    assert_eq!(
        lines_of(&state),
        vec![
            ("docs/note.md".to_owned(), 1, 1),
            ("src/main.rs".to_owned(), 1, 1),
            ("src/main.rs".to_owned(), 4, 1),
        ]
    );

    state.search_toggle_word();
    settle(&mut state);
    assert_eq!(
        lines_of(&state),
        vec![
            ("docs/note.md".to_owned(), 1, 1),
            ("src/main.rs".to_owned(), 1, 1),
        ]
    );

    state.search_toggle_regex();
    state.files.search_panel.query.set_text("needle(_two)?");
    state.restart_search();
    settle(&mut state);
    assert_eq!(
        lines_of(&state),
        vec![
            ("docs/note.md".to_owned(), 1, 1),
            ("src/main.rs".to_owned(), 1, 1),
            ("src/main.rs".to_owned(), 4, 1),
        ]
    );

    state.files.search_panel.include.set_text("**/*.rs");
    state.restart_search();
    settle(&mut state);
    assert_eq!(state.search().file_count(), 1);
    assert_eq!(state.search().match_count(), 2);

    state.files.search_panel.include.set_text("");
    state.files.search_panel.exclude.set_text("src/**");
    state.restart_search();
    settle(&mut state);
    assert_eq!(lines_of(&state), vec![("docs/note.md".to_owned(), 1, 1)]);
    assert_eq!(state.search().summary_line(), "1 match in 1 file");
}

#[test]
fn gitignore_secrets_and_binary_files_stay_out() {
    let (mut state, scratch) = state_for("ignore");
    scratch.write(".gitignore", "ignored.txt\nbuild/\n");
    scratch.write("kept.txt", "needle\n");
    scratch.write("ignored.txt", "needle\n");
    scratch.write("build/out.txt", "needle\n");
    scratch.write(".env", "needle\n");
    scratch.write("blob.bin", "needle\0binary");
    run_query(&mut state, "needle");
    assert_eq!(lines_of(&state), vec![("kept.txt".to_owned(), 1, 1)]);
    assert!(state.search().engine().is_some());
}

#[test]
fn streaming_fills_results_and_cancel_stops_the_scan() {
    let (mut state, scratch) = state_for("stream");
    for index in 0..40 {
        scratch.write(
            &format!("dir/file_{index:02}.txt"),
            "alpha\nneedle here\nbeta needle\n",
        );
    }
    state.search_panel_query("needle");
    assert!(state.search().is_running());
    assert_eq!(state.search().phase, SearchPhase::Running);
    settle(&mut state);
    assert_eq!(state.search().file_count(), 40);
    assert_eq!(state.search().match_count(), 80);
    let rows = state.search_rows();
    assert!(matches!(rows.first(), Some(SearchRow::File { .. })));
    assert!(matches!(rows.get(1), Some(SearchRow::Match { .. })));

    state.search_panel_query("needle");
    assert!(state.search().is_running());
    state.search_cancel();
    assert!(!state.search().is_running());
    assert_eq!(state.search().phase, SearchPhase::Cancelled);
    let first_len = state.search().match_count();
    state.tick();
    state.tick();
    assert_eq!(
        state.search().match_count(),
        first_len,
        "cancelled scan adds nothing"
    );
}

#[test]
fn cap_and_honest_truncation_notice() {
    let (mut state, scratch) = state_for("cap");
    let mut body = String::new();
    for index in 0..2105 {
        body.push_str(&format!("needle {index}\n"));
    }
    scratch.write("big.txt", &body);
    run_query(&mut state, "needle");
    assert_eq!(
        state.search().match_count(),
        lumen_workspace::search::DEFAULT_MAX_RESULTS
    );
    assert!(state.search().truncated());
    let summary = state.search().summary_line();
    assert!(summary.contains("truncated"), "{summary}");
    assert!(summary.contains("2000"), "{summary}");
}

#[test]
fn invalid_regex_reports_error_instead_of_results() {
    let (mut state, scratch) = state_for("bad");
    scratch.write("a.txt", "x\n");
    state.search_toggle_regex();
    run_query(&mut state, "(unclosed");
    assert!(matches!(state.search().phase, SearchPhase::Error(_)));
    assert!(state.search().results.is_empty());
    assert_eq!(
        state.search().summary_line(),
        "Invalid pattern: unclosed group"
    );
    assert_eq!(&*state.status, "Invalid pattern: unclosed group");
    assert!(state.search().pattern_invalid());
    assert!(!state.search().is_running(), "no scan starts");

    run_query(&mut state, "x");
    assert!(!state.search().pattern_invalid());
    assert_eq!(state.search().match_count(), 1);
}

#[test]
fn regex_replace_fills_capture_groups_in_preview_and_files() {
    let (mut state, scratch) = state_for("groups");
    scratch.write("a.txt", "let width = 1;\nlet height = 2;\n");
    state.search_toggle_regex();
    run_query(&mut state, r"let (\w+) = (\d)");
    state.search_toggle_replace();
    state
        .files
        .search_panel
        .replacement
        .set_text("const ${1}_px = $2 & $$");
    state.search_toggle_preview();
    let previews: Vec<String> = state
        .search_rows()
        .iter()
        .filter_map(|row| match row {
            SearchRow::Match { m, .. } => state.search_preview_for(m),
            SearchRow::File { .. } => None,
        })
        .collect();
    assert_eq!(
        previews,
        ["const width_px = 1 & $;", "const height_px = 2 & $;"]
    );
    state.search_apply_all();
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("a.txt")).unwrap_or_default(),
        "const width_px = 1 & $;\nconst height_px = 2 & $;\n"
    );
}

#[test]
fn replace_preview_per_match_per_file_all_and_undo() {
    let (mut state, scratch) = state_for("replace");
    scratch.write("a.txt", "old one\nold two\n");
    scratch.write("b.txt", "old three\n");
    run_query(&mut state, "old");
    assert_eq!(state.search().match_count(), 3);
    state.search_toggle_replace();
    state.files.search_panel.replacement.set_text("new");
    state.search_toggle_preview();
    let preview = {
        let rows = state.search_rows();
        rows.iter().find_map(|row| match row {
            SearchRow::Match { m, .. } => state.search_preview_for(m),
            SearchRow::File { .. } => None,
        })
    };
    assert_eq!(preview.as_deref(), Some("new one"));

    // Per match.
    state.search_apply_match("a.txt", 1, 1);
    assert!(state.search().is_replacing());
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("a.txt")).unwrap_or_default(),
        "new one\nold two\n"
    );
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("b.txt")).unwrap_or_default(),
        "old three\n"
    );
    assert!(state.search().checkpoint_available());
    assert!(
        state.status.contains("Replaced 1 match in 1 file"),
        "{}",
        state.status
    );

    // Undo puts the original back.
    state.search_undo_replace();
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("a.txt")).unwrap_or_default(),
        "old one\nold two\n"
    );
    assert!(!state.search().checkpoint_available());

    // Per file.
    run_query(&mut state, "old");
    state.search_apply_file("a.txt");
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("a.txt")).unwrap_or_default(),
        "new one\nnew two\n"
    );
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("b.txt")).unwrap_or_default(),
        "old three\n"
    );
    state.search_undo_replace();
    settle(&mut state);

    // All files.
    run_query(&mut state, "old");
    state.search_apply_all();
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("a.txt")).unwrap_or_default(),
        "new one\nnew two\n"
    );
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("b.txt")).unwrap_or_default(),
        "new three\n"
    );
    assert!(
        state.status.contains("Replaced 3 matches in 2 files"),
        "{}",
        state.status
    );
    state.search_undo_replace();
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("b.txt")).unwrap_or_default(),
        "old three\n"
    );
    assert!(!state.search().checkpoint_available());
}

#[test]
fn typing_a_query_debounces_into_one_scan_thread() {
    let (mut state, scratch) = state_for("debounce");
    scratch.write("a.txt", "needle\n");
    state.store.clock.freeze();
    state.toggle_search_panel();
    let spawns0 = state.search().scan_count();
    for ch in ["n", "e", "e", "d", "l", "e"] {
        state.handle_key(KeyInput::Text(ch.into()));
    }
    assert_eq!(
        state.search().scan_count(),
        spawns0,
        "typing must not start a scan thread per key"
    );
    assert!(
        state.search().is_running(),
        "the due scan keeps the host awake"
    );
    assert_eq!(state.search().phase, SearchPhase::Running);
    state
        .store
        .clock
        .advance(super::SEARCH_DEBOUNCE - Duration::from_millis(1));
    state.tick();
    assert_eq!(
        state.search().scan_count(),
        spawns0,
        "still inside the quiet period"
    );
    state.store.clock.advance(Duration::from_millis(1));
    state.tick();
    assert_eq!(
        state.search().scan_count(),
        spawns0 + 1,
        "one scan for the burst"
    );
    settle(&mut state);
    assert_eq!(lines_of(&state), vec![("a.txt".to_owned(), 1, 1)]);

    // Cancelling a scheduled scan drops it without starting a thread.
    let spawns1 = state.search().scan_count();
    for ch in ["x", "y"] {
        state.handle_key(KeyInput::Text(ch.into()));
    }
    assert!(state.search().is_running());
    state.search_cancel();
    assert!(!state.search().is_running());
    assert_eq!(state.search().phase, SearchPhase::Cancelled);
    state.store.clock.advance(Duration::from_secs(1));
    state.tick();
    assert_eq!(state.search().scan_count(), spawns1);
}

#[test]
fn replace_refuses_secret_and_outside_paths() {
    let (mut state, scratch) = state_for("replace-safe");
    scratch.write(".env", "old\n");
    scratch.write("a.txt", "old\n");
    run_query(&mut state, "old");
    state.search_toggle_replace();
    state.files.search_panel.replacement.set_text("new");
    state.search_apply_file("../outside.txt");
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("a.txt")).unwrap_or_default(),
        "old\n"
    );
    state.search_apply_file(".env");
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(scratch.workspace.join(".env")).unwrap_or_default(),
        "old\n"
    );
}

#[cfg(unix)]
#[test]
fn replace_refuses_a_link_that_leaves_the_workspace() {
    let (mut state, scratch) = state_for("replace-symlink");
    scratch.write("../outside.txt", "old\n");
    scratch.write("inside.txt", "old\n");
    let link = scratch.workspace.join("escape.txt");
    std::os::unix::fs::symlink(scratch.root.join("outside.txt"), &link).expect("symlink");
    run_query(&mut state, "old");
    state.search_toggle_replace();
    state.files.search_panel.replacement.set_text("new");
    state.search_apply_file("escape.txt");
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(scratch.root.join("outside.txt")).unwrap_or_default(),
        "old\n",
        "a symlink pointing outside the workspace must not be rewritten"
    );
    assert_eq!(
        fs::read_to_string(scratch.workspace.join("inside.txt")).unwrap_or_default(),
        "old\n"
    );
}
