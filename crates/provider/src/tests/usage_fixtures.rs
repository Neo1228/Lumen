//! Token/cost accounting across the provider wire formats.

use crate::sse::parse_sse_payload;
use crate::wire::{usage_numbers, usage_tokens};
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
    let details = usage_numbers(&json!({
        "input_tokens": 100,
        "cache_creation_input_tokens": 2_000,
        "cache_read_input_tokens": 30_000,
        "output_tokens": 42
    }));
    assert_eq!(details.cached_input_tokens, 30_000);
    assert_eq!(details.input_tokens, 32_100);
}

#[test]
fn openai_cached_tokens_are_surfaced_without_double_counting_input() {
    let details = usage_numbers(&json!({
        "prompt_tokens": 1_000,
        "prompt_tokens_details": {"cached_tokens": 700},
        "completion_tokens": 50,
        "cost": 0.001
    }));
    assert_eq!(details.input_tokens, 1_000);
    assert_eq!(details.cached_input_tokens, 700);
    assert_eq!(details.output_tokens, 50);
    assert!((details.cost_usd - 0.001).abs() < 1e-12);
    let deepseek = usage_numbers(&json!({
        "prompt_tokens": 500,
        "prompt_cache_hit_tokens": 300,
        "completion_tokens": 10
    }));
    assert_eq!(
        (deepseek.input_tokens, deepseek.cached_input_tokens),
        (500, 300)
    );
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
    assert_eq!(
        chunk.usage,
        Some(usage_numbers(&json!({
            "input_tokens": 10,
            "cache_creation_input_tokens": 20,
            "cache_read_input_tokens": 30,
            "output_tokens": 4,
            "cost": 0.5
        })))
    );
    assert_eq!(chunk.usage.map(|u| u.cached_input_tokens), Some(30));
}

#[test]
fn registry_prices_usage_with_the_model_table_when_the_provider_reports_no_cost() {
    use crate::ProviderRegistry;
    use crate::types::{ChatEvent, ChatMessage, ChatRequest, Effort, HarnessMode, ModelSpec, Role};
    use std::sync::{Arc, atomic::AtomicBool};

    let mut registry = ProviderRegistry::discover();
    registry.add_fake_model(
        ModelSpec {
            provider: "fake".into(),
            provider_label: "Fake".into(),
            id: "deepseek/fake-model".into(),
            label: "Fake DeepSeek".into(),
            efforts: vec![Effort::High],
            available: true,
            note: String::new(),
            agentic: false,
        },
        Arc::new(|_, emit| {
            emit(ChatEvent::Usage {
                input_tokens: 1_000_000,
                output_tokens: 1_000_000,
                cached_input_tokens: 500_000,
                cost_usd: 0.0,
            });
            emit(ChatEvent::Done { text: "ok".into() });
        }),
    );
    let request = ChatRequest {
        provider: "fake".into(),
        model: "deepseek/fake-model".into(),
        effort: Effort::High,
        mode: HarnessMode::Plan,
        cwd: std::env::temp_dir(),
        system: String::new(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "price this".into(),
            images: Vec::new(),
        }],
        cancel: Arc::new(AtomicBool::new(false)),
        approval: None,
        mcp_servers: Vec::new(),
        agent_session: None,
    };
    let mut events = Vec::new();
    let result = registry.send(&request, &mut |event| events.push(event));
    assert!(result.is_ok(), "{result:?}");
    let usage = events
        .iter()
        .find_map(|event| match event {
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => Some((
                *input_tokens,
                *output_tokens,
                *cached_input_tokens,
                *cost_usd,
            )),
            _ => None,
        })
        .expect("usage event");
    assert_eq!((usage.0, usage.1, usage.2), (1_000_000, 1_000_000, 500_000));
    // DeepSeek table: 0.28 input / 0.028 cached / 0.42 output per MTok.
    assert!((usage.3 - 0.574).abs() < 1e-9, "cost={}", usage.3);
}
