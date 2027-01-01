//! Undo grouping, line endings, size limits and changes on disk.

use super::super::support::*;
use crate::*;
use lumen_input::KeyInput;
use std::fs;
use std::time::Duration;

#[test]
fn crlf_files_keep_crlf_through_an_edit_and_a_save() {
    let (mut state, dir) = fresh_state("depth-crlf");
    fs::write(dir.join("workspace/win.txt"), b"one\r\ntwo\r\n").expect("fixture");
    state.open_file("win.txt");
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    state.enter_edit_mode();
    assert_eq!(text(&state), "one\ntwo\n", "the buffer is LF");
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::End);
    state.handle_key(KeyInput::Enter);
    type_text(&mut state, "three");
    state.save_editor(false);
    assert_eq!(
        fs::read(dir.join("workspace/win.txt")).unwrap_or_default(),
        b"one\r\ntwo\r\nthree\r\n"
    );
}

#[test]
fn a_file_that_changes_on_disk_is_followed_when_clean_and_asks_when_dirty() {
    let (mut state, dir) = editing_state("depth-disk", "one\n");
    state.store.clock.freeze();
    state.store.clock.advance(Duration::from_millis(1100));
    fs::write(dir.join("workspace/note.rs"), "from outside\n").expect("write");
    assert!(state.poll_editor_disk());
    assert_eq!(
        text(&state),
        "from outside\n",
        "a clean buffer follows the file"
    );
    assert!(state.status.contains("reloaded"), "{}", state.status);

    type_text(&mut state, "X");
    state.store.clock.advance(Duration::from_millis(1100));
    fs::write(dir.join("workspace/note.rs"), "changed again\n").expect("write");
    assert!(state.poll_editor_disk());
    assert_eq!(
        state.edit_prompt(),
        Some(&EditPrompt::Conflict),
        "a dirty buffer asks before anything is overwritten"
    );
    assert!(text(&state).starts_with('X'), "nothing was thrown away");
    state.resolve_edit_prompt(PromptChoice::Reload);
    assert_eq!(text(&state), "changed again\n");
}

#[test]
fn a_file_over_the_limit_is_refused_with_a_read_only_message() {
    let (mut state, dir) = fresh_state("depth-big");
    let big = "x\n".repeat(lumen_editor::limits::EDIT_MAX_BYTES / 2 + 5);
    fs::write(dir.join("workspace/big.txt"), big).expect("fixture");
    state.open_file("big.txt");
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    state.enter_edit_mode();
    assert!(!state.code.edit_mode && state.code.editor.is_none());
    assert!(state.status.contains("read-only"), "{}", state.status);
}
