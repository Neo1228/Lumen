//! The in-tree model table: context windows, tokenizer family and per-million-token pricing.
//!
//! The table is the single source for budget decisions, the context indicator and cost fallback
//! when a provider omits its own price. Models outside the table get conservative defaults
//! (32k window, generic estimator, zero price) rather than an invented value.

/// Conservative context window for an unknown model id (tokens).
pub const DEFAULT_CONTEXT_WINDOW: usize = 32_768;
/// Window used when a discovered local model reports nothing.
pub const LOCAL_DEFAULT_CONTEXT_WINDOW: usize = 8_192;
/// Smallest output reserve, in tokens.
pub const MIN_OUTPUT_RESERVE: usize = 1_024;
/// Largest output reserve, in tokens.
pub const MAX_OUTPUT_RESERVE: usize = 8_192;

use lumen_core::pricing::{self, names_model as names};
pub use lumen_core::pricing::{ModelPricing, PRICES_CHECKED};

use crate::types::ProviderError;

/// Tokenizer family used by the in-tree estimator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelFamily {
    DeepSeek,
    Claude,
    OpenAi,
    Llama,
    Generic,
}

impl ModelFamily {
    pub fn name(self) -> &'static str {
        match self {
            Self::DeepSeek => "DeepSeek",
            Self::Claude => "Claude",
            Self::OpenAi => "OpenAI",
            Self::Llama => "Llama",
            Self::Generic => "Generic",
        }
    }
}

/// One model's table facts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelInfo {
    pub family: ModelFamily,
    pub context_window: usize,
    pub pricing: ModelPricing,
}

const UNPRICED: ModelPricing = ModelPricing::new(0.0, 0.0, 0.0);

/// Claude models Anthropic's own API no longer serves: `(id, retired on, replacement)`. Other
/// platforms set their own dates.
const RETIRED_CLAUDE: [(&str, &str, &str); 9] = [
    ("claude-sonnet-4-5", "2026-11-30", "claude-sonnet-5-6"),
    ("claude-opus-4-1", "2026-08-05", "claude-opus-4-8"),
    ("claude-sonnet-4", "2026-06-15", "claude-sonnet-5-5"),
    ("claude-opus-4", "2026-06-15", "claude-opus-4-8"),
    ("claude-3-haiku", "2026-04-20", "claude-haiku-4-5"),
    ("claude-3-7-sonnet", "2026-02-19", "claude-sonnet-5-5"),
    ("claude-3-5-haiku", "2026-02-19", "claude-haiku-4-5"),
    ("claude-3-opus", "2026-01-05", "claude-opus-4-8"),
    ("claude-3-5-sonnet", "2025-10-28", "claude-sonnet-5-5"),
];

/// When a Claude id was retired and what replaces it.
pub(crate) fn retired_claude(id: &str) -> Option<(&'static str, &'static str)> {
    let id = normalized(id);
    RETIRED_CLAUDE
        .iter()
        .find(|(name, ..)| names(&id, name))
        .map(|(_, date, replacement)| (*date, *replacement))
}

/// A "not found" answer for a model, said with what to do about it: a bare 404 names neither the
/// retirement nor a model that works. Other errors are returned as they came, as is a 404 that
/// says nothing about a model: that is a wrong base URL or path, which another model will not fix.
pub(crate) fn model_error(error: ProviderError, provider: &str, model: &str) -> ProviderError {
    let ProviderError::Status {
        status: status @ 404,
        message,
        retry_after,
    } = error
    else {
        return error;
    };
    if !message.to_ascii_lowercase().contains("model") {
        return ProviderError::Status {
            status,
            message,
            retry_after,
        };
    }
    let hint = match retired_claude(model).filter(|_| provider == "anthropic") {
        Some((date, replacement)) => {
            format!("{model} was retired on {date}; choose {replacement} in the model picker")
        }
        None => {
            let known: Vec<String> = crate::config::default_direct_models(provider)
                .into_iter()
                .map(|(id, _)| id)
                .collect();
            format!(
                "the API does not serve {model}; choose another model in the model picker, such as {}",
                known.join(" or ")
            )
        }
    };
    ProviderError::Status {
        status,
        message: format!("{message}. {hint}"),
        retry_after,
    }
}

/// How a Claude model takes thinking and effort on the Messages API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClaudeThinking {
    /// `thinking: adaptive` with `output_config.effort` up to `max`; a budget is refused.
    Adaptive,
    /// Adaptive thinking and effort, without the `xhigh` level.
    AdaptiveNoXhigh,
    /// A thinking budget, and effort up to `high`; adaptive is refused.
    BudgetAndEffort,
    /// A thinking budget only.
    Budget,
}

