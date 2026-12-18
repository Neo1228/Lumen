//! Grapheme-aware editing, limits and sanitising.

use super::*;

// ---- graphemes ------------------------------------------------------------------------------

#[test]
fn arrows_step_whole_clusters() {
    for cluster in [FAMILY, FLAG, KO_SYLLABLE, KO_JAMO, E_ACUTE, "a", "\r\n"] {
        let text = format!("x{cluster}y");
        let mut f = field_at(&text, 0);
        f.move_right(false);
        assert_eq!(f.caret(), 1, "{cluster:?}");
        f.move_right(false);
        assert_eq!(f.caret(), 1 + cluster.len(), "right over {cluster:?}");
        f.move_left(false);
        assert_eq!(f.caret(), 1, "left over {cluster:?}");
        assert_eq!(f.caret_index(), 1);
    }
}

#[test]
fn backspace_and_delete_remove_one_cluster() {
    for cluster in [FAMILY, FLAG, KO_JAMO, E_ACUTE, "\r\n"] {
        let text = format!("a{cluster}b");
        let mut f = field_at(&text, 1 + cluster.len());
        assert!(f.backspace());
        assert_eq!(f.text(), "ab", "backspace {cluster:?}");
        let mut f = field_at(&text, 1);
        assert!(f.delete_forward());
        assert_eq!(f.text(), "ab", "delete {cluster:?}");
        assert_eq!(f.caret(), 1);
    }
}

#[test]
fn caret_never_rests_inside_a_cluster() {
    let text = format!("a{FAMILY}{E_ACUTE}{FLAG}{KO_JAMO}\r\nz");
    let allowed = stops(&text);
    for probe in 0..=text.len() + 3 {
        let f = field_at(&text, probe);
        assert!(
            allowed.contains(&f.caret()),
            "probe {probe} -> {}",
            f.caret()
        );
    }
    let mut f = field_at(&text, 0);
    for _ in 0..40 {
        f.move_right(true);
        assert!(allowed.contains(&f.caret()));
    }
    assert_eq!(f.caret(), text.len());
}

#[test]
fn grapheme_index_round_trips() {
    let text = format!("a{FAMILY}b{E_ACUTE}c");
    let mut f = field(&text);
    assert_eq!(f.caret_index(), 5);
    f.set_caret_index(2, false);
    assert_eq!(f.caret(), 1 + FAMILY.len());
    assert_eq!(f.caret_index(), 2);
    f.set_caret_index(99, false);
    assert_eq!(f.caret(), text.len());
}

#[test]
fn composing_jamo_extends_the_cluster() {
    // Typing the three jamo one by one ends as one grapheme; backspace removes all of it.
    let mut f = field("");
    f.insert("\u{1112}");
    f.insert("\u{1161}");
    f.insert("\u{11ab}");
    assert_eq!(boundary::count(f.text()), 1);
    assert!(f.backspace());
    assert_eq!(f.text(), "");
}

#[test]
fn combining_mark_typed_after_a_letter_joins_it() {
    let mut f = field("e");
    f.insert("\u{301}");
    assert_eq!(f.caret_index(), 1);
    f.move_left(false);
    assert_eq!(f.caret(), 0);
}

#[test]
fn crlf_is_one_step_and_inserts_normalise() {
    let mut f = field_at("a\r\nb", 1);
    f.move_right(false);
    assert_eq!(f.caret(), 3);
    assert_eq!(f.line_col(), (1, 0));
    let mut f = field("");
    f.insert("one\r\ntwo\rthree");
    assert_eq!(f.text(), "one\ntwo\nthree");
}

#[test]
fn insert_filters_control_characters_and_single_line_flattens() {
    let mut f = field("");
    f.insert("a\u{0}b\u{7}c\td");
    assert_eq!(f.text(), "abc\td");
    let mut single = TextField::new(Lines::Single);
    single.insert("one\ntwo\r\nthree");
    assert_eq!(single.text(), "one two three");
    assert!(!single.insert_newline());
}

#[test]
fn limit_cuts_by_graphemes() {
    let mut f = TextField::new(Lines::Multi).with_limit(3);
    f.insert(&format!("{FAMILY}{FAMILY}{FAMILY}{FAMILY}"));
    assert_eq!(boundary::count(f.text()), 3);
    assert!(!f.insert("x"));
    f.select_all();
    assert!(f.insert("ab"));
    assert_eq!(f.text(), "ab");
}

#[test]
fn limit_counts_graphemes_not_bytes_and_a_big_text_without_limit_skips_counting() {
    // 3 graphemes but 9 bytes: a byte-based shortcut must not reject the next character wrongly.
    let mut f = TextField::new(Lines::Multi).with_limit(4);
    f.insert("ééé");
    assert!(f.insert("é"), "4th grapheme fits");
    assert!(!f.insert("é"), "5th does not");
    assert_eq!(boundary::count(f.text()), 4);
    // An unlimited field takes inserts into a large text, and a limited one with room likewise.
    let big = "word ".repeat(40_000);
    let mut open = TextField::with_text(Lines::Multi, &big);
    assert!(open.insert("x"));
    assert!(open.text().ends_with("word x"));
    let mut roomy = TextField::with_text(Lines::Multi, &big).with_limit(1_000_000);
    assert!(roomy.insert("x"));
}
