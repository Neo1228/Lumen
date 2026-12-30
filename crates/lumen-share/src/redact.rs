//! Redaction pass for bundle contents: secrets and absolute home paths never leave this machine.
//!
//! Secrets are what [`lumen_common::secrets::scan`] finds, both tiers, plus `Authorization`
//! header lines. Home paths become `~`.

use std::path::Path;

use lumen_common::secrets::scan;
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
    let mut cleaned = String::with_capacity(text.len());
    let mut report = RedactionReport::default();
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        let (mut shown, hits) = redact_paths(content, home);
        report.paths += hits.paths;
        if let Some(header) = authorization_header(&shown) {
            shown = header;
            report.secrets += 1;
        }
        cleaned.push_str(&shown);
        cleaned.push_str(&line[content.len()..]);
    }
    let (out, secrets) = redact_secrets(&cleaned);
    report.secrets += secrets;
    (out, report)
}

/// `Authorization: <anything>` with its value replaced, whatever the scheme.
fn authorization_header(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let rest = trimmed
        .get(.."authorization:".len())
        .filter(|head| head.eq_ignore_ascii_case("authorization:"))
        .map(|head| &trimmed[head.len()..])?;
    let lead = &line[..line.len() - trimmed.len()];
    (!rest.trim().is_empty()).then(|| format!("{lead}Authorization: [REDACTED]"))
}

/// Replace every finding of the engine; overlapping ones count once.
fn redact_secrets(text: &str) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    let mut hits = 0;
    for finding in scan::find(text) {
        if finding.range.start < done {
            if finding.range.end > done {
                done = finding.range.end;
            }
            continue;
        }
        out.push_str(&text[done..finding.range.start]);
        done = finding.range.end;
        hits += 1;
        if finding.rule == scan::PRIVATE_KEY {
            out.push_str("[REDACTED PRIVATE KEY]\n");
        } else {
            out.push_str("[REDACTED]");
        }
    }
    out.push_str(&text[done..]);
    (out, hits)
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
