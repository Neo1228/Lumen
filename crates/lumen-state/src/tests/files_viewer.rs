//! State tests: file tree, viewer and path handling.

use std::fs;
use std::sync::mpsc;
use std::time::Duration;

use super::support::*;
use crate::chat_context::*;
use crate::drag::{Drag, Resize};
use crate::files::*;
use crate::model::*;
use crate::types::*;
use crate::*;
use lumen_input::KeyInput;
use lumen_provider::Role;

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
    state.frame.context_menu = Some(ContextMenuState {
        x: 1.0,
        y: 2.0,
        key: Some("old".into()),
    });
    state.layout.drag = Drag::Resize(Resize::LeftSidebar);
    state.handle_key(KeyInput::QuickOpen);
    assert_eq!(state.palette.picker, PickerKind::Quick);
    state.open_file("old.txt");
    state.set_workspace(&second);
    assert!(state.frame.context_menu.is_none());
    assert!(state.layout.drag == Drag::None);
    assert_eq!(state.palette.picker, PickerKind::None);
    assert!(state.palette.quick_results.is_empty());
    wait_for(&mut state, |s| s.files.tree.pending_open == 0);
    state.tick();
    assert!(
        state.preview.viewer.is_none(),
        "stale file open should be ignored"
    );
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
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    let viewer = state.preview.viewer.as_ref().expect("viewer opened");
    assert_eq!(viewer.path, "note.txt");
    assert_eq!(viewer.selected_line, Some(2));
    assert!((state.preview.viewer_scroll - 40.0).abs() < 0.1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_press_on_a_code_line_is_dispatched_by_its_key() {
    let dir = fresh_dir("line-press");
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "one\ntwo\nthree\n");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    state.handle_pointer_down(10.0, 10.0, Some("viewline.1".to_owned()));
    let selected = state.preview.viewer.as_ref().map(|v| v.selected_line);
    assert_eq!(selected, Some(Some(1)));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_file_job_blocks_dotenv_secret() {
    let dir = fresh_dir("dotenv-block");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let secret = dir.join(".env");
    let _ = fs::write(&secret, "TOKEN=secret\n");
    let root = lumen_common::paths::canonicalize(&dir).unwrap();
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

/// The viewer's byte cap (`files/open.rs`): the largest file the editor takes.
const VIEW_CAP: usize = lumen_editor::limits::EDIT_MAX_BYTES;

#[test]
fn build_history_keeps_compaction_summary_and_read_file_handles_utf8_truncation() {
    let messages = vec![
        Msg::system("[Compacted earlier session context]\n- User: hi"),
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
    let root = lumen_common::paths::canonicalize(&dir).unwrap();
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
fn failed_open_file_is_not_remembered_as_recent() {
    let dir = fresh_dir("failed-recent");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("ws");
    let _ = fs::create_dir_all(&workspace);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.ws.cwd = workspace;
    state.open_file("missing-file.rs");
    wait_for(&mut state, |s| s.files.tree.pending_open == 0);
    assert_eq!(state.files.tree.pending_open, 0);
    assert!(
        !state
            .ws
            .recent_files
            .iter()
            .any(|path| path.contains("missing-file.rs")),
        "recent={:?}",
        state.ws.recent_files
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
    let root = lumen_common::paths::canonicalize(&dir).unwrap();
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
    let root = lumen_common::paths::canonicalize(&dir).unwrap();
    let big = dir.join("big.txt");
    let _ = fs::write(&big, numbered_lines(20_000));
    let result = read_file_job(root.clone(), big, "big.txt".into(), 1);
    assert_eq!(result.lines.len(), 20_000);
    assert_eq!(&result.lines[15_000], "line 15000");
    assert!(!result.truncated);

    let huge = dir.join("huge.txt");
    let line = "x".repeat(99);
    let total = VIEW_CAP / 100 + VIEW_CAP / 800;
    let body = format!("{line}\n").repeat(total);
    assert!(body.len() > VIEW_CAP);
    let size = body.len() as u64;
    let _ = fs::write(&huge, body);
    let result = read_file_job(root.clone(), huge, "huge.txt".into(), 2);
    assert!(result.truncated, "past the byte cap the footer must say so");
    assert!(result.lines.len() < total && result.lines.len() >= VIEW_CAP / 100);
    assert_eq!(result.size, size);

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

#[test]
fn viewer_decodes_utf16_bom_and_crlf_and_reports_the_format() {
    let dir = fresh_dir("viewer-encodings");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let root = lumen_common::paths::canonicalize(&dir).unwrap();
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
    let root = lumen_common::paths::canonicalize(&dir).unwrap();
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
