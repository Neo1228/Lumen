//! The lenient mode: more masked than the findings, for text nobody runs.

use super::redact_certain;

/// Words whose `name=value`, `name: value` or `"name":"value"` value [`redact_loose`] hides.
const LOOSE_WORDS: [&str; 7] = [
    "api_key",
    "apikey",
    "api-key",
    "token",
    "secret",
    "password",
    "authorization",
];
/// Lowercase markers whose following token [`redact_loose`] hides when it is long.
const LOOSE_MARKERS: [&str; 11] = [
    "bearer ",
    "sk-",
    "sk_live_",
    "ghp_",
    "gho_",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "github_pat_",
    "glpat-",
    "npm_",
];

/// For logs, crash reports and server diagnostics, where hiding too much costs nothing: every
/// certain finding, every long token after a marker and every value of a secret-named pair.
#[must_use]
pub fn redact_loose(text: &str, mask: &str) -> String {
    loose_pairs(&loose_markers(&redact_certain(text, mask), mask), mask)
}

/// Every place one of `words` stands in `lower`, in order. Found once, so that many matches in
/// one text do not search its rest again and again.
fn word_matches(lower: &str, words: &[&'static str]) -> Vec<(usize, &'static str)> {
    let mut found: Vec<(usize, &'static str)> = words
        .iter()
        .flat_map(|word| lower.match_indices(word).map(|(at, _)| (at, *word)))
        .collect();
    found.sort_by_key(|(at, _)| *at);
    found
}

fn loose_markers(text: &str, mask: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    let mut from = 0;
    for (at, marker) in word_matches(&lower, &LOOSE_MARKERS) {
        if at < from {
            continue;
        }
        let bearer = marker == "bearer ";
        let start = at + if bearer { marker.len() } else { 0 };
        let len = text[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')'))
            .unwrap_or(text.len() - start);
        // A short run after `sk-` is an ordinary word (`task-list`).
        if !bearer && len < 16 {
            from = at + marker.len();
            continue;
        }
        out.push_str(&text[done..start]);
        out.push_str(mask);
        done = start + len;
        from = done;
    }
    out.push_str(&text[done..]);
    out
}

fn loose_pairs(text: &str, mask: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    let mut from = 0;
    for (at, word) in word_matches(&lower, &LOOSE_WORDS) {
        if at < from {
            continue;
        }
        from = at + word.len();
        // Skip a closing quote and spaces, then require `=` or `:` before the value.
        let trimmed = text[from..].trim_start_matches(['"', '\'', ' ']);
        let Some(value) = trimmed.strip_prefix(['=', ':']) else {
            continue;
        };
        let value = value.trim_start_matches([' ', '"', '\'']);
        let start = text.len() - value.len();
        let len = value
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | '&' | '}'))
            .unwrap_or(value.len());
        out.push_str(&text[done..start]);
        out.push_str(mask);
        done = start + len;
        from = done;
    }
    out.push_str(&text[done..]);
    out
}
