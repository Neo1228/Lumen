//! Grapheme-safe text truncation shared by Lumen's non-rendering code.
//!
//! Pixel-width truncation belongs to `lumen_render::ellipsize_to_width`; these
//! helpers cut by grapheme count where no font metrics exist (titles, status
//! lines, stored previews). A cut never lands inside a ZWJ emoji, a flag, a
//! combining sequence or a Hangul syllable.

use unicode_segmentation::UnicodeSegmentation;

pub use crate::hash::fnv1a64;

/// `text` cut to `max` graphemes with `marker` appended when something was dropped.
pub fn truncate_with(text: &str, max: usize, marker: &str) -> String {
    let kept = head(text, max);
    if kept.len() == text.len() {
        return text.to_owned();
    }
    format!("{kept}{marker}")
}

/// The first `max` graphemes of `text`.
pub fn head(text: &str, max: usize) -> &str {
    match text.grapheme_indices(true).nth(max) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

/// The last `max` graphemes of `text`.
pub fn tail(text: &str, max: usize) -> &str {
    let count = text.graphemes(true).count();
    if count <= max {
        return text;
    }
    match text.grapheme_indices(true).nth(count - max) {
        Some((index, _)) => &text[index..],
        None => text,
    }
}

/// `text` limited to `max` graphemes, ending in `…` when it was cut (the ellipsis counts).
pub fn ellipsize(text: &str, max: usize) -> String {
    if text.graphemes(true).nth(max).is_none() {
        return text.to_owned();
    }
    let mut out = head(text, max.saturating_sub(1)).to_owned();
    out.push('…');
    out
}

/// `text` limited to `max` graphemes by cutting the middle: `src/…/main.rs`.
/// Keeps the file name end of a path visible.
pub fn ellipsize_middle(text: &str, max: usize) -> String {
    let count = text.graphemes(true).count();
    if count <= max {
        return text.to_owned();
    }
    if max <= 1 {
        return "…".repeat(max);
    }
    let keep = max - 1;
    let tail_len = keep.div_ceil(2);
    let head_len = keep - tail_len;
    format!("{}…{}", head(text, head_len), tail(text, tail_len))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_and_tail_never_split_graphemes() {
        let text = "a👨‍👩‍👧‍👦b🇰🇷e\u{301}한";
        assert_eq!(head(text, 2), "a👨‍👩‍👧‍👦");
        assert_eq!(head(text, 4), "a👨‍👩‍👧‍👦b🇰🇷");
        assert_eq!(tail(text, 2), "e\u{301}한");
        assert_eq!(head("short", 10), "short");
        assert_eq!(tail("short", 10), "short");
        assert_eq!(head("", 3), "");
        assert_eq!(head("abc", 0), "");
    }

    #[test]
    fn ellipsize_counts_the_ellipsis_and_keeps_clusters() {
        assert_eq!(ellipsize("hello", 5), "hello");
        assert_eq!(ellipsize("hello world", 5), "hell…");
        assert_eq!(ellipsize("👨‍👩‍👧‍👦👨‍👩‍👧‍👦👨‍👩‍👧‍👦", 2), "👨‍👩‍👧‍👦…");
        assert_eq!(ellipsize("🇰🇷🇰🇷🇰🇷", 2), "🇰🇷…");
        assert_eq!(ellipsize("abc", 0), "…");
    }

    #[test]
    fn ellipsize_middle_keeps_both_ends() {
        let path = "crates/provider/src/native/session.rs";
        let short = ellipsize_middle(path, 20);
        assert_eq!(short.graphemes(true).count(), 20);
        assert!(
            short.starts_with("crates/p") && short.ends_with("ssion.rs"),
            "{short}"
        );
        assert!(short.contains('…'));
        assert_eq!(ellipsize_middle("a/b.rs", 20), "a/b.rs");
        assert_eq!(ellipsize_middle("한글한글한글한글", 5), "한글…한글");
    }
}
