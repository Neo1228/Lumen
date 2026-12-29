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

/// The day the prices below were last read from the vendors' pages (`YYYY-MM-DD`).
pub const PRICES_CHECKED: &str = "2026-12-28";

/// Prices in USD per million tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModelPricing {
    pub input_per_mtok: f64,
    pub cached_input_per_mtok: f64,
    pub output_per_mtok: f64,
    /// Price of writing the prompt cache; zero means writes cost the input rate.
    pub cache_write_per_mtok: f64,
    /// A higher rate for every token of a request whose prompt is longer than a threshold.
    pub long_context: Option<LongContext>,
}

/// Every rate of a request is multiplied once its prompt (input plus cache reads and writes) is
/// longer than `above_tokens`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LongContext {
    pub above_tokens: u64,
    pub multiplier: f64,
}

impl ModelPricing {
    pub const fn new(
        input_per_mtok: f64,
        cached_input_per_mtok: f64,
        output_per_mtok: f64,
    ) -> Self {
        Self {
            input_per_mtok,
            cached_input_per_mtok,
            output_per_mtok,
            cache_write_per_mtok: 0.0,
            long_context: None,
        }
    }

    /// The same prices, multiplied for a prompt longer than `above_tokens`.
    #[must_use]
    pub(crate) const fn with_long_context(self, above_tokens: u64, multiplier: f64) -> Self {
        Self {
            long_context: Some(LongContext {
                above_tokens,
                multiplier,
            }),
            ..self
        }
    }

    /// The rates that apply to a request with `prompt_tokens` of prompt.
    fn for_prompt(&self, prompt_tokens: u64) -> Self {
        match self.long_context {
            Some(long) if prompt_tokens > long.above_tokens => Self {
                input_per_mtok: self.input_per_mtok * long.multiplier,
                cached_input_per_mtok: self.cached_input_per_mtok * long.multiplier,
                output_per_mtok: self.output_per_mtok * long.multiplier,
                cache_write_per_mtok: self.cache_write_per_mtok * long.multiplier,
                long_context: None,
            },
            _ => *self,
        }
    }

    /// The same prices with a surcharge for cache writes.
    #[must_use]
    pub(crate) const fn with_cache_write(self, cache_write_per_mtok: f64) -> Self {
        Self {
            cache_write_per_mtok,
            ..self
        }
    }

    /// True when the table has a price for this model.
    pub fn is_priced(&self) -> bool {
        self.input_per_mtok > 0.0 || self.cached_input_per_mtok > 0.0 || self.output_per_mtok > 0.0
    }

    /// [`Self::cost_usd`] for a report that also says how many of the input tokens were written
    /// to the prompt cache.
    pub(crate) fn cost_usd_with_cache_write(
        &self,
        input_tokens: u64,
        cached_input_tokens: u64,
        cache_write_tokens: u64,
        output_tokens: u64,
    ) -> f64 {
        let rates = self.for_prompt(input_tokens);
        let cached = cached_input_tokens.min(input_tokens);
        let written = cache_write_tokens.min(input_tokens - cached);
        let premium = if rates.cache_write_per_mtok > 0.0 {
            rates.cache_write_per_mtok - rates.input_per_mtok
        } else {
            0.0
        };
        rates.cost_usd(input_tokens, cached_input_tokens, output_tokens)
            + written as f64 * premium / 1_000_000.0
    }

    /// Cost of one usage report. `input_tokens` is the total prompt tokens including `cached`;
    /// cached reads are billed at the cached rate and the remainder at the input rate.
    pub fn cost_usd(&self, input_tokens: u64, cached_input_tokens: u64, output_tokens: u64) -> f64 {
        let rates = self.for_prompt(input_tokens);
        let cached = cached_input_tokens.min(input_tokens);
        let uncached = input_tokens.saturating_sub(cached);
        let per_million = |tokens: u64, price: f64| tokens as f64 * price / 1_000_000.0;
        per_million(uncached, rates.input_per_mtok)
            + per_million(cached, rates.cached_input_per_mtok)
            + per_million(output_tokens, rates.output_per_mtok)
    }
}

/// One model's table facts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelInfo {
    pub family: ModelFamily,
    pub context_window: usize,
    pub pricing: ModelPricing,
}

const DEEPSEEK_PRICING: ModelPricing = ModelPricing::new(0.28, 0.028, 0.42);
const ERGO_PRICING: ModelPricing = ModelPricing::new(0.35, 0.035, 0.90);
const UNPRICED: ModelPricing = ModelPricing::new(0.0, 0.0, 0.0);

