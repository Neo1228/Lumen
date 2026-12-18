//! Server results reduced to what the editor shows: hover text, definition targets, completion
//! items (with snippet expansion) and the edits of a rename.

use std::ops::Range;
use std::path::PathBuf;

use serde_json::Value;

use crate::editor_tools::uri_to_path;

/// Longest hover text kept, in bytes.
const MAX_HOVER_TEXT_BYTES: usize = 4000;
/// Most completion items parsed from one response.
const MAX_COMPLETION_ITEMS: usize = 500;

/// A `TextEdit` with positions as the server sent them (its own encoding).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub start: (u32, u32),
    pub end: (u32, u32),
    pub new_text: String,
}

pub(super) fn position(value: Option<&Value>) -> Option<(u32, u32)> {
    let value = value?;
    let line = u32::try_from(value.get("line")?.as_u64()?).ok()?;
    let character = u32::try_from(value.get("character")?.as_u64()?).ok()?;
    Some((line, character))
}

/// Parse one `TextEdit` (or an `InsertReplaceEdit`, taking its insert range).
pub fn parse_text_edit(value: &Value) -> Option<TextEdit> {
    let range = value.get("range").or_else(|| value.get("insert"))?;
    Some(TextEdit {
        start: position(range.get("start"))?,
        end: position(range.get("end"))?,
        new_text: value.get("newText")?.as_str()?.to_owned(),
    })
}

/// Hover contents as plain text: `MarkedString`, `MarkupContent` or an array of them. Code fences
/// lose their marker lines; the result is trimmed and capped.
pub fn parse_hover(result: &Value) -> Option<String> {
    fn flatten(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(text) => out.push(text.clone()),
            Value::Array(items) => items.iter().for_each(|item| flatten(item, out)),
            Value::Object(map) => {
                if let Some(text) = map.get("value").and_then(Value::as_str) {
                    out.push(text.to_owned());
                }
            }
            _ => {}
        }
    }
    let mut parts = Vec::new();
    flatten(result.get("contents")?, &mut parts);
    let joined = parts.join("\n\n");
    let mut lines: Vec<&str> = Vec::new();
    for line in joined.lines() {
        if line.trim_start().starts_with("```") {
            continue;
        }
        lines.push(line);
    }
    let text = lines.join("\n").trim().to_owned();
    (!text.is_empty()).then(|| {
        if text.len() > MAX_HOVER_TEXT_BYTES {
            let mut cut = MAX_HOVER_TEXT_BYTES;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            format!("{}…", &text[..cut])
        } else {
            text
        }
    })
}

/// A place a definition points to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub line: u32,
    pub character: u32,
}

/// `Location`, `Location[]`, `LocationLink[]` or null.
pub fn parse_targets(result: &Value) -> Vec<Target> {
    let items: Vec<&Value> = match result {
        Value::Array(list) => list.iter().collect(),
        Value::Object(_) => vec![result],
        _ => Vec::new(),
    };
    items
        .into_iter()
        .filter_map(|item| {
            let uri = item
                .get("targetUri")
                .or_else(|| item.get("uri"))?
                .as_str()?;
            let range = item
                .get("targetSelectionRange")
                .or_else(|| item.get("range"))
                .or_else(|| item.get("targetRange"))?;
            let (line, character) = position(range.get("start"))?;
            Some(Target {
                path: uri_to_path(uri)?,
                line,
                character,
            })
        })
        .collect()
}

/// One completion candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    pub detail: String,
    /// LSP `CompletionItemKind` number (0 unknown).
    pub kind: u8,
    /// Text to insert (snippets already expanded) when there is no `edit`.
    pub insert: String,
    /// Where the caret goes inside `insert` / the edit text, when a snippet said so.
    pub caret: Option<usize>,
    /// End of the first tab stop's default text (select `caret..caret_end` after inserting).
    pub caret_end: Option<usize>,
    pub filter: String,
    pub sort: String,
    pub edit: Option<TextEdit>,
    pub extra_edits: Vec<TextEdit>,
    pub documentation: Option<String>,
    /// The raw item, sent back for `completionItem/resolve`.
    pub raw: Value,
}

