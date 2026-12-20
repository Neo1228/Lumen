//! State tests: file tree, viewer and path handling.

use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use super::support::*;
use crate::chat_context::*;
use crate::drag::{Drag, Resize};
use crate::files::*;
use crate::model::*;
use crate::types::*;
use crate::util::*;
use crate::*;
use lumen_input::KeyInput;
use lumen_provider::Role;

#[test]
fn ime_preedit_commit_and_file_mentions_work() {
    let dir = fresh_dir("ime");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let ctx = dir.join("context.txt");
    let _ = fs::write(&ctx, "secret-context-value");
    let expanded = expand_mentions("please read @context.txt now", &dir);
    assert!(expanded.contains("secret-context-value"));
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_key(KeyInput::Preedit("안".into()));
    assert_eq!(state.preedit, "안");
    state.handle_key(KeyInput::Text("안녕".into()));
    assert_eq!(state.draft, "안녕");
    assert!(state.preedit.is_empty());
    state.push_system("prior message");
    let before = state
        .active_session()
        .map(|s| s.messages.len())
        .unwrap_or(0);
    state.undo_last();
    let after = state
        .active_session()
        .map(|s| s.messages.len())
        .unwrap_or(0);
    assert!(after < before);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn workspace_switch_drops_stale_selection_and_pending_open() {
    let dir = fresh_dir("workspace-cleanup");
    let first = dir.join("first");
    let second = dir.join("second");
    let _ = fs::create_dir_all(&first);
    let _ = fs::create_dir_all(&second);
    let _ = fs::write(first.join("old.txt"), "old workspace file\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&first);
    state.context_menu = Some(ContextMenuState {
        x: 1.0,
        y: 2.0,
        key: Some("old".into()),
    });
    state.drag = Drag::Resize(Resize::LeftSidebar);
    state.handle_key(KeyInput::QuickOpen);
    assert_eq!(state.picker, PickerKind::Quick);
    state.open_file("old.txt");
    state.set_workspace(&second);
    assert!(state.context_menu.is_none());
    assert!(state.drag == Drag::None);
    assert_eq!(state.picker, PickerKind::None);
    assert!(state.quick_results.is_empty());
    wait_for(&mut state, |s| s.tree.pending_open == 0);
    state.tick();
    assert!(state.viewer.is_none(), "stale file open should be ignored");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn markdown_preview_toggles_only_for_markdown_files() {
    let dir = fresh_dir("md-preview");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("README.md"), "# Title\n\nHello\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("README.md");
    wait_for(&mut state, |s| s.viewer.is_some());
    assert!(state.viewer.is_some());
    state.toggle_viewer_preview();
    assert!(state.viewer_preview);
    state.toggle_viewer_preview();
    assert!(!state.viewer_preview);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn open_file_line_suffix_selects_line() {
    let dir = fresh_dir("file-line");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "one\ntwo\nthree\nfour\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt:3");
    wait_for(&mut state, |s| s.viewer.is_some());
    let viewer = state.viewer.as_ref().expect("viewer opened");
    assert_eq!(viewer.path, "note.txt");
    assert_eq!(viewer.selected_line, Some(2));
    assert!((state.viewer_scroll - 40.0).abs() < 0.1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn open_file_line_suffix_scrolls_by_wrapped_rows() {
    let dir = fresh_dir("file-line-wrapped");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    // Ten lines of 400 chars wrap to several rows each at any inspector width.
    let mut text = String::new();
    for n in 0..10 {
        text.push_str(&format!("{n}{}\n", "w".repeat(400)));
    }
    text.push_str("target\nlast\n");
    let _ = fs::write(workspace.join("wide.txt"), text);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("wide.txt:11");
    wait_for(&mut state, |s| s.viewer.is_some());
    assert_eq!(
        state.viewer.as_ref().map(|v| v.selected_line),
        Some(Some(10))
    );
    // A fixed 20px per line would give 200; every wrapped row above the line counts.
    assert!(
        state.viewer_scroll >= 10.0 * 2.0 * 20.0,
        "scroll {} counts wrapped rows",
        state.viewer_scroll
    );
    let row = state.viewer_scroll / 20.0;
    assert!((row - row.round()).abs() < 1e-3, "lands on a whole row");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_file_job_blocks_dotenv_secret() {
    let dir = fresh_dir("dotenv-block");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let secret = dir.join(".env");
    let _ = fs::write(&secret, "TOKEN=secret\n");
    let root = fs::canonicalize(&dir).unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_file_job(root, secret, ".env".into(), 1));
    });
    let result = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("reader result");
    assert!(
        result
            .error
            .as_deref()
            .is_some_and(|err| err.contains("Blocked (secret file)")),
        "error was {:?}",
        result.error
    );
    let _ = fs::remove_dir_all(&dir);
}

/// The viewer's byte cap (`files/open.rs`): 8 MiB.
const VIEW_CAP: usize = 8 * 1024 * 1024;

#[test]
fn build_history_keeps_compaction_summary_and_read_file_handles_utf8_truncation() {
    let messages = vec![
        Msg::system("[Compacted earlier conversation]\n- User: hi"),
        Msg::system("Noise"),
        Msg::user("next"),
        Msg::assistant("reply"),
    ];
    let history = build_context(&messages, CONTEXT_TOKEN_BUDGET).history;
    assert!(
        history
            .iter()
            .any(|msg| msg.role == Role::System && msg.content.contains("Compacted")),
        "history={history:?}"
    );
    assert!(!history.iter().any(|msg| msg.content == "Noise"));
    assert_eq!(history.last().map(|m| m.content.as_str()), Some("reply"));

    let dir = fresh_dir("utf8-trunc");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let root = fs::canonicalize(&dir).unwrap();
    let boundary = dir.join("boundary.txt");
    // The byte cap splits the two-byte `é`: the valid prefix stays text.
    let cap = VIEW_CAP;
    let mut content = vec![b'a'; cap - 1];
    content.extend_from_slice("é".as_bytes());
    let _ = fs::write(&boundary, &content);
    let result = read_file_job(root.clone(), boundary, "boundary.txt".into(), 1);
    assert!(!result.is_binary, "truncated UTF-8 should stay text");
    assert!(result.truncated, "a file past the cap says so");
    assert_eq!(result.lines.len(), 1);
    assert_eq!(result.lines[0].len(), cap - 1);

    // Past the old 1200-line and 200 kB caps everything is kept.
    let many = dir.join("many.txt");
    let body: String = (0..1500).map(|i| format!("line-{i}\n")).collect();
    let _ = fs::write(&many, body);
    let result = read_file_job(root, many, "many.txt".into(), 2);
    assert_eq!(result.lines.len(), 1500);
    assert!(!result.truncated);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mentions_ignore_missing_files_and_dedupe() {
    let dir = fresh_dir("mentions");
    let _ = fs::write(dir.join("a.rs"), "fn a() {}\n");
    let _ = fs::create_dir_all(dir.join("sub"));
    let plain = expand_mentions("ping @alice about it", &dir);
    assert_eq!(
        plain, "ping @alice about it",
        "unknown handles are plain text"
    );
    let twice = expand_mentions("@a.rs and again @a.rs", &dir);
    assert_eq!(twice.matches("[attached file @a.rs]").count(), 1, "{twice}");
    let wrapped = expand_mentions("see (@a.rs), then:", &dir);
    assert!(wrapped.contains("[attached file @a.rs]"), "{wrapped}");
    let punct = expand_mentions("read @a.rs: it matters", &dir);
    assert!(punct.contains("[attached file @a.rs]"), "{punct}");
    let folder = expand_mentions("look in @sub", &dir);
    assert!(folder.contains("@sub: is a directory"), "{folder}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn absolute_path_prompt_is_not_an_unknown_command() {
    let (mut state, dir) = fresh_state("path-prompt");
    state.draft = "/usr/bin/env is missing, why?".into();
    state.submit();
    let texts: Vec<String> = state
        .active_session()
        .map(|session| {
            session
                .messages
                .iter()
                .map(|msg| msg.text.clone())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        texts.iter().all(|text| !text.contains("Unknown command")),
        "{texts:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cwd_accepts_quoted_paths_with_spaces() {
    let (mut state, dir) = fresh_state("cwd-quotes");
    let spaced = dir.join("my project");
    let _ = fs::create_dir_all(&spaced);
    state.handle_command(&format!("/cwd \"{}\"", spaced.display()));
    assert_eq!(
        state.cwd,
        fs::canonicalize(&spaced).unwrap_or_else(|_| spaced.clone()),
        "status={}",
        state.status
    );
    state.handle_command(&format!("/cwd '{}'", dir.join("workspace").display()));
    assert!(state.cwd.ends_with("workspace"), "status={}", state.status);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tilde_display_matches_whole_components_only() {
    let home = Path::new("/Users/ann");
    assert_eq!(tilde_display(Path::new("/Users/ann"), Some(home)), "~");
    assert_eq!(
        tilde_display(Path::new("/Users/ann/work/app"), Some(home)),
        "~/work/app"
    );
    assert_eq!(
        tilde_display(Path::new("/Users/ann2/work"), Some(home)),
        "/Users/ann2/work"
    );
    assert_eq!(tilde_display(Path::new("/srv/app"), None), "/srv/app");
    assert_eq!(
        tilde_display(Path::new("/srv/app"), Some(Path::new(""))),
        "/srv/app"
    );
}

#[test]
fn long_paths_in_status_keep_both_ends() {
    let long = format!("{}/deep/file_name.rs", "dir/".repeat(40));
    let label = path_label(&long);
    assert!(label.starts_with("dir/dir/"), "{label}");
    assert!(label.ends_with("file_name.rs"), "{label}");
    assert_eq!(label.chars().count(), PATH_LABEL_MAX);
    assert_eq!(path_label("src/main.rs"), "src/main.rs");
}

#[test]
fn failed_open_file_is_not_remembered_as_recent() {
    let dir = fresh_dir("failed-recent");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("ws");
    let _ = fs::create_dir_all(&workspace);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.cwd = workspace;
    state.open_file("missing-file.rs");
    wait_for(&mut state, |s| s.tree.pending_open == 0);
    assert_eq!(state.tree.pending_open, 0);
    assert!(
        !state
            .recent_files
            .iter()
            .any(|path| path.contains("missing-file.rs")),
        "recent={:?}",
        state.recent_files
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_file_job_blocks_git_metadata_paths() {
    let dir = fresh_dir("git-block");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join(".git"));
    let _ = fs::write(
        dir.join(".git/config"),
        "[core]
",
    );
    let root = fs::canonicalize(&dir).unwrap();
    let result = read_file_job(
        root.clone(),
        dir.join(".git/config"),
        ".git/config".into(),
        1,
    );
    assert!(
        result
            .error
            .as_deref()
            .is_some_and(|err| err.contains("Blocked")),
        "error={:?}",
        result.error
    );
    let nested = dir.join("sub/.git");
    let _ = fs::create_dir_all(&nested);
    let _ = fs::write(nested.join("HEAD"), "ref");
    let result = read_file_job(root, dir.join("sub/.git/HEAD"), "sub/.git/HEAD".into(), 2);
    assert!(
        result
            .error
            .as_deref()
            .is_some_and(|err| err.contains("Blocked")),
        "error={:?}",
        result.error
    );
    let _ = fs::remove_dir_all(&dir);
}

fn numbered_lines(count: usize) -> String {
    (0..count).map(|n| format!("line {n}\n")).collect()
}

#[test]
fn a_twenty_thousand_line_file_opens_whole_and_a_binary_file_says_it_is_cut() {
    let dir = fresh_dir("viewer-20k");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let root = fs::canonicalize(&dir).unwrap();
    let big = dir.join("big.txt");
    let _ = fs::write(&big, numbered_lines(20_000));
    let result = read_file_job(root.clone(), big, "big.txt".into(), 1);
    assert_eq!(result.lines.len(), 20_000);
    assert_eq!(result.lines[15_000], "line 15000");
    assert!(!result.truncated);

    let huge = dir.join("huge.txt");
    let line = "x".repeat(99);
    let body: String = (0..90_000).map(|_| format!("{line}\n")).collect();
    assert!(body.len() > VIEW_CAP);
    let _ = fs::write(&huge, body);
    let result = read_file_job(root.clone(), huge, "huge.txt".into(), 2);
    assert!(result.truncated, "past the byte cap the footer must say so");
    assert!(result.lines.len() < 90_000 && result.lines.len() > 80_000);
    assert_eq!(result.size, 9_000_000);

    let small_bin = dir.join("small.bin");
    let _ = fs::write(&small_bin, [0u8; 100]);
    let result = read_file_job(root.clone(), small_bin, "small.bin".into(), 3);
    assert!(
        result.is_binary && !result.truncated,
        "100 bytes are all shown"
    );
    let big_bin = dir.join("big.bin");
    let _ = fs::write(&big_bin, vec![0u8; 4096]);
    let result = read_file_job(root, big_bin, "big.bin".into(), 4);
    assert!(
        result.is_binary && result.truncated,
        "hex shows 512 of 4096 bytes"
    );
    let _ = fs::remove_dir_all(&dir);
}

fn opened_viewer(tag: &str, lines: usize) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let _ = fs::write(dir.join("workspace/big.txt"), numbered_lines(lines));
    state.open_file("big.txt");
    assert!(wait_until(|| {
        state.tick();
        state.viewer.is_some()
    }));
    (state, dir)
}

#[test]
fn the_row_index_finds_a_line_by_row_and_follows_wrapping() {
    let (mut state, _dir) = opened_viewer("viewer-rows", 20_000);
    assert_eq!(state.viewer_total_rows(60, false), 20_000);
    assert_eq!(state.viewer_total_rows(60, true), 20_001, "caret row");
    assert_eq!(state.viewer_line_at_row(15_000), (15_000, 15_000));
    assert_eq!(state.viewer_line_at_row(20_000), (20_000, 20_000));
    // Narrow rows wrap the longer lines onto more rows; the index agrees with a direct count.
    let count_rows = |max_chars: usize, lines: &[String]| -> usize {
        let mut scratch = Vec::new();
        lines
            .iter()
            .map(|line| {
                lumen_core::textfield::code::wrap_code_line_count_with(
                    line,
                    max_chars,
                    &mut scratch,
                )
                .max(1)
            })
            .sum()
    };
    let lines: Vec<String> = state
        .viewer
        .as_ref()
        .map(|viewer| viewer.lines.clone())
        .unwrap_or_default();
    let wrapped = count_rows(8, &lines);
    assert!(wrapped > 20_000);
    assert_eq!(state.viewer_total_rows(8, false), wrapped);
    let (line, row) = state.viewer_line_at_row(15_000);
    assert!(
        line < 15_000 && row <= 15_000,
        "wrapped rows come before the line"
    );
    // A reload under the same path and length takes the new text's rows.
    if let Some(viewer) = state.viewer.as_mut() {
        viewer.lines = (0..20_000).map(|_| "y".repeat(200)).collect();
    }
    let replaced: Vec<String> = (0..20_000).map(|_| "y".repeat(200)).collect();
    assert_eq!(state.viewer_total_rows(8, false), count_rows(8, &replaced));
}

#[test]
fn viewer_keys_scroll_whole_rows_and_the_ends() {
    let (mut state, _dir) = opened_viewer("viewer-keys", 20_000);
    let total = state.viewer_total_rows(60, false) as f32 * 20.0;
    state.report_viewer_extent("big.txt", total, 800.0);
    assert_eq!(state.focus(), FocusArea::Viewer);
    state.handle_key(KeyInput::Down);
    assert_eq!(state.viewer_scroll, 20.0);
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Up);
    assert_eq!(state.viewer_scroll, 20.0);
    state.handle_key(KeyInput::PageDown);
    assert_eq!(
        state.viewer_scroll,
        20.0 + 39.0 * 20.0,
        "a page is 39 of 40 rows"
    );
    state.handle_key(KeyInput::PageUp);
    assert_eq!(state.viewer_scroll, 20.0);
    state.handle_key(KeyInput::End);
    assert_eq!(
        state.viewer_scroll,
        total - 800.0,
        "End uses the real total height"
    );
    state.handle_key(KeyInput::Down);
    assert_eq!(state.viewer_scroll, total - 800.0, "clamped at the end");
    state.handle_key(KeyInput::Home);
    assert_eq!(state.viewer_scroll, 0.0);
    state.handle_key(KeyInput::Up);
    assert_eq!(state.viewer_scroll, 0.0);
}

#[test]
fn the_wheel_reaches_the_last_row_of_a_long_file() {
    let (mut state, _dir) = opened_viewer("viewer-wheel", 20_000);
    let total = state.viewer_total_rows(60, false) as f32 * 20.0;
    state.report_viewer_extent("big.txt", total, 800.0);
    state.scroll_active(-1.0e9);
    assert_eq!(state.viewer_scroll, total - 800.0);
}

#[test]
fn the_caret_scrolls_into_view_at_line_fifteen_thousand() {
    let text = numbered_lines(20_000);
    let (mut state, _dir) = editing_state("viewer-caret", &text);
    // The view's first frame reports the width and the heights it laid out.
    let total = state.viewer_total_rows(60, true) as f32 * 20.0;
    state.report_viewer_extent("note.rs", total, 800.0);
    let target = text.find("line 15000\n").unwrap_or(0);
    state.edit_buffer_for_test(|field| field.move_to(target, false));
    assert_eq!(state.viewer_scroll, 15_000.0 * 20.0 + 20.0 - 800.0);
    // Typing at the caret keeps the index in step without a rebuild and the caret in view.
    state.handle_key(KeyInput::Text("z".into()));
    assert_eq!(state.viewer_total_rows(60, true), 20_001);
    assert_eq!(state.viewer_line_at_row(15_000), (15_000, 15_000));
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.viewer_total_rows(60, true), 20_002);
    assert_eq!(state.viewer_line_at_row(15_001), (15_001, 15_001));
    assert!(state.viewer_scroll <= 15_001.0 * 20.0);
    assert!(state.viewer_scroll + 800.0 >= 15_001.0 * 20.0 + 20.0);
}

#[test]
fn viewer_decodes_utf16_bom_and_crlf_and_reports_the_format() {
    let dir = fresh_dir("viewer-encodings");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let root = fs::canonicalize(&dir).unwrap();
    let utf16 = dir.join("utf16.txt");
    let mut bytes = vec![0xFF, 0xFE];
    for unit in "hi\n안녕\n".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let _ = fs::write(&utf16, &bytes);
    let result = read_file_job(root.clone(), utf16, "utf16.txt".into(), 1);
    assert!(!result.is_binary, "a UTF-16 text file is text");
    assert_eq!(result.lines, vec!["hi".to_owned(), "안녕".to_owned()]);
    assert_eq!(result.encoding, Some("UTF-16 LE"));
    assert_eq!(result.eol, Some("LF"));

    let bom = dir.join("bom.txt");
    let _ = fs::write(
        &bom,
        [0xEF, 0xBB, 0xBF, b'a', b'\r', b'\n', b'b', b'\r', b'\n'],
    );
    let result = read_file_job(root, bom, "bom.txt".into(), 2);
    assert!(!result.is_binary);
    assert_eq!(result.lines, vec!["a".to_owned(), "b".to_owned()]);
    assert_eq!(result.encoding, Some("UTF-8 with BOM"));
    assert_eq!(result.eol, Some("CRLF"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn png_files_open_as_images_and_other_binaries_stay_hex() {
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4,
        0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 248, 15, 0, 1, 5,
        1, 1, 39, 24, 227, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let dir = fresh_dir("viewer-png");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let root = fs::canonicalize(&dir).unwrap();
    let image = dir.join("pixel.png");
    let _ = fs::write(&image, PNG);
    let result = read_file_job(root, image, "pixel.png".into(), 1);
    assert!(result.is_binary);
    assert_eq!(result.image_png.as_deref(), Some(PNG));
    assert!(
        !result.truncated,
        "the whole PNG is kept for the image view"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn indentation_folds_collapse_and_reopen_the_viewer() {
    let (mut state, dir) = fresh_state("viewer-folds");
    let _ = fs::write(
        dir.join("workspace/main.rs"),
        "fn main() {\n    let x = 1;\n    x\n}\n",
    );
    state.open_file("main.rs");
    wait_for(&mut state, |s| s.viewer.is_some());
    assert_eq!(state.editor_fold_ranges(), vec![(0, 3)]);
    assert_eq!(state.viewer_total_rows(1000, false), 4);
    state.toggle_fold(0);
    assert_eq!(state.editor_folds(), vec![(0, 3)]);
    assert_eq!(state.viewer_total_rows(1000, false), 1);
    state.toggle_fold(0);
    assert!(state.editor_folds().is_empty());
    assert_eq!(state.viewer_total_rows(1000, false), 4);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dropping_a_file_on_the_file_pane_opens_it_in_the_viewer() {
    let (mut state, dir) = fresh_state("viewer-drop-open");
    let file = dir.join("workspace/lib.rs");
    let _ = fs::write(&file, "fn a() {}\n");
    state.show_files();
    state.attach_dropped_path(&file);
    wait_for(&mut state, |s| s.viewer.is_some());
    assert_eq!(
        state.viewer.as_ref().map(|viewer| viewer.path.as_str()),
        Some("lib.rs")
    );
    assert!(state.draft.is_empty(), "chat draft stays untouched");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn minimap_press_and_drag_scrolls_proportionally_and_release_ends_drag() {
    let (mut state, _dir) = opened_viewer("viewer-minimap-drag", 200);
    let total = state.viewer_total_rows(60, false) as f32 * 20.0;
    state.report_viewer_extent("big.txt", total, 800.0);
    let max = total - 800.0;
    let y0 = 300.0;
    state.handle_pointer_down(900.0, y0, Some("viewer.minimap.5".into()));
    let start = state.viewer_scroll;
    assert!(state.fields.minimap_drag.is_some(), "press arms a drag");
    // Dragging 200px down on an 800px-tall map moves a quarter of the document.
    assert!(state.handle_pointer_move(900.0, y0 + 200.0));
    let want = (start + 0.25 * total).min(max);
    assert!(
        (state.viewer_scroll - want).abs() < 0.01,
        "{} vs {want}",
        state.viewer_scroll
    );
    // Dragging far past the edge clamps at the end and at the start.
    state.handle_pointer_move(900.0, y0 + 5000.0);
    assert_eq!(state.viewer_scroll, max);
    state.handle_pointer_move(900.0, y0 - 5000.0);
    assert_eq!(state.viewer_scroll, 0.0);
    // Releasing ends the drag: later moves no longer scroll.
    state.handle_pointer_up(900.0, y0 - 5000.0, Some("viewer.minimap.5".into()));
    assert!(state.fields.minimap_drag.is_none());
    let frozen = state.viewer_scroll;
    assert!(!state.handle_pointer_move(900.0, y0 + 400.0));
    assert_eq!(state.viewer_scroll, frozen);
}