/// One Claude model's table facts.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ClaudeModel {
    id: &'static str,
    /// Context window in tokens on Anthropic's API.
    window: usize,
    pub(crate) thinking: ClaudeThinking,
    /// The API refuses thinking blocks once anything before them was rewritten.
    pub(crate) preserved_thinking: bool,
}

const fn claude(
    id: &'static str,
    thinking: ClaudeThinking,
    preserved_thinking: bool,
) -> ClaudeModel {
    ClaudeModel {
        id,
        window: CLAUDE_FULL_WINDOW,
        thinking,
        preserved_thinking,
    }
}

/// The 1M window of Claude 4.6 and later, at the standard rate.
const CLAUDE_FULL_WINDOW: usize = 1_000_000;
/// The window of Claude models before 4.6.
const CLAUDE_OLD_WINDOW: usize = 200_000;

impl ClaudeModel {
    const fn window(self, window: usize) -> Self {
        Self { window, ..self }
    }
}

/// Models retired on Anthropic's own API stay for the platforms that still serve them.
const CLAUDE_MODELS: [ClaudeModel; 22] = {
    use ClaudeThinking::{Adaptive, AdaptiveNoXhigh, Budget, BudgetAndEffort};
    [
        claude("claude-fable-5-2", Adaptive, true),
        claude("claude-mythos-5-2", Adaptive, true),
        claude("claude-fable-5-1", Adaptive, true),
        claude("claude-mythos-5-1", Adaptive, true),
        claude("claude-fable-5", Adaptive, false).window(500_000),
        claude("claude-mythos-5", Adaptive, false).window(500_000),
        claude("claude-opus-5-6", Adaptive, true),
        claude("claude-opus-5-5", Adaptive, true),
        claude("claude-opus-5", Adaptive, false),
        claude("claude-sonnet-5-6", Adaptive, true),
        claude("claude-sonnet-5-5", Adaptive, true),
        claude("claude-sonnet-5", Adaptive, false),
        claude("claude-haiku-5-5", Adaptive, true),
        claude("claude-opus-4-8", Adaptive, false),
        claude("claude-opus-4-7", Adaptive, false),
        claude("claude-opus-4-6", AdaptiveNoXhigh, false),
        claude("claude-sonnet-4-6", AdaptiveNoXhigh, false),
        claude("claude-opus-4-5", BudgetAndEffort, false).window(CLAUDE_OLD_WINDOW),
        claude("claude-haiku-4-5", Budget, false).window(CLAUDE_OLD_WINDOW),
        claude("claude-opus-4-1", Budget, false).window(CLAUDE_OLD_WINDOW),
        claude("claude-sonnet-4-5", Budget, false).window(CLAUDE_OLD_WINDOW),
        claude("claude-sonnet-4", Budget, false).window(CLAUDE_OLD_WINDOW),
    ]
};

fn normalized(id: &str) -> String {
    id.to_ascii_lowercase().replace('.', "-")
}

/// The table row of a Claude model id, `None` for one the table does not know.
pub(crate) fn claude_model(id: &str) -> Option<&'static ClaudeModel> {
    let id = normalized(id);
    CLAUDE_MODELS.iter().find(|model| names(&id, model.id))
}

/// The row of a Claude id: its own, else the newest model of its line.
fn claude_row(id: &str) -> Option<&'static ClaudeModel> {
    claude_model(id).or_else(|| {
        let line = if id.contains("opus") {
            "claude-opus-5-6"
        } else if id.contains("fable") {
            "claude-fable-5-2"
        } else {
            "claude-sonnet-5-6"
        };
        claude_model(line)
    })
}

/// Classify a model id into the estimator family. Provider names are used only as a hint.
pub fn family_for(provider: &str, id: &str) -> ModelFamily {
    let lower = id.to_ascii_lowercase();
    let hint =
        crate::registry::table::lookup(&provider.to_ascii_lowercase()).and_then(|row| row.family);
    if lower.contains("deepseek")
        || lower.contains("claude")
        || hint == Some(ModelFamily::Claude)
        || matches!(lower.as_str(), "opus" | "sonnet" | "fable")
    {
        if lower.contains("deepseek") {
            ModelFamily::DeepSeek
        } else {
            ModelFamily::Claude
        }
    } else if lower.contains("gpt")
        || lower.contains("ergo")
        || lower.contains("o3")
        || lower.contains("o4")
        || hint == Some(ModelFamily::OpenAi)
    {
        ModelFamily::OpenAi
    } else if lower.contains("llama")
        || lower.contains("qwen")
        || lower.contains("mistral")
        || lower.contains("gemma")
        || hint == Some(ModelFamily::Llama)
    {
        ModelFamily::Llama
    } else {
        ModelFamily::Generic
    }
}