/// `CompletionItem[]` or `CompletionList`; the bool says the list is incomplete.
pub fn parse_completion(result: &Value) -> (Vec<CompletionItem>, bool) {
    let (items, incomplete) = match result {
        Value::Array(list) => (list.as_slice(), false),
        Value::Object(map) => (
            map.get("items")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice),
            map.get("isIncomplete")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
        _ => (&[][..], false),
    };
    (
        items
            .iter()
            .take(MAX_COMPLETION_ITEMS)
            .filter_map(parse_completion_item)
            .collect(),
        incomplete,
    )
}

pub fn parse_completion_item(item: &Value) -> Option<CompletionItem> {
    let label = item.get("label")?.as_str()?.to_owned();
    let snippet = item.get("insertTextFormat").and_then(Value::as_u64) == Some(2);
    let raw_insert = item
        .get("insertText")
        .and_then(Value::as_str)
        .map_or_else(|| label.clone(), str::to_owned);
    let edit = item.get("textEdit").and_then(parse_text_edit);
    let (edit, stop) = match edit {
        Some(mut edit) if snippet => {
            let (text, stop) = expand_snippet_selecting(&edit.new_text);
            edit.new_text = text;
            (Some(edit), stop)
        }
        other => (other, None),
    };
    let (insert, stop) = if edit.is_some() {
        (String::new(), stop)
    } else if snippet {
        expand_snippet_selecting(&raw_insert)
    } else {
        (raw_insert, None)
    };
    let caret = stop.as_ref().map(|range| range.start);
    let caret_end = stop.map(|range| range.end);
    Some(CompletionItem {
        detail: item
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        kind: item
            .get("kind")
            .and_then(Value::as_u64)
            .and_then(|k| u8::try_from(k).ok())
            .unwrap_or(0),
        filter: item
            .get("filterText")
            .and_then(Value::as_str)
            .unwrap_or(&label)
            .to_owned(),
        sort: item
            .get("sortText")
            .and_then(Value::as_str)
            .unwrap_or(&label)
            .to_owned(),
        extra_edits: item
            .get("additionalTextEdits")
            .and_then(Value::as_array)
            .map(|edits| edits.iter().filter_map(parse_text_edit).collect())
            .unwrap_or_default(),
        documentation: item.get("documentation").and_then(doc_text),
        label,
        insert,
        caret,
        caret_end,
        edit,
        raw: item.clone(),
    })
}

fn doc_text(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => text.as_str(),
        Value::Object(map) => map.get("value")?.as_str()?,
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Expand LSP snippet syntax to plain text: `$1`, `${1:default}`, `${1|a,b|}` (first choice),
/// `$0`, `$TM_*` variables (empty) and `\$` escapes. Returns the text and the byte offset of the
/// first tab stop (`$0` if there is no other), where the caret goes.
pub fn expand_snippet(snippet: &str) -> (String, Option<usize>) {
    let (text, stop) = expand_snippet_selecting(snippet);
    (text, stop.map(|range| range.start))
}

/// [`expand_snippet`] with the whole first tab stop: its default text is the range to select so
/// typing replaces it. A stop without default text is an empty range.
pub fn expand_snippet_selecting(snippet: &str) -> (String, Option<Range<usize>>) {
    let mut out = String::new();
    let mut first_stop: Option<(u32, Range<usize>)> = None;
    let mut zero: Option<usize> = None;
    let chars: Vec<char> = snippet.chars().collect();
    let mut i = 0;
    let note = |index: u32,
                range: Range<usize>,
                first_stop: &mut Option<(u32, Range<usize>)>,
                zero: &mut Option<usize>| {
        if index == 0 {
            zero.get_or_insert(range.start);
        } else if first_stop.as_ref().is_none_or(|(best, _)| index < *best) {
            *first_stop = Some((index, range));
        }
    };
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() && matches!(chars[i + 1], '$' | '}' | '\\') => {
                out.push(chars[i + 1]);
                i += 2;
            }
            '$' if i + 1 < chars.len() && chars[i + 1].is_ascii_digit() => {
                let mut j = i + 1;
                let mut n = 0u32;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    n = n
                        .saturating_mul(10)
                        .saturating_add(chars[j] as u32 - '0' as u32);
                    j += 1;
                }
                note(n, out.len()..out.len(), &mut first_stop, &mut zero);
                i = j;
            }
            '$' if i + 1 < chars.len() && chars[i + 1] == '{' => {
                let Some(close) = matching_brace(&chars, i + 1) else {
                    out.push('$');
                    i += 1;
                    continue;
                };
                let body: String = chars[i + 2..close].iter().collect();
                let (head, rest) = body
                    .split_once([':', '|'])
                    .map_or((body.as_str(), None), |(h, r)| (h, Some(r)));
                let separator = body.chars().nth(head.chars().count());
                if let Ok(n) = head.parse::<u32>() {
                    let start = out.len();
                    if let Some(rest) = rest {
                        if separator == Some('|') {
                            let choices = rest.trim_end_matches('|');
                            out.push_str(choices.split(',').next().unwrap_or_default());
                        } else {
                            out.push_str(&expand_snippet(rest).0);
                        }
                    }
                    note(n, start..out.len(), &mut first_stop, &mut zero);
                } else if let Some(rest) = rest.filter(|_| separator == Some(':')) {
                    // A variable with a default: use the default.
                    out.push_str(&expand_snippet(rest).0);
                }
                i = close + 1;
            }
            '$' => {
                // `$NAME`: a variable, empty.
                let mut j = i + 1;
                while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
                    j += 1;
                }
                if j == i + 1 {
                    out.push('$');
                }
                i = j.max(i + 1);
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    (
        out,
        first_stop.map(|(_, range)| range).or(zero.map(|at| at..at)),
    )
}