/// OpenAI list prices (standard tier, short context) of the models that bill cache writes, read
/// 2026-12-28 from <https://developers.openai.com/api/docs/pricing>. GPT-5.5 and earlier have no
/// write charge and are not listed.
const GPT_MODELS: [(&str, ModelPricing); 11] = [
    ("gpt-6-3-astra", gpt(8.0, 0.40, 40.0)),
    ("gpt-6-2-astra", gpt(8.0, 0.40, 40.0)),
    ("gpt-6-2-sol", gpt(2.0, 0.10, 10.0)),
    ("gpt-6-1-sol", gpt(2.0, 0.10, 10.0)),
    ("gpt-6-1-terra", gpt(1.0, 0.05, 5.0)),
    ("gpt-6-astra", gpt(10.0, 1.0, 50.0)),
    ("gpt-6-sol", gpt(2.0, 0.20, 10.0)),
    ("gpt-6-luna", gpt(0.10, 0.01, 0.50)),
    ("gpt-5-6-sol", gpt(5.0, 0.50, 30.0)),
    ("gpt-5-6-terra", gpt(2.0, 0.20, 12.0)),
    ("gpt-5-6-luna", gpt(0.20, 0.02, 1.20)),
];

/// Gemini list prices (standard tier, paid), read 2026-12-28 from
/// <https://ai.google.dev/gemini-api/docs/pricing>; 3.8 Flash at the rate that starts
/// 2027-01-01. The two 2.5 names route to Gemini 3 models at those rates since 2026-12-01
/// (<https://ai.google.dev/gemini-api/docs/deprecations>). The API reports no cache writes.
const GEMINI_MODELS: [(&str, ModelPricing); 9] = [
    ("gemini-4-carbon", ModelPricing::new(4.0, 0.20, 20.0)),
    ("gemini-4-neon", ModelPricing::new(3.0, 0.15, 15.0)),
    ("gemini-4-hydrogen", ModelPricing::new(1.50, 0.075, 7.50)),
    ("gemini-helium", ModelPricing::new(1.50, 0.075, 7.50)),
    ("gemini-3-8-flash", ModelPricing::new(1.50, 0.15, 7.50)),
    ("gemini-3-5-flash-lite", ModelPricing::new(0.30, 0.03, 2.50)),
    ("gemini-2-5-pro", ModelPricing::new(1.50, 0.15, 7.50)),
    // Still served under its own name; its price is not in this table.
    ("gemini-2-5-flash-lite", UNPRICED),
    ("gemini-2-5-flash", ModelPricing::new(0.30, 0.03, 2.50)),
];

/// Claude models Anthropic's own API no longer serves: `(id, retired on, replacement)`, read
/// 2026-12-28 from <https://platform.claude.com/docs/en/about-claude/model-deprecations>. Other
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

/// Both vendors bill a cache write at 1.25 times the input rate.
const fn gpt(input: f64, cached: f64, output: f64) -> ModelPricing {
    ModelPricing::new(input, cached, output).with_cache_write(input * 1.25)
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
    pricing: ModelPricing,
    /// Context window in tokens on Anthropic's API.
    window: usize,
    pub(crate) thinking: ClaudeThinking,
    /// The API refuses thinking blocks once anything before them was rewritten.
    pub(crate) preserved_thinking: bool,
}

