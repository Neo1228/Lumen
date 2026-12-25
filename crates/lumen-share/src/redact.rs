//! Redaction pass for bundle contents: secrets and absolute home paths never leave this machine.
//!
//! The scanner is deliberately pattern based (no regular-expression dependency). It covers the
//! credential shapes Lumen itself can see: provider keys, forge tokens, cloud access keys, chat
//! webhooks, private keys, `Authorization` headers and common `name = value` secret assignments,
//! plus URL credentials and query tokens. Home paths become `~`.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Counts of what a redaction pass replaced.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionReport {
    pub secrets: usize,
    pub paths: usize,
}

impl RedactionReport {
    /// True when nothing was replaced.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.secrets == 0 && self.paths == 0
    }

    /// Add another report into this one.
    pub fn merge(&mut self, other: &Self) {
        self.secrets += other.secrets;
        self.paths += other.paths;
    }
}

/// Redact secrets and home paths from UTF-8 text; non-UTF-8 bytes are returned unchanged.
#[must_use]
pub fn redact_text(text: &str, home: Option<&Path>) -> (String, RedactionReport) {
    let mut out = String::with_capacity(text.len());
    let mut report = RedactionReport::default();
    let mut in_private_key = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("-----BEGIN ") && trimmed.contains("PRIVATE KEY-----") {
            in_private_key = true;
            out.push_str("[REDACTED PRIVATE KEY]\n");
            report.secrets += 1;
            continue;
        }
        if in_private_key {
            if trimmed.starts_with("-----END ") && trimmed.contains("PRIVATE KEY-----") {
                in_private_key = false;
            }
            continue;
        }
        let (redacted, hits) = redact_line(line, home);
        report.secrets += hits.secrets;
        report.paths += hits.paths;
        out.push_str(&redacted);
    }
    if in_private_key {
        // Unterminated private key block: keep the marker only.
    }
    (out, report)
}

/// Redact one line, preserving its line ending.
fn redact_line(line: &str, home: Option<&Path>) -> (String, RedactionReport) {
    let (content, ending) = match line.strip_suffix("\r\n") {
        Some(rest) => (rest, "\r\n"),
        None => match line.strip_suffix('\n') {
            Some(rest) => (rest, "\n"),
            None => (line, ""),
        },
    };
    let (mut text, mut report) = redact_paths(content, home);
    let (next, secrets) = redact_secrets(&text);
    text = next;
    report.secrets += secrets;
    text.push_str(ending);
    (text, report)
}

fn redact_paths(line: &str, home: Option<&Path>) -> (String, RedactionReport) {
    let mut report = RedactionReport::default();
    let mut text = line.to_owned();
    if let Some(home) = home {
        let home = home.to_string_lossy();
        let home = home.trim_end_matches(['/', '\\']);
        if home.len() > 1 {
            let variants = [
                home.to_owned(),
                home.replace('\\', "/"),
                home.replace('/', "\\"),
            ];
            for variant in variants {
                if variant.len() > 1 && text.contains(&variant) {
                    text = text.replace(&variant, "~");
                    report.paths += 1;
                }
            }
        }
    }
    // Generic absolute user-home paths when no explicit home was passed (or a foreign machine's).
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/'
            && let Some((end, Some(marker))) = home_path_at(&text, i, "Unix")
        {
            out.push_str(marker);
            i = end;
            report.paths += 1;
            continue;
        }
        if (bytes[i] == b'C' || bytes[i] == b'c')
            && i + 2 < bytes.len()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
            && let Some(end) = windows_home_end(&text, i)
        {
            out.push('~');
            i = end;
            report.paths += 1;
            continue;
        }
        let ch = text[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    if report.paths > 0 {
        text = out;
    }
    (text, report)
}

/// Detect `/Users/<name>`, `/home/<name>` (and `C:\Users\<name>`): returns end offset and the
/// replacement prefix (`~`).
fn home_path_at(text: &str, start: usize, _kind: &str) -> Option<(usize, Option<&'static str>)> {
    let rest = text.get(start..)?;
    for marker in ["/Users/", "/home/"] {
        if let Some(after) = rest.strip_prefix(marker) {
            let user_len = after
                .char_indices()
                .take_while(|(_, c)| *c != '/' && *c != '\\' && !c.is_whitespace() && *c != '"')
                .map(|(index, c)| index + c.len_utf8())
                .last()
                .unwrap_or(0);
            if user_len > 0 {
                let end = start + marker.len() + user_len;
                return Some((end, Some("~")));
            }
        }
    }
    None
}

fn windows_home_end(text: &str, start: usize) -> Option<usize> {
    let rest = text.get(start + 2..)?;
    for marker in ["\\Users\\", "/Users/", "\\users\\", "/users/"] {
        if let Some(after) = rest.strip_prefix(marker) {
            let user_len = after
                .char_indices()
                .take_while(|(_, c)| *c != '\\' && *c != '/' && !c.is_whitespace() && *c != '"')
                .map(|(index, c)| index + c.len_utf8())
                .last()
                .unwrap_or(0);
            if user_len > 0 {
                return Some(start + 2 + marker.len() + user_len);
            }
        }
    }
    None
}

fn is_token_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')
}

