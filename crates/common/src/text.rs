//! Character-counted cuts, ASCII slugs and Hangul composition shared across crates. Grapheme-safe
//! cuts live in `lumen_core::textutil`; the cuts here keep the exact output of stored and wire text.

use std::borrow::Cow;

/// `text` with decomposed Hangul (conjoining jamo, as in macOS file names) joined into syllables,
/// so both spellings of a word compare equal. This is NFC for Hangul only: every other
/// character, accented Latin included, stays as it is.
#[must_use]
pub fn compose_hangul(text: &str) -> Cow<'_, str> {
    // Every conjoining jamo starts with this byte in UTF-8; most text has none.
    if !text.as_bytes().contains(&0xE1) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    for c in text.chars() {
        if let Some(joined) = out.chars().next_back().and_then(|last| join_jamo(last, c)) {
            out.pop();
            out.push(joined);
            changed = true;
        } else {
            out.push(c);
        }
    }
    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(text)
    }
}

/// A leading consonant and a vowel, or such a syllable and a final consonant, as one character.
fn join_jamo(first: char, next: char) -> Option<char> {
    const SYLLABLES: u32 = 0xAC00;
    const VOWELS: u32 = 21;
    const FINALS: u32 = 28;
    let (first, next) = (u32::from(first), u32::from(next));
    let joined = match (first, next) {
        (0x1100..=0x1112, 0x1161..=0x1175) => {
            SYLLABLES + ((first - 0x1100) * VOWELS + (next - 0x1161)) * FINALS
        }
        (0xAC00..=0xD7A3, 0x11A8..=0x11C2) if (first - SYLLABLES).is_multiple_of(FINALS) => {
            first + (next - 0x11A7)
        }
        _ => return None,
    };
    char::from_u32(joined)
}

/// The first `max` characters of `text`.
#[must_use]
pub fn prefix_chars(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

/// `text` cut to `max` characters, with `marker` appended when something was dropped.
#[must_use]
pub fn truncate_chars(text: &str, max: usize, marker: &str) -> String {
    let kept = prefix_chars(text, max);
    if kept.len() == text.len() {
        return text.to_owned();
    }
    format!("{kept}{marker}")
}

/// `text` limited to `max` characters, ending in an ellipsis when it was cut (the ellipsis counts).
#[must_use]
pub fn ellipsize_chars(text: &str, max: usize) -> String {
    if prefix_chars(text, max).len() == text.len() {
        return text.to_owned();
    }
    format!("{}\u{2026}", prefix_chars(text, max.saturating_sub(1)))
}

/// The first `max` characters that are not control characters, then trimmed.
#[must_use]
pub fn printable_chars(text: &str, max: usize) -> String {
    let kept: String = text
        .chars()
        .filter(|ch| !ch.is_control())
        .take(max)
        .collect();
    kept.trim().to_owned()
}

/// Lower-case ASCII alphanumeric runs of `text` joined by single dashes. May be empty.
#[must_use]
pub fn slug(text: &str) -> String {
    let words: Vec<String> = text
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    words.join("-")
}

/// [`slug`], or `fallback` when `text` holds no ASCII letter or digit.
#[must_use]
pub fn slug_or(text: &str, fallback: &str) -> String {
    let slug = slug(text);
    if slug.is_empty() {
        fallback.to_owned()
    } else {
        slug
    }
}

/// A file-name slug of a chat title: letters and digits of any script are kept, every other
/// character becomes one dash, at most 48 characters, `session` when nothing is left.
#[must_use]
pub fn title_slug(title: &str) -> String {
    let slug: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "session".to_owned()
    } else {
        prefix_chars(trimmed, 48).to_owned()
    }
}

/// Where `needle` first starts in `haystack`; `None` for an empty needle.
#[must_use]
pub fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The string under `key`, or empty when it is missing or not a string.
#[must_use]
pub fn str_field(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_bytes_handles_empty_and_long_needles() {
        assert_eq!(find_bytes(b"abcabc", b"bc"), Some(1));
        assert_eq!(find_bytes(b"ab", b"abc"), None);
        assert_eq!(find_bytes(b"ab", b""), None);
    }

    #[test]
    fn decomposed_hangul_composes_and_everything_else_stays() {
        // "한글 값" spelled in jamo: vowels, finals and a cluster final.
        let decomposed =
            "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af} \u{1100}\u{1161}\u{11b9}";
        assert_eq!(compose_hangul(decomposed), "한글 값");
        // Already composed text is handed back as it is.
        assert!(matches!(
            compose_hangul("한글 값"),
            Cow::Borrowed("한글 값")
        ));
        // A composed syllable takes a decomposed final; one that has a final does not.
        assert_eq!(compose_hangul("하\u{11ab}"), "한");
        assert_eq!(compose_hangul("한\u{11ab}"), "한\u{11ab}");
        // Mixed with ASCII, accented Latin (left decomposed) and lone jamo.
        let mixed = "a\u{1112}\u{1161}\u{11ab}.txt e\u{301} \u{1112} \u{1161}";
        assert_eq!(compose_hangul(mixed), "a한.txt e\u{301} \u{1112} \u{1161}");
        // The same lead byte outside the jamo block.
        assert!(matches!(compose_hangul("\u{10d0}"), Cow::Borrowed(_)));
    }

    #[test]
    fn cuts_count_characters_and_mark_only_real_loss() {
        assert_eq!(prefix_chars("h\u{e9}llo", 2), "h\u{e9}");
        assert_eq!(truncate_chars("h\u{e9}llo", 5, "+"), "h\u{e9}llo");
        assert_eq!(truncate_chars("h\u{e9}llo", 2, "+"), "h\u{e9}+");
        assert_eq!(ellipsize_chars("hello", 5), "hello");
        assert_eq!(ellipsize_chars("hello", 3), "he\u{2026}");
        assert_eq!(ellipsize_chars("ab", 0), "\u{2026}");
        assert_eq!(printable_chars(" a\n\tbcd", 3), "ab");
    }

    #[test]
    fn slugs_keep_their_stored_form() {
        assert_eq!(slug("  My_Project -- v2! "), "my-project-v2");
        assert_eq!(slug("\u{d55c}a\u{d55c}b"), "a-b");
        assert_eq!(slug_or("!!!", "bot"), "bot");
        assert_eq!(title_slug(" Fix: a  b "), "fix--a--b");
        assert_eq!(title_slug("\u{d55c} A"), "\u{d55c}-a");
        assert_eq!(title_slug("--"), "session");
        assert_eq!(title_slug(&"x".repeat(60)).len(), 48);
    }
}
