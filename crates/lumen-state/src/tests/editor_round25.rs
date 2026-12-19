//! Round 25 editor features: JPEG/GIF preview decode, brace folds, sticky symbol header, column
//! selection, find/replace at multiple cursors and split scroll sync.

use std::fs;

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::*;

const TINY_GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x37, 0x61, 0x04, 0x00, 0x04, 0x00, 0x81, 0x00, 0x00, 0x3D, 0x61, 0x1D,
    0x7A, 0xC2, 0x3A, 0xB7, 0x23, 0x57, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00,
    0x04, 0x00, 0x00, 0x08, 0x0C, 0x00, 0x01, 0x04, 0x10, 0x20, 0x90, 0xE0, 0xC0, 0x82, 0x08, 0x03,
    0x02, 0x00, 0x3B,
];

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
fn gif_bytes_decode_for_the_viewer_preview() {
    let (mut state, _dir) = fresh_state("r25-image");
    let decoded = state.decode_viewer_image(TINY_GIF).expect("gif decodes");
    assert_eq!((decoded.0, decoded.1), (4, 4));
    assert_eq!(decoded.2.len(), 4 * 4 * 4);
    assert_eq!(&decoded.2[..4], &[61, 97, 29, 255]);
    assert!(state.decode_viewer_image(b"not an image").is_none());
    // WebP keeps its metadata path: bytes stay undecoded and the note names the format.
    state.viewer = Some(ViewerState {
        rev: 1,
        path: "photo.webp".into(),
        is_binary: true,
        size: 32,
        lines: vec!["52 49 46 46".into()],
        image_png: Some(
            b"RIFF\x24\x00\x00\x00WEBPVP8 \x10\x00\x00\x00\x00\x00\x00\x9D\x01\x2A\x80\x02\xE0\x01"
                .to_vec(),
        ),
        encoding: None,
        eol: None,
        truncated: false,
        search: String::new(),
        search_matches: Vec::new(),
        search_index: 0,
        selected_line: None,
    });
    assert!(!state.viewer_image_is_png());
    assert!(
        state
            .decode_viewer_image(b"RIFF\x24\x00\x00\x00WEBPVP8 ")
            .is_none()
    );
    assert!(
        state
            .viewer_image_note()
            .is_some_and(|note| note.contains("WebP"))
    );
}

#[test]
fn brace_folds_and_sticky_symbol_header() {
    let source = "fn outer() {\nlet a = 1;\nif a > 0 {\nlet b = 2;\n}\n}\n";
    let (mut state, _dir) = editing_state("r25-fold-sticky", source);
    let ranges = state.editor_fold_ranges();
    assert!(ranges.contains(&(0, 5)), "flat braces fold: {ranges:?}");
    assert!(ranges.contains(&(2, 4)), "nested braces fold: {ranges:?}");
    state.toggle_fold(0);
    assert!(state.editor_folds().iter().any(|(first, _)| *first == 0));
    state.toggle_fold(0);
    assert!(!state.editor_folds().iter().any(|(first, _)| *first == 0));

    // Sticky header follows the scroll position inside the function.
    let row_h = lumen_core::layout::VIEWER_ROW_H;
    state.viewer_scroll = 0.0;
    assert!(state.viewer_sticky_symbol().is_none(), "top of file");
    state.viewer_scroll = 3.0 * row_h;
    let sticky = state.viewer_sticky_symbol().expect("inside outer");
    assert_eq!(sticky.name, "outer");
    assert_eq!(sticky.line, 0);
    assert_eq!(sticky.kind.label(), "fn");
    state.viewer_scroll = row_h;
    assert!(
        state.viewer_sticky_symbol().is_some(),
        "header scrolled off"
    );
    state.viewer_scroll = 0.0;
    assert!(state.viewer_sticky_symbol().is_none(), "top of file");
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

#[test]
fn multi_cursor_auto_closes_pairs_and_steps_over_shared_closers() {
    let (mut state, _dir) = editing_state("r25-multi-pairs", "let a = \nlet b = \n");
    state.edit_buffer_for_test(|field| field.move_to(8, false));
    state.multi_add_cursor_at(17);
    assert_eq!(state.editor_cursor_count(), 2);
    type_text(&mut state, "(");
    assert_eq!(text(&state), "let a = ()\nlet b = ()\n");
    let carets = state.editor_extra_carets();
    assert_eq!(carets[0].0, (1, 9), "caret sits inside the pair");
    // A closing bracket steps over the closer at both carets without inserting.
    type_text(&mut state, ")");
    assert_eq!(text(&state), "let a = ()\nlet b = ()\n");
    type_text(&mut state, "x");
    assert_eq!(text(&state), "let a = ()x\nlet b = ()x\n");
    state.handle_key(KeyInput::Undo);
    assert_eq!(text(&state), "let a = ()\nlet b = ()\n");
    // Backspace at both carets deletes the empty pairs.
    state.handle_key(KeyInput::Escape);
    state.edit_buffer_for_test(|field| field.move_to(9, false));
    state.multi_add_cursor_at(20);
    state.handle_key(KeyInput::Backspace);
    assert_eq!(text(&state), "let a = \nlet b = \n");
}

#[test]
fn split_scroll_sync_toggles_and_scrolls_both_panes_together() {
    let (mut state, dir) = fresh_state("r25-split-sync");
    let workspace = dir.join("workspace");
    let long: String = (0..200).map(|i| format!("line {i}\n")).collect();
    fs::write(workspace.join("long.rs"), &long).expect("write long");
    state.handle_resize(1200.0, 640.0);
    state.open_file("long.rs");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.toggle_split_editor();
    assert!(state.split_editor_open());
    assert!(!state.split_scroll_sync());
    state.report_split_view_height(300.0);

    // Independent scroll first.
    state.focus_split_pane();
    assert!(state.split_key_scroll(&KeyInput::Down));
    assert!(state.split_editor_view().expect("split").scroll > 0.0);
    assert_eq!(state.viewer_scroll, 0.0);

    // Turning sync on aligns the split pane to the primary scroll.
    state.toggle_split_scroll_sync();
    assert!(state.split_scroll_sync());
    let _ = state.split_key_scroll(&KeyInput::Down);
    let synced_split = state.split_editor_view().expect("split").scroll;
    assert!(synced_split > 0.0);
    assert_eq!(synced_split, state.viewer_scroll);

    // Scrolling the primary with the wheel moves the split pane too.
    state.focus_primary_pane();
    state.scroll_viewer_wheel(-80.0);
    assert!(state.viewer_scroll > synced_split);
    assert_eq!(
        state.split_editor_view().expect("split").scroll,
        state.viewer_scroll
    );

    // Turning sync off leaves the panes where they are, then they diverge again.
    state.toggle_split_scroll_sync();
    assert!(!state.split_scroll_sync());
    let fixed = state.split_editor_view().expect("split").scroll;
    state.scroll_viewer_wheel(-60.0);
    assert!(state.viewer_scroll > fixed);
    assert_eq!(state.split_editor_view().expect("split").scroll, fixed);
}
