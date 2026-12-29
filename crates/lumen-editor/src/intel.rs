//! Pure helpers of the language-server editor integration.

use lumen_core::textfield::boundary;

pub fn word_start_before(text: &str, caret: usize) -> usize {
    let mut start = caret.min(text.len());
    for (at, ch) in text[..start].char_indices().rev() {
        if is_word_char(ch) {
            start = at;
        } else {
            break;
        }
    }
    start
}

pub fn line_col_of(text: &str, offset: usize) -> (usize, usize) {
    let offset = boundary::floor(text, offset);
    let start = boundary::line_start(text, offset);
    (
        boundary::line_of(text, offset),
        text[start..offset].chars().count(),
    )
}

pub fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = haystack.chars();
    needle.chars().all(|n| chars.any(|h| h == n))
}

pub fn jump_status(what: Option<&str>, line: usize) -> String {
    match what {
        Some(what) => {
            let mut chars = what.chars();
            let head: String = chars
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_default();
            format!("{head}{} · line {line}", chars.as_str())
        }
        None => format!("Line {line}"),
    }
}

pub fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}
