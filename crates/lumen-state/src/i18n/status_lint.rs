//! Lint for the migrated state status and error messages.
//!
//! Every status/error message in `crates/lumen-state` must come from the catalog (`tr` /
//! `tr_args`). This test walks the state modules, strips their `#[cfg(test)]` blocks, checks
//! that catalog ids used by state code exist, and rejects new raw prose literals passed to
//! [`StatusMessage`](crate::status::StatusMessage) constructors or `ChatEvent::Status`.

use std::fs;
use std::path::{Path, PathBuf};

use super::lookup;

const SKIP_DIRS: &[&str] = &["persist", "i18n", "tests"];
const SKIP_FILES: &[&str] = &[
    "lib.rs",
    "status.rs",
    "errors.rs",
    "session.rs",
    "scenes.rs",
    "test_hooks.rs",
];

#[test]
fn state_status_messages_use_catalog_ids() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_sources(&root, &mut files);
    assert!(
        files.len() > 80,
        "expected the state modules, found {}",
        files.len()
    );
    let mut problems = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .display()
            .to_string();
        let source = fs::read_to_string(&path).expect("read a state source file");
        let source = strip_test_modules(&source);
        check_catalog_ids(&rel, &source);
        check_raw_status_text(&rel, &source, &mut problems);
    }
    assert!(
        problems.is_empty(),
        "status lint failed:\n{}",
        problems.join("\n")
    );
}

fn collect_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).expect("read the state source directory");
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !SKIP_DIRS.contains(&name) {
                collect_sources(&path, out);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !SKIP_FILES.contains(&name) && !name.starts_with("tests") {
                out.push(path);
            }
        }
    }
}

/// Blank out `#[cfg(test)] mod …` blocks so test strings and helper calls are not linted.
fn strip_test_modules(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut i = 0;
    while i < bytes.len() {
        if !source.is_char_boundary(i) {
            i += 1;
            continue;
        }
        if source[i..].starts_with("#[cfg(test)]") {
            let after = i + "#[cfg(test)]".len();
            let rest = &source[after..];
            let trimmed = rest.trim_start();
            if trimmed.starts_with("mod ") {
                let brace_rel = rest.find('{');
                let Some(brace_rel) = brace_rel else { break };
                let open = after + brace_rel;
                let mut depth = 0usize;
                let mut j = open;
                while j < bytes.len() {
                    match bytes[j] {
                        b'"' => {
                            j = skip_quoted(source, j);
                            continue;
                        }
                        b'\'' => {
                            j = skip_char(source, j);
                            continue;
                        }
                        b'/' if j + 1 < bytes.len() && bytes[j + 1] == b'/' => {
                            j = source[j..].find('\n').map_or(bytes.len(), |n| j + n);
                            continue;
                        }
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                let end = (j + 1).min(bytes.len());
                for byte in &mut out[i..end] {
                    if *byte != b'\n' {
                        *byte = b' ';
                    }
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn skip_quoted(source: &str, start: usize) -> usize {
    let bytes = source.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn skip_char(source: &str, start: usize) -> usize {
    let bytes = source.as_bytes();
    if start + 1 < bytes.len() && bytes[start + 1] == b'\\' {
        return source[start + 2..]
            .find('\'')
            .map_or(bytes.len(), |n| start + 3 + n);
    }
    if start + 2 < bytes.len() && bytes[start + 2] == b'\'' {
        return start + 3;
    }
    start + 1
}

fn find_close_paren(source: &str, open: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i = skip_quoted(source, i);
                continue;
            }
            b'\'' => {
                i = skip_char(source, i);
                continue;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                i = source[i..].find('\n').map_or(bytes.len(), |n| i + n);
                continue;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                i = source[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |n| i + 4 + n);
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn check_catalog_ids(rel: &str, source: &str) {
    for needle in [
        "crate::i18n::tr(",
        "crate::i18n::tr_args(",
        "crate::i18n::tr_with(",
        "crate::i18n::text(",
        "crate::i18n::text_args(",
    ] {
        let mut from = 0;
        while let Some(offset) = source[from..].find(needle) {
            let at = from + offset;
            let after = at + needle.len();
            let rest = &source[after..];
            // A non-literal first argument (`tr(id)`) is checked where the id is built.
            let trimmed = rest.trim_start();
            if !trimmed.starts_with('"') {
                from = after;
                continue;
            }
            let quote = rest.len() - trimmed.len();
            let id_start = after + quote + 1;
            let Some(end_quote) = source[id_start..].find('"') else {
                break;
            };
            let id = &source[id_start..id_start + end_quote];
            if !id.is_empty()
                && !id.contains(' ')
                && lookup(id).is_none()
                && needle.contains("::tr")
            {
                panic!("{rel}: unknown catalog id {id:?}");
            }
            if !id.is_empty()
                && !id.contains(' ')
                && needle.contains("text")
                && lookup(id).is_none()
            {
                // `text` calls always pass a literal id after the language in state code.
                panic!("{rel}: unknown catalog id {id:?}");
            }
            from = id_start + end_quote + 1;
        }
    }
}

fn check_raw_status_text(rel: &str, source: &str, problems: &mut Vec<String>) {
    for needle in [
        "StatusMessage::info(",
        "StatusMessage::success(",
        "StatusMessage::error(",
        "StatusMessage::save_failed(",
        "StatusMessage::from(",
        "StatusMessage::working(",
        "ChatEvent::Status(",
    ] {
        let mut from = 0;
        while let Some(offset) = source[from..].find(needle) {
            let at = from + offset;
            let line_start = source[..at].rfind('\n').map_or(0, |n| n + 1);
            if source[line_start..at].trim_start().starts_with("//") {
                from = at + needle.len();
                continue;
            }
            let open = at + needle.len() - 1;
            let Some(close) = find_close_paren(source, open) else {
                panic!("{rel}: unterminated {needle}");
            };
            if let Some(raw) = raw_user_literal(&source[open + 1..close]) {
                problems.push(format!(
                    "{rel}:{line}: raw status text {raw:?}; add it to the catalog and use tr/tr_args",
                    line = 1 + source[..at].matches('\n').count()
                ));
            }
            from = close + 1;
        }
    }
}

/// Find a prose string literal passed to a status constructor outside a catalog call.
fn raw_user_literal(expr: &str) -> Option<String> {
    let bytes = expr.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !expr.is_char_boundary(i) {
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i = expr[i..].find('\n').map_or(bytes.len(), |n| i + n);
            continue;
        }
        if (expr[i..].starts_with("crate::i18n::tr") || expr[i..].starts_with("crate::i18n::text"))
            && let Some(paren) = expr[i..].find('(')
        {
            let open = i + paren;
            if let Some(close) = find_close_paren(expr, open) {
                i = close + 1;
                continue;
            }
        }
        if bytes[i] == b'"' {
            let end = skip_quoted(expr, i);
            if end <= i + 1 {
                break;
            }
            let raw = &expr[i + 1..end.saturating_sub(1)];
            let text = remove_placeholders(raw);
            let has_alpha = text.chars().any(|c| c.is_alphabetic());
            let prose = has_alpha
                && (text.chars().any(char::is_whitespace)
                    || text
                        .trim_start()
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_uppercase()));
            if prose {
                return Some(raw.to_owned());
            }
            i = end;
            continue;
        }
        i += 1;
    }
    None
}

fn remove_placeholders(raw: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for ch in raw.chars() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}
