//! `textDocument/signatureHelp` reduced to one signature with its active parameter marked.

use std::ops::Range;

use serde_json::Value;

use super::markdown::{self, Block};

/// The signature to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureHelp {
    pub label: String,
    /// Byte range of the active parameter inside `label`.
    pub active: Option<Range<usize>>,
    pub documentation: Vec<Block>,
    /// Documentation of the active parameter.
    pub parameter_documentation: Vec<Block>,
    /// Which overload (0-based) and how many there are.
    pub index: usize,
    pub count: usize,
}

/// Byte offset in `label` of UTF-16 unit `unit`.
fn byte_of_utf16(label: &str, unit: usize) -> usize {
    let mut seen = 0usize;
    for (at, ch) in label.char_indices() {
        if seen >= unit {
            return at;
        }
        seen += ch.len_utf16();
    }
    label.len()
}

fn docs(value: Option<&Value>) -> Vec<Block> {
    value
        .map(markdown::blocks_from_contents)
        .unwrap_or_default()
}

/// Read a `SignatureHelp`; `None` for null or an empty signature list.
pub fn parse_signature_help(result: &Value) -> Option<SignatureHelp> {
    let signatures = result.get("signatures")?.as_array()?;
    if signatures.is_empty() {
        return None;
    }
    let index = result
        .get("activeSignature")
        .and_then(Value::as_u64)
        .and_then(|i| usize::try_from(i).ok())
        .filter(|i| *i < signatures.len())
        .unwrap_or(0);
    let signature = &signatures[index];
    let label = signature.get("label")?.as_str()?.to_owned();
    let parameters = signature
        .get("parameters")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    // The signature's own `activeParameter` wins over the list-wide one; null means none.
    let wanted = signature
        .get("activeParameter")
        .or_else(|| result.get("activeParameter"));
    let active_index = match wanted {
        Some(Value::Null) => None,
        Some(value) => value.as_u64().and_then(|i| usize::try_from(i).ok()),
        None => Some(0),
    };
    let parameter = active_index.and_then(|i| parameters.get(i));
    let active = parameter.and_then(|parameter| match parameter.get("label")? {
        Value::String(text) => label.find(text.as_str()).map(|at| at..at + text.len()),
        Value::Array(pair) => {
            let start = usize::try_from(pair.first()?.as_u64()?).ok()?;
            let end = usize::try_from(pair.get(1)?.as_u64()?).ok()?;
            let (a, b) = (byte_of_utf16(&label, start), byte_of_utf16(&label, end));
            (a < b).then_some(a..b)
        }
        _ => None,
    });
    Some(SignatureHelp {
        documentation: docs(signature.get("documentation")),
        parameter_documentation: docs(parameter.and_then(|p| p.get("documentation"))),
        active,
        label,
        index,
        count: signatures.len(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_active_parameter_is_found_by_offsets_by_text_and_by_default() {
        let help = parse_signature_help(&json!({
            "signatures": [
                {"label": "fn a(x: i32)"},
                {"label": "fn push(😀: u8, value: T)", "documentation": "Adds `value`.",
                 "parameters": [
                    {"label": [8, 13]},
                    {"label": "value: T", "documentation": {"kind": "markdown", "value": "the **item**"}}
                 ]}
            ],
            "activeSignature": 1,
            "activeParameter": 1
        }))
        .expect("help");
        assert_eq!((help.index, help.count), (1, 2));
        let active = help.active.clone().expect("range");
        assert_eq!(&help.label[active], "value: T");
        assert_eq!(markdown::plain_text(&help.documentation), "Adds value.");
        assert_eq!(
            markdown::plain_text(&help.parameter_documentation),
            "the item"
        );
        let wide = parse_signature_help(&json!({
            "signatures": [{"label": "f(😀: u8, v: T)", "parameters": [{"label": [2, 8]}, {"label": [10, 14]}]}]
        }))
        .expect("help");
        let active = wide.active.expect("range");
        assert_eq!(&wide.label[active], "😀: u8", "offsets count UTF-16 units");
    }

    #[test]
    fn null_empty_and_out_of_range_answers_degrade() {
        assert_eq!(parse_signature_help(&Value::Null), None);
        assert_eq!(parse_signature_help(&json!({"signatures": []})), None);
        let none = parse_signature_help(&json!({
            "signatures": [{"label": "f(a)", "parameters": [{"label": "a"}], "activeParameter": null}]
        }))
        .expect("help");
        assert_eq!(none.active, None);
        let beyond = parse_signature_help(&json!({
            "signatures": [{"label": "f(a)", "parameters": [{"label": "a"}]}], "activeParameter": 5
        }))
        .expect("help");
        assert_eq!(beyond.active, None);
    }
}
