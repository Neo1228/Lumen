//! Text-run facts AccessKit wants about a value: character lengths, word
//! starts, and conversions between byte offsets and character indices (a
//! "character" is a grapheme cluster, the smallest unit a user can select).

use unicode_segmentation::UnicodeSegmentation;

/// UTF-8 length of every character. A cluster longer than 255 bytes (AccessKit
/// stores one byte per length) is split into its scalar values instead.
pub(super) fn character_lengths(text: &str) -> Vec<u8> {
    text.graphemes(true)
        .map(|cluster| u8::try_from(cluster.len()))
        .collect::<Result<Vec<u8>, _>>()
        .unwrap_or_else(|_| text.chars().map(|c| c.len_utf8() as u8).collect())
}

/// Index (in characters) where each word starts; `None` when the text has
/// more characters than a one-byte index can address.
pub(super) fn word_starts(text: &str) -> Option<Vec<u8>> {
    let mut starts = Vec::new();
    let mut index = 0_usize;
    for segment in text.split_word_bounds() {
        if segment.chars().any(char::is_alphanumeric) {
            starts.push(u8::try_from(index).ok()?);
        }
        index += segment.graphemes(true).count();
    }
    (index <= usize::from(u8::MAX) + 1).then_some(starts)
}

/// Character index of byte `offset` (rounded up to the next boundary).
pub(super) fn character_index(text: &str, offset: usize) -> usize {
    text.grapheme_indices(true)
        .take_while(|(start, _)| *start < offset)
        .count()
}

/// Byte offset of character `index` (the end of the text past the last one).
pub(super) fn byte_offset(text: &str, index: usize) -> usize {
    text.grapheme_indices(true)
        .nth(index)
        .map_or(text.len(), |(start, _)| start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_indices_follow_grapheme_clusters() {
        let text = "a한e\u{301}👨‍👩‍👧";
        assert_eq!(character_lengths(text), [1, 3, 3, 18]);
        assert_eq!(text.len(), 25);
        assert_eq!(character_index(text, 0), 0);
        assert_eq!(character_index(text, 1), 1);
        assert_eq!(character_index(text, 4), 2);
        assert_eq!(character_index(text, text.len()), 4);
        assert_eq!(byte_offset(text, 2), 4);
        assert_eq!(byte_offset(text, 99), text.len());
    }

    #[test]
    fn words_start_at_letters_not_separators() {
        assert_eq!(word_starts("ab cd  ef"), Some(vec![0, 3, 7]));
        assert_eq!(word_starts("안녕 세계"), Some(vec![0, 3]));
        assert_eq!(word_starts(&"x".repeat(400)), None);
    }

    #[test]
    fn a_giant_cluster_falls_back_to_scalars() {
        let text = format!("e{}", "\u{301}".repeat(200));
        assert_eq!(character_lengths(&text).len(), 201);
    }
}
