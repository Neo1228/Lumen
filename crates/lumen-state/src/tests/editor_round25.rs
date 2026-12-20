//! Round 25 editor features: JPEG/GIF preview decode, brace folds, sticky symbol header, column
//! selection, find/replace at multiple cursors and split scroll sync.


use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::*;

fn chord(key: ChordKey, shift: bool, alt: bool, cmd: bool) -> Chord {
    Chord {
        key,
        mods: ChordMods { shift, alt, cmd },
    }
}

fn type_text(state: &mut State, text: &str) {
    for ch in text.chars() {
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

#[test]
fn column_selection_replaces_every_line_in_the_rectangle() {
    let (mut state, _dir) = editing_state("r25-box", "abcd\nefgh\nijkl\n");
    state.edit_buffer_for_test(|field| field.move_to(1, false));
    state.multi_start_box_selection(1);
    assert!(state.multi_extend_box_selection(13));
    assert_eq!(state.editor_block_selection(), Some(((0, 1), (2, 3))));
    let decor = state.editor_decor(0..3);
    assert_eq!(decor.block_rows.len(), 3);
    assert_eq!((decor.block_rows[0].from, decor.block_rows[0].to), (1, 3));
    assert_eq!((decor.block_rows[2].line, decor.block_rows[2].to), (2, 3));

    type_text(&mut state, "X");
    assert_eq!(text(&state), "aXd\neXh\niXl\n");
    assert!(state.editor_block_selection().is_none());
    assert_eq!(state.editor.as_ref().map(|e| e.cursor), Some(2));
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "abcd\nefgh\nijkl\n");

    // Delete clears the rectangle as one undo step; Escape drops it without editing.
    state.multi_start_box_selection(0);
    assert!(state.multi_extend_box_selection(11));
    assert_eq!(state.editor_block_selection(), Some(((0, 0), (2, 1))));
    state.handle_key(KeyInput::Delete);
    assert_eq!(text(&state), "bcd\nfgh\njkl\n");
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "abcd\nefgh\nijkl\n");
    state.multi_start_box_selection(1);
    state.multi_extend_box_selection(7);
    state.handle_key(KeyInput::Escape);
    assert!(state.editor_block_selection().is_none());
    assert_eq!(text(&state), "abcd\nefgh\nijkl\n");
}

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