/// Context window and pricing for `(provider, id)` from the in-tree table.
pub fn model_info(provider: &str, id: &str) -> ModelInfo {
    let lower = id.to_ascii_lowercase();
    let family = family_for(provider, id);
    let is_claude =
        matches!(lower.as_str(), "opus" | "sonnet" | "fable") || lower.contains("claude");
    // A Claude id the table lacks costs what the newest model of its line does.
    let price = pricing::price(&lower)
        .or_else(|| pricing::price(claude_row(&lower).filter(|_| is_claude)?.id))
        .unwrap_or_default();
    let (context_window, pricing) = if lower.contains("deepseek") {
        (128_000, price)
    } else if lower.contains("ergo") {
        (200_000, price)
    } else if lower.contains("gpt-6") || lower.contains("gpt-5.6") {
        let normalized = normalized(&lower);
        let window = if normalized.contains("astra") {
            400_000
        } else if normalized.contains("gpt-6") {
            256_000
        } else {
            DEFAULT_CONTEXT_WINDOW
        };
        (window, price)
    } else if is_claude {
        let window = claude_row(&lower).map_or(CLAUDE_OLD_WINDOW, |model| model.window);
        // A long-prompt tier that starts where the window ends is for the wider window other
        // agents may ask for; a request of ours never reaches it.
        let fits = price
            .long_context
            .is_some_and(|long| long.above_tokens >= window as u64);
        let price = if fits {
            price.without_long_context()
        } else {
            price
        };
        (window, price)
    } else if lower.contains("gemini") {
        (DEFAULT_CONTEXT_WINDOW, price)
    } else if crate::registry::table::lookup(provider).is_some_and(|row| row.local) {
        (LOCAL_DEFAULT_CONTEXT_WINDOW, UNPRICED)
    } else if lower.contains("llama") || lower.contains("qwen") || lower.contains("mistral") {
        (32_768, UNPRICED)
    } else {
        (DEFAULT_CONTEXT_WINDOW, UNPRICED)
    };
    ModelInfo {
        family,
        // What the agent itself says beats the table's guess.
        context_window: crate::discovery::reported_window(provider, id).unwrap_or(context_window),
        pricing,
    }
}

/// Context window in tokens for `(provider, id)`.
pub fn context_window(provider: &str, id: &str) -> usize {
    model_info(provider, id).context_window
}

/// Tokens held back for the model's answer so the input never fills the whole window.
pub fn output_reserve(window_tokens: usize) -> usize {
    (window_tokens / 4).clamp(MIN_OUTPUT_RESERVE, MAX_OUTPUT_RESERVE)
}

/// Tokens available for system prompt, memory, history and the user's new prompt.
pub fn input_budget(window_tokens: usize) -> usize {
    window_tokens
        .saturating_sub(output_reserve(window_tokens))
        .max(1)
}

#[cfg(test)]
mod tests {
    use lumen_core::pricing::{DEEPSEEK as DEEPSEEK_PRICING, price as table_price};

    use super::*;

    #[test]
    fn each_claude_generation_gets_its_own_window() {
        assert_eq!(context_window("anthropic", "claude-sonnet-5-6"), 1_000_000);
        assert_eq!(context_window("anthropic", "claude-haiku-5-5"), 1_000_000);
        assert_eq!(context_window("anthropic", "claude-opus-4-6"), 1_000_000);
        assert_eq!(context_window("anthropic", "claude-fable-5"), 500_000);
        assert_eq!(context_window("anthropic", "claude-sonnet-4-5"), 200_000);
        assert_eq!(
            context_window("anthropic", "claude-haiku-4-5-20251001"),
            200_000
        );
    }