fn matching_brace(chars: &[char], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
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

/// Apply `edits` (positions in `encoding`, relative to `text`) and return the new text. Edits may
/// come in any order but must not overlap; positions are clamped to the document like servers
/// expect.
pub fn apply_edits(
    text: &str,
    edits: &[TextEdit],
    encoding: super::PositionEncoding,
) -> Result<String, String> {
    let mut spans: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|edit| {
            (
                super::position_to_offset(text, edit.start.0, edit.start.1, encoding),
                super::position_to_offset(text, edit.end.0, edit.end.1, encoding),
                edit.new_text.as_str(),
            )
        })
        .collect();
    spans.sort_by_key(|(start, end, _)| (*start, *end));
    let mut out = String::with_capacity(text.len());
    let mut copied = 0usize;
    for (start, end, replacement) in spans {
        if start < copied || end < start {
            return Err("edits overlap".into());
        }
        out.push_str(&text[copied..start]);
        out.push_str(replacement);
        copied = end;
    }
    out.push_str(&text[copied..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn hover_flattens_every_content_shape() {
        assert_eq!(
            parse_hover(&json!({"contents": "plain"})).as_deref(),
            Some("plain")
        );
        assert_eq!(
            parse_hover(
                &json!({"contents": {"kind": "markdown", "value": "```rust\nfn x()\n```\ndocs"}})
            )
            .as_deref(),
            Some("fn x()\ndocs")
        );
        assert_eq!(
            parse_hover(&json!({"contents": [{"language": "rust", "value": "a"}, "b"]})).as_deref(),
            Some("a\n\nb")
        );
        assert_eq!(parse_hover(&json!({"contents": ""})), None);
        assert_eq!(parse_hover(&Value::Null), None);
    }

    #[test]
    fn targets_accept_locations_links_and_lists() {
        let loc = json!({"uri": "file:///w/a.rs", "range": {"start": {"line": 3, "character": 4}, "end": {"line": 3, "character": 9}}});
        assert_eq!(
            parse_targets(&loc),
            vec![Target {
                path: "/w/a.rs".into(),
                line: 3,
                character: 4
            }]
        );
        let link = json!([{"targetUri": "file:///w/b%20c.rs", "targetRange": {"start": {"line": 0, "character": 0}, "end": {"line": 9, "character": 0}},
                          "targetSelectionRange": {"start": {"line": 5, "character": 2}, "end": {"line": 5, "character": 3}}}]);
        assert_eq!(
            parse_targets(&link),
            vec![Target {
                path: "/w/b c.rs".into(),
                line: 5,
                character: 2
            }]
        );
        assert!(parse_targets(&Value::Null).is_empty());
    }

    #[test]
    fn snippets_expand_to_text_and_point_at_the_first_stop() {
        assert_eq!(expand_snippet("foo($1, $2)$0"), ("foo(, )".into(), Some(4)));
        assert_eq!(
            expand_snippet("for ${1:item} in ${2:items} {\n\t$0\n}"),
            ("for item in items {\n\t\n}".into(), Some(4))
        );
        assert_eq!(
            expand_snippet("${1|alpha,beta|} x"),
            ("alpha x".into(), Some(0))
        );
        assert_eq!(
            expand_snippet(r"cost \$5 ${TM_FILENAME:file}"),
            ("cost $5 file".into(), None)
        );
        assert_eq!(
            expand_snippet("a$0b"),
            ("ab".into(), Some(1)),
            "$0 alone is the end stop"
        );
        assert_eq!(expand_snippet("${1:a${2:b}}"), ("ab".into(), Some(0)));
        assert_eq!(
            expand_snippet("unclosed ${1:x").0,
            "unclosed ${1:x",
            "an unclosed placeholder stays text"
        );
    }

    #[test]
    fn the_first_tab_stop_selects_its_default_text() {
        assert_eq!(
            expand_snippet_selecting("for ${1:item} in ${2:items} {}"),
            ("for item in items {}".into(), Some(4..8))
        );
        assert_eq!(
            expand_snippet_selecting("f($1)$0"),
            ("f()".into(), Some(2..2))
        );
        assert_eq!(expand_snippet_selecting("plain"), ("plain".into(), None));
        let (items, _) = parse_completion(&json!([
            {"label": "for", "insertText": "for ${1:x} in", "insertTextFormat": 2}
        ]));
        assert_eq!((items[0].caret, items[0].caret_end), (Some(4), Some(5)));
    }

    #[test]
    fn completion_items_keep_edits_filters_and_docs() {
        let (items, incomplete) = parse_completion(&json!({
            "isIncomplete": true,
            "items": [
                {"label": "push", "kind": 2, "detail": "fn(&mut self)", "insertText": "push($0)", "insertTextFormat": 2, "sortText": "1"},
                {"label": "len", "textEdit": {"range": {"start": {"line": 0, "character": 2}, "end": {"line": 0, "character": 4}}, "newText": "len"},
                 "additionalTextEdits": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}, "newText": "use x;\n"}],
                 "documentation": {"kind": "markdown", "value": " Length. "}},
                {"nolabel": true}
            ]
        }));
        assert!(incomplete);
        assert_eq!(items.len(), 2);
        assert_eq!(
            (items[0].insert.as_str(), items[0].caret, items[0].kind),
            ("push()", Some(5), 2)
        );
        assert_eq!(
            items[1].edit.as_ref().map(|e| (e.start, e.end)),
            Some(((0, 2), (0, 4)))
        );
        assert_eq!(items[1].extra_edits.len(), 1);
        assert_eq!(items[1].documentation.as_deref(), Some("Length."));
        assert_eq!(parse_completion(&json!([{"label": "x"}])).0.len(), 1);
        assert!(parse_completion(&Value::Null).0.is_empty());
    }

    #[test]
    fn edits_apply_in_any_order_in_the_servers_encoding_and_overlaps_are_refused() {
        use super::super::PositionEncoding::{Utf8, Utf16};
        let text = "a😀b\nsecond\n";
        let edit = |l1, c1, l2, c2, t: &str| TextEdit {
            start: (l1, c1),
            end: (l2, c2),
            new_text: t.into(),
        };
        let edits = [edit(1, 0, 1, 6, "two"), edit(0, 0, 0, 1, "X")];
        assert_eq!(
            apply_edits(text, &edits, Utf16).as_deref(),
            Ok("X😀b\ntwo\n")
        );
        let bytes = [edit(0, 5, 0, 6, "B")];
        assert_eq!(
            apply_edits(text, &bytes, Utf8).as_deref(),
            Ok("a😀B\nsecond\n")
        );
        assert!(apply_edits(text, &[edit(0, 0, 0, 3, "x"), edit(0, 1, 0, 2, "y")], Utf16).is_err());
        assert_eq!(
            apply_edits("", &[edit(5, 5, 5, 5, "new")], Utf16).as_deref(),
            Ok("new"),
            "clamped"
        );
    }
}
