//! The rules of the possible tier: guesses from what stands around a value.

use std::ops::Range;

use super::{ASSIGNMENT, AUTH_SCHEME, URL_PASSWORD, is_key_char};

pub(super) fn in_line(line: &str, mut report: impl FnMut(&'static str, Range<usize>)) {
    // Cheap test first: most lines name nothing.
    let lower = line.to_ascii_lowercase();
    let auth = lower.contains("bearer ") || lower.contains("basic ");
    let url = lower.contains("://");
    let named = ["key", "token", "secret", "passw", "pwd", "sig"]
        .iter()
        .any(|word| lower.contains(word));
    if !(auth || url || named) {
        return;
    }
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Every rule slices at `i`: never inside a multi-byte character.
        if line.is_char_boundary(i) && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let hit = auth
                .then(|| auth_scheme(line, i).map(|r| (AUTH_SCHEME, r)))
                .flatten()
                .or_else(|| {
                    url.then(|| url_password(line, i).map(|r| (URL_PASSWORD, r)))
                        .flatten()
                })
                .or_else(|| {
                    named
                        .then(|| assignment(line, i).map(|r| (ASSIGNMENT, r)))
                        .flatten()
                });
            if let Some((rule, range)) = hit {
                i = range.end;
                report(rule, range);
                continue;
            }
        }
        i += 1;
    }
}

/// The token of `Bearer <token>` / `Basic <token>` at `i`.
fn auth_scheme(line: &str, i: usize) -> Option<Range<usize>> {
    let rest = &line.as_bytes()[i..];
    // Compare in place: lowercasing the rest at every position is quadratic.
    let starts = |word: &str| {
        rest.get(..word.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(word.as_bytes()))
    };
    let skip = if starts("bearer ") {
        7
    } else if starts("basic ") {
        6
    } else {
        return None;
    };
    let n = rest[skip..]
        .iter()
        .take_while(|b| is_key_char(**b) || **b == b'.')
        .count();
    (n >= 8).then_some(i + skip..i + skip + n)
}

/// The `user:password` of `scheme://user:password@host` at `i`.
fn url_password(line: &str, i: usize) -> Option<Range<usize>> {
    let head = &line.as_bytes()[i..(i + 15).min(line.len())];
    let scheme_end = head.windows(3).position(|part| part == b"://")?;
    if scheme_end == 0 || scheme_end > 12 {
        return None;
    }
    let start = i + scheme_end + 3;
    let rest = line.get(start..)?;
    let authority = &rest[..rest.find(['/', ' ', '@']).unwrap_or(rest.len())];
    (rest[authority.len()..].starts_with('@') && authority.contains(':'))
        .then_some(start..start + authority.len())
}

/// Words that make a name a secret one when they are one of its `_`, `-`, `.` or camel segments.
const SECRET_WORDS: [&str; 8] = [
    "apikey",
    "passwd",
    "password",
    "pwd",
    "secret",
    "signature",
    "sig",
    "token",
];

/// Neighbouring segments that name a secret together (`api_key`, `accessKey`).
const SECRET_PAIRS: [(&str, &str); 3] = [("api", "key"), ("access", "key"), ("private", "key")];

fn is_name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')
}

fn names_secret(name: &str) -> bool {
    let mut words: Vec<String> = vec![String::new()];
    let mut lower_before = false;
    for c in name.chars() {
        if matches!(c, '_' | '-' | '.') || (c.is_ascii_uppercase() && lower_before) {
            words.push(String::new());
        }
        lower_before = c.is_ascii_lowercase() || c.is_ascii_digit();
        if !matches!(c, '_' | '-' | '.')
            && let Some(word) = words.last_mut()
        {
            word.push(c.to_ascii_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    words.iter().any(|w| SECRET_WORDS.contains(&w.as_str()))
        || words
            .windows(2)
            .any(|w| SECRET_PAIRS.contains(&(w[0].as_str(), w[1].as_str())))
}

/// An unquoted value that is program text reading the secret from elsewhere, not the secret:
/// a call, a subscript, or a member of a configuration object. `rest` is the line from the value.
fn is_code_expression(value: &str, rest: &str) -> bool {
    let path = |text: &str| {
        text.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    };
    if let Some(open) = value.find(['(', '[']) {
        let close = if value.as_bytes()[open] == b'(' {
            ')'
        } else {
            ']'
        };
        return path(&value[..open]) && rest[open..].contains(close);
    }
    const RECEIVERS: [&str; 10] = [
        "args", "cfg", "config", "env", "options", "opts", "process", "self", "settings", "this",
    ];
    path(value)
        && value
            .split_once('.')
            .is_some_and(|(first, _)| RECEIVERS.contains(&first))
}

/// The value of `api_key = "value"` style assignments (also quoted names, as in JSON) and of query
/// parameters like `?token=value`, starting at the name at `i`.
fn assignment(line: &str, i: usize) -> Option<Range<usize>> {
    let all = line.as_bytes();
    if i > 0 && is_name_char(all[i - 1]) {
        return None;
    }
    let rest = &line[i..];
    let name_len = rest.bytes().take_while(|b| is_name_char(*b)).count();
    let name = rest.get(..name_len)?;
    if name_len == 0 || !names_secret(name) {
        return None;
    }
    let after = &rest[name_len..];
    let bytes = after.as_bytes();
    let mut pos = 0;
    // The closing quote of a quoted name, possibly escaped.
    if after.starts_with("\\\"") || after.starts_with("\\'") {
        pos += 2;
    } else if after.starts_with(['"', '\'']) {
        pos += 1;
    }
    let skip_space = |mut pos: usize| {
        while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') {
            pos += 1;
        }
        pos
    };
    pos = skip_space(pos);
    if !matches!(bytes.get(pos), Some(b'=' | b':')) {
        return None;
    }
    pos = skip_space(pos + 1);
    if pos >= bytes.len() {
        return None;
    }
    if after[pos..].starts_with("\\\"") {
        pos += 1;
    }
    let quote = if matches!(bytes[pos], b'"' | b'\'') {
        let q = bytes[pos];
        pos += 1;
        Some(q)
    } else {
        None
    };
    let start = pos;
    // Already redacted. Asked before the end is looked for, which can be the end of a long line.
    if bytes.get(start) == Some(&b'[') {
        return None;
    }
    let end = if let Some(q) = quote {
        bytes[pos..]
            .iter()
            .position(|b| *b == q)
            .map(|offset| pos + offset)
            .map(|end| end - usize::from(end > pos && bytes[end - 1] == b'\\'))
            .unwrap_or(bytes.len())
    } else {
        bytes[pos..]
            .iter()
            .position(|b| {
                b.is_ascii_whitespace() || matches!(b, b',' | b';' | b'&' | b')' | b'}' | b']')
            })
            .map_or(bytes.len(), |offset| pos + offset)
    };
    let value = &after[start..end];
    if quote.is_none() && is_code_expression(value, &after[start..]) {
        return None;
    }
    // Do not touch a value that is already redacted or a short English word in prose.
    if value.len() < 4
        || value == "null"
        || value == "true"
        || value == "false"
        // Counts and limits (`token_limit: 8000`) are not secrets; passwords may be digits.
        || (value.bytes().all(|b| b.is_ascii_digit()) && !name.to_ascii_lowercase().contains('p'))
    {
        return None;
    }
    let base = i + name_len;
    Some(base + start..base + end)
}
