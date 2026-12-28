use super::*;
use serde_json::json;

const LEGACY: [&str; 1] = ["2025-06-18"];

fn rpc(code: i64, supported: &[&str]) -> McpError {
    McpError::Rpc {
        code,
        text: "refused".to_string(),
        supported: supported.iter().map(|v| (*v).to_string()).collect(),
    }
}

#[test]
fn only_recognised_modern_answers_keep_a_server_out_of_the_handshake() {
    let found = json!({"supportedVersions": [MODERN_VERSION]});
    assert_eq!(
        judge_probe(Ok(found.clone()), &LEGACY),
        Ok(Era::Modern(found))
    );
    for legacy in [
        Err(rpc(-32601, &[])),
        Err(McpError::Message("timed out".to_string())),
        Ok(json!({})),
        Err(rpc(UNSUPPORTED_VERSION, &["2025-06-18"])),
    ] {
        assert_eq!(judge_probe(legacy, &LEGACY), Ok(Era::Legacy));
    }
    assert!(judge_probe(Err(rpc(UNSUPPORTED_VERSION, &["2099-01-01"])), &LEGACY).is_err());
    assert!(judge_probe(Ok(json!({"supportedVersions": ["2099-01-01"]})), &LEGACY).is_err());
    assert!(judge_probe(Err(rpc(HEADER_MISMATCH, &[])), &LEGACY).is_err());
}

#[test]
fn header_annotations_outside_plain_properties_reject_the_tool() {
    let nested = json!({"type": "object", "properties": {"a": {"type": "object",
        "properties": {"b": {"type": "integer", "x-mcp-header": "B"}}}}});
    assert_eq!(
        header_parameters(&nested),
        Ok(vec![(
            "B".to_string(),
            vec!["a".to_string(), "b".to_string()]
        )])
    );
    for bad in [
        json!({"properties": {"a": {"type": "number", "x-mcp-header": "A"}}}),
        json!({"properties": {"a": {"type": "string", "x-mcp-header": "a b"}}}),
        json!({"properties": {"a": {"type": "string", "x-mcp-header": "A"},
            "b": {"type": "string", "x-mcp-header": "a"}}}),
        json!({"properties": {"a": {"type": "array",
            "items": {"type": "string", "x-mcp-header": "A"}}}}),
        json!({"oneOf": [{"properties": {"a": {"type": "string", "x-mcp-header": "A"}}}]}),
    ] {
        assert!(header_parameters(&bad).is_err(), "{bad}");
    }
}

#[test]
fn header_values_that_are_not_plain_ascii_are_wrapped() {
    assert_eq!(header_value("us-west1"), "us-west1");
    assert_eq!(header_value(" padded "), "=?base64?IHBhZGRlZCA=?=");
    assert_eq!(header_value("a\nb"), "=?base64?YQpi?=");
    assert!(header_value("=?base64?x?=").starts_with("=?base64?PT9"));
}

#[test]
fn a_schema_hiding_control_characters_in_values_is_refused() {
    let shown = visible_schema(&json!({"properties": {
        "a": {"type": "string", "title": "x\u{202e}y"}}}))
    .expect("escaped");
    assert_eq!(shown["properties"]["a"]["title"], "x\\u{202e}y");
    assert!(
        visible_schema(&json!({"properties": {
            "a": {"type": "string", "enum": ["ok", "x\u{202e}y"]}}}))
        .is_none()
    );
}
