//! Find and replace in the editor.

use super::super::support::*;
use crate::editor::BarKind;
use crate::*;
use lumen_input::Chord;
use lumen_input::ChordKey;
use lumen_input::ChordMods;
use lumen_input::KeyInput;

#[test]
fn find_select_all_matches_edits_and_replaces_at_every_cursor() {
    let (mut state, _dir) = editing_state("r25-find-cursors", "foo a\nfoo b\nfoo c\n");
    state.handle_chord(chord(ChordKey::Char('f'), false, false, true));
    type_text(&mut state, "foo");
    assert!(state.handle_chord(chord(ChordKey::Enter, false, true, false)));
    assert_eq!(
        state.editor_cursor_count(),
        3,
        "primary plus two extra matches"
    );
    assert_eq!(state.editor_extra_carets().len(), 2);
    state.handle_key(KeyInput::Escape);
    type_text(&mut state, "bar");
    assert_eq!(text(&state), "bar a\nbar b\nbar c\n");
    for _ in 0..3 {
        state.handle_key(KeyInput::Undo);
    }
    assert_eq!(text(&state), "foo a\nfoo b\nfoo c\n");

    // Replace bar: reopen keeps the query; select every match as a cursor from the replacement
    // field, then replace them all in one step.
    state.handle_key(KeyInput::Escape);
    state.handle_chord(chord(ChordKey::Char('f'), false, true, true));
    assert_eq!(
        state.editor_bar().map(|b| b.bar.kind),
        Some(BarKind::Replace)
    );
    assert_eq!(
        state.editor_bar().map(|b| b.bar.query),
        Some("foo".to_owned())
    );
    state.handle_key(KeyInput::Tab);
    type_text(&mut state, "baz");
    state.handle_chord(chord(ChordKey::Enter, false, true, false));
    assert_eq!(state.editor_cursor_count(), 3);
    assert_eq!(
        state.editor_bar().map(|b| b.bar.focus),
        Some(BarField::Replacement)
    );
    state.handle_key(KeyInput::Enter);
    assert_eq!(text(&state), "baz a\nbaz b\nbaz c\n");
    state.handle_key(KeyInput::Escape);
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "foo a\nfoo b\nfoo c\n");
}

fn cmd_chord(ch: char, shift: bool, alt: bool) -> Chord {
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
        state.handle_chord(cmd_chord('f', false, false)),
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
        state.handle_chord(cmd_chord('c', false, true)),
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
    assert!(state.handle_chord(cmd_chord('f', false, true)));
    assert_eq!(
        state.editor_bar().map(|b| b.bar.kind),
        Some(BarKind::Replace)
    );
    assert!(
        state.handle_chord(cmd_chord('r', false, true)),
        "regex mode"
    );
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
    state.handle_chord(cmd_chord('f', false, false));
    state.handle_chord(cmd_chord('r', false, true));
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
    state.handle_chord(cmd_chord('f', false, true));
    type_text(&mut state, "a.b");
    state.handle_key(KeyInput::Tab);
    type_text(&mut state, "$1&\\n");
    state.bar_action(BarAction::ReplaceAll);
    assert_eq!(text(&state), "$1&\\n $1&\\n\n");
}
