//! State tests: editor, format-on-save and language server.

use std::fs;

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
