//! A small JSONC editor: append a string to an array at a key path inside a JSON-with-comments
//! document while leaving every other byte (comments, order, indentation, trailing commas) alone.
//!
//! Agent CLIs write and read these settings files themselves, so a rewrite through a data model
//! would drop comments and reorder keys. Only what trust needs is supported.

use serde_json::Value;

/// Why an edit was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditError {
    /// The text is not a JSON object (or is damaged).
    Syntax,
    /// A key on the path holds a value of the wrong type.
    Conflict,
}

fn skip_trivia(b: &[u8], mut i: usize) -> usize {
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) == Some(&b'/') && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b.get(i) == Some(&b'/') && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(b.len());
        } else {
            return i;
        }
    }
}

/// Index just past the string starting at `i` (`b[i] == b'"'`).
fn skip_string(b: &[u8], mut i: usize) -> Option<usize> {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// Index just past the value starting at `i`.
fn skip_value(b: &[u8], i: usize) -> Option<usize> {
    match *b.get(i)? {
        b'"' => skip_string(b, i),
        open @ (b'{' | b'[') => {
            let close = if open == b'{' { b'}' } else { b']' };
            let mut j = i + 1;
            loop {
                j = skip_trivia(b, j);
                let c = *b.get(j)?;
                if c == close {
                    return Some(j + 1);
                }
                if c == b',' {
                    j += 1;
                    continue;
                }
                if open == b'{' {
                    // key, then colon
                    j = skip_string(b, j)?;
                    j = skip_trivia(b, j);
                    if b.get(j) != Some(&b':') {
                        return None;
                    }
                    j = skip_trivia(b, j + 1);
                }
                j = skip_value(b, j)?;
            }
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']') && !b[j].is_ascii_whitespace()
            {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

struct Member {
    key: String,
    key_start: usize,
    value_start: usize,
    value_end: usize,
}

/// Members of the object whose `{` is at `start`, and the index of its `}`.
fn members(text: &str, start: usize) -> Option<(Vec<Member>, usize)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut j = start + 1;
    loop {
        j = skip_trivia(b, j);
        match *b.get(j)? {
            b'}' => return Some((out, j)),
            b',' => j += 1,
            b'"' => {
                let key_start = j;
                let key_end = skip_string(b, j)?;
                let key: String = serde_json::from_str(&text[key_start..key_end]).ok()?;
                j = skip_trivia(b, key_end);
                if b.get(j) != Some(&b':') {
                    return None;
                }
                let value_start = skip_trivia(b, j + 1);
                let value_end = skip_value(b, value_start)?;
                out.push(Member {
                    key,
                    key_start,
                    value_start,
                    value_end,
                });
                j = value_end;
            }
            _ => return None,
        }
    }
}

/// Elements of the array whose `[` is at `start`: (start, end) spans and the index of its `]`.
fn elements(text: &str, start: usize) -> Option<(Vec<(usize, usize)>, usize)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut j = start + 1;
    loop {
        j = skip_trivia(b, j);
        match *b.get(j)? {
            b']' => return Some((out, j)),
            b',' => j += 1,
            _ => {
                let end = skip_value(b, j)?;
                out.push((j, end));
                j = end;
            }
        }
    }
}

fn line_indent(text: &str, at: usize) -> &str {
    let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let line = &text[line_start..];
    let width = line
        .bytes()
        .take_while(|c| *c == b' ' || *c == b'\t')
        .count();
    &line[..width]
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Insert `item` (already JSON text) as a new member/element into the container whose open
/// bracket is at `open`, closing at `close`, with `last_end` the end of its last child.
fn insert_child(
    text: &str,
    open: usize,
    close: usize,
    last_end: Option<usize>,
    first_start: Option<usize>,
    item: &str,
) -> String {
    let multiline = first_start.map_or_else(
        || text[open..close].contains('\n'),
        |first| text[open..first].contains('\n'),
    );
    match (last_end, multiline) {
        (Some(end), true) => {
            let indent = line_indent(text, first_start.unwrap_or(end)).to_owned();
            format!("{},\n{indent}{item}{}", &text[..end], &text[end..])
        }
        (Some(end), false) => format!("{}, {item}{}", &text[..end], &text[end..]),
        (None, _) => {
            let base = line_indent(text, open).to_owned();
            let inner = format!("{base}  ");
            format!(
                "{}\n{inner}{item}\n{base}{}",
                &text[..=open],
                &text[close..]
            )
        }
    }
}

/// Append `value` to the string array at `path`, creating the path when absent.
pub(crate) fn append_to_string_array(
    text: &str,
    path: &[&str],
    value: &str,
) -> Result<String, EditError> {
    let Some((last, parents)) = path.split_last() else {
        return Err(EditError::Syntax);
    };
    let bom = text.strip_prefix('\u{feff}');
    let body = bom.unwrap_or(text);
    let prefix = if bom.is_some() { "\u{feff}" } else { "" };
    if body.trim().is_empty() {
        return Ok(format!("{prefix}{}\n", nested_json(path, value)));
    }
    let b = body.as_bytes();
    let mut open = skip_trivia(b, 0);
    if b.get(open) != Some(&b'{') {
        return Err(EditError::Syntax);
    }
    for key in parents {
        let (found, close) = members(body, open).ok_or(EditError::Syntax)?;
        match found.iter().find(|m| m.key == *key) {
            Some(member) => {
                if b.get(member.value_start) != Some(&b'{') {
                    return Err(EditError::Conflict);
                }
                open = member.value_start;
            }
            None => {
                let rest = &path[path.iter().position(|k| k == key).unwrap_or(0) + 1..];
                let item = format!("{}: {}", json_string(key), nested_json(rest, value));
                let edited = insert_child(
                    body,
                    open,
                    close,
                    found.last().map(|m| m.value_end),
                    found.first().map(|m| m.key_start),
                    &item,
                );
                return Ok(format!("{prefix}{edited}"));
            }
        }
    }
    let (found, close) = members(body, open).ok_or(EditError::Syntax)?;
    let edited = match found.iter().find(|m| m.key == *last) {
        Some(member) => {
            if b.get(member.value_start) != Some(&b'[') {
                return Err(EditError::Conflict);
            }
            let (items, array_close) =
                elements(body, member.value_start).ok_or(EditError::Syntax)?;
            insert_child(
                body,
                member.value_start,
                array_close,
                items.last().map(|e| e.1),
                items.first().map(|e| e.0),
                &json_string(value),
            )
        }
        None => {
            let item = format!("{}: [{}]", json_string(last), json_string(value));
            insert_child(
                body,
                open,
                close,
                found.last().map(|m| m.value_end),
                found.first().map(|m| m.key_start),
                &item,
            )
        }
    };
    Ok(format!("{prefix}{edited}"))
}

/// `{"a": {"b": ["value"]}}` for `path = [a, b]`, with spaces after colons.
fn nested_json(path: &[&str], value: &str) -> String {
    match path.split_first() {
        None => format!("[{}]", json_string(value)),
        Some((key, [])) => {
            format!("{{\"{key}\": [{}]}}", json_string(value))
        }
        Some((key, rest)) => format!("{{\"{key}\": {}}}", nested_json(rest, value)),
    }
}

/// Parse JSONC (comments and trailing commas allowed) into a value.
pub(crate) fn parse(text: &str) -> Option<Value> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let end = skip_string(b, i)?;
                out.push_str(&text[i..end]);
                i = end;
            }
            b'/' if b.get(i + 1) == Some(&b'/') || b.get(i + 1) == Some(&b'*') => {
                i = skip_trivia(b, i);
            }
            b',' => {
                // Trailing comma: next significant byte closes a container.
                let next = skip_trivia(b, i + 1);
                if !matches!(b.get(next), Some(b'}' | b']')) {
                    out.push(',');
                }
                i += 1;
            }
            _ => {
                let ch = text[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    serde_json::from_str(&out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_to_an_existing_multiline_array_and_keeps_comments() {
        let text = "{\n  // user note\n  \"trustedFolders\": [\n    \"/a\"\n  ],\n  \"x\": 1\n}\n";
        let out = append_to_string_array(text, &["trustedFolders"], "/b").unwrap();
        assert_eq!(
            out,
            "{\n  // user note\n  \"trustedFolders\": [\n    \"/a\",\n    \"/b\"\n  ],\n  \"x\": 1\n}\n"
        );
        assert!(parse(&out).is_some());
    }

    #[test]
    fn appends_to_an_inline_array() {
        let out = append_to_string_array("{\"t\": [\"/a\"]}", &["t"], "/b").unwrap();
        assert_eq!(out, "{\"t\": [\"/a\", \"/b\"]}");
    }

    #[test]
    fn fills_an_empty_array_and_creates_missing_members() {
        let out = append_to_string_array("{\"t\": []}", &["t"], "/b").unwrap();
        assert_eq!(parse(&out).unwrap()["t"][0], "/b");
        let out = append_to_string_array("{\n  \"x\": 1\n}\n", &["t"], "/b").unwrap();
        assert_eq!(out, "{\n  \"x\": 1,\n  \"t\": [\"/b\"]\n}\n");
        let out = append_to_string_array("{}", &["permissions", "trustDirectories"], "/b").unwrap();
        assert_eq!(
            parse(&out).unwrap()["permissions"]["trustDirectories"][0],
            "/b"
        );
        let out = append_to_string_array("", &["permissions", "trustDirectories"], "/b").unwrap();
        assert_eq!(
            parse(&out).unwrap()["permissions"]["trustDirectories"][0],
            "/b"
        );
    }

    #[test]
    fn descends_into_existing_objects() {
        let text = "{\n  \"permissions\": {\n    \"allow\": [],\n    \"trustDirectories\": [\"/a\"]\n  }\n}";
        let out = append_to_string_array(text, &["permissions", "trustDirectories"], "/b").unwrap();
        let value = parse(&out).unwrap();
        assert_eq!(value["permissions"]["trustDirectories"][1], "/b");
        assert!(out.contains("\"allow\": []"));
        // A missing array under an existing object is added in place.
        let out = append_to_string_array(
            "{\"permissions\": {\"allow\": []}}",
            &["permissions", "trustDirectories"],
            "/b",
        )
        .unwrap();
        assert_eq!(
            parse(&out).unwrap()["permissions"]["trustDirectories"][0],
            "/b"
        );
    }

    #[test]
    fn wrong_types_and_damage_are_refused() {
        assert_eq!(
            append_to_string_array("{\"t\": 3}", &["t"], "/b"),
            Err(EditError::Conflict)
        );
        assert_eq!(
            append_to_string_array("{\"p\": []}", &["p", "t"], "/b"),
            Err(EditError::Conflict)
        );
        assert_eq!(
            append_to_string_array("[1]", &["t"], "/b"),
            Err(EditError::Syntax)
        );
        assert_eq!(
            append_to_string_array("{\"t\": [", &["t"], "/b"),
            Err(EditError::Syntax)
        );
    }

    #[test]
    fn strings_with_comment_markers_and_a_bom_survive() {
        let text = "\u{feff}{\"url\": \"http://x//y\", \"t\": [\"/a\"], /* c */ }";
        let out = append_to_string_array(text, &["t"], "/b").unwrap();
        assert!(out.starts_with('\u{feff}'));
        let value = parse(&out).unwrap();
        assert_eq!(value["url"], "http://x//y");
        assert_eq!(value["t"][1], "/b");
    }

    #[test]
    fn parse_accepts_comments_and_trailing_commas() {
        let value = parse("{\n // c\n \"a\": [1, 2,], /* x */\n \"b\": \"//\",\n}").unwrap();
        assert_eq!(value["a"][1], 2);
        assert_eq!(value["b"], "//");
        assert!(parse("{\"a\": ").is_none());
    }
}
