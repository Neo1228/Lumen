//! One undo history per buffer: the same whether the plain editor, several cursors or Vim made
//! the change, and never another file's.

use std::fs;

use lumen_input::KeyInput;

use super::support::*;
use crate::*;

fn open(state: &mut State, name: &str, text: &str) {
    fs::write(state.ws.cwd.join(name), text).expect("write fixture");
    state.open_file(name);
    wait_for(state, |s| {
        s.preview.viewer.as_ref().is_some_and(|v| v.path == name)
    });
    state.enter_edit_mode();
    assert!(state.code.editor.is_some(), "{}", state.status);
}

fn typed(state: &mut State, text: &str) {
    for ch in text.chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
}

#[test]
fn vim_undo_after_switching_tabs_leaves_the_other_file_alone() {
    let (mut state, dir) = fresh_state("history-tabs");
    state.set_vim_mode(true);
    open(&mut state, "a.txt", "alpha\n");
    typed(&mut state, "x");
    // A dirty buffer asks before another file takes the viewer.
    state.save_editor(false);
    wait_for(&mut state, |s| {
        s.code.editor.as_ref().is_some_and(|e| !e.dirty)
    });
    state.promote_preview_active();
    open(&mut state, "b.txt", "beta\n");
    state.promote_preview_active();
    typed(&mut state, "u");
    assert_eq!(text(&state), "beta\n", "nothing was changed in b yet");
    typed(&mut state, "Ab");
    state.handle_key(KeyInput::Escape);
    state.switch_editor_tab(0);
    assert_eq!(text(&state), "lpha\n");
    typed(&mut state, "u");
    assert_eq!(text(&state), "alpha\n", "a kept its own history");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn one_history_serves_the_plain_editor_and_vim() {
    let (mut state, dir) = fresh_state("history-modes");
    open(&mut state, "note.txt", "one\n");
    typed(&mut state, "zero ");
    state.set_vim_mode(true);
    typed(&mut state, "x");
    assert_eq!(text(&state), "zero ne\n");
    typed(&mut state, "uuu");
    assert_eq!(text(&state), "one\n", "Vim undoes what was typed before it");
    state.set_vim_mode(false);
    state.handle_key(KeyInput::Redo);
    state.handle_key(KeyInput::Redo);
    state.handle_key(KeyInput::Redo);
    assert_eq!(text(&state), "zero ne\n", "and the plain editor redoes it");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_multi_cursor_edit_stays_undoable_after_later_typing() {
    let (mut state, dir) = fresh_state("history-multi");
    open(&mut state, "note.txt", "aa\nbb\n");
    state.multi_add_cursor_vertical(true);
    typed(&mut state, "-");
    assert_eq!(text(&state), "-aa\n-bb\n");
    state.clear_multi_cursors();
    typed(&mut state, "!");
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "-aa\n-bb\n");
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "aa\nbb\n");
    assert_eq!(state.editor_cursor_count(), 2, "both carets come back");
    let _ = fs::remove_dir_all(&dir);
}
