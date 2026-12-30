//! Column selection and auto-closed pairs.

use super::super::support::*;
use crate::*;
use lumen_input::KeyInput;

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
    assert_eq!(state.code.editor.as_ref().map(|e| e.cursor), Some(2));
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

fn caret(state: &State) -> usize {
    state.code.editor.as_ref().map_or(0, |e| e.cursor)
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
