//! The line tokenizer that colors code.

use super::*;
use crate::view::theme::{
    accent, code_cmt, code_control, code_fn, code_kw, code_num, code_str, code_text, green, red,
    yellow,
};

/// Highlight a line that starts inside `carry` (a comment or string opened on an earlier line).
pub(in crate::view) fn highlight_with_carry(
    line: &str,
    lang: &str,
    carry: Carry,
) -> Vec<(String, Color)> {
    // Source lines, diffs and fenced blocks all draw through here: hidden characters are shown.
    let line = &*lumen_core::visible::reveal(line);
    let Some((closer, comment)) = carry.closer() else {
        return highlight_code_line(line, lang);
    };
    let color = if comment { code_cmt() } else { code_str() };
    let Some(end) = line.find(closer).map(|at| at + closer.len()) else {
        return vec![(line.to_owned(), color)];
    };
    let mut out = vec![(line[..end].to_owned(), color)];
    out.extend(highlight_code_line(&line[end..], lang));
    out
}

pub(super) fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

/// Length of a Rust char literal (`'a'`, `'\n'`, `'\u{1F600}'`) at `chars[start] == '\''`.
/// `None` for a lifetime (`'a`) or an apostrophe: the quote stays punctuation.
pub(super) fn rust_char_literal_len(chars: &[char], start: usize) -> Option<usize> {
    let next = *chars.get(start + 1)?;
    if next == '\\' {
        let mut j = start + 2;
        if j >= chars.len() {
            return None;
        }
        // An escape is either `\x`/`\n`/`\0` (one closing quote) or `\u{...}`.
        if chars[j] == 'u' && chars.get(j + 1) == Some(&'{') {
            j += 2;
            while j < chars.len() && chars[j] != '}' {
                j += 1;
            }
            j += 1;
        } else {
            j += 1;
        }
        if chars.get(j) == Some(&'\'') {
            return Some(j + 1 - start);
        }
        return None;
    }
    if next == '\'' || next == '\n' {
        return None;
    }
    if chars.get(start + 2) == Some(&'\'') {
        return Some(3);
    }
    None
}

pub(super) fn push_str(out: &mut Vec<(String, Color)>, text: &[char], color: Color) {
    if !text.is_empty() {
        out.push((text.iter().collect(), color));
    }
}

