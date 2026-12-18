//! Selection and caret movement.

use super::*;

// ---- selection --------------------------------------------------------------------------------

#[test]
fn shift_extends_and_plain_moves_collapse() {
    let mut f = field_at("hello", 2);
    f.move_right(true);
    f.move_right(true);
    assert_eq!(f.selection(), Some(2..4));
    assert_eq!(f.selected_text(), Some("ll"));
    f.move_left(true);
    assert_eq!(f.selection(), Some(2..3));
    f.move_left(true);
    assert!(!f.has_selection(), "back on the anchor");
    f.move_left(true);
    f.move_left(true);
    assert_eq!(f.selection(), Some(0..2));
    assert_eq!(f.anchor(), Some(2));
    f.move_right(false);
    assert_eq!(f.caret(), 2, "plain Right collapses to the selection end");
    assert!(!f.has_selection());
}

#[test]
fn collapsing_with_arrows_lands_on_the_selection_edge() {
    let mut f = field_at("abcdef", 1);
    f.select(1..4);
    f.move_left(false);
    assert_eq!((f.caret(), f.has_selection()), (1, false));
    f.select(1..4);
    f.move_right(false);
    assert_eq!((f.caret(), f.has_selection()), (4, false));
}

#[test]
fn select_all_then_type_replaces() {
    let mut f = field("old text");
    f.select_all();
    assert_eq!(f.selection(), Some(0..8));
    f.insert("n");
    assert_eq!(f.text(), "n");
    assert!(!f.has_selection());
}

#[test]
fn selection_collapsing_onto_the_anchor_is_no_selection() {
    let mut f = field_at("abc", 1);
    f.move_right(true);
    f.move_left(true);
    assert!(!f.has_selection());
    assert_eq!(f.selection(), None);
}

#[test]
fn backspace_with_selection_deletes_only_the_selection() {
    let mut f = field("abcdef");
    f.select(1..3);
    assert!(f.backspace());
    assert_eq!(f.text(), "adef");
    assert_eq!(f.caret(), 1);
    f.select(0..2);
    assert!(f.delete_forward());
    assert_eq!(f.text(), "ef");
}

#[test]
fn cut_copy_paste_hooks() {
    let mut f = field("hello world");
    assert_eq!(f.copy(), None);
    assert_eq!(f.cut(), None);
    f.select(6..11);
    assert_eq!(f.copy(), Some("world"));
    assert_eq!(f.cut().as_deref(), Some("world"));
    assert_eq!(f.text(), "hello ");
    assert!(f.paste("there\r\nfriend"));
    assert_eq!(f.text(), "hello there\nfriend");
    assert_eq!(f.caret(), f.text().len());
    assert!(!f.paste(""));
}

// ---- movement ---------------------------------------------------------------------------------

#[test]
fn word_moves_stop_at_word_edges() {
    let text = "foo  bar_baz, qux";
    let mut f = field_at(text, 0);
    f.move_word_right(false);
    assert_eq!(f.caret(), 3);
    f.move_word_right(false);
    assert_eq!(f.caret(), 12, "foo_bar is one word");
    f.move_word_right(false);
    assert_eq!(f.caret(), 17);
    f.move_word_left(false);
    assert_eq!(f.caret(), 14);
    f.move_word_left(false);
    assert_eq!(f.caret(), 5);
    f.move_word_left(false);
    assert_eq!(f.caret(), 0);
    f.move_word_left(false);
    assert_eq!(f.caret(), 0);
}

#[test]
fn word_moves_cross_lines_one_step_at_a_time() {
    let mut f = field_at("ab\ncd", 2);
    f.move_word_right(false);
    assert_eq!(f.caret(), 3, "line end -> next line start");
    f.move_word_right(false);
    assert_eq!(f.caret(), 5);
    f.move_word_left(false);
    assert_eq!(f.caret(), 3);
    f.move_word_left(false);
    assert_eq!(f.caret(), 2, "line start -> previous line end");
}

#[test]
fn word_moves_handle_hangul_cjk_and_emoji() {
    let text = "안녕 세계 👨‍👩‍👧‍👦 end";
    let mut f = field_at(text, 0);
    f.move_word_right(false);
    assert_eq!(&text[..f.caret()], "안녕");
    f.move_word_right(false);
    assert_eq!(&text[..f.caret()], "안녕 세계");
    f.move_word_right(false); // emoji is not a word: runs to the next word end
    assert_eq!(&text[f.caret() - 3..f.caret()], "end");
    f.move_word_left(false);
    assert_eq!(&text[f.caret()..], "end");
    f.move_word_left(false);
    assert_eq!(&text[f.caret()..], "세계 👨‍👩‍👧‍👦 end");
}

#[test]
fn line_and_doc_moves() {
    let text = "one\ntwo three\nfour";
    let mut f = field_at(text, 8);
    f.move_line_start(false);
    assert_eq!(f.caret(), 4);
    f.move_line_end(false);
    assert_eq!(f.caret(), 13);
    f.move_doc_start(true);
    assert_eq!(f.selection(), Some(0..13));
    f.move_doc_end(false);
    assert_eq!(f.caret(), text.len());
    let mut crlf = field_at("a\r\nb", 0);
    crlf.move_line_end(false);
    assert_eq!(crlf.caret(), 1, "line end is before \\r\\n");
}

#[test]
fn vertical_moves_keep_a_sticky_column() {
    let mut f = field_at("abcdef\nab\nabcdef", 5);
    assert!(f.move_down(false));
    assert_eq!(f.caret(), 9, "clamped to the short line");
    assert!(f.move_down(false));
    assert_eq!(f.caret(), 15, "sticky column 5 restored");
    assert!(!f.move_down(false));
    assert!(f.move_up(false));
    assert!(f.move_up(false));
    assert_eq!(f.caret(), 5);
    assert!(!f.move_up(false));
    assert_eq!(f.caret(), 5, "no move on the first line");
}

#[test]
fn vertical_move_counts_graphemes_not_bytes() {
    let text = format!("{FAMILY}{FAMILY}b\n{KO_SYLLABLE}{KO_SYLLABLE}{KO_SYLLABLE}x");
    let mut f = field_at(&text, 2 * FAMILY.len());
    assert!(f.move_down(false));
    assert_eq!(f.line_col(), (1, 2));
    let mut f = field_at(&text, 2 * FAMILY.len());
    f.move_down(true);
    assert!(f.has_selection());
}
