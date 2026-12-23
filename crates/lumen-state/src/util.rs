//! Small pure helpers shared by the state modules.

use std::path::{Path, PathBuf};

use unicode_segmentation::UnicodeSegmentation;

/// A workspace-relative path as the app names files: `/` separated on every platform, so it
/// matches tree rows, tabs and links. A `\\` is left alone elsewhere, where it is a name character.
pub(crate) fn relative_text(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

/// A saved workspace path in today's spelling: earlier Windows builds stored `\\?\C:\…`, which no
/// longer equals the canonical path of the same folder.
pub(crate) fn plain_path_text(text: String) -> String {
    let plain = lumen_common::paths::simplified(Path::new(&text));
    if plain.as_os_str().len() == text.len() {
        text
    } else {
        plain.to_string_lossy().into_owned()
    }
}

/// The path of a `file:` URL as the file system takes it: Windows writes `file:///C:/dir`, whose
/// path part has a slash before the drive.
pub(crate) fn local_url_path(path: &str) -> &str {
    match path.as_bytes() {
        [b'/', drive, b':', ..] if cfg!(windows) && drive.is_ascii_alphabetic() => &path[1..],
        _ => path,
    }
}

pub(super) fn keyword_arg<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    if text == keyword {
        return Some("");
    }
    let rest = text.strip_prefix(keyword)?;
    let mut chars = rest.chars();
    match chars.next() {
        Some(ch) if ch.is_whitespace() => Some(rest[ch.len_utf8()..].trim_start()),
        _ => None,
    }
}

pub(super) fn clamp_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// Split a command argument string into tokens (shell-like, no expansion).
///
/// - Tokens are separated by unquoted whitespace.
/// - `'…'` is literal; `"…"` groups text and still honours backslash escapes.
/// - A backslash outside single quotes escapes the next character only when that
///   character is whitespace, a quote or another backslash (`my\ file`, `\"`, `\\`).
///   Before any other character it is kept, so paths such as `C:\work` survive.
/// - A quoted empty string (`""`) is a real, empty token, so `--comment ""` can clear a value.
/// - An unterminated quote runs to the end of the input; a trailing lone backslash is kept.
pub(super) fn split_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut has_token = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && quote != Some('\'') {
            match chars.peek().copied() {
                Some(next) if next.is_whitespace() || matches!(next, '"' | '\'' | '\\') => {
                    current.push(next);
                    chars.next();
                }
                _ => current.push(ch),
            }
            has_token = true;
            continue;
        }
        match quote {
            Some(active) if ch == active => quote = None,
            Some(_) => {
                current.push(ch);
                has_token = true;
            }
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                has_token = true;
            }
            None if ch.is_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            None => {
                current.push(ch);
                has_token = true;
            }
        }
    }
    if has_token {
        tokens.push(current);
    }
    tokens
}

pub(super) fn pop_grapheme(text: &mut String) {
    if let Some((index, _)) = text.grapheme_indices(true).next_back() {
        text.truncate(index);
    }
}

pub(super) fn shorten(text: &str, max: usize) -> String {
    lumen_core::textutil::ellipsize(text, max)
}

pub(super) fn truncate_output(text: &str, max_chars: usize) -> String {
    lumen_core::textutil::truncate_with(text, max_chars, "\n… [truncated]")
}

/// The user's home directory: `HOME`, or `USERPROFILE` on Windows.
pub(super) fn home_dir() -> Option<PathBuf> {
    std::env::var_os(lumen_core::env::HOME)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var_os(lumen_core::env::USERPROFILE).filter(|value| !value.is_empty())
        })
        .map(PathBuf::from)
}

/// `path` with a leading `home` replaced by `~`. Matches whole path components, so
/// `/Users/ann2` is not shown as `~2` for the home `/Users/ann`.
pub(super) fn tilde_display(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home
        && !home.as_os_str().is_empty()
        && let Ok(rest) = path.strip_prefix(home)
    {
        return if rest.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", rest.to_string_lossy().replace('\\', "/"))
        };
    }
    path.to_string_lossy().into_owned()
}

pub(super) fn expand_tilde(input: &str) -> PathBuf {
    let home = home_dir();
    if input == "~" {
        return home.unwrap_or_else(|| PathBuf::from("."));
    }
    if let Some(rest) = input
        .strip_prefix("~/")
        .or_else(|| cfg!(windows).then(|| input.strip_prefix("~\\")).flatten())
        && let Some(home) = home
    {
        return home.join(rest);
    }
    PathBuf::from(input)
}