/// Syntax-highlight one line of `lang`. Every character of `line` is emitted exactly once in
/// order; `diff` lines are tinted whole by marker.
pub(in crate::view) fn highlight_code_line(line: &str, lang: &str) -> Vec<(String, Color)> {
    let lang_owned = syntax_lang(lang);
    let lang = lang_owned.as_str();
    if lang == "diff" {
        let trimmed = line.trim_start();
        let color = if trimmed.starts_with("+++") || trimmed.starts_with("---") {
            code_cmt()
        } else if trimmed.starts_with('+') {
            green()
        } else if trimmed.starts_with('-') {
            red()
        } else if trimmed.starts_with("@@")
            || trimmed.starts_with("diff ")
            || trimmed.starts_with("index ")
        // i18n-ignore
        {
            accent()
        } else if trimmed.starts_with('\\') {
            yellow()
        } else {
            code_text()
        };
        return vec![(line.to_owned(), color)];
    }
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    if len == 0 {
        return Vec::new();
    }
    if lang == "plaintext" {
        return vec![(line.to_owned(), code_text())];
    }
    let mut out: Vec<(String, Color)> = Vec::new();
    let mut i = 0usize;
    while i < len {
        let ch = chars[i];
        // ---- comments ----
        if uses_slash_comment(lang) && ch == '/' && chars.get(i + 1) == Some(&'/') {
            push_str(&mut out, &chars[i..], code_cmt());
            break;
        }
        if uses_slash_block(lang) && ch == '/' && chars.get(i + 1) == Some(&'*') {
            let start = i;
            i += 2;
            while i < len {
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    i += 2;
                    break;
                }
                i += 1;
            }
            push_str(&mut out, &chars[start..i], code_cmt());
            continue;
        }
        if (lang == "html" || lang == "xml" || lang == "markdown")
            && ch == '<'
            && chars.get(i + 1) == Some(&'!')
            && chars.get(i + 2) == Some(&'-')
            && chars.get(i + 3) == Some(&'-')
        {
            let start = i;
            i += 4;
            while i < len {
                if chars[i] == '-'
                    && chars.get(i + 1) == Some(&'-')
                    && chars.get(i + 2) == Some(&'>')
                {
                    i += 3;
                    break;
                }
                i += 1;
            }
            push_str(&mut out, &chars[start..i], code_cmt());
            continue;
        }
        if uses_dash_comment(lang) && ch == '-' && chars.get(i + 1) == Some(&'-') {
            push_str(&mut out, &chars[i..], code_cmt());
            break;
        }
        if (uses_hash_comment(lang) || lang == "lisp" || lang == "clojure")
            && ch == '#'
            && lang != "ini"
        {
            push_str(&mut out, &chars[i..], code_cmt());
            break;
        }
        if (lang == "ini" || lang == "lisp" || lang == "clojure") && ch == ';' {
            push_str(&mut out, &chars[i..], code_cmt());
            break;
        }
        // ---- markdown headings ----
        if lang == "markdown" && i == 0 && ch == '#' {
            let mut j = 0;
            while j < len && chars[j] == '#' {
                j += 1;
            }
            push_str(&mut out, &chars[..j], code_kw());
            i = j;
            continue;
        }
        // ---- HTML/XML tags ----
        if (lang == "html" || lang == "xml") && ch == '<' {
            let start = i;
            let mut j = i + 1;
            if chars.get(j) == Some(&'/') {
                j += 1;
            }
            while j < len && (chars[j].is_alphanumeric() || matches!(chars[j], '-' | ':' | '_')) {
                j += 1;
            }
            if j > start + 1 || chars.get(start + 1) == Some(&'/') {
                push_str(&mut out, &chars[start..j], code_kw());
                i = j;
                continue;
            }
        }
        // ---- Rust char literal vs lifetime ----
        if lang == "rust" && ch == '\'' {
            if let Some(width) = rust_char_literal_len(&chars, i) {
                push_str(&mut out, &chars[i..i + width], code_str());
                i += width;
            } else {
                push_str(&mut out, &chars[i..i + 1], code_text());
                i += 1;
            }
            continue;
        }
        // ---- strings ----
        let is_quote = ch == '"'
            || (ch == '\'' && allows_single_quote(lang))
            || (ch == '`' && allows_backtick(lang));
        if is_quote {
            // Python triple-quoted strings run to the closing triple or the end of the line.
            let triple = matches!(lang, "python")
                && matches!(ch, '"' | '\'')
                && chars.get(i + 1) == Some(&ch)
                && chars.get(i + 2) == Some(&ch);
            let start = i;
            if triple {
                i += 3;
                while i < len {
                    if chars[i] == ch
                        && chars.get(i + 1) == Some(&ch)
                        && chars.get(i + 2) == Some(&ch)
                    {
                        i += 3;
                        break;
                    }
                    i += 1;
                }
            } else {
                let escapes = !(lang == "shell" && ch == '\'') && !(lang == "go" && ch == '`');
                i += 1;
                while i < len {
                    if escapes && chars[i] == '\\' {
                        i += 2;
                        continue;
                    }
                    if chars[i] == ch {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            push_str(&mut out, &chars[start..i.min(len)], code_str());
            continue;
        }
        if lang == "markdown" && ch == '`' {
            let start = i;
            i += 1;
            while i < len && chars[i] != '`' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            push_str(&mut out, &chars[start..i], code_str());
            continue;
        }
        // ---- numbers ----
        if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric()
                    || matches!(chars[i], '.' | '_')
                    || (matches!(chars[i], '+' | '-') && matches!(chars[i - 1], 'e' | 'E')))
            {
                i += 1;
            }
            push_str(&mut out, &chars[start..i], code_num());
            continue;
        }
        // ---- identifiers ----
        if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let start = i;
            i += 1;
            while i < len && is_word_char(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let mut next = i;
            while next < len && chars[next].is_whitespace() {
                next += 1;
            }
            let color = if is_keyword_for(lang, &word) {
                if is_control_keyword(lang, &word) {
                    code_control()
                } else {
                    code_kw()
                }
            } else if chars.get(next) == Some(&'(')
                || (lang == "rust" && chars.get(next) == Some(&'!'))
            {
                code_fn()
            } else {
                identifier_color(lang, &word)
            };
            out.push((word, color));
            continue;
        }
        // ---- other punctuation runs ----
        let start = i;
        i += 1;
        while i < len {
            let c = chars[i];
            if c == '"'
                || c == '\''
                || c == '`'
                || c == '#'
                || c == ';'
                || c == '/'
                || c == '-'
                || c.is_alphanumeric()
                || c == '_'
            {
                break;
            }
            i += 1;
        }
        push_str(&mut out, &chars[start..i], code_text());
    }
    out
}
