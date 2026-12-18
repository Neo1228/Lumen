//! Grapheme, word and line boundaries over a UTF-8 string. Every function takes and returns byte
//! offsets and only ever returns an offset on a grapheme-cluster boundary.

use unicode_segmentation::UnicodeSegmentation;

/// Largest grapheme boundary at or before `index` (`index` is clamped to the text).
pub fn floor(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    if index == 0 || index == text.len() {
        return index;
    }
    // Clusters never span a line break except CRLF, so restart at the line start.
    let window_start = text[..index].rfind('\n').map_or(0, |i| i + 1);
    let mut best = window_start;
    for (offset, _) in text[window_start..].grapheme_indices(true) {
        let at = window_start + offset;
        if at > index {
            break;
        }
        best = at;
    }
    best
}

/// The grapheme boundary before `index` (0 at the start).
pub fn prev(text: &str, index: usize) -> usize {
    let index = floor(text, index);
    text[..index]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(at, _)| at)
}

/// The grapheme boundary after `index` (the text length at the end).
pub fn next(text: &str, index: usize) -> usize {
    let index = floor(text, index);
    text[index..]
        .graphemes(true)
        .next()
        .map_or(text.len(), |cluster| index + cluster.len())
}

/// Byte offset of the first character of the logical line holding `index`.
pub fn line_start(text: &str, index: usize) -> usize {
    let index = index.min(text.len());
    text[..floor_char(text, index)]
        .rfind('\n')
        .map_or(0, |at| at + 1)
}

/// Byte offset of the end of the logical line holding `index` (before `\n` or `\r\n`).
pub fn line_end(text: &str, index: usize) -> usize {
    let index = floor_char(text, index);
    let end = text[index..].find('\n').map_or(text.len(), |at| index + at);
    if end > index && text[..end].ends_with('\r') && end < text.len() {
        end - 1
    } else {
        end
    }
}

/// Zero-based logical line of `index`.
pub fn line_of(text: &str, index: usize) -> usize {
    let index = floor_char(text, index);
    text[..index].bytes().filter(|byte| *byte == b'\n').count()
}

/// Number of grapheme clusters between the line start and `index`.
pub fn column(text: &str, index: usize) -> usize {
    let start = line_start(text, index);
    let index = floor(text, index).max(start);
    text[start..index].graphemes(true).count()
}

/// Byte offset of the `column`-th grapheme of the line starting at `start`, clamped to the line.
pub fn at_column(text: &str, start: usize, column: usize) -> usize {
    let end = line_end(text, start);
    let line = &text[start..end];
    line.grapheme_indices(true)
        .nth(column)
        .map_or(end, |(at, _)| start + at)
}

/// Number of grapheme clusters in `text`.
pub fn count(text: &str) -> usize {
    text.graphemes(true).count()
}

/// Byte offset of grapheme index `index` (the text length when past the end).
pub fn offset_of_index(text: &str, index: usize) -> usize {
    text.grapheme_indices(true)
        .nth(index)
        .map_or(text.len(), |(at, _)| at)
}

/// Grapheme index of the byte offset `offset`.
pub fn index_of_offset(text: &str, offset: usize) -> usize {
    let offset = floor(text, offset);
    text[..offset].graphemes(true).count()
}

fn floor_char(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// The boundary Alt+Right reaches: the end of the next word on this line; the line end when no
/// word remains; past the line break from the line end.
pub fn word_right(text: &str, index: usize) -> usize {
    let index = floor(text, index);
    let end = line_end(text, index);
    if index >= end {
        return next(text, index);
    }
    for (at, segment) in text[index..end].split_word_bound_indices() {
        if is_word(segment) {
            return index + at + segment.len();
        }
    }
    end
}

/// The boundary Alt+Left reaches: the start of the previous word on this line; the line start
/// when no word precedes; the end of the previous line from the line start.
pub fn word_left(text: &str, index: usize) -> usize {
    let index = floor(text, index);
    let start = line_start(text, index);
    if index <= start {
        return prev(text, index);
    }
    for (at, segment) in text[start..index].split_word_bound_indices().rev() {
        if is_word(segment) {
            return start + at;
        }
    }
    start
}
