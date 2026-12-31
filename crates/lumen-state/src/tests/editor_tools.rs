//! State tests: editor, format-on-save and language server.

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::support::*;
use crate::*;
use lumen_input::KeyInput;

#[test]
fn dirty_editor_is_preserved_when_reentering_edit_mode() {
    let dir = fresh_dir("editor-preserve");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(workspace.join("note.txt"), "hello");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("note.txt");
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    state.enter_edit_mode();
    assert!(state.code.edit_mode);
    state.handle_key(KeyInput::Text("X".into()));
    state.exit_edit_mode();
    assert!(!state.code.edit_mode);
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty)
    );
    state.enter_edit_mode();
    assert!(state.code.edit_mode);
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty && editor.text.starts_with('X'))
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn save_bang_overwrites_after_disk_conflict() {
    let (mut state, dir) = fresh_state("save-bang");
    let file = dir.join("workspace/note.txt");
    let _ = fs::write(&file, "one\n");
    state.open_file("note.txt");
    assert!(wait_until(|| {
        state.tick();
        state.preview.viewer.is_some()
    }));
    state.enter_edit_mode();
    if let Some(editor) = state.code.editor.as_mut() {
        editor.text = "mine\n".into();
        editor.dirty = true;
    }
    // Different length so the change is detected even within one mtime tick.
    let _ = fs::write(&file, "theirs changed on disk\n");
    state.handle_command("/save");
    assert!(
        state.status.contains("changed on disk"),
        "status={}",
        state.status
    );
    state.handle_command("/save!");
    assert!(state.status.starts_with("Saved"), "status={}", state.status);
    assert_eq!(fs::read_to_string(&file).unwrap_or_default(), "mine\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn format_result_is_discarded_when_buffer_changed_meanwhile() {
    let (mut state, _dir) = editing_state("fmt-stale", "let a = 1;\n");
    state.code.tools.format_runner = slow_upper;
    state.handle_command("/format");
    state.handle_key(KeyInput::Text("x".into()));
    state.settle_background_jobs(CEILING);
    let text = state
        .code
        .editor
        .as_ref()
        .map(|e| e.text.clone())
        .unwrap_or_default();
    assert!(
        text.contains('x') && !text.contains("LET"),
        "text: {text:?}"
    );
    assert!(state.status.contains("discarded"), "{}", state.status);
}

#[test]
fn format_on_save_aborts_when_formatter_fails() {
    let (mut state, dir) = editing_state("fmt-save-fail", "let a = 1;\n");
    state.code.tools.format_runner = failing_format;
    state.set_format_on_save(true);
    state.save_editor(false);
    state.settle_background_jobs(CEILING);
    assert!(
        state.status.starts_with("Format failed; save aborted"),
        "{}",
        state.status
    );
    assert!(state.code.edit_mode);
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "let a = 1;\n"
    );
}

#[test]
fn format_on_save_cancels_when_buffer_changes_while_formatting() {
    let (mut state, dir) = editing_state("fmt-save-stale", "let a = 1;\n");
    state.code.tools.format_runner = slow_upper;
    state.set_format_on_save(true);
    state.save_editor(false);
    state.handle_key(KeyInput::Text("x".into()));
    state.settle_background_jobs(CEILING);
    assert!(state.status.contains("Save cancelled"), "{}", state.status);
    assert!(state.code.edit_mode);
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "let a = 1;\n"
    );
}

#[test]
fn a_save_during_a_running_format_is_not_lost() {
    let (mut state, dir) = editing_state("fmt-join", "let a = 1;\n");
    state.code.tools.format_runner = slow_upper;
    state.handle_command("/format");
    state.set_format_on_save(true);
    state.save_editor(false);
    state.settle_background_jobs(CEILING);
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "LET A = 1;\n"
    );
}

#[test]
fn a_save_after_typing_supersedes_the_older_format() {
    let (mut state, dir) = editing_state("fmt-again", "let a = 1;\n");
    state.code.tools.format_runner = slow_upper;
    state.set_format_on_save(true);
    state.save_editor(false);
    state.handle_key(KeyInput::Text("x".into()));
    state.save_editor(false);
    state.settle_background_jobs(CEILING);
    let written = fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default();
    assert!(
        written.contains('X') && written.contains("LET"),
        "{written:?}"
    );
}

#[test]
fn opening_another_file_while_editor_dirty_is_blocked() {
    let dir = fresh_dir("dirty-open-block");
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = fs::write(
        workspace.join("one.txt"),
        "one
",
    );
    let _ = fs::write(
        workspace.join("two.txt"),
        "two
",
    );
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&workspace);
    state.open_file("one.txt");
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    state.enter_edit_mode();
    state.handle_key(KeyInput::Text("X".into()));
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty)
    );
    state.open_file("two.txt");
    assert!(
        state.status.contains("Unsaved edits"),
        "status={}",
        state.status
    );
    assert_eq!(state.files.tree.pending_open, 0);
    assert_eq!(
        state
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.as_str()),
        Some("one.txt")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn incremental_viewer_rows_always_equal_a_full_rebuild() {
    use lumen_editor::metrics::editor_plain_lines;
    use lumen_editor::metrics::sync_plain_lines;
    let mut text = String::new();
    let mut rows = editor_plain_lines(&text);
    // Deterministic pseudo-random edits: insert, delete a span, split and join lines.
    let mut seed = 0x2545_f491_u64;
    let mut next = move |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound.max(1) as u64) as usize
    };
    for step in 0..600 {
        let chars: Vec<char> = text.chars().collect();
        let at = next(chars.len() + 1);
        match next(5) {
            0 | 1 => {
                let piece = ["a", "bc", "\n", "x\ny", "é", ""][next(6)];
                text = chars[..at].iter().collect::<String>()
                    + piece
                    + &chars[at..].iter().collect::<String>();
            }
            2 => {
                let to = (at + next(6)).min(chars.len());
                text = chars[..at].iter().chain(&chars[to..]).collect();
            }
            3 => text.push_str("\n\n"),
            _ => text.clear(),
        }
        sync_plain_lines(&mut rows, &text);
        assert_eq!(rows, editor_plain_lines(&text), "step {step}: {text:?}");
    }
}