    #[test]
    fn a_haiku_prompt_over_100k_is_priced_at_the_long_rate() {
        let pricing = model_info("anthropic", "claude-haiku-5-5").pricing;
        let short = pricing.cost_usd(100_000, 0, 1_000_000);
        assert!((short - (0.01 + 0.50)).abs() < 1e-9, "{short}");
        let long = pricing.cost_usd(100_001, 1, 1_000_000);
        let expected = 100_000.0 * 0.50 / 1e6 + 0.05 / 1e6 + 2.50;
        assert!((long - expected).abs() < 1e-9, "{long}");
        let sonnet = model_info("anthropic", "claude-sonnet-5-6").pricing;
        let wide = sonnet.cost_usd(900_000, 0, 0);
        assert!(
            (wide - 1.8).abs() < 1e-9,
            "a 1M model has no long rate: {wide}"
        );
    }

    #[test]
    fn known_families_get_their_window_and_price() {
        assert_eq!(
            context_window("opengateway", "deepseek/deepseek-v4.1-flash-eco"),
            128_000
        );
        assert_eq!(
            context_window("lumen-native", "deepseek/deepseek-v4.1-flash-eco"),
            128_000
        );
        assert_eq!(context_window("claude-cli", "opus"), 1_000_000);
        assert_eq!(context_window("codex-cli", "gpt-6.3-astra"), 400_000);
        assert_eq!(
            context_window("ollama", "llama3.2"),
            LOCAL_DEFAULT_CONTEXT_WINDOW
        );
        assert_eq!(
            context_window("opengateway", "unknown/model"),
            DEFAULT_CONTEXT_WINDOW
        );
        assert_eq!(family_for("claude-cli", "sonnet"), ModelFamily::Claude);
        assert_eq!(family_for("ollama", "qwen3"), ModelFamily::Llama);
        assert_eq!(
            family_for("opengateway", "deepseek/x"),
            ModelFamily::DeepSeek
        );
        assert_eq!(
            family_for("codex-cli", "gpt-6.3-astra"),
            ModelFamily::OpenAi
        );
    }

    #[test]
    fn local_pricing_bills_cached_reads_at_the_cached_rate() {
        let pricing = ModelPricing::new(2.0, 0.5, 8.0);
        // 1M input, half cached, 1M output: 0.5M uncached * 2 + 0.5M cached * 0.5 + 1M * 8 = 9.25.
        let cost = pricing.cost_usd(1_000_000, 500_000, 1_000_000);
        assert!((cost - 9.25).abs() < 1e-9, "cost={cost}");
        // Cached can never exceed total input.
        assert!((pricing.cost_usd(100, 500, 0) - 100.0 * 0.5 / 1e6).abs() < 1e-12);
        assert!(!UNPRICED.is_priced());
        assert!(DEEPSEEK_PRICING.is_priced());
    }

    #[test]
    fn cache_writes_are_billed_at_their_own_rate() {
        let sonnet = model_info("anthropic", "claude-sonnet-5-6").pricing;
        let written = sonnet.cost_usd_with_cache_write(1_000_000, 0, 1_000_000, 0);
        assert!((written - 2.5).abs() < 1e-9, "cost={written}");
        let mixed = sonnet.cost_usd_with_cache_write(1_000_000, 500_000, 900_000, 0);
        assert!((mixed - (0.05 + 0.5 * 2.5)).abs() < 1e-9, "cost={mixed}");
        let flat = DEEPSEEK_PRICING.cost_usd_with_cache_write(1_000_000, 0, 1_000_000, 0);
        assert!((flat - 0.28).abs() < 1e-9, "cost={flat}");
    }

    #[test]
    fn a_model_is_priced_by_its_own_id_and_not_a_shorter_or_later_one() {
        let price = |id: &str| {
            let pricing = model_info("opengateway", id).pricing;
            (pricing.input_per_mtok, pricing.cache_write_per_mtok)
        };
        assert_eq!(price("claude-opus-5-6"), (4.0, 5.0));
        assert_eq!(price("anthropic/claude-opus-5"), (5.0, 6.25));
        assert_eq!(price("claude-sonnet-4-5-20250929"), (3.0, 3.75));
        assert_eq!(price("anthropic/claude-sonnet-4.6"), (3.0, 3.75));
        assert_eq!(price("openai/gpt-6.3-astra"), (8.0, 10.0));
        assert_eq!(price("gpt-6-astra"), (10.0, 12.5));
        assert_eq!(price("gpt-5.6-terra"), (2.0, 2.5));
        assert_eq!(price("gpt-6-9-nova"), (0.0, 0.0), "no invented price");
        let thinking = |id: &str| claude_model(id).map(|model| model.thinking);
        assert_eq!(thinking("claude-opus-4-8"), Some(ClaudeThinking::Adaptive));
        assert_eq!(
            thinking("claude-haiku-4-5-20251001"),
            Some(ClaudeThinking::Budget)
        );
        assert_eq!(
            thinking("claude-opus-5-7"),
            None,
            "a later model is not this one"
        );
    }

