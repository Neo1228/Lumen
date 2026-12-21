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
