//! Vim editing through the real key path: registers and the clipboard seam, Ex commands that
//! save and quit, undo, `.` repeat, the status line and the pasted-text rule.

use std::fs;

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::*;

fn open_in_vim(tag: &str, text: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    fs::write(state.cwd.join("note.txt"), text).expect("write fixture");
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
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            let name: String = chars.clone().take_while(|c| *c != '>').collect();
            let key = match name.as_str() {
                "Esc" => Some(KeyInput::Escape),
                "CR" => Some(KeyInput::Enter),
                "BS" => Some(KeyInput::Backspace),
                _ => None,
            };
            if let Some(key) = key {
                for _ in 0..=name.len() {
                    chars.next();
                }
                state.handle_key(key);
                continue;
            }
        }
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
}

fn text(state: &State) -> String {
    state
        .editor
        .as_ref()
        .map(|e| e.text.clone())
        .unwrap_or_default()
}

fn cmd(ch: char) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
    }
}

#[test]
fn yank_delete_and_put_use_the_clipboard_seam() {
    let clipboard = install_clipboard_double();
    let (mut state, dir) = open_in_vim("vimed-clip", "one\ntwo\n");
    keys(&mut state, "yy");
    assert_eq!(clipboard.copied().last().map(String::as_str), Some("one\n"));
    keys(&mut state, "jdd");
    assert_eq!(
        clipboard.copied().last().map(String::as_str),
        Some("two\n"),
        "deletes fill the clipboard too"
    );
    keys(&mut state, "P");
    assert_eq!(text(&state), "two\none\n", "put reads the clipboard back");
    keys(&mut state, "\"ayw\"_dd");
    assert_eq!(
        clipboard.copied().last().map(String::as_str),
        Some("two\n"),
        "named and black-hole registers leave the clipboard alone"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ex_write_saves_and_wq_leaves_edit_mode_and_q_refuses_unsaved_changes() {
    let (mut state, dir) = open_in_vim("vimed-ex", "alpha\nbeta\n");
    keys(&mut state, "xjx");
    keys(&mut state, ":q<CR>");
    assert!(state.edit_mode, "{}", state.status);
    assert!(state.status.contains("E37"), "{}", state.status);
    keys(&mut state, ":w<CR>");
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.txt")).unwrap_or_default(),
        "lpha\neta\n"
    );
    assert!(
        state.edit_mode && state.editor.as_ref().is_some_and(|e| !e.dirty),
        "saving keeps editing"
    );
    keys(&mut state, "x:wq<CR>");
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.txt")).unwrap_or_default(),
        "lpha\nta\n"
    );
    assert!(!state.edit_mode, "{}", state.status);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn q_bang_discards_and_ex_substitute_edits_with_one_undo_step() {
    let (mut state, dir) = open_in_vim("vimed-sub", "foo bar\nfoo baz\n");
    keys(&mut state, ":%s/foo/X/<CR>");
    assert_eq!(text(&state), "X bar\nX baz\n");
    assert!(state.status.contains("NORMAL"), "{}", state.status);
    keys(&mut state, "u");
    assert_eq!(text(&state), "foo bar\nfoo baz\n");
    assert!(
        state.editor.as_ref().is_some_and(|e| !e.dirty),
        "undoing back to the saved text is clean again"
    );
    keys(&mut state, "dd:q!<CR>");
    assert!(!state.edit_mode && state.editor.is_none());
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.txt")).unwrap_or_default(),
        "foo bar\nfoo baz\n"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dot_macros_and_counts_work_through_the_state() {
    let (mut state, dir) = open_in_vim("vimed-dot", "a b c d\nline2\nline3\n");
    keys(&mut state, "dw..");
    assert_eq!(text(&state), "d\nline2\nline3\n");
    keys(&mut state, "qqA!<Esc>jq@q");
    assert_eq!(text(&state), "d!\nline2!\nline3\n");
    keys(&mut state, "u");
    assert_eq!(
        text(&state),
        "d!\nline2\nline3\n",
        "the whole macro run is one undo step"
    );
    keys(&mut state, "u");
    assert_eq!(text(&state), "d\nline2\nline3\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cmd_z_and_ctrl_r_style_chords_undo_and_redo_in_vim_mode() {
    let (mut state, dir) = open_in_vim("vimed-undo", "abc\n");
    keys(&mut state, "xx");
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "bc\n", "one undo step per command");
    state.handle_key(KeyInput::Redo);
    assert_eq!(text(&state), "c\n");
    keys(&mut state, "u");
    assert!(state.handle_chord(cmd('r')), "Cmd+R is redo in Normal mode");
    assert_eq!(text(&state), "c\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn text_arriving_in_one_piece_is_a_paste_never_a_command_sequence() {
    let (mut state, dir) = open_in_vim("vimed-paste", "abc\n");
    state.handle_key(KeyInput::Text("dd".into()));
    assert_eq!(
        text(&state),
        "ddabc\n",
        "pasted `dd` is text in the buffer, not a delete"
    );
    keys(&mut state, "A");
    state.handle_key(KeyInput::Text("xy".into()));
    keys(&mut state, "<Esc>");
    assert_eq!(text(&state), "ddabcxy\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn escape_in_normal_mode_leaves_the_editor_but_cancels_a_pending_command_first() {
    let (mut state, dir) = open_in_vim("vimed-esc", "abc\n");
    keys(&mut state, "d<Esc>");
    assert!(state.edit_mode, "Escape cancelled the pending `d`");
    keys(&mut state, "<Esc>");
    assert!(!state.edit_mode, "a second Escape leaves edit mode");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn vim_search_highlights_use_the_engine_pattern_syntax() {
    let (mut state, dir) = open_in_vim("vimed-highlight", "foobar one\nfooqux two\n");
    keys(&mut state, "/\\vfoo\\zsbar<CR>");
    assert_eq!(
        state.matches().ranges,
        vec![3..6],
        "\\v and \\zs highlight only what the engine matched"
    );
    keys(&mut state, "/\\v(one|two)<CR>");
    assert_eq!(state.matches().ranges, vec![7..10, 18..21]);
    let _ = fs::remove_dir_all(&dir);
}