#[test]
fn saving_keeps_the_buffer_the_caret_and_the_undo_history() {
    let (mut state, dir) = editing_state("save-keeps-editing", "one\n");
    state.handle_key(KeyInput::Text("X".into()));
    state.handle_key(KeyInput::Text("Y".into()));
    state.save_editor(false);
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "XYone\n"
    );
    let editor = state.code.editor.as_ref();
    assert!(state.code.edit_mode && editor.is_some_and(|e| !e.dirty && e.cursor == 2));
    state.handle_key(KeyInput::Text("Z".into()));
    assert!(state.code.editor.as_ref().is_some_and(|e| e.dirty));
    state.handle_key(KeyInput::Undo);
    state.handle_key(KeyInput::Undo);
    assert_eq!(
        state.code.editor.as_ref().map(|e| e.text.as_str()),
        Some("one\n"),
        "undo reaches back past the save"
    );
}

/// A state editing `note.rs` with an unsaved `x`, and a fake model whose turns record what the
/// file on disk held when they ran.
fn turn_state(tag: &str) -> (State, TestDir, Arc<Mutex<Vec<String>>>) {
    let (mut state, dir) = editing_state(tag, "one\n");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let file = dir.join("workspace/note.rs");
    assert!(
        state.add_fake_model("fake", "fake-save", move |_request, emit| {
            if let Ok(mut list) = sink.lock() {
                list.push(fs::read_to_string(&file).unwrap_or_default());
            }
            emit(lumen_provider::ChatEvent::Done { text: "ok".into() });
        })
    );
    state.models.provider = "fake".into();
    state.models.model = "fake-save".into();
    state.handle_key(KeyInput::Text("x".into()));
    (state, dir, seen)
}

fn send(state: &mut State) {
    state.composer.draft = "go".into();
    state.submit();
    wait_for(state, |s| !s.busy());
}

#[test]
fn unsaved_buffers_are_on_disk_before_the_turn_runs() {
    let (mut state, _dir, seen) = turn_state("turn-save");
    send(&mut state);
    assert_eq!(
        seen.lock().map(|s| s.clone()).unwrap_or_default(),
        ["xone\n"]
    );
    assert!(
        state.toasts().iter().any(|t| t.body == "note.rs"),
        "it says what it saved: {:?}",
        state.toasts()
    );
}

#[test]
fn a_conflicted_buffer_and_the_setting_turned_off_leave_the_disk_alone() {
    let (mut state, dir, seen) = turn_state("turn-conflict");
    let file = dir.join("workspace/note.rs");
    let _ = fs::write(&file, "changed outside\n");
    send(&mut state);
    assert_eq!(
        fs::read_to_string(&file).unwrap_or_default(),
        "changed outside\n"
    );
    assert!(
        state
            .toasts()
            .iter()
            .any(|t| t.title.starts_with("Not saved")),
        "{:?}",
        state.toasts()
    );
    drop(seen);

    let (mut state, dir, _seen) = turn_state("turn-off");
    state.set_save_before_turn(false);
    send(&mut state);
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "one\n"
    );
}

#[test]
fn sending_does_not_create_a_never_saved_file() {
    let (mut state, dir) = fresh_state("turn-new");
    state.open_unsaved_file("new.rs", "draft\n".into());
    state.save_before_turn(&state.ws.cwd.clone());
    assert!(!dir.join("workspace/new.rs").exists());
}

#[test]
fn a_turn_waits_for_the_running_save_and_the_text_typed_since() {
    let (mut state, dir, seen) = turn_state("turn-slow-save");
    let big = "line\n".repeat(60_000);
    if let Some(editor) = state.code.editor.as_mut() {
        editor.text = format!("first {big}");
        editor.cursor = 0;
        editor.dirty = true;
    }
    state.save_editor(false);
    assert!(state.editor_save_in_flight());
    state.handle_key(KeyInput::Text("second ".into()));
    state.composer.draft = "go".into();
    state.submit();
    // The save cannot land before a tick, so the turn is held all this while.
    std::thread::sleep(Duration::from_millis(200));
    assert!(seen.lock().is_ok_and(|seen| seen.is_empty()));
    wait_for(&mut state, |s| !s.busy() && !s.editor_save_in_flight());
    let expected = state.code.editor.as_ref().map(|e| e.text.clone());
    assert_eq!(seen.lock().ok().and_then(|s| s.first().cloned()), expected);
    assert!(
        !state
            .toasts()
            .iter()
            .any(|t| t.title.starts_with("Not saved")),
        "{:?}",
        state.toasts()
    );
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).ok(),
        expected
    );
}

#[test]
fn a_turn_sees_the_text_of_a_save_still_being_formatted() {
    let (mut state, dir, seen) = turn_state("turn-formatting");
    state.code.tools.format_runner = gated_upper;
    state.set_format_on_save(true);
    state.save_editor(false);
    send(&mut state);
    assert_eq!(
        seen.lock().map(|s| s.clone()).unwrap_or_default(),
        ["xone\n"]
    );
    release(&dir.join("workspace"));
    state.settle_background_jobs(CEILING);
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.rs")).unwrap_or_default(),
        "XONE\n"
    );
}
