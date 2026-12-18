//! Bounded repair of streamed tool-call arguments.
//!
//! Models sometimes wrap a JSON object in a code fence, append prose, drop a closing brace or leave a
//! trailing comma. Repair is deliberately small and budgeted: past [`MAX_REPAIR_BYTES`], deeper than
//! [`MAX_REPAIR_DEPTH`] or needing more than [`MAX_REPAIR_AFTER`] appended bytes the call is refused
//! instead of being guessed at.

use super::error::ToolError;
use serde_json::{Map, Value};

/// Most raw argument bytes considered for repair (larger values are a provider bug, not a typo).
pub(crate) const MAX_REPAIR_BYTES: usize = 64 * 1024;
/// Deepest object/array nesting the scanner will walk.
pub(crate) const MAX_REPAIR_DEPTH: usize = 32;
/// Most closing bytes (`}`, `]`, `"`) a repair may append.
pub(crate) const MAX_REPAIR_AFTER: usize = 4 * 1024;

/// Parse model-supplied tool arguments into a JSON object, repairing only bounded, well-known damage.
pub(crate) fn parse_tool_arguments(raw: &str) -> Result<Value, ToolError> {
    if raw.trim().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    if raw.len() > MAX_REPAIR_BYTES {
        return Err(
            format!("arguments exceed {MAX_REPAIR_BYTES} bytes; refusing to repair").into(),
        );
    }
    if let Ok(value) = serde_json::from_str::<Value>(raw) {
        return object_only(value);
    }
    let candidate = candidate_slice(raw)?;
    let without_commas = strip_trailing_commas(candidate);
    let mut scanner = Scanner::default();
    scanner.scan(&without_commas)?;
    let mut repaired =
        String::with_capacity(without_commas.len().saturating_add(scanner.closers.len()));
    repaired.push_str(&without_commas);
    repaired.push_str(&scanner.closers);
    if scanner.closers.len() > MAX_REPAIR_AFTER {
        return Err(format!("arguments need more than {MAX_REPAIR_AFTER} bytes of repair").into());
    }
    let value: Value =
        serde_json::from_str(&repaired).map_err(|err| format!("invalid JSON arguments: {err}"))?;
    object_only(value)
}

/// Remove commas whose next non-whitespace byte closes their object/array. String contents are
/// copied verbatim, so a comma inside a quoted value is never touched.
fn strip_trailing_commas(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            out.push(byte);
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        match byte {
            b'"' => {
                in_string = true;
                out.push(byte);
            }
            b',' => {
                let next = bytes[index + 1..]
                    .iter()
                    .find(|next| !next.is_ascii_whitespace());
                // A comma at the very end is fixed by the closing brace the scanner appends.
                if next.is_some() && !matches!(next, Some(b'}' | b']')) {
                    out.push(byte);
                }
            }
            _ => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn object_only(value: Value) -> Result<Value, ToolError> {
    match value {
        Value::Object(_) => Ok(value),
        _ => Err(ToolError::Message(
            "arguments must be a JSON object".to_string(),
        )),
    }
}

/// Strip a code fence and/or surrounding prose, keeping the first balanced-looking `{...}` span.
fn candidate_slice(raw: &str) -> Result<&str, ToolError> {
    let trimmed = raw.trim();
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```JSON"))
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|rest| rest.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);
    let start = unfenced
        .find('{')
        .ok_or_else(|| "invalid JSON arguments: no object found".to_string())?;
    let end = unfenced
        .rfind('}')
        .map(|index| index + 1)
        .unwrap_or(unfenced.len());
    if end <= start {
        return Err(ToolError::Message(
            "invalid JSON arguments: empty object".to_string(),
        ));
    }
    Ok(&unfenced[start..end])
}

#[derive(Debug, Default)]
struct Scanner {
    stack: Vec<u8>,
    in_string: bool,
    escaped: bool,
    closers: String,
}

impl Scanner {
    fn scan(&mut self, text: &str) -> Result<(), ToolError> {
        for byte in text.bytes() {
            if self.in_string {
                if self.escaped {
                    self.escaped = false;
                } else if byte == b'\\' {
                    self.escaped = true;
                } else if byte == b'"' {
                    self.in_string = false;
                }
                continue;
            }
            match byte {
                b'"' => {
                    self.in_string = true;
                }
                b'{' | b'[' => {
                    if self.stack.len() == MAX_REPAIR_DEPTH {
                        return Err(format!(
                            "arguments nest deeper than {MAX_REPAIR_DEPTH} levels"
                        )
                        .into());
                    }
                    self.stack.push(byte);
                }
                b'}' => {
                    if self.stack.pop() != Some(b'{') {
                        return Err(ToolError::Message(
                            "invalid JSON arguments: unbalanced braces".to_string(),
                        ));
                    }
                }
                b']' => {
                    if self.stack.pop() != Some(b'[') {
                        return Err(ToolError::Message(
                            "invalid JSON arguments: unbalanced brackets".to_string(),
                        ));
                    }
                }
                b',' | b':' => {}
                byte if byte.is_ascii_whitespace() => {}
                _ => {}
            }
        }
        if self.in_string {
            if self.escaped {
                return Err(ToolError::Message(
                    "invalid JSON arguments: trailing escape in string".to_string(),
                ));
            }
            // Close the string; the closer budget accounts for it.
            self.closers.push('"');
        }
        for opener in self.stack.iter().rev() {
            self.closers.push(if *opener == b'{' { '}' } else { ']' });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_json_and_empty_arguments_are_objects() {
        assert_eq!(
            parse_tool_arguments("{\"path\":\".\"}").ok(),
            Some(serde_json::json!({"path": "."}))
        );
        assert_eq!(parse_tool_arguments("  ").ok(), Some(serde_json::json!({})));
        assert!(parse_tool_arguments("[1,2]").is_err());
    }

    #[test]
    fn repairs_fences_prose_trailing_commas_and_missing_closers() {
        assert_eq!(
            parse_tool_arguments("```json\n{\"a\":1,\n```").ok(),
            Some(serde_json::json!({"a": 1}))
        );
        assert_eq!(
            parse_tool_arguments("Here you go: {\"a\":[1,2,],}").ok(),
            Some(serde_json::json!({"a": [1, 2]}))
        );
        assert_eq!(
            parse_tool_arguments("{\"text\":\"hello").ok(),
            Some(serde_json::json!({"text": "hello"}))
        );
    }

    #[test]
    fn bounds_bytes_depth_and_appended_closers() {
        let deep = format!(
            "{}1{}",
            "{".repeat(MAX_REPAIR_DEPTH + 1),
            "}".repeat(MAX_REPAIR_DEPTH + 1)
        );
        assert!(parse_tool_arguments(&deep).is_err());
        let huge = format!("{{\"x\":\"{}\"}}", "a".repeat(MAX_REPAIR_BYTES));
        assert!(parse_tool_arguments(&huge).is_err());
        let mut open = String::from("{\"a\":");
        for _ in 0..MAX_REPAIR_AFTER + 2 {
            open.push('[');
        }
        let err = parse_tool_arguments(&open)
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert!(err.contains("deeper") || err.contains("repair"), "{err}");
    }

    #[test]
    fn never_accepts_unbalanced_or_non_object_repairs() {
        for bad in ["{not json", "{\"a\": }", "{\"a\":1}}", "{\"a\": nope}"] {
            assert!(parse_tool_arguments(bad).is_err(), "{bad}");
        }
    }
}
