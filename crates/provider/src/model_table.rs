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

/// Prices in USD per million tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModelPricing {
    pub input_per_mtok: f64,
    pub cached_input_per_mtok: f64,
    pub output_per_mtok: f64,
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
        }
    }

    /// True when the table has a price for this model.
    pub fn is_priced(&self) -> bool {
        self.input_per_mtok > 0.0 || self.cached_input_per_mtok > 0.0 || self.output_per_mtok > 0.0
    }

    /// Cost of one usage report. `input_tokens` is the total prompt tokens including `cached`;
    /// cached reads are billed at the cached rate and the remainder at the input rate. Cache
    /// creation tokens are part of the uncached remainder in this table.
    pub fn cost_usd(&self, input_tokens: u64, cached_input_tokens: u64, output_tokens: u64) -> f64 {
        let cached = cached_input_tokens.min(input_tokens);
        let uncached = input_tokens.saturating_sub(cached);
        let per_million = |tokens: u64, price: f64| tokens as f64 * price / 1_000_000.0;
        per_million(uncached, self.input_per_mtok)
            + per_million(cached, self.cached_input_per_mtok)
            + per_million(output_tokens, self.output_per_mtok)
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
const GPT_ASTRA_PRICING: ModelPricing = ModelPricing::new(2.50, 0.25, 10.0);
const GPT_LUNA_PRICING: ModelPricing = ModelPricing::new(0.50, 0.05, 2.0);
const OPUS_PRICING: ModelPricing = ModelPricing::new(15.0, 1.50, 75.0);
const SONNET_PRICING: ModelPricing = ModelPricing::new(3.0, 0.30, 15.0);
const UNPRICED: ModelPricing = ModelPricing::new(0.0, 0.0, 0.0);

/// Classify a model id into the estimator family. Provider names are used only as a hint.
pub fn family_for(provider: &str, id: &str) -> ModelFamily {
    let lower = id.to_ascii_lowercase();
    let provider = provider.to_ascii_lowercase();
    if lower.contains("deepseek")
        || lower.contains("claude")
        || provider == "claude-cli"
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
        || provider == "codex-cli"
    {
        ModelFamily::OpenAi
    } else if lower.contains("llama")
        || lower.contains("qwen")
        || lower.contains("mistral")
        || lower.contains("gemma")
        || provider == "ollama"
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
    } else if lower.contains("gpt-6.3-astra") || lower.contains("gpt-6-astra") {
        (400_000, GPT_ASTRA_PRICING)
    } else if lower.contains("gpt-6-luna") || lower.contains("gpt-6") {
        (256_000, GPT_LUNA_PRICING)
    } else if matches!(lower.as_str(), "opus" | "sonnet" | "fable") || lower.contains("claude") {
        if lower.contains("opus") {
            (200_000, OPUS_PRICING)
        } else {
            (200_000, SONNET_PRICING)
        }
    } else if provider == "ollama" {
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
    fn known_families_get_their_window_and_price() {
        assert_eq!(
            context_window("opengateway", "deepseek/deepseek-v4.1-flash-eco"),
            128_000
        );
        assert_eq!(
            context_window("lumen-native", "deepseek/deepseek-v4.1-flash-eco"),
            128_000
        );
        assert_eq!(context_window("claude-cli", "opus"), 200_000);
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
    fn output_reserve_stays_bounded_and_input_budget_positive() {
        assert_eq!(output_reserve(2_000), MIN_OUTPUT_RESERVE);
        assert_eq!(output_reserve(128_000), MAX_OUTPUT_RESERVE);
        assert_eq!(output_reserve(400_000), MAX_OUTPUT_RESERVE);
        assert_eq!(input_budget(128_000), 128_000 - MAX_OUTPUT_RESERVE);
        assert_eq!(input_budget(500), 1);
    }
}