    /// The priced walk-throughs on the vendors' own pages.
    #[test]
    fn costs_match_the_published_walkthroughs() {
        // Anthropic's session pricing walk-through: Opus 5.6, 50,000
        // input and 15,000 output tokens; then with 40,000 of the input read from the cache. The
        // page's totals add $0.08 of session runtime, which is not a token cost.
        let opus = model_info("anthropic", "claude-opus-5-6").pricing;
        assert!((opus.cost_usd(50_000, 0, 15_000) - (0.58 - 0.08)).abs() < 1e-9);
        assert!((opus.cost_usd(50_000, 40_000, 15_000) - (0.428 - 0.08)).abs() < 1e-9);
        // developers.openai.com/api/docs/guides/prompt-caching: at a 0.1x read rate, one write
        // and one full reuse cost 1.35x the prefix's ordinary input cost, one write and nine
        // reads 2.15x.
        let terra = model_info("openai", "gpt-5.6-terra").pricing;
        let prefix = 100_000;
        let ordinary = terra.cost_usd(prefix, 0, 0);
        let write = terra.cost_usd_with_cache_write(prefix, 0, prefix, 0);
        let read = terra.cost_usd(prefix, prefix, 0);
        assert!(((write + read) / ordinary - 1.35).abs() < 1e-9);
        assert!(((write + 9.0 * read) / ordinary - 2.15).abs() < 1e-9);
    }

    #[test]
    fn first_run_defaults_are_served_and_priced() {
        for provider in ["anthropic", "gemini"] {
            let defaults = crate::config::default_direct_models(provider);
            assert!(!defaults.is_empty());
            for (id, _) in defaults {
                assert!(retired_claude(&id).is_none(), "{id} is retired");
                assert!(
                    !["gemini-2.5-pro", "gemini-2.5-flash"].contains(&id.as_str()),
                    "{id} is deprecated"
                );
                assert!(model_info(provider, &id).pricing.is_priced(), "{id}");
                if provider == "anthropic" {
                    assert!(claude_model(&id).is_some(), "{id} has no request shape");
                }
            }
        }
    }

    #[test]
    fn a_missing_model_is_answered_with_what_to_do() {
        let missing = |provider: &str, model: &str| {
            let error = ProviderError::Status {
                status: 404,
                message: "model: not found".to_owned(),
                retry_after: None,
            };
            model_error(error, provider, model).to_string()
        };
        let retired = missing("anthropic", "claude-sonnet-4-5");
        assert!(retired.contains("404"), "{retired}");
        assert!(
            retired.contains("retired on 2026-11-30; choose claude-sonnet-5-6"),
            "{retired}"
        );
        // A custom base URL with a wrong path answers 404 for every model.
        let wrong_path = model_error(
            ProviderError::Status {
                status: 404,
                message: "404 page not found".to_owned(),
                retry_after: None,
            },
            "anthropic",
            "claude-sonnet-5-6",
        )
        .to_string();
        assert!(!wrong_path.contains("does not serve"), "{wrong_path}");
        let unknown = missing("gemini", "gemini-9");
        assert!(unknown.contains("does not serve gemini-9"), "{unknown}");
        assert!(unknown.contains("gemini-3.8-flash"), "{unknown}");
        assert!(retired_claude("claude-sonnet-4-6").is_none());
        assert!(retired_claude("claude-sonnet-4-20250514").is_some());
    }

    #[test]
    fn every_model_chat_prices_is_priced_for_external_usage_too() {
        for model in CLAUDE_MODELS {
            let chat = model_info("anthropic", model.id).pricing;
            assert!(chat.is_priced(), "{}", model.id);
            // External agents keep the long-prompt tier of the 200k window models.
            assert_eq!(
                table_price(model.id).map(ModelPricing::without_long_context),
                Some(chat.without_long_context()),
                "{}",
                model.id
            );
        }
    }

    #[test]
    fn output_reserve_stays_bounded_and_input_budget_positive() {
        assert_eq!(output_reserve(2_000), MIN_OUTPUT_RESERVE);
        assert_eq!(output_reserve(128_000), MAX_OUTPUT_RESERVE);
        assert_eq!(output_reserve(400_000), MAX_OUTPUT_RESERVE);
        assert_eq!(input_budget(128_000), 128_000 - MAX_OUTPUT_RESERVE);
        assert_eq!(input_budget(500), 1);
    }
}
