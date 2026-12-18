//! Vim visual mode through the real key path: selection range, delete, yank, `gg`.

use std::fs;

use lumen_input::KeyInput;

use super::support::*;
use crate::*;

fn open_in_vim(tag: &str, text: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let file = state.cwd.join("note.txt");
    fs::write(&file, text).expect("write fixture");
    state.set_vim_mode(true);
    state.open_file("note.txt");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "note.txt")
    });
    state.enter_edit_mode();
    assert!(
        state.edit_mode && state.editor.is_some(),
        "{}",
        state.status
    );
    (state, dir)
}

fn keys(state: &mut State, input: &str) {
    for ch in input.chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
}

fn text(state: &State) -> String {
    state
        .editor
        .as_ref()
        .map(|editor| editor.text.clone())
        .unwrap_or_default()
}

fn cursor(state: &State) -> usize {
    state.editor.as_ref().map_or(0, |editor| editor.cursor)
}

#[test]
fn visual_x_deletes_the_whole_selection_and_returns_to_normal() {
    let (mut state, dir) = open_in_vim("vim-visual-x", "hello world\nsecond\n");
    keys(&mut state, "vlll");
    assert_eq!(
        state.vim_editor_mode(),
        lumen_editor::vim::Mode::Visual(lumen_editor::vim::VisualKind::Char)
    );
    keys(&mut state, "x");
    assert_eq!(text(&state), "o world\nsecond\n");
    assert_eq!(state.vim_editor_mode(), lumen_editor::vim::Mode::Normal);
    assert_eq!(cursor(&state), 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn visual_anchor_is_where_v_was_pressed_not_the_file_start() {
    let (mut state, dir) = open_in_vim("vim-visual-anchor", "abcdef\n");
    keys(&mut state, "lll");
    keys(&mut state, "vld");
    assert_eq!(text(&state), "abcf\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn visual_backwards_selection_deletes_the_same_span() {
    let (mut state, dir) = open_in_vim("vim-visual-back", "abcdef\n");
    keys(&mut state, "llll");
    keys(&mut state, "vhh");
    keys(&mut state, "x");
    assert_eq!(text(&state), "abf\n");
    assert_eq!(cursor(&state), 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn visual_line_delete_removes_whole_lines() {
    let (mut state, dir) = open_in_vim("vim-visual-line", "one\ntwo\nthree\nfour\n");
    keys(&mut state, "jVjd");
    assert_eq!(text(&state), "one\nfour\n");
    assert_eq!(cursor(&state), 4);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gg_returns_to_the_first_line_and_extends_a_selection() {
    let (mut state, dir) = open_in_vim("vim-gg", "one\ntwo\nthree\n");
    keys(&mut state, "jj");
    assert_eq!(cursor(&state), 8);
    keys(&mut state, "gg");
    assert_eq!(cursor(&state), 0);
    keys(&mut state, "jjvggd");
    assert_eq!(text(&state), "hree\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn visual_delete_is_one_undo_step() {
    let (mut state, dir) = open_in_vim("vim-visual-undo", "abcdef\n");
    keys(&mut state, "vlld");
    assert_eq!(text(&state), "def\n");
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "abcdef\n");
    let _ = fs::remove_dir_all(&dir);
}