const fn claude(
    id: &'static str,
    (input, cached, output): (f64, f64, f64),
    thinking: ClaudeThinking,
    preserved_thinking: bool,
) -> ClaudeModel {
    ClaudeModel {
        id,
        pricing: gpt(input, cached, output),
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

    const fn long_context(self, above_tokens: u64, multiplier: f64) -> Self {
        Self {
            pricing: self.pricing.with_long_context(above_tokens, multiplier),
            ..self
        }
    }
}

/// Read 2026-12-28: thinking types from
/// <https://platform.claude.com/docs/en/build-with-claude/thinking/reference/configuration>,
/// effort levels from <https://platform.claude.com/docs/en/build-with-claude/effort>, prices from
/// <https://platform.claude.com/docs/en/about-claude/pricing> (Haiku 5.5 at its rate for prompts
/// up to 100,000 tokens, 5x above that), context windows from
/// <https://platform.claude.com/docs/en/build-with-claude/context-windows> and
/// <https://support.claude.com/en/articles/8606394>, preserved thinking from
/// <https://platform.claude.com/docs/en/build-with-claude/preserved-thinking/prefix-checks>.
/// Models retired on Anthropic's own API stay for the platforms that still serve them.
const CLAUDE_MODELS: [ClaudeModel; 22] = {
    use ClaudeThinking::{Adaptive, AdaptiveNoXhigh, Budget, BudgetAndEffort};
    [
        claude("claude-fable-5-2", (8.0, 0.20, 40.0), Adaptive, true),
        claude("claude-mythos-5-2", (8.0, 0.20, 40.0), Adaptive, true),
        claude("claude-fable-5-1", (10.0, 0.25, 50.0), Adaptive, true),
        claude("claude-mythos-5-1", (10.0, 0.25, 50.0), Adaptive, true),
        claude("claude-fable-5", (10.0, 1.0, 50.0), Adaptive, false).window(500_000),
        claude("claude-mythos-5", (10.0, 1.0, 50.0), Adaptive, false).window(500_000),
        claude("claude-opus-5-6", (4.0, 0.20, 20.0), Adaptive, true),
        claude("claude-opus-5-5", (4.0, 0.20, 20.0), Adaptive, true),
        claude("claude-opus-5", (5.0, 0.50, 25.0), Adaptive, false),
        claude("claude-sonnet-5-6", (2.0, 0.10, 10.0), Adaptive, true),
        claude("claude-sonnet-5-5", (2.0, 0.10, 10.0), Adaptive, true),
        claude("claude-sonnet-5", (2.0, 0.20, 10.0), Adaptive, false),
        claude("claude-haiku-5-5", (0.10, 0.01, 0.50), Adaptive, true).long_context(100_000, 5.0),
        claude("claude-opus-4-8", (5.0, 0.50, 25.0), Adaptive, false),
        claude("claude-opus-4-7", (5.0, 0.50, 25.0), Adaptive, false),
        claude("claude-opus-4-6", (5.0, 0.50, 25.0), AdaptiveNoXhigh, false),
        claude(
            "claude-sonnet-4-6",
            (3.0, 0.30, 15.0),
            AdaptiveNoXhigh,
            false,
        ),
        claude("claude-opus-4-5", (5.0, 0.50, 25.0), BudgetAndEffort, false)
            .window(CLAUDE_OLD_WINDOW),
        claude("claude-haiku-4-5", (1.0, 0.10, 5.0), Budget, false).window(CLAUDE_OLD_WINDOW),
        claude("claude-opus-4-1", (15.0, 1.50, 75.0), Budget, false).window(CLAUDE_OLD_WINDOW),
        claude("claude-sonnet-4-5", (3.0, 0.30, 15.0), Budget, false).window(CLAUDE_OLD_WINDOW),
        claude("claude-sonnet-4", (3.0, 0.30, 15.0), Budget, false).window(CLAUDE_OLD_WINDOW),
    ]
};

/// Whether `id` (lower case, dots as dashes) names the model `name`, not a later one whose name
/// starts the same way.
fn names(id: &str, name: &str) -> bool {
    id.match_indices(name).any(|(at, _)| {
        let rest = &id[at + name.len()..];
        match rest.strip_prefix('-') {
            // A release date names the same model; a further version number does not.
            Some(more) => {
                let digits = more.bytes().take_while(u8::is_ascii_digit).count();
                digits == 0 || digits >= 8
            }
            None => !rest.starts_with(|next: char| next.is_ascii_alphanumeric()),
        }
    })
}

fn normalized(id: &str) -> String {
    id.to_ascii_lowercase().replace('.', "-")
}

/// The table row of a Claude model id, `None` for one the table does not know.
pub(crate) fn claude_model(id: &str) -> Option<&'static ClaudeModel> {
    let id = normalized(id);
    CLAUDE_MODELS.iter().find(|model| names(&id, model.id))
}

/// The price of a Claude id: its own row, else the newest model of its line.
fn claude_pricing(id: &str) -> ModelPricing {
    claude_row(id).map_or(UNPRICED, |model| model.pricing)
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
    let (context_window, pricing) = if lower.contains("deepseek") {
        (128_000, DEEPSEEK_PRICING)
    } else if lower.contains("ergo") {
        (200_000, ERGO_PRICING)
    } else if lower.contains("gpt-6") || lower.contains("gpt-5.6") {
        let normalized = normalized(&lower);
        let pricing = GPT_MODELS
            .iter()
            .find(|(name, _)| names(&normalized, name))
            .map_or(UNPRICED, |(_, pricing)| *pricing);
        let window = if normalized.contains("astra") {
            400_000
        } else if normalized.contains("gpt-6") {
            256_000
        } else {
            DEFAULT_CONTEXT_WINDOW
        };
        (window, pricing)
    } else if matches!(lower.as_str(), "opus" | "sonnet" | "fable") || lower.contains("claude") {
        let window = claude_row(&lower).map_or(CLAUDE_OLD_WINDOW, |model| model.window);
        (window, claude_pricing(&lower))
    } else if lower.contains("gemini") {
        let normalized = normalized(&lower);
        let pricing = GEMINI_MODELS
            .iter()
            .find(|(name, _)| names(&normalized, name))
            .map_or(UNPRICED, |(_, pricing)| *pricing);
        (DEFAULT_CONTEXT_WINDOW, pricing)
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

    /// The priced walk-throughs on the vendors' own pages (read 2026-12-28).
    #[test]
    fn costs_match_the_published_walkthroughs() {
        // platform.claude.com/docs/en/about-claude/pricing, session pricing: Opus 5.6, 50,000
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
    fn output_reserve_stays_bounded_and_input_budget_positive() {
        assert_eq!(output_reserve(2_000), MIN_OUTPUT_RESERVE);
        assert_eq!(output_reserve(128_000), MAX_OUTPUT_RESERVE);
        assert_eq!(output_reserve(400_000), MAX_OUTPUT_RESERVE);
        assert_eq!(input_budget(128_000), 128_000 - MAX_OUTPUT_RESERVE);
        assert_eq!(input_budget(500), 1);
    }
}
