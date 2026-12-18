//! The smallest `didChange` edit that turns the text the server has into the text we have.

use super::{PositionEncoding, offset_to_position};

/// One incremental content change: replace the range (in the old text) with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub start: (u32, u32),
    pub end: (u32, u32),
    pub text: String,
}

/// Compare `old` and `new` by common head and tail (on character boundaries). `None` when equal.
pub fn incremental_change(old: &str, new: &str, encoding: PositionEncoding) -> Option<Change> {
    if old == new {
        return None;
    }
    let mut head = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(head) || !new.is_char_boundary(head) {
        head -= 1;
    }
    let room = old.len().min(new.len()) - head;
    let mut tail = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    let old_end = old.len() - tail;
    let new_end = new.len() - tail;
    Some(Change {
        start: offset_to_position(old, head, encoding),
        end: offset_to_position(old, old_end, encoding),
        text: new[head..new_end].to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(old: &str, change: &Change, encoding: PositionEncoding) -> String {
        let from = super::super::position_to_offset(old, change.start.0, change.start.1, encoding);
        let to = super::super::position_to_offset(old, change.end.0, change.end.1, encoding);
        format!("{}{}{}", &old[..from], change.text, &old[to..])
    }

    #[test]
    fn changes_are_minimal_and_reproduce_the_new_text_in_every_encoding() {
        let cases = [
            ("hello\nworld\n", "hello\nwor\u{1F600}ld\n"),
            ("a😀b", "a😀bc"),
            ("a😀b", "ab"),
            ("x", ""),
            ("", "new"),
            ("same", "sameX"),
            ("é😀é", "é😁é"),
            ("line1\nline2\nline3\n", "line1\nline3\n"),
        ];
        for encoding in [
            PositionEncoding::Utf8,
            PositionEncoding::Utf16,
            PositionEncoding::Utf32,
        ] {
            for (old, new) in cases {
                let change = incremental_change(old, new, encoding)
                    .unwrap_or_else(|| panic!("{old:?} -> {new:?}"));
                assert_eq!(
                    apply(old, &change, encoding),
                    new,
                    "{encoding:?} {old:?} -> {new:?}"
                );
            }
        }
        assert_eq!(
            incremental_change("same", "same", PositionEncoding::Utf16),
            None
        );
    }

    #[test]
    fn a_single_keystroke_after_an_emoji_changes_only_that_spot() {
        let change = incremental_change("a😀b\n", "a😀xb\n", PositionEncoding::Utf16);
        assert_eq!(
            change,
            Some(Change {
                start: (0, 3),
                end: (0, 3),
                text: "x".into()
            }),
            "the emoji counts as two UTF-16 units"
        );
        let utf8 = incremental_change("a😀b\n", "a😀xb\n", PositionEncoding::Utf8);
        assert_eq!(utf8.map(|c| c.start), Some((0, 5)));
    }
}
