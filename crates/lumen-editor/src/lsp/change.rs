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
    // A position cannot name the gap inside `\r\n`, so an edit never starts or ends there.
    if splits_crlf(old, head) || splits_crlf(new, head) {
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
    while !old.is_char_boundary(old.len() - tail)
        || !new.is_char_boundary(new.len() - tail)
        || splits_crlf(old, old.len() - tail)
        || splits_crlf(new, new.len() - tail)
    {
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

/// Whether byte `at` falls between the `\r` and the `\n` of one terminator.
fn splits_crlf(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    at > 0 && bytes[at - 1] == b'\r' && bytes.get(at) == Some(&b'\n')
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

    /// Line starts as the specification counts them, independent of the code under test.
    fn spec_offset(text: &str, (line, character): (u32, u32), encoding: PositionEncoding) -> usize {
        let mut starts = vec![0];
        let bytes = text.as_bytes();
        let mut at = 0;
        while at < bytes.len() {
            if bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n') {
                at += 1;
                starts.push(at + 1);
            } else if matches!(bytes[at], b'\r' | b'\n') {
                starts.push(at + 1);
            }
            at += 1;
        }
        let start = starts[line as usize];
        let content = text[start..].split(['\r', '\n']).next().unwrap_or_default();
        let mut units = 0;
        for (index, ch) in content.char_indices() {
            if units >= character as usize {
                return start + index;
            }
            units += match encoding {
                PositionEncoding::Utf8 => ch.len_utf8(),
                PositionEncoding::Utf16 => ch.len_utf16(),
                PositionEncoding::Utf32 => 1,
            };
        }
        start + content.len()
    }

    #[test]
    fn changes_across_every_line_terminator_reproduce_the_new_text() {
        const ALPHABET: [&str; 6] = ["a", "é", "\u{1F600}", "\r", "\n", "\r\n"];
        let mut seed = 0x9e37_79b9_u64;
        let mut next = move |bound: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % bound as u64) as usize
        };
        for encoding in [
            PositionEncoding::Utf8,
            PositionEncoding::Utf16,
            PositionEncoding::Utf32,
        ] {
            let mut old = String::new();
            for step in 0..2000 {
                let mut chars: Vec<char> = old.chars().collect();
                let from = next(chars.len() + 1);
                let to = (from + next(4)).min(chars.len());
                let insert: String = (0..next(4)).map(|_| ALPHABET[next(6)]).collect();
                chars.splice(from..to, insert.chars());
                let new: String = chars.into_iter().collect();
                if let Some(change) = incremental_change(&old, &new, encoding) {
                    let start = spec_offset(&old, change.start, encoding);
                    let end = spec_offset(&old, change.end, encoding);
                    let applied = format!("{}{}{}", &old[..start], change.text, &old[end..]);
                    assert_eq!(applied, new, "{encoding:?} step {step}: {old:?} -> {new:?}");
                }
                old = if new.len() > 60 { String::new() } else { new };
            }
        }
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
