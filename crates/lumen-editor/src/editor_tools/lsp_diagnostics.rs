//! `textDocument/publishDiagnostics` parsing.

use super::uri::diagnostic_path;
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct LspDiagnostic {
    pub path: String,
    pub line: u32,
    pub character: u32,
    /// End of the range (equal to the start when the server sent none). Characters count in the
    /// server's position encoding, like `character`.
    #[serde(default)]
    pub end_line: u32,
    #[serde(default)]
    pub end_character: u32,
    pub severity: u8,
    pub message: String,
    pub source: String,
    #[serde(default)]
    pub code: String,
}

impl LspDiagnostic {
    /// `error`, `warning`, `info` or `hint` for the LSP severity number (1-4).
    pub const fn severity_label(&self) -> &'static str {
        match self.severity {
            1 => "error",
            2 => "warning",
            3 => "info",
            4 => "hint",
            _ => "diagnostic",
        }
    }

    /// One line for humans: `path:line:column severity message`, 1-based like compilers and
    /// editors print them (the wire format counts lines and columns from 0).
    pub fn summary(&self) -> String {
        format!(
            "{}:{}:{} {} {}",
            self.path,
            self.line.saturating_add(1),
            self.character.saturating_add(1),
            self.severity_label(),
            self.message
        )
    }
}

fn json_u32(value: Option<&Value>) -> u32 {
    value
        .and_then(Value::as_u64)
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
        .unwrap_or(0)
}

/// Parse a `textDocument/publishDiagnostics` notification into flat diagnostics.
pub(crate) fn diagnostics_from_message(value: &Value, root: &Path) -> Vec<LspDiagnostic> {
    if value.get("method").and_then(Value::as_str) != Some("textDocument/publishDiagnostics") {
        return Vec::new();
    }
    let Some(params) = value.get("params") else {
        return Vec::new();
    };
    let Some(uri) = params.get("uri").and_then(Value::as_str) else {
        return Vec::new();
    };
    let Some(items) = params.get("diagnostics").and_then(Value::as_array) else {
        return Vec::new();
    };
    let path = diagnostic_path(root, uri);
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let start = item.get("range").and_then(|range| range.get("start"));
        let line = json_u32(start.and_then(|start| start.get("line")));
        let character = json_u32(start.and_then(|start| start.get("character")));
        let end = item.get("range").and_then(|range| range.get("end"));
        let end_line = end.map_or(line, |end| json_u32(end.get("line")));
        let end_character = end.map_or(character, |end| json_u32(end.get("character")));
        let code = match item.get("code") {
            Some(Value::String(code)) => code.clone(),
            Some(Value::Number(code)) => code.to_string(),
            _ => String::new(),
        };
        let severity = item
            .get("severity")
            .and_then(Value::as_u64)
            .map(|n| u8::try_from(n).unwrap_or(u8::MAX))
            .unwrap_or(1);
        let message = item
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let source = item
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        out.push(LspDiagnostic {
            path: path.clone(),
            line,
            character,
            end_line,
            end_character,
            severity,
            message,
            source,
            code,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn summary_is_one_based_with_a_severity_word() {
        let mut diag = LspDiagnostic {
            path: "src/main.rs".into(),
            line: 1,
            character: 4,
            severity: 2,
            message: "unused".into(),
            ..LspDiagnostic::default()
        };
        assert_eq!(diag.summary(), "src/main.rs:2:5 warning unused");
        for (severity, word) in [(1, "error"), (3, "info"), (4, "hint"), (9, "diagnostic")] {
            diag.severity = severity;
            assert_eq!(diag.severity_label(), word);
        }
        diag.line = u32::MAX;
        assert!(diag.summary().contains(&format!(":{}:", u32::MAX)));
    }

    #[test]
    fn diagnostics_parse_publish_diagnostics() {
        let root = Path::new("/tmp/lumen-lsp-root");
        let message = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": "file:///tmp/lumen-lsp-root/src/main%20file.rs",
                "diagnostics": [
                    {
                        "range": {
                            "start": {"line": 3, "character": 7},
                            "end": {"line": 3, "character": 9}
                        },
                        "severity": 2,
                        "source": "rustc",
                        "message": "unused variable"
                    },
                    {
                        "range": {
                            "start": {"line": 1, "character": 0},
                            "end": {"line": 1, "character": 1}
                        },
                        "message": "missing severity"
                    }
                ]
            }
        });
        let parsed = diagnostics_from_message(&message, root);
        assert_eq!(parsed.len(), 2);
        if let Some(first) = parsed.first() {
            assert_eq!(first.path, "src/main file.rs");
            assert_eq!(first.line, 3);
            assert_eq!(first.character, 7);
            assert_eq!(first.severity, 2);
            assert_eq!(first.message, "unused variable");
            assert_eq!(first.source, "rustc");
        }
        if let Some(second) = parsed.get(1) {
            assert_eq!(second.path, "src/main file.rs");
            assert_eq!(second.line, 1);
            assert_eq!(second.severity, 1);
            assert_eq!(second.source, "");
        }

        let outside = json!({
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": "file:///var/tmp/other.rs",
                "diagnostics": [{
                    "range": {"start": {"line": 0, "character": 0}},
                    "message": "x"
                }]
            }
        });
        let parsed_outside = diagnostics_from_message(&outside, root);
        if let Some(first) = parsed_outside.first() {
            assert_eq!(first.path, "/var/tmp/other.rs");
        }
        assert!(diagnostics_from_message(&json!({"method": "other"}), root).is_empty());
    }
}
