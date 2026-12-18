//! Token/cost accounting across the provider wire formats.

use crate::sse::parse_sse_payload;
use crate::wire::usage_tokens;
use serde_json::json;

#[test]
fn openai_compatible_usage_and_cost_forms() {
    let (input, output, cost) = usage_tokens(&json!({
        "prompt_tokens": 1234,
        "completion_tokens": 56,
        "cost": "0.0042"
    }));
    assert_eq!((input, output), (1234, 56));
    assert!((cost - 0.0042).abs() < 1e-12);

    let (input, output, cost) = usage_tokens(&json!({
        "input_tokens": 7,
        "output_tokens": 8,
        "total_cost_usd": 1.25
    }));
    assert_eq!((input, output), (7, 8));
    assert!((cost - 1.25).abs() < f64::EPSILON);
}

#[test]
fn anthropic_usage_counts_cache_tokens_in_the_input_total() {
    // Claude reports input, cache creation and cache reads separately. Billing counts all three.
    let (input, output, _) = usage_tokens(&json!({
        "input_tokens": 100,
        "cache_creation_input_tokens": 2_000,
        "cache_read_input_tokens": 30_000,
        "output_tokens": 42
    }));
    assert_eq!(input, 32_100, "cache reads are still prompt tokens");
    assert_eq!(output, 42);
}

#[test]
fn missing_or_malformed_usage_never_panics_or_invents_tokens() {
    assert_eq!(usage_tokens(&json!({})), (0, 0, 0.0));
    assert_eq!(usage_tokens(&json!({"prompt_tokens": -1})), (0, 0, 0.0));
    assert_eq!(usage_tokens(&json!({"input_tokens": "many"})), (0, 0, 0.0));
    // The first recognised spelling wins, matching the existing adapters.
    let (input, output, _) = usage_tokens(&json!({
        "prompt_tokens": 5,
        "input_tokens": 99,
        "completion_tokens": 1,
        "output_tokens": 99
    }));
    assert_eq!((input, output), (5, 1));
}

#[test]
fn sse_usage_fixture_emits_the_same_accounting() {
    let chunk = parse_sse_payload(
        r#"{"choices":[],"usage":{"input_tokens":10,"cache_creation_input_tokens":20,"cache_read_input_tokens":30,"output_tokens":4,"cost":0.5}}"#,
    );
    assert_eq!(chunk.usage, Some((60, 4, 0.5)));
}
