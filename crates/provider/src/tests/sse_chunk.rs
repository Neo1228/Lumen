//! The typed chunk reader against the `Value` reader it replaced: same `SseChunk` for every
//! payload shape seen in the wild, including the odd ones.

use crate::sse::{SseChunk, parse_sse_payload, value_chunk};

const PAYLOADS: &[&str] = &[
    r#"{"choices":[{"delta":{"content":"hi"}}]}"#,
    r#"{"choices":[{"delta":{"content":"esc \"q\" \n \u00e9 \ud83d\ude00"}}]}"#,
    r#"{"choices":[{"delta":{"role":"assistant","content":""},"finish_reason":null}],"usage":null}"#,
    r#"{"choices":[{"delta":{"content":null}}]}"#,
    r#"{"choices":[{"delta":{"content":[{"type":"text","text":"a"},{"text":"b"},{"type":"image"},7,"x",null,[1]]}}]}"#,
    r#"{"choices":[{"delta":{"content":{"nested":true}}}]}"#,
    r#"{"choices":[{"delta":{"content":7}}]}"#,
    r#"{"choices":[{"delta":{"reasoning_content":"think","content":"x"}}]}"#,
    r#"{"choices":[{"delta":{"reasoning":"alias"}}]}"#,
    r#"{"choices":[{"delta":{"reasoning_content":"","reasoning":"alias"}}]}"#,
    r#"{"choices":[{"delta":{"reasoning_content":"r","reasoning":"alias"}}]}"#,
    r#"{"choices":[{"delta":{"reasoning_content":null,"reasoning":"alias"}}]}"#,
    r#"{"choices":[{"message":{"content":"whole","reasoning":"why"}}]}"#,
    r#"{"choices":[{"delta":{},"message":{"content":"m"}}]}"#,
    r#"{"choices":[{"delta":{"content":"first"}},{"delta":{"content":"second"}}]}"#,
    r#"{"choices":[]}"#,
    r#"{"choices":null}"#,
    r#"{"choices":"nope"}"#,
    r#"{"choices":[null]}"#,
    r#"{"choices":[{"delta":"str"}]}"#,
    r#"{"usage":{"prompt_tokens":3,"completion_tokens":4,"cost":0.5}}"#,
    r#"{"usage":{"input_tokens":3,"output_tokens":4,"total_cost":"0.25"}}"#,
    r#"{"usage":{"prompt_tokens":0,"completion_tokens":0}}"#,
    r#"{"choices":[{"delta":{"content":"x"}}],"usage":{"prompt_tokens":1,"completion_tokens":2}}"#,
    r#"{"error":{"message":"bad key"}}"#,
    r#"{"error":{"message":"bad","code":502}}"#,
    r#"{"error":{"message":"bad","code":"429"}}"#,
    r#"{"error":{"code":401}}"#,
    r#"{"error":"plain text"}"#,
    r#"{"error":null,"choices":[{"delta":{"content":"ok"}}]}"#,
    r#"{"error":{"message":"x"},"choices":[{"delta":{"content":"ignored"}}]}"#,
    r#"{"unknown":{"deep":[1,2,3]},"choices":[{"delta":{"content":"k"},"index":0,"logprobs":null}]}"#,
    r#"[1,2,3]"#,
    r#""just a string""#,
    r#"42"#,
    r#"null"#,
    r#"{}"#,
    r#"{not json"#,
    r#"{"choices":[{"delta":{"content":"cut"#,
];

#[test]
fn typed_reader_matches_the_value_reader_on_every_shape() {
    for payload in PAYLOADS {
        let typed = parse_sse_payload(payload);
        let reference = value_chunk(payload.trim(), SseChunk::default());
        assert_eq!(typed, reference, "{payload}");
    }
}

#[test]
fn borrowed_and_escaped_content_both_come_out_intact() {
    let plain = parse_sse_payload(r#"{"choices":[{"delta":{"content":"plain"}}]}"#);
    assert_eq!(plain.delta.as_deref(), Some("plain"));
    let escaped = parse_sse_payload(r#"{"choices":[{"delta":{"content":"a\tb\u00e9"}}]}"#);
    assert_eq!(escaped.delta.as_deref(), Some("a\tb\u{e9}"));
}
