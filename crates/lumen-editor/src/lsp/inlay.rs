//! `textDocument/inlayHint` results reduced to character columns of the open text.

use serde_json::Value;

use super::PositionEncoding;

/// Most hints kept from one answer; a server cannot grow the list without bound.
const MAX_INLAY_HINTS: usize = 2_000;

/// One inlay hint anchored after `col` characters of `line` (0-based).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlayHintSpan {
    pub line: usize,
    pub col: usize,
    pub label: String,
    pub padding_left: bool,
    pub padding_right: bool,
}

/// Line start byte offsets of `text` (an empty text has one line).
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (at, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(at + 1);
        }
    }
    starts
}

fn line_text<'a>(text: &'a str, starts: &[usize], line: usize) -> Option<&'a str> {
    let start = *starts.get(line)?;
    let end = starts
        .get(line + 1)
        .map_or(text.len(), |next| next.saturating_sub(1));
    let end = end.min(text.len());
    (start <= end).then(|| {
        let line = &text[start..end];
        line.strip_suffix('\r').unwrap_or(line)
    })
}

/// Parse an `InlayHint[]` result. Labels made of parts are joined; positions count characters in
/// `text` under the server's encoding. Hints are sorted by (line, column).
pub fn parse_inlay_hints(
    result: &Value,
    text: &str,
    encoding: PositionEncoding,
) -> Vec<InlayHintSpan> {
    let Some(items) = result.as_array() else {
        return Vec::new();
    };
    let starts = line_starts(text);
    let mut out = Vec::with_capacity(items.len().min(MAX_INLAY_HINTS));
    for item in items {
        if out.len() >= MAX_INLAY_HINTS {
            break;
        }
        let Some(position) = item.get("position") else {
            continue;
        };
        let line = position
            .get("line")
            .and_then(Value::as_u64)
            .and_then(|line| usize::try_from(line).ok());
        let character = position
            .get("character")
            .and_then(Value::as_u64)
            .and_then(|character| u32::try_from(character).ok());
        let (Some(line), Some(character)) = (line, character) else {
            continue;
        };
        let Some(label) = item.get("label") else {
            continue;
        };
        let label = match label {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part.get("value").and_then(Value::as_str))
                .collect::<String>(),
            _ => continue,
        };
        let label = label
            .trim_end_matches(['\r', '\n'])
            .replace(['\r', '\n'], " ");
        if label.is_empty() {
            continue;
        }
        let Some(line_text) = line_text(text, &starts, line) else {
            continue;
        };
        let byte = encoding.to_byte(line_text, character).min(line_text.len());
        let col = line_text[..byte].chars().count();
        out.push(InlayHintSpan {
            line,
            col,
            label,
            padding_left: item
                .get("paddingLeft")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            padding_right: item
                .get("paddingRight")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        });
    }
    out.sort_by(|a, b| (a.line, a.col, &a.label).cmp(&(b.line, b.col, &b.label)));
    out.dedup_by(|a, b| a.line == b.line && a.col == b.col && a.label == b.label);
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_hint_list_is_capped() {
        let items: Vec<_> = (0..MAX_INLAY_HINTS + 50)
            .map(|col| json!({"position": {"line": 0, "character": col}, "label": "x"}))
            .collect();
        let text = "a".repeat(MAX_INLAY_HINTS + 50);
        let hints = parse_inlay_hints(&json!(items), &text, PositionEncoding::Utf16);
        assert_eq!(hints.len(), MAX_INLAY_HINTS);
    }

    #[test]
    fn hints_use_character_columns_and_join_label_parts() {
        let text = "a😀 let x = 1\nsecond\n";
        let hints = parse_inlay_hints(
            &json!([
                {"position": {"line": 0, "character": 6}, "label": ": i32", "paddingLeft": true},
                {"position": {"line": 1, "character": 3}, "label": [{"value": "->"}, {"value": " ()"}]},
                {"position": {"line": 9, "character": 0}, "label": "ignored"}
            ]),
            text,
            PositionEncoding::Utf16,
        );
        assert_eq!(hints.len(), 2);
        assert_eq!(hints[0].line, 0);
        assert_eq!(hints[0].col, 5, "the emoji is one column");
        assert_eq!(hints[0].label, ": i32");
        assert!(hints[0].padding_left && !hints[0].padding_right);
        assert_eq!((hints[1].line, hints[1].col), (1, 3));
        assert_eq!(hints[1].label, "-> ()");
    }
}
