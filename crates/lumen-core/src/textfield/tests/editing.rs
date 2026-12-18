//! Deleting, undo/redo and its bounds.

use super::*;

// ---- deleting ---------------------------------------------------------------------------------

#[test]
fn delete_word_back_and_forward() {
    let mut f = field("hello big world");
    assert!(f.delete_word_back());
    assert_eq!(f.text(), "hello big ");
    assert!(f.delete_word_back());
    assert_eq!(f.text(), "hello ");
    let mut f = field_at("hello big world", 5);
    assert!(f.delete_word_forward());
    assert_eq!(f.text(), "hello world");
    let mut empty = field("");
    assert!(!empty.delete_word_back());
    assert!(!empty.delete_word_forward());
}

#[test]
fn delete_to_line_edges() {
    let mut f = field_at("one two\nthree four", 13);
    assert!(f.delete_to_line_start());
    assert_eq!(f.text(), "one two\n four");
    assert_eq!(f.caret(), 8);
    assert!(f.delete_to_line_start(), "at line start it eats the break");
    assert_eq!(f.text(), "one two four");
    let mut f = field_at("one two\nthree", 3);
    assert!(f.delete_to_line_end());
    assert_eq!(f.text(), "one\nthree");
    assert!(f.delete_to_line_end());
    assert_eq!(f.text(), "onethree");
}

#[test]
fn delete_commands_prefer_the_selection() {
    let mut f = field("abc def");
    f.select(0..3);
    assert!(f.delete_word_back());
    assert_eq!(f.text(), " def");
    f.select(0..1);
    assert!(f.delete_to_line_start());
    assert_eq!(f.text(), "def");
}

// ---- undo / redo ------------------------------------------------------------------------------

#[test]
fn typing_coalesces_per_word() {
    let mut f = field("");
    for ch in "hello world".chars() {
        f.insert(&ch.to_string());
    }
    assert_eq!(f.text(), "hello world");
    assert!(f.undo());
    assert_eq!(f.text(), "hello ");
    assert!(f.undo());
    assert_eq!(f.text(), "hello");
    assert!(f.undo());
    assert_eq!(f.text(), "");
    assert!(!f.undo());
    assert!(f.redo());
    assert_eq!(f.text(), "hello");
    assert!(f.redo());
    assert!(f.redo());
    assert_eq!(f.text(), "hello world");
    assert!(!f.redo());
}

#[test]
fn caret_move_breaks_the_typing_group() {
    let mut f = field("");
    f.insert("a");
    f.insert("b");
    f.move_left(false);
    f.insert("X");
    assert_eq!(f.text(), "aXb");
    f.undo();
    assert_eq!(f.text(), "ab");
    f.undo();
    assert_eq!(f.text(), "");
}

#[test]
fn backspace_runs_coalesce_and_restore_caret() {
    let mut f = field("abcdef");
    f.backspace();
    f.backspace();
    f.backspace();
    assert_eq!(f.text(), "abc");
    f.undo();
    assert_eq!(f.text(), "abcdef");
    assert_eq!(f.caret(), 6);
    f.move_to(0, false);
    f.delete_forward();
    f.delete_forward();
    assert_eq!(f.text(), "cdef");
    f.undo();
    assert_eq!(f.text(), "abcdef");
    assert_eq!(f.caret(), 0);
}

#[test]
fn undo_restores_the_replaced_selection() {
    let mut f = field("keep THIS keep");
    f.select(5..9);
    f.insert("that");
    assert_eq!(f.text(), "keep that keep");
    f.undo();
    assert_eq!(f.text(), "keep THIS keep");
    assert_eq!(f.selection(), Some(5..9));
    f.redo();
    assert_eq!(f.text(), "keep that keep");
}

#[test]
fn paste_and_cut_are_single_steps_even_when_one_grapheme() {
    let mut f = field("");
    f.insert("a");
    f.paste("b");
    f.insert("c");
    assert_eq!(f.text(), "abc");
    f.undo();
    assert_eq!(f.text(), "ab");
    f.undo();
    assert_eq!(f.text(), "a");
    f.select_all();
    f.cut();
    assert_eq!(f.text(), "");
    f.undo();
    assert_eq!(f.text(), "a");
}

#[test]
fn new_edit_clears_redo() {
    let mut f = field("");
    f.insert("a");
    f.undo();
    assert!(f.can_redo());
    f.insert("b");
    assert!(!f.can_redo());
}

#[test]
fn stale_history_is_dropped_not_misapplied() {
    let mut f = field("");
    f.insert("hello");
    // The host replaced the text behind the field's back.
    f.swap_in("totally different".into(), 3);
    assert!(!f.undo(), "the inserted run is no longer there");
    assert!(!f.can_undo());
    let (text, caret) = f.swap_out();
    assert_eq!((text.as_str(), caret), ("totally different", 3));
}

#[test]
fn swap_in_keeps_selection_only_when_the_caret_did_not_move() {
    let mut f = field("abcdef");
    f.select(1..4);
    let (text, caret) = f.swap_out();
    f.swap_in(text, caret);
    assert_eq!(f.selection(), Some(1..4));
    let (text, _) = f.swap_out();
    f.swap_in(text, 0);
    assert!(!f.has_selection());
}

#[test]
fn history_is_capped() {
    let mut f = field("");
    for _ in 0..500 {
        f.paste("x");
    }
    let mut undone = 0;
    while f.undo() {
        undone += 1;
    }
    assert_eq!(undone, 200);
    assert_eq!(f.text().len(), 300);
}
