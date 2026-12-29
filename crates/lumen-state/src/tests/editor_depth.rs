//! The non-Vim editor from the key path: find / replace, go to line, comment toggle, auto-indent,
//! undo grouping, file formats and the file changing on disk.

use std::fs;
use std::time::Duration;

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::editor::BarKind;
use crate::*;

fn chord(ch: char, shift: bool, alt: bool) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift,
            alt,
            cmd: true,
        },
    }
}

fn caret(state: &State) -> usize {
    state.code.editor.as_ref().map_or(0, |e| e.cursor)
}

#[test]
fn find_walks_matches_with_wraparound_and_reports_the_position() {
    let (mut state, _dir) = editing_state("depth-find", "let foo = 1;\nlet Foo = foo;\n");
    assert!(
        state.handle_chord(chord('f', false, false)),
        "Cmd+F opens the bar"
    );
    type_text(&mut state, "foo");
    let bar = state.editor_bar().expect("bar open");
    assert_eq!(
        (bar.total, bar.current),
        (3, Some(1)),
        "typing selects the first match from the caret"
    );
    assert_eq!(state.code.editor.as_ref().and_then(|e| e.anchor), Some(4));
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        caret(&state),
        "let foo = 1;\nlet Foo".len(),
        "case-insensitive by default"
    );
    state.handle_key(KeyInput::Enter);
    state.handle_key(KeyInput::Enter);
    assert!(state.status.contains("wrapped"), "{}", state.status);
    assert_eq!(caret(&state), "let foo".len());
    state.handle_key(KeyInput::Newline);
    assert_eq!(
        state.editor_bar().and_then(|b| b.current),
        Some(3),
        "Shift+Enter steps back"
    );
    assert!(
        state.handle_chord(chord('c', false, true)),
        "Cmd+Opt+C toggles case"
    );
    assert_eq!(state.editor_bar().map(|b| b.total), Some(2));
    state.handle_key(KeyInput::Escape);
    assert!(
        state.editor_bar().is_none() && state.code.edit_mode,
        "Esc closes the bar, not the editor"
    );
}

#[test]
fn replace_one_and_replace_all_with_regex_captures_are_single_undo_steps() {
    let (mut state, _dir) = editing_state("depth-replace", "a1 b22 c333\n");
    assert!(state.handle_chord(chord('f', false, true)));
    assert_eq!(
        state.editor_bar().map(|b| b.bar.kind),
        Some(BarKind::Replace)
    );
    assert!(state.handle_chord(chord('r', false, true)), "regex mode");
    type_text(&mut state, r"(\d+)");
    state.handle_key(KeyInput::Tab);
    type_text(&mut state, "<$1>");
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        text(&state),
        "a<1> b22 c333\n",
        "Enter in the replacement field replaces the current match"
    );
    let all = Chord {
        key: ChordKey::Enter,
        mods: ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
    };
    assert!(state.handle_chord(all));
    assert_eq!(text(&state), "a<<1>> b<22> c<333>\n");
    state.handle_key(KeyInput::Escape);
    state.handle_key(KeyInput::Undo);
    assert_eq!(
        text(&state),
        "a<1> b22 c333\n",
        "replace all undoes as one step"
    );
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "a1 b22 c333\n");
}

#[test]
fn a_bad_regex_shows_the_reason_instead_of_matching_nothing_silently() {
    let (mut state, _dir) = editing_state("depth-badre", "abc\n");
    state.handle_chord(chord('f', false, false));
    state.handle_chord(chord('r', false, true));
    let plain = state.editor_chrome_height();
    type_text(&mut state, "(");
    assert!(
        state
            .editor_bar()
            .is_some_and(|b| b.bar.error.as_deref() == Some("unclosed group"))
    );
    assert!(
        state.editor_chrome_height() > plain,
        "the bar makes room for the reason"
    );
    state.handle_key(KeyInput::Backspace);
    type_text(&mut state, "b");
    assert!(state.editor_bar().is_some_and(|b| b.bar.error.is_none()));
    assert!((state.editor_chrome_height() - plain).abs() < f32::EPSILON);
}

#[test]
fn replacing_in_a_file_fills_groups_only_for_a_regex() {
    let (mut state, _dir) = editing_state("depth-literal", "a.b a.b\n");
    state.handle_chord(chord('f', false, true));
    type_text(&mut state, "a.b");
    state.handle_key(KeyInput::Tab);
    type_text(&mut state, "$1&\\n");
    state.bar_action(BarAction::ReplaceAll);
    assert_eq!(text(&state), "$1&\\n $1&\\n\n");
}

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
    let big = "x".repeat(2 * 1024 * 1024 + 10);
    fs::write(dir.join("workspace/big.txt"), big).expect("fixture");
    state.open_file("big.txt");
    wait_for(&mut state, |s| s.preview.viewer.is_some());
    state.enter_edit_mode();
    assert!(!state.code.edit_mode && state.code.editor.is_none());
    assert!(state.status.contains("read-only"), "{}", state.status);
}

#[test]
fn auto_close_pairs_insert_skip_and_wrap_selections() {
    let (mut state, _dir) = editing_state("depth-auto-close", "");
    type_text(&mut state, "(");
    assert_eq!(text(&state), "()");
    assert_eq!(caret(&state), 1, "caret sits inside the pair");
    state.handle_key(KeyInput::Backspace);
    assert_eq!(text(&state), "");
    assert_eq!(caret(&state), 0);

    type_text(&mut state, "(");
    type_text(&mut state, ")");
    assert_eq!(text(&state), "()", "typing the closer steps over it");
    assert_eq!(caret(&state), 2);

    state.edit_buffer_for_test(|field| field.move_to(1, false));
    state.handle_key(KeyInput::Backspace);
    assert_eq!(text(&state), "", "Backspace between a pair removes both");

    type_text(&mut state, "foo");
    state.edit_buffer_for_test(|field| field.select(0..3));
    state.handle_key(KeyInput::Text("(".into()));
    assert_eq!(
        text(&state),
        "(foo)",
        "typing an opener wraps the selection"
    );
    state.handle_key(KeyInput::Text("\"".into()));
    assert_eq!(
        text(&state),
        "(\"foo\")",
        "quotes wrap the selected run too"
    );
}
