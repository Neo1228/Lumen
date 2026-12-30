//! The one price table: USD per million tokens, used by chat and by the usage of external agents.
//!
//! A model outside the table has no price; callers never invent one.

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
    /// Price of a one hour cache write; zero means the ordinary write price.
    pub cache_write_1h_per_mtok: f64,
    /// A higher rate for every token of a request whose prompt is longer than a threshold.
    pub long_context: Option<LongContext>,
}

/// Rates of a request are multiplied once its prompt (input plus cache reads and writes) is
/// longer than `above_tokens`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LongContext {
    pub above_tokens: u64,
    /// Applied to input, cache reads and cache writes.
    pub input_multiplier: f64,
    pub output_multiplier: f64,
}

/// Token counts of a transcript; `input` excludes cache reads and writes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Billable {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    /// All cache writes, one hour ones included.
    pub cache_write: u64,
    pub cache_write_1h: u64,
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
            cache_write_1h_per_mtok: 0.0,
            long_context: None,
        }
    }

    /// The same prices with a surcharge for cache writes.
    #[must_use]
    pub const fn with_cache_write(self, cache_write_per_mtok: f64) -> Self {
        Self {
            cache_write_per_mtok,
            ..self
        }
    }

    const fn with_long_context(
        self,
        above_tokens: u64,
        input_multiplier: f64,
        output_multiplier: f64,
    ) -> Self {
        Self {
            long_context: Some(LongContext {
                above_tokens,
                input_multiplier,
                output_multiplier,
            }),
            ..self
        }
    }

    /// The same prices without the long-prompt tier, for totals summed over many requests.
    #[must_use]
    pub const fn without_long_context(self) -> Self {
        Self {
            long_context: None,
            ..self
        }
    }

    /// The rates that apply to a request with `prompt_tokens` of prompt.
    fn for_prompt(&self, prompt_tokens: u64) -> Self {
        match self.long_context {
            Some(long) if prompt_tokens > long.above_tokens => Self {
                input_per_mtok: self.input_per_mtok * long.input_multiplier,
                cached_input_per_mtok: self.cached_input_per_mtok * long.input_multiplier,
                output_per_mtok: self.output_per_mtok * long.output_multiplier,
                cache_write_per_mtok: self.cache_write_per_mtok * long.input_multiplier,
                cache_write_1h_per_mtok: self.cache_write_1h_per_mtok * long.input_multiplier,
                long_context: None,
            },
            _ => *self,
        }
    }

    /// True when the table has a price for this model.
    pub fn is_priced(&self) -> bool {
        self.input_per_mtok > 0.0 || self.cached_input_per_mtok > 0.0 || self.output_per_mtok > 0.0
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

    /// [`Self::cost_usd`] for a report that also says how many of the input tokens were written
    /// to the prompt cache.
    pub fn cost_usd_with_cache_write(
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

    /// Cost of transcript token counts, one hour cache writes at their own rate.
    pub fn transcript_cost_usd(&self, tokens: &Billable) -> f64 {
        let rates = self.for_prompt(tokens.input + tokens.cache_read + tokens.cache_write);
        let write = if rates.cache_write_per_mtok > 0.0 {
            rates.cache_write_per_mtok
        } else {
            rates.input_per_mtok
        };
        let write_1h = if rates.cache_write_1h_per_mtok > 0.0 {
            rates.cache_write_1h_per_mtok
        } else {
            write
        };
        let hour = tokens.cache_write_1h.min(tokens.cache_write);
        (tokens.input as f64 * rates.input_per_mtok
            + tokens.output as f64 * rates.output_per_mtok
            + tokens.cache_read as f64 * rates.cached_input_per_mtok
            + (tokens.cache_write - hour) as f64 * write
            + hour as f64 * write_1h)
            / 1_000_000.0
    }
}

pub const DEEPSEEK: ModelPricing = ModelPricing::new(0.28, 0.028, 0.42);
pub const ERGO: ModelPricing = ModelPricing::new(0.35, 0.035, 0.90);
const UNPRICED: ModelPricing = ModelPricing::new(0.0, 0.0, 0.0);

/// Anthropic bills a cache write at 1.25 times the input rate, a one hour write at twice.
const fn claude(input: f64, cached: f64, output: f64) -> ModelPricing {
    let mut pricing = ModelPricing::new(input, cached, output).with_cache_write(input * 1.25);
    pricing.cache_write_1h_per_mtok = input * 2.0;
    pricing
}

/// OpenAI bills a cache write at 1.25 times the input rate (GPT-5.6 and later only).
const fn gpt(input: f64, cached: f64, output: f64) -> ModelPricing {
    ModelPricing::new(input, cached, output).with_cache_write(input * 1.25)
}

/// Claude rows by [`normalize_claude_model`] key. Retired models stay for old transcripts and
/// for the platforms that still serve them.
const CLAUDE_MODELS: [(&str, ModelPricing); 26] = [
    ("claude-fable-5-2", claude(8.0, 0.20, 40.0)),
    ("claude-mythos-5-2", claude(8.0, 0.20, 40.0)),
    ("claude-fable-5-1", claude(10.0, 0.25, 50.0)),
    ("claude-mythos-5-1", claude(10.0, 0.25, 50.0)),
    ("claude-fable-5", claude(10.0, 1.0, 50.0)),
    ("claude-mythos-5", claude(10.0, 1.0, 50.0)),
    ("claude-opus-5-6", claude(4.0, 0.20, 20.0)),
    ("claude-opus-5-5", claude(4.0, 0.20, 20.0)),
    ("claude-opus-5", claude(5.0, 0.50, 25.0)),
    ("claude-opus-4-8", claude(5.0, 0.50, 25.0)),
    ("claude-opus-4-7", claude(5.0, 0.50, 25.0)),
    ("claude-opus-4-6", claude(5.0, 0.50, 25.0)),
    ("claude-opus-4-5", claude(5.0, 0.50, 25.0)),
    ("claude-opus-4-1", claude(15.0, 1.50, 75.0)),
    ("claude-opus-4", claude(15.0, 1.50, 75.0)),
    ("claude-sonnet-5-6", claude(2.0, 0.10, 10.0)),
    ("claude-sonnet-5-5", claude(2.0, 0.10, 10.0)),
    ("claude-sonnet-5", claude(2.0, 0.20, 10.0)),
    ("claude-sonnet-4-6", claude(3.0, 0.30, 15.0)),
    (
        "claude-sonnet-4-5",
        claude(3.0, 0.30, 15.0).with_long_context(200_000, 2.0, 1.5),
    ),
    (
        "claude-sonnet-4",
        claude(3.0, 0.30, 15.0).with_long_context(200_000, 2.0, 1.5),
    ),
    ("claude-sonnet-3-7", claude(3.0, 0.30, 15.0)),
    ("claude-sonnet-3-5", claude(3.0, 0.30, 15.0)),
    (
        "claude-haiku-5-5",
        claude(0.10, 0.01, 0.50).with_long_context(100_000, 5.0, 5.0),
    ),
    ("claude-haiku-4-5", claude(1.0, 0.10, 5.0)),
    ("claude-haiku-3-5", claude(0.8, 0.08, 4.0)),
];

/// Claude 3 Haiku does not follow the 1.25 times write rule.
const CLAUDE_HAIKU_3: ModelPricing = {
    let mut pricing = claude(0.25, 0.03, 1.25);
    pricing.cache_write_per_mtok = 0.3;
    pricing
};

/// Models named inside longer ids (vendor prefixes, dates, reasoning tiers). Order matters:
/// a longer name stands before a shorter one that also matches it.
const NAMED_MODELS: [(&str, ModelPricing); 20] = [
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
    // Gemini, standard paid tier; 3.8 Flash at the rate that starts 2027-01-01. The API
    // reports no cache writes.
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

const fn long_gpt(input: f64, cached: f64, output: f64) -> ModelPricing {
    ModelPricing::new(input, cached, output).with_long_context(272_000, 2.0, 1.5)
}

/// GPT-5.5 and earlier, by [`normalize_codex_model`] key with dashes. No write charge.
const CODEX_MODELS: [(&str, ModelPricing); 16] = [
    ("gpt-5", ModelPricing::new(1.25, 0.125, 10.0)),
    ("gpt-5-1", ModelPricing::new(1.25, 0.125, 10.0)),
    ("gpt-5-1-codex", ModelPricing::new(1.25, 0.125, 10.0)),
    ("gpt-5-1-codex-max", ModelPricing::new(1.25, 0.125, 10.0)),
    ("gpt-5-1-codex-mini", ModelPricing::new(0.25, 0.025, 2.0)),
    ("gpt-5-2", ModelPricing::new(1.75, 0.175, 14.0)),
    ("gpt-5-2-codex", ModelPricing::new(1.75, 0.175, 14.0)),
    ("gpt-5-2-pro", ModelPricing::new(21.0, 21.0, 168.0)),
    ("gpt-5-3", ModelPricing::new(1.75, 0.175, 14.0)),
    ("gpt-5-3-codex", ModelPricing::new(1.75, 0.175, 14.0)),
    ("gpt-5-3-codex-spark", ModelPricing::new(1.75, 0.175, 14.0)),
    ("gpt-5-4", long_gpt(2.5, 0.25, 15.0)),
    ("gpt-5-4-mini", ModelPricing::new(0.75, 0.075, 4.5)),
    ("gpt-5-4-nano", ModelPricing::new(0.2, 0.02, 1.25)),
    ("gpt-5-4-pro", long_gpt(30.0, 30.0, 180.0)),
    ("gpt-5-5", long_gpt(5.0, 0.5, 30.0)),
];

const GPT_5_5_PRO: ModelPricing = long_gpt(30.0, 30.0, 180.0);

/// Whether `id` (lower case, dots as dashes) names the model `name`, not a later one whose name
/// starts the same way.
pub fn names_model(id: &str, name: &str) -> bool {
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

/// The price of a model id as any agent or provider spells it, `None` when the table has none.
pub fn price(model: &str) -> Option<ModelPricing> {
    let lower = model.trim().to_ascii_lowercase();
    let dashed = lower.replace('.', "-");
    if dashed.contains("deepseek") {
        return Some(DEEPSEEK);
    }
    if dashed.contains("ergo") {
        return Some(ERGO);
    }
    let found = |rows: &[(&str, ModelPricing)], key: &str| {
        rows.iter()
            .find(|(name, _)| *name == key)
            .map(|(_, pricing)| *pricing)
    };
    if let Some(key) = normalize_claude_model(&lower) {
        return found(&CLAUDE_MODELS, &key)
            .or_else(|| (key == "claude-haiku-3").then_some(CLAUDE_HAIKU_3));
    }
    if let Some((_, pricing)) = NAMED_MODELS
        .iter()
        .find(|(name, _)| names_model(&dashed, name))
    {
        return Some(*pricing).filter(ModelPricing::is_priced);
    }
    let bare = lower.rsplit('/').next().unwrap_or(&lower);
    let key = normalize_codex_model(bare)?.replace('.', "-");
    found(&CODEX_MODELS, &key).or_else(|| (key == "gpt-5-5-pro").then_some(GPT_5_5_PRO))
}

/// Normalise a Claude model name to its table key.
pub fn normalize_claude_model(model: &str) -> Option<String> {
    let lower = model.trim().to_ascii_lowercase().replace('.', "-");
    let lower = lower.rsplit('/').next().unwrap_or_default();
    // An 8 digit part is a release date, not a minor version.
    fn minor<'a>(part: Option<&&'a str>) -> Option<&'a str> {
        part.copied()
            .filter(|minor| *minor != "0" && minor.len() < 8)
            .filter(|minor| minor.bytes().all(|byte| byte.is_ascii_digit()))
    }
    let key = |family: &str, major: &str, part: Option<&str>| match part {
        Some(part) => format!("claude-{family}-{major}-{part}"),
        None => format!("claude-{family}-{major}"),
    };
    for family in ["opus", "sonnet", "haiku", "fable", "mythos"] {
        let marker = format!("claude-{family}-");
        if let Some(pos) = lower.find(&marker) {
            let digits: Vec<&str> = lower[pos + marker.len()..]
                .split(['-', '_'])
                .take_while(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
                .collect();
            if let Some(major) = digits.first() {
                return Some(key(family, major, minor(digits.get(1))));
            }
        }
        // Legacy order: `claude-3-5-sonnet-20241022`.
        if let Some(pos) = lower.find(&format!("-{family}"))
            && let Some((_, version)) = lower[..pos].split_once("claude-")
        {
            let digits: Vec<&str> = version.split(['-', '_']).collect();
            if let Some(major) = digits.first() {
                return Some(key(family, major, minor(digits.get(1))));
            }
        }
    }
    None
}

/// Normalise a Codex model name: strip reasoning tier suffixes and dated snapshots.
pub fn normalize_codex_model(model: &str) -> Option<String> {
    let mut lower = model.trim().to_ascii_lowercase();
    if let (Some(open), Some(close)) = (lower.rfind('('), lower.rfind(')'))
        && close > open
    {
        let tier = lower[open + 1..close].trim();
        if matches!(
            tier,
            "minimal" | "low" | "medium" | "high" | "xhigh" | "auto" | "none" | "max" | "ultra"
        ) {
            lower = lower[..open].trim().to_owned();
        }
    }
    let tiers = [
        "-minimal", "-low", "-medium", "-high", "-xhigh", "-auto", "-none",
    ];
    for _ in 0..4 {
        if let Some(tier) = tiers.iter().find(|tier| lower.ends_with(**tier)) {
            lower.truncate(lower.len() - tier.len());
        } else {
            break;
        }
    }
    if lower.len() > 11 && lower.is_char_boundary(lower.len() - 11) {
        let tail = &lower[lower.len() - 11..];
        if tail.starts_with('-')
            && tail[1..].chars().filter(|ch| ch.is_ascii_digit()).count() >= 6
            && tail.chars().filter(|ch| *ch == '-').count() == 3
        {
            lower.truncate(lower.len() - 11);
        }
    }
    if lower.is_empty() {
        return None;
    }
    if lower == "gpt-5" || lower == "gpt-5-codex" {
        return Some("gpt-5".to_owned());
    }
    const PREFIXED: &[&str] = &[
        "gpt-5.1-codex-max",
        "gpt-5.1-codex-mini",
        "gpt-5.1-codex",
        "gpt-5.1",
        "gpt-5.2-pro",
        "gpt-5.2-codex",
        "gpt-5.2",
        "gpt-5.3-codex-spark",
        "gpt-5.3-codex",
        "gpt-5.3",
        "gpt-5.4-mini",
        "gpt-5.4-nano",
        "gpt-5.4-pro",
        "gpt-5.4",
        "gpt-5.5-pro",
        "gpt-5.5",
    ];
    for key in PREFIXED {
        if lower == *key || lower.starts_with(&format!("{key}-")) {
            return Some((*key).to_owned());
        }
    }
    Some(lower)
}

/// `microusd` as dollars and cents, rounded half up.
#[must_use]
pub fn usd(microusd: u64) -> String {
    let cents = microusd.saturating_add(5_000) / 10_000;
    format!("${}.{:02}", cents / 100, cents % 100)
}

/// A price in dollars as the app shows it: [`usd`], with four places below a cent.
#[must_use]
pub fn format_usd(dollars: f64) -> String {
    if dollars > 0.0 && dollars < 0.01 {
        format!("${dollars:.4}")
    } else {
        // The cast saturates, so a negative or unreadable price shows as nothing spent.
        usd((dollars * 1_000_000.0).round() as u64)
    }
}

#[cfg(test)]
mod money_tests {
    use super::{format_usd, usd};

    #[test]
    fn money_is_shown_one_way() {
        assert_eq!(usd(1_500_000), "$1.50");
        assert_eq!(usd(u64::MAX), "$18446744073709.55");
        for (dollars, shown) in [
            (0.0, "$0.00"),
            (0.0043, "$0.0043"),
            (0.01, "$0.01"),
            (1.5, "$1.50"),
            (1234.567, "$1234.57"),
            (-1.0, "$0.00"),
            (f64::NAN, "$0.00"),
        ] {
            assert_eq!(format_usd(dollars), shown, "{dollars}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_found_however_the_id_is_spelled() {
        let input = |id: &str| price(id).map(|pricing| pricing.input_per_mtok);
        for (id, rate) in [
            ("claude-sonnet-5-6", 2.0),
            ("anthropic/claude-opus-5.6", 4.0),
            ("claude-sonnet-4-20250514", 3.0),
            ("claude-fable-5-2", 8.0),
            ("claude-3-haiku-20240307", 0.25),
            ("openai/gpt-6.3-astra", 8.0),
            ("gpt-5.4-codex-high", 2.5),
            ("gemini-2.5-flash", 0.30),
        ] {
            assert_eq!(input(id), Some(rate), "{id}");
        }
        for id in [
            "claude-opus-5-7",
            "gpt-6-9-nova",
            "gemini-2.5-flash-lite",
            "llama3.2",
            "",
        ] {
            assert_eq!(input(id), None, "{id}");
        }
    }
}
