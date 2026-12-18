#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use super::*;

fn field(text: &str) -> TextField {
    TextField::new(text)
}

#[test]
fn typing_replaces_the_selection_and_stays_on_grapheme_boundaries() {
    let mut f = field("hello world");
    f.select_word_at(0);
    assert_eq!(f.selected_text(), Some("hello"));
    assert!(f.insert("안녕"));
    assert_eq!(f.text(), "안녕 world");
    assert_eq!(f.caret(), "안녕".len());
}

#[test]
fn backspace_and_arrows_step_over_whole_clusters() {
    // Decomposed Hangul (ㅎ ㅏ ㄴ), a ZWJ family, e + combining acute, a flag.
    let text = "\u{1112}\u{1161}\u{11AB}👨‍👩‍👧é🇰🇷";
    let mut f = field(text);
    f.backspace(false);
    assert_eq!(f.text(), "\u{1112}\u{1161}\u{11AB}👨‍👩‍👧é");
    f.backspace(false);
    f.backspace(false);
    assert_eq!(f.text(), "\u{1112}\u{1161}\u{11AB}");
    f.move_caret(Motion::Left, false);
    assert_eq!(f.caret(), 0, "the jamo block is one step");
    f.move_caret(Motion::Right, false);
    assert_eq!(f.caret(), f.text().len());
}

#[test]
fn crlf_is_one_grapheme_but_never_enters_a_single_line_field() {
    let mut f = field("");
    f.insert("a\r\nb\tc\u{7}d");
    assert_eq!(f.text(), "a b cd");
}

#[test]
fn word_motions_and_deletes_skip_separators() {
    let mut f = field("foo bar  baz");
    f.move_caret(Motion::WordLeft, false);
    assert_eq!(f.caret(), 9);
    f.move_caret(Motion::WordLeft, false);
    assert_eq!(f.caret(), 4);
    f.move_caret(Motion::WordRight, false);
    assert_eq!(f.caret(), 7);
    f.backspace(true);
    assert_eq!(f.text(), "foo   baz");
    f.move_caret(Motion::Home, false);
    f.delete(true);
    assert_eq!(f.text(), "   baz");
}

#[test]
fn shift_extends_and_plain_arrows_collapse_to_the_edge() {
    let mut f = field("abcdef");
    f.place_caret(2, false);
    f.move_caret(Motion::Right, true);
    f.move_caret(Motion::Right, true);
    assert_eq!(f.selected_text(), Some("cd"));
    f.move_caret(Motion::Left, false);
    assert_eq!((f.caret(), f.has_selection()), (2, false));
    f.select_all();
    f.move_caret(Motion::Right, false);
    assert_eq!(f.caret(), 6);
}

#[test]
fn undo_coalesces_typing_and_redo_returns() {
    let mut f = field("");
    for c in ["a", "b", "c"] {
        f.insert(c);
    }
    f.backspace(false);
    assert_eq!(f.text(), "ab");
    assert!(f.undo());
    assert_eq!(f.text(), "abc", "the delete was one step");
    assert!(f.undo());
    assert_eq!(f.text(), "", "the typing run was one step");
    assert!(!f.undo());
    assert!(f.redo());
    assert_eq!(f.text(), "abc");
    f.insert("d");
    assert!(!f.redo(), "a new edit drops the redo stack");
}

#[test]
fn cut_returns_the_selection_and_is_undoable() {
    let mut f = field("keep drop");
    f.select_word_at(5);
    assert_eq!(f.cut().as_deref(), Some("drop"));
    assert_eq!(f.text(), "keep ");
    assert!(f.undo());
    assert_eq!(f.text(), "keep drop");
    f.place_caret(0, false);
    assert_eq!(f.cut(), None, "nothing selected, nothing cut");
}

#[test]
fn composition_sits_at_the_caret_and_commit_replaces_it() {
    let mut f = field("ab");
    f.place_caret(1, false);
    f.set_preedit("한", Some((0, 3)));
    assert_eq!(f.text(), "ab", "not committed yet");
    let (shown, range) = f.composed();
    assert_eq!(shown, "a한b");
    assert_eq!(range, Some(1..4));
    assert_eq!(f.composed_caret(), 4);
    assert!(f.commit("한"));
    assert_eq!(f.text(), "a한b");
    assert!(f.preedit().is_none());
    assert_eq!(f.caret(), 4);
}

#[test]
fn starting_a_composition_over_a_selection_removes_it_once() {
    let mut f = field("hello");
    f.select_all();
    assert!(f.set_preedit("ㅎ", None), "the selection went away");
    assert_eq!(f.text(), "");
    assert!(
        !f.set_preedit("하", None),
        "later updates do not touch the text"
    );
    f.set_preedit("", None);
    assert!(f.preedit().is_none());
    assert_eq!(f.text(), "");
}

#[test]
fn a_bad_ime_cursor_range_is_ignored() {
    let mut f = field("");
    f.set_preedit("한", Some((1, 2))); // inside a UTF-8 sequence
    assert_eq!(f.preedit().unwrap().cursor, None);
    f.set_preedit("한", Some((0, 99)));
    assert_eq!(f.preedit().unwrap().cursor, None);
}

#[test]
fn place_caret_snaps_into_the_middle_of_a_cluster_back_to_its_start() {
    let mut f = field("e\u{301}x");
    f.place_caret(1, false); // between `e` and the accent
    assert_eq!(f.caret(), 0);
    f.place_caret(999, false);
    assert_eq!(f.caret(), f.text().len());
}

#[test]
fn replace_range_moves_text() {
    let mut f = field("one two three");
    let caret = f.replace_range(4..8, "");
    assert_eq!(f.text(), "one three");
    assert_eq!(caret, 4);
}

#[test]
fn move_text_relocates_a_range_in_one_undo_step() {
    let mut f = field("one two three");
    assert!(f.move_text(4..8, 13, false));
    assert_eq!(f.text(), "one threetwo ");
    assert_eq!(f.selected_text(), Some("two "));
    assert!(f.undo());
    assert_eq!(f.text(), "one two three");

    assert!(f.move_text(0..4, 7, true), "copy keeps the original");
    assert_eq!(f.text(), "one twoone  three");
    let mut g = field("abcdef");
    assert!(
        !g.move_text(1..4, 2, false),
        "dropping inside the selection is a no-op"
    );
    assert!(!g.move_text(2..2, 5, false), "empty range");
    assert!(g.move_text(3..6, 0, false));
    assert_eq!(g.text(), "defabc");
}

#[test]
fn undo_history_bytes_stay_bounded_for_large_text() {
    let mut f = field(&"x".repeat(200_000));
    for round in 0..40 {
        assert!(f.insert("a"));
        // Different edit kind: each pair creates a separate snapshot.
        assert!(f.backspace(false));
        if round == 39 {
            assert_eq!(f.text().len(), 200_000);
        }
        assert!(
            f.undo_bytes() <= (1 << 20) + 200_001,
            "round {round}: {} bytes of undo snapshots",
            f.undo_bytes()
        );
    }
    assert!(f.undo(), "the latest edit still undoes");
    assert!(f.redo(), "and redoes");
}
