#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod common;

use common::{fixture_home, limits};

use lumen_agent_history::pricing::{
    TokenCounts, estimate_claude_cost, estimate_codex_cost, normalize_claude_model,
    normalize_codex_model,
};
use lumen_agent_history::{Source, UsageEvent, rollup, scan_source_usage};

#[test]
fn claude_streaming_duplicate_is_merged_and_costed() {
    let home = fixture_home();
    let events = scan_source_usage(&home, Source::Claude, &limits());
    assert_eq!(events.len(), 2);
    let sonnet = events
        .iter()
        .find(|event| event.model == "claude-sonnet-4-5-20250929")
        .expect("sonnet event");
    assert_eq!(sonnet.tokens.input, 1200);
    assert_eq!(sonnet.tokens.output, 350);
    assert_eq!(sonnet.tokens.cache_read, 5000);
    assert_eq!(sonnet.tokens.cache_write, 1000);
    assert!((sonnet.cost_usd - 0.0141).abs() < 1e-9);
    assert!(sonnet.priced);
}

#[test]
fn codex_token_delta_skips_duplicate_and_handles_totals() {
    let home = fixture_home();
    let events = scan_source_usage(&home, Source::Codex, &limits());
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].tokens.input, 800);
    assert_eq!(events[0].tokens.cache_read, 200);
    assert_eq!(events[0].tokens.output, 150);
    assert_eq!(events[0].tokens.reasoning, 50);
    assert_eq!(events[1].tokens.input, 1000);
    assert_eq!(events[1].tokens.cache_read, 500);
    assert!((events[0].cost_usd - 0.0043).abs() < 1e-9);
    assert!((events[1].cost_usd - 0.006375).abs() < 1e-9);
}

#[test]
fn pricing_handles_family_normalisation_and_long_context() {
    assert_eq!(
        normalize_claude_model("claude-sonnet-4-5-20250929").as_deref(),
        Some("claude-sonnet-4-5")
    );
    assert_eq!(
        normalize_claude_model("claude-opus-4-6").as_deref(),
        Some("claude-opus-4-6")
    );
    assert_eq!(
        normalize_claude_model("claude-3-5-sonnet-20241022").as_deref(),
        Some("claude-sonnet-3-5")
    );
    assert!(normalize_claude_model("some-local-model").is_none());

    let short = TokenCounts {
        input: 100_000,
        output: 0,
        cache_read: 0,
        cache_write: 0,
        cache_write_1h: 0,
        reasoning: 0,
    };
    let long = TokenCounts {
        input: 250_000,
        output: 0,
        cache_read: 0,
        cache_write: 0,
        cache_write_1h: 0,
        reasoning: 0,
    };
    let short_cost = estimate_claude_cost("claude-sonnet-4-5", &short).usd;
    let long_cost = estimate_claude_cost("claude-sonnet-4-5", &long).usd;
    assert!((short_cost - 0.3).abs() < 1e-9);
    assert!((long_cost - 1.5).abs() < 1e-9);

    let cache = TokenCounts {
        input: 0,
        output: 0,
        cache_read: 0,
        cache_write: 1000,
        cache_write_1h: 400,
        reasoning: 0,
    };
    assert!((estimate_claude_cost("claude-opus-4-5", &cache).usd - 0.00775).abs() < 1e-9);

    assert_eq!(
        normalize_codex_model("gpt-5.4-codex-high").as_deref(),
        Some("gpt-5.4")
    );
    assert_eq!(
        normalize_codex_model("gpt-5.4-2026-01-01").as_deref(),
        Some("gpt-5.4")
    );
    assert!(!estimate_codex_cost("unknown-model", &short).priced);

    let codex_long = TokenCounts {
        input: 280_000,
        output: 1000,
        cache_read: 0,
        cache_write: 0,
        cache_write_1h: 0,
        reasoning: 0,
    };
    let cost = estimate_codex_cost("gpt-5.4", &codex_long).usd;
    // Long-context gpt-5.4 rates: $5 input, $22.5 output.
    assert!((cost - (280_000.0 * 5.0 + 1000.0 * 22.5) / 1e6).abs() < 1e-9);
}

#[test]
fn rollup_groups_by_day_model_session_and_provider() {
    let events = vec![
        UsageEvent {
            source: Source::Claude,
            session_id: "s1".to_owned(),
            timestamp: 86_400 * 10,
            model: "claude-sonnet-4-5".to_owned(),
            cwd: None,
            branch: None,
            tokens: TokenCounts {
                input: 1000,
                output: 1000,
                ..TokenCounts::default()
            },
            cost_usd: 0.018,
            priced: true,
        },
        UsageEvent {
            source: Source::Claude,
            session_id: "s1".to_owned(),
            timestamp: 86_400 * 10 + 60,
            model: "claude-sonnet-4-5".to_owned(),
            cwd: None,
            branch: None,
            tokens: TokenCounts {
                input: 500,
                output: 500,
                cache_read: 1000,
                ..TokenCounts::default()
            },
            cost_usd: 0.0033,
            priced: true,
        },
    ];
    let report = rollup(&events);
    assert_eq!(report.events, 2);
    assert_eq!(report.active_days, 1);
    assert_eq!(report.best_day.as_deref(), Some("1970-01-11"));
    assert_eq!(report.days.len(), 1);
    assert_eq!(report.models.len(), 1);
    assert_eq!(report.sessions.len(), 1);
    assert_eq!(report.providers.len(), 1);
    assert!((report.cache_share - 0.25).abs() < 1e-9);
    assert!((report.cost_usd - 0.0213).abs() < 1e-9);
}

#[test]
fn current_models_are_priced_for_external_usage() {
    let tokens = TokenCounts {
        input: 1_000_000,
        ..TokenCounts::default()
    };
    for (model, usd) in [
        ("claude-sonnet-5-6", 2.0),
        ("claude-opus-5-6", 4.0),
        ("claude-fable-5-2", 8.0),
        ("claude-sonnet-4-20250514", 6.0),
        ("gpt-6.3-astra", 8.0),
    ] {
        let estimate = estimate_codex_cost(model, &tokens);
        assert!(estimate.priced, "{model}");
        assert!(
            (estimate.usd - usd).abs() < 1e-9,
            "{model} {}",
            estimate.usd
        );
    }
}
