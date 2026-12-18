//! `textDocument/semanticTokens/full` results: LSP's delta-encoded integer array decoded to
//! character spans with one of the editor's existing token classes.

use serde_json::Value;

use super::PositionEncoding;

/// Most semantic tokens kept from one answer; a server cannot grow the list without bound.
const MAX_SEMANTIC_TOKENS: usize = 20_000;

/// A colour role of a semantic token, mapped to the existing syntax-highlighter colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SemanticClass {
    Keyword,
    String,
    Number,
    Comment,
    Function,
    Type,
    Operator,
    Variable,
}

impl SemanticClass {
    /// Class of an LSP `tokenTypes` legend entry.
    pub fn from_type(name: &str) -> Self {
        match name {
            "keyword" | "modifier" => Self::Keyword,
            "operator" => Self::Operator,
            "string" | "regexp" | "escapeSequence" | "formatSpecifier" | "character" => {
                Self::String
            }
            "number" => Self::Number,
            "comment" | "documentation" => Self::Comment,
            "function" | "method" | "macro" | "attribute" | "decorator" => Self::Function,
            "type" | "class" | "enum" | "interface" | "struct" | "typeParameter" | "enumMember"
            | "namespace" | "typeAlias" | "event" | "label" => Self::Type,
            _ => Self::Variable,
        }
    }
}

/// One semantic token on a line, in character columns (`to` exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticSpan {
    pub line: usize,
    pub from: usize,
    pub to: usize,
    pub class: SemanticClass,
}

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

/// Decode a `SemanticTokens` result (or a bare data array) against `token_types`, the server's
/// `semanticTokensProvider.legend.tokenTypes` list.
pub fn parse_semantic_tokens(
    result: &Value,
    text: &str,
    encoding: PositionEncoding,
    token_types: &[String],
) -> Vec<SemanticSpan> {
    let data = result
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| result.as_array());
    let Some(data) = data else {
        return Vec::new();
    };
    let starts = line_starts(text);
    let mut out = Vec::with_capacity((data.len() / 5).min(MAX_SEMANTIC_TOKENS));
    let mut line = 0usize;
    let mut start_col = 0u64;
    for tuple in data.as_chunks::<5>().0 {
        if out.len() >= MAX_SEMANTIC_TOKENS {
            break;
        }
        let (Some(delta_line), Some(delta_start), Some(length), Some(token_type)) = (
            tuple[0].as_u64(),
            tuple[1].as_u64(),
            tuple[2].as_u64(),
            tuple[3].as_u64(),
        ) else {
            break;
        };
        if delta_line > 0 {
            line = line.saturating_add(usize::try_from(delta_line).unwrap_or(usize::MAX));
            start_col = delta_start;
        } else {
            start_col = start_col.saturating_add(delta_start);
        }
        let Some(span_line) = line_text(text, &starts, line) else {
            break;
        };
        if length == 0 {
            continue;
        }
        let start_units = u32::try_from(start_col).unwrap_or(u32::MAX);
        let end_units = u32::try_from(start_col.saturating_add(length)).unwrap_or(u32::MAX);
        let start_byte = encoding
            .to_byte(span_line, start_units)
            .min(span_line.len());
        let end_byte = encoding.to_byte(span_line, end_units).min(span_line.len());
        if end_byte <= start_byte {
            continue;
        }
        let from = span_line[..start_byte].chars().count();
        let to = span_line[..end_byte].chars().count();
        let class = token_types
            .get(usize::try_from(token_type).unwrap_or(usize::MAX))
            .map_or(SemanticClass::Variable, |name| {
                SemanticClass::from_type(name)
            });
        out.push(SemanticSpan {
            line,
            from,
            to,
            class,
        });
    }
    out.sort_by_key(|a| (a.line, a.from, a.to));
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn delta_decoding_maps_utf16_columns_to_characters_and_token_classes() {
        let text = "fn a😀() -> i32 {\n    let x = 1;\n}\n";
        let types: Vec<String> = ["function", "keyword", "number", "variable"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let result = json!({"data": [
            0, 0, 2, 1, 0,
            0, 3, 3, 0, 0,
            1, 4, 3, 1, 0,
            0, 4, 1, 3, 0,
            0, 4, 1, 2, 0
        ]});
        let spans = parse_semantic_tokens(&result, text, PositionEncoding::Utf16, &types);
        assert_eq!(
            spans,
            vec![
                SemanticSpan {
                    line: 0,
                    from: 0,
                    to: 2,
                    class: SemanticClass::Keyword
                },
                SemanticSpan {
                    line: 0,
                    from: 3,
                    to: 5,
                    class: SemanticClass::Function
                },
                SemanticSpan {
                    line: 1,
                    from: 4,
                    to: 7,
                    class: SemanticClass::Keyword
                },
                SemanticSpan {
                    line: 1,
                    from: 8,
                    to: 9,
                    class: SemanticClass::Variable
                },
                SemanticSpan {
                    line: 1,
                    from: 12,
                    to: 13,
                    class: SemanticClass::Number
                },
            ]
        );
    }

    #[test]
    fn the_token_list_is_capped() {
        let types = vec!["keyword".to_owned()];
        let count = MAX_SEMANTIC_TOKENS + 100;
        let mut data = Vec::with_capacity(count * 5);
        data.extend_from_slice(&[0u64, 0, 1, 0, 0]);
        for _ in 1..count {
            data.extend_from_slice(&[0u64, 1, 1, 0, 0]);
        }
        let text = "a".repeat(count + 1);
        let spans = parse_semantic_tokens(
            &json!({"data": data}),
            &text,
            PositionEncoding::Utf16,
            &types,
        );
        assert_eq!(spans.len(), MAX_SEMANTIC_TOKENS);
    }

    #[test]
    fn an_extreme_delta_line_does_not_overflow() {
        let types = vec!["keyword".to_owned()];
        let result = json!({"data": [u64::MAX, 0, 1, 0, 0, 0, 0, 1, 0, 0]});
        assert!(parse_semantic_tokens(&result, "x", PositionEncoding::Utf16, &types).is_empty());
    }

    #[test]
    fn empty_or_malformed_results_give_no_tokens() {
        let types = vec!["keyword".to_owned()];
        assert!(
            parse_semantic_tokens(&json!(null), "x", PositionEncoding::Utf16, &types).is_empty()
        );
        assert!(
            parse_semantic_tokens(
                &json!({"data": [1, 2]}),
                "x",
                PositionEncoding::Utf16,
                &types
            )
            .is_empty()
        );
    }
}
