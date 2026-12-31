//! The shape a reviewer's verdict must have, handed to the CLIs that can enforce one, and the
//! verdict read back out of their answer.

use std::path::Path;

use serde_json::{Value, json};

use crate::agent::extract_json;
use crate::model::AgentConfig;

/// `{"approved": …, "summary": …}`.
pub(super) fn review_schema() -> Value {
    object(json!({"approved": {"type": "boolean"}, "summary": {"type": "string"}}))
}

/// One judgement per numbered criterion.
pub(super) fn criteria_schema() -> Value {
    let entry = object(json!({
        "number": {"type": "integer"},
        "approved": {"type": "boolean"},
        "note": {"type": "string"},
    }));
    object(json!({"criteria": {"type": "array", "items": entry}}))
}

/// A closed object with every property required, as both CLIs accept it.
fn object(properties: Value) -> Value {
    let required: Vec<&String> = properties
        .as_object()
        .map(|fields| fields.keys().collect())
        .unwrap_or_default();
    json!({"type": "object", "properties": properties, "required": required,
        "additionalProperties": false})
}

/// Ask `config`'s CLI to answer in `schema`: Claude Code takes it inline, Codex from a file
/// written into `folder`. Other programs, and arguments that already choose an output shape,
/// are left as configured.
pub(super) fn require(config: &mut AgentConfig, schema: &Value, folder: &Path) {
    let program = Path::new(&config.program)
        .file_stem()
        .and_then(std::ffi::OsStr::to_str);
    let has = |flags: &[&str]| {
        config.args.iter().any(|arg| {
            flags
                .iter()
                .any(|flag| arg == flag || arg.starts_with(&format!("{flag}=")))
        })
    };
    match program {
        Some("claude")
            if has(&["-p", "--print"]) && !has(&["--output-format", "--json-schema"]) =>
        {
            config.args.extend([
                "--output-format".to_owned(),
                "json".to_owned(),
                "--json-schema".to_owned(),
                schema.to_string(),
            ]);
        }
        Some("codex")
            if config.args.first().is_some_and(|first| first == "exec")
                && !has(&["--output-schema", "--json"]) =>
        {
            let name = if schema["properties"]["criteria"].is_null() {
                "review-schema.json"
            } else {
                "criteria-schema.json"
            };
            let file = folder.join(name);
            // Without the file the prompt still asks for the shape and the parser checks it.
            if std::fs::write(&file, schema.to_string()).is_ok() {
                config.args.extend([
                    "--output-schema".to_owned(),
                    file.to_string_lossy().into_owned(),
                ]);
            }
        }
        _ => {}
    }
}

/// The JSON a reviewer answered with: the `structured_output` of a Claude Code result, else the
/// first object in the text.
pub(super) fn answer(stdout: &str) -> Option<Value> {
    let mut value: Value = serde_json::from_str(extract_json(stdout)?).ok()?;
    if value["type"] != "result" {
        return Some(value);
    }
    if value["structured_output"].is_object() {
        return Some(value["structured_output"].take());
    }
    serde_json::from_str(extract_json(value["result"].as_str()?)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schema_is_asked_for_and_its_answer_read() {
        let mut claude = AgentConfig::new("claude", &["-p"]);
        require(&mut claude, &review_schema(), Path::new("unused"));
        assert_eq!(claude.args[3], "--json-schema");
        let mut own = AgentConfig::new("claude", &["-p", "--output-format=text"]);
        require(&mut own, &review_schema(), Path::new("unused"));
        assert_eq!(own.args.len(), 2);
        let wrapped = r#"{"type":"result","result":"","structured_output":{"approved":false}}"#;
        assert_eq!(answer(wrapped), Some(json!({"approved": false})));
        assert_eq!(
            answer(r#"ok {"approved":true}"#),
            Some(json!({"approved": true}))
        );
    }

    #[test]
    fn a_status_word_is_no_decision_and_the_expected_shape_is_named() {
        let output = crate::agent::AgentOutput {
            code: Some(0),
            stdout: r#"{"status":"ok"}"#.to_owned(),
            stderr: String::new(),
            timed_out: false,
            usage: None,
            session: None,
            blocked: None,
        };
        let (approved, message) = super::super::parse_results::parse_reviewer_result(&output);
        assert_eq!(approved, None);
        assert!(message.contains(r#"{"approved": true|false"#), "{message}");
    }
}