/// Replace token-like values and header/assignment secrets.
fn redact_secrets(line: &str) -> (String, usize) {
    let trimmed = line.trim_start();
    let lower_trimmed = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower_trimmed.strip_prefix("authorization:")
        && !rest.trim().is_empty()
    {
        let lead = &line[..line.len() - trimmed.len()];
        return (format!("{lead}Authorization: [REDACTED]"), 1);
    }
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut hits = 0;
    while i < bytes.len() {
        if let Some((end, _)) = known_prefix_token(line, i) {
            out.push_str("[REDACTED]");
            i = end;
            hits += 1;
            continue;
        }
        // `Bearer <token>` / `Basic <token>`.
        if i == 0 || !bytes[i - 1].is_ascii_alphanumeric() {
            if let Some((end, replacement)) = auth_scheme(line, i) {
                out.push_str(&replacement);
                i = end;
                hits += 1;
                continue;
            }
            if let Some((end, replacement)) = url_credentials(line, i) {
                out.push_str(&replacement);
                i = end;
                hits += 1;
                continue;
            }
            if let Some((end, assignment)) = secret_assignment(line, i) {
                out.push_str(&assignment);
                i = end;
                hits += 1;
                continue;
            }
        }
        let ch = line[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    (out, hits)
}

/// Recognise well-known token prefixes from `i`.
fn known_prefix_token(line: &str, i: usize) -> Option<(usize, usize)> {
    let rest = line.get(i..)?;
    const PREFIXES: [(&str, usize); 13] = [
        ("sk-ant-", 16),
        ("sk-proj-", 16),
        ("sk-", 20),
        ("ghp_", 20),
        ("gho_", 20),
        ("ghu_", 20),
        ("ghs_", 20),
        ("ghr_", 20),
        ("github_pat_", 20),
        ("xoxb-", 10),
        ("xoxa-", 10),
        ("xoxp-", 10),
        ("xoxr-", 10),
    ];
    for (prefix, min_tail) in PREFIXES {
        if let Some(tail) = rest.strip_prefix(prefix) {
            let n = tail.bytes().take_while(|b| is_token_char(*b)).count();
            if n >= min_tail {
                return Some((i + prefix.len() + n, prefix.len()));
            }
        }
    }
    if let Some(tail) = rest.strip_prefix("AIza") {
        let n = tail.bytes().take_while(|b| is_token_char(*b)).count();
        if n >= 30 {
            return Some((i + 4 + n, 4));
        }
    }
    if (rest.starts_with("AKIA") || rest.starts_with("ASIA")) && rest.len() >= 20 {
        let n = rest
            .bytes()
            .take_while(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            .count();
        if n >= 20 {
            return Some((i + n, 4));
        }
    }
    None
}

fn auth_scheme(line: &str, i: usize) -> Option<(usize, String)> {
    let rest = line.get(i..)?;
    // Compare in place: lowercasing the rest at every position is quadratic.
    let starts = |word: &str| {
        rest.as_bytes()
            .get(..word.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(word.as_bytes()))
    };
    let scheme_len = if starts("bearer ") {
        7
    } else if starts("basic ") {
        6
    } else {
        return None;
    };
    let tail = rest.get(scheme_len..)?;
    let n = tail.bytes().take_while(|b| is_token_char(*b)).count();
    if n >= 8 {
        Some((
            i + scheme_len + n,
            format!("{}[REDACTED]", &rest[..scheme_len]),
        ))
    } else {
        None
    }
}

/// `scheme://user:password@host` -> `scheme://[REDACTED]@host`.
fn url_credentials(line: &str, i: usize) -> Option<(usize, String)> {
    let rest = line.get(i..)?;
    let head = &rest.as_bytes()[..rest.len().min(15)];
    let scheme_end = head.windows(3).position(|part| part == b"://")?;
    if scheme_end == 0 || scheme_end > 12 {
        return None;
    }
    let after = &rest[scheme_end + 3..];
    let at = after.find('@')?;
    let authority = &after[..at];
    if authority.contains('/') || authority.contains(' ') {
        return None;
    }
    if !authority.contains(':') {
        return None;
    }
    Some((
        i + scheme_end + 3 + at + 1,
        format!("{}://[REDACTED]@", &rest[..scheme_end]),
    ))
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

/// `api_key = "value"` style assignments (also quoted names, as in JSON), and query parameters
/// like `?token=value`.
fn secret_assignment(line: &str, i: usize) -> Option<(usize, String)> {
    let bytes = line.as_bytes();
    if i > 0 && is_name_char(bytes[i - 1]) {
        return None;
    }
    let rest = line.get(i..)?;
    let name_len = rest.bytes().take_while(|b| is_name_char(*b)).count();
    let name = rest.get(..name_len)?;
    if !names_secret(name) {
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
    // Do not touch a value that is already redacted or a short English word in prose.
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
    let start_content = pos;
    let end_content = if let Some(q) = quote {
        bytes[pos..]
            .iter()
            .position(|b| *b == q)
            .map(|offset| pos + offset)
            .map(|end| end - usize::from(bytes[end - 1] == b'\\' && end > pos))
            .unwrap_or(bytes.len())
    } else {
        bytes[pos..]
            .iter()
            .position(|b| {
                b.is_ascii_whitespace() || matches!(b, b',' | b';' | b'&' | b')' | b'}' | b']')
            })
            .map(|offset| pos + offset)
            .unwrap_or(bytes.len())
    };
    let value = &after[start_content..end_content];
    if quote.is_none() && is_code_expression(value, &after[start_content..]) {
        return None;
    }
    if value.len() < 4
        || value.starts_with('[')
        || value == "null"
        || value == "true"
        || value == "false"
        // Counts and limits (`token_limit: 8000`) are not secrets; passwords may be digits.
        || (value.bytes().all(|b| b.is_ascii_digit()) && !name.to_ascii_lowercase().contains('p'))
    {
        return None;
    }
    let mut end = end_content;
    let mut replacement = format!("{}{}[REDACTED]", name, &after[..start_content]);
    if let Some(q) = quote {
        // Keep the closing quote, with the backslash that escapes it.
        if bytes.get(end) == Some(&b'\\') {
            replacement.push('\\');
            end += 1;
        }
        if bytes.get(end) == Some(&q) {
            replacement.push(char::from(q));
            end += 1;
        }
    }
    Some((i + name_len + end, replacement))
}

/// Redact bytes when they are valid UTF-8; binary data is returned as-is.
#[must_use]
pub fn redact_bytes(bytes: &[u8], home: Option<&Path>) -> (Vec<u8>, RedactionReport) {
    match std::str::from_utf8(bytes) {
        Ok(text) => {
            let (redacted, report) = redact_text(text, home);
            (redacted.into_bytes(), report)
        }
        Err(_) => (bytes.to_vec(), RedactionReport::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_and_headers_are_redacted() {
        let aws_key = concat!("AKIAIOSFODNN7", "EX", "AMPLE");
        let input = format!(
            "OPENAI=sk-proj-abcdefghijklmnopqrstuvwx\nGH ghp_abcdefghijklmnopqrstuvwxyz0123456789\nAuthorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig\naws={aws_key}\n"
        );
        let (out, report) = redact_text(&input, None);
        for secret in ["sk-proj-", "ghp_", "eyJhbGci", aws_key] {
            assert!(!out.contains(secret), "{secret} leaked: {out}");
        }
        assert!(report.secrets >= 4, "{report:?}");
    }

    #[test]
    fn assignments_and_query_tokens_are_redacted() {
        let input = "api_key = \"s3cr3t-value\"\nurl = https://user:pass@host/x?token=abcd1234efgh\npassword: hunter2\n";
        let (out, _) = redact_text(input, None);
        assert!(!out.contains("s3cr3t-value"));
        assert!(!out.contains("user:pass"));
        assert!(!out.contains("abcd1234efgh"));
        assert!(!out.contains("hunter2"));
        assert!(out.contains("api_key = \"[REDACTED]\""));
    }

    #[test]
    fn private_key_blocks_collapse_to_one_marker() {
        let input = "before\n-----BEGIN RSA PRIVATE KEY-----\nMIIEow\nabc\n-----END RSA PRIVATE KEY-----\nafter\n";
        let (out, report) = redact_text(input, None);
        assert_eq!(out, "before\n[REDACTED PRIVATE KEY]\nafter\n");
        assert_eq!(report.secrets, 1);
    }

    #[test]
    fn home_paths_become_tilde() {
        let home = Path::new("/Users/alice/project");
        let input = "path: /Users/alice/project/notes.txt\nother: /Users/bob/secret\nwin: C:\\Users\\carol\\x\n";
        let (out, report) = redact_text(input, Some(home));
        assert_eq!(out, "path: ~/notes.txt\nother: ~/secret\nwin: ~\\x\n");
        assert_eq!(report.paths, 3);
    }

    #[test]
    fn binary_bytes_are_untouched() {
        let bytes = [0xff, 0x00, 0xfe];
        let (out, report) = redact_bytes(&bytes, None);
        assert_eq!(out, bytes);
        assert!(report.is_empty());
    }

    #[test]
    fn secret_names_are_matched_as_segments_and_json_keys() {
        for line in [
            r#"  "api_key": "Zq8vLmN2pRtY7wXc4kJh","#,
            r#"{"password":"hunter2hunter2"}"#,
            r#"{\"clientSecret\":\"GOCSPXabcdefgh12345\"}"#,
            "AWS_SECRET_ACCESS_KEY=Zq8vLmN2pRtY7w/K7MDENG",
            "SECRET_KEY_BASE=8f3a9c1e7b2d4a6f8e0c",
            "PASSWORD_DB=Zq8vLmN2pRtY7w",
            "DB_PASSWORD=12345678",
            "  apiKey: Zq8vLmN2pRtY7w",
        ] {
            let (out, report) = redact_text(line, None);
            assert_eq!(report.secrets, 1, "{line} -> {out}");
            for leaked in ["Zq8v", "hunter2", "GOCSPX", "8f3a9c", "12345678"] {
                assert!(!out.contains(leaked), "{line} -> {out}");
            }
        }
        assert_eq!(
            redact_text(r#"{"password":"hunter2hunter2"}"#, None).0,
            r#"{"password":"[REDACTED]"}"#
        );
        for plain in ["max_tokens = 4096", "token_limit: 8000", "secretary: Robin"] {
            assert_eq!(redact_text(plain, None).0, plain);
        }
    }

    #[test]
    fn code_that_reads_a_secret_is_left_runnable() {
        for line in [
            "token = get_token(user)",
            "password = os.environ[\"PASSWORD\"]",
            "self.api_key = config.api_key",
            "const token = process.env.API_TOKEN;",
        ] {
            assert_eq!(redact_text(line, None).0, line);
        }
    }
}
