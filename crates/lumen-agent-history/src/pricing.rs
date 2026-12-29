//! Token price tables and estimated cost for external agents' sessions.
//!
//! Rates are USD per million tokens. Unknown model versions stay unpriced and are reported as
//! such instead of guessed.

use serde::{Deserialize, Serialize};

/// Billable token counts of one request or rollup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenCounts {
    /// Fresh input tokens (cache reads and writes excluded).
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    /// 5-minute TTL cache writes.
    pub cache_write: u64,
    /// 1-hour TTL cache writes (included in `cache_write`).
    pub cache_write_1h: u64,
    /// Reasoning tokens (included in `output` where the provider reports both).
    pub reasoning: u64,
}

impl TokenCounts {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }

    pub fn add(&mut self, other: Self) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.cache_write_1h += other.cache_write_1h;
        self.reasoning += other.reasoning;
    }
}

/// Claude per-token rates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClaudeRates {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub cache_write_1h: f64,
}

/// Long-context rates applied to the whole request above a prompt threshold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClaudeLongContext {
    pub threshold_tokens: u64,
    pub rates: ClaudeRates,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClaudePricing {
    pub rates: ClaudeRates,
    pub long_context: Option<ClaudeLongContext>,
}

/// Codex per-token rates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CodexRates {
    pub input: f64,
    pub cached_input: f64,
    pub output: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CodexPricing {
    pub rates: CodexRates,
    pub long_context: Option<CodexRates>,
}

/// Long-context threshold for Codex models that define long-context rates.
pub(crate) const CODEX_LONG_CONTEXT_THRESHOLD: u64 = 272_000;

/// Cost estimate for one model/token tuple.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CostEstimate {
    pub usd: f64,
    /// False when the model is not in the price table.
    pub priced: bool,
}

const fn opus_4(threshold: u64) -> ClaudeLongContext {
    ClaudeLongContext {
        threshold_tokens: threshold,
        rates: ClaudeRates {
            input: 6.0,
            output: 22.5,
            cache_read: 0.6,
            cache_write: 7.5,
            cache_write_1h: 12.0,
        },
    }
}

fn claude_table() -> &'static [(&'static str, ClaudePricing)] {
    static TABLE: &[(&str, ClaudePricing)] = &[
        (
            "claude-opus-5-5",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 4.0,
                    output: 20.0,
                    cache_read: 0.2,
                    cache_write: 5.0,
                    cache_write_1h: 8.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-opus-5",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 5.0,
                    output: 25.0,
                    cache_read: 0.5,
                    cache_write: 6.25,
                    cache_write_1h: 10.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-sonnet-5-5",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 2.0,
                    output: 10.0,
                    cache_read: 0.1,
                    cache_write: 2.5,
                    cache_write_1h: 4.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-sonnet-5",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 2.0,
                    output: 10.0,
                    cache_read: 0.2,
                    cache_write: 2.5,
                    cache_write_1h: 4.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-opus-4-8",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 5.0,
                    output: 25.0,
                    cache_read: 0.5,
                    cache_write: 6.25,
                    cache_write_1h: 10.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-opus-4-7",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 5.0,
                    output: 25.0,
                    cache_read: 0.5,
                    cache_write: 6.25,
                    cache_write_1h: 10.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-opus-4-6",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 5.0,
                    output: 25.0,
                    cache_read: 0.5,
                    cache_write: 6.25,
                    cache_write_1h: 10.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-opus-4-5",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 5.0,
                    output: 25.0,
                    cache_read: 0.5,
                    cache_write: 6.25,
                    cache_write_1h: 10.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-opus-4-1",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 15.0,
                    output: 75.0,
                    cache_read: 1.5,
                    cache_write: 18.75,
                    cache_write_1h: 30.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-opus-4",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 15.0,
                    output: 75.0,
                    cache_read: 1.5,
                    cache_write: 18.75,
                    cache_write_1h: 30.0,
                },
                long_context: None,
            },
        ),
        (
            "claude-sonnet-4-6",
            ClaudePricing {
                rates: ClaudeRates {
                    input: 3.0,
                    output: 15.0,
                    cache_read: 0.3,
                    cache_write: 3.75,
                    cache_write_1h: 6.0,
                },
                long_context: None,
            },
        ),
    ];
    TABLE
}

fn claude_sonnet_4() -> ClaudePricing {
    ClaudePricing {
        rates: ClaudeRates {
            input: 3.0,
            output: 15.0,
            cache_read: 0.3,
            cache_write: 3.75,
            cache_write_1h: 6.0,
        },
        long_context: Some(ClaudeLongContext {
            threshold_tokens: 200_000,
            rates: ClaudeRates {
                input: 6.0,
                output: 22.5,
                cache_read: 0.6,
                cache_write: 7.5,
                cache_write_1h: 12.0,
            },
        }),
    }
}

/// Normalise a Claude model name to its table key.
pub fn normalize_claude_model(model: &str) -> Option<String> {
    let lower = model.trim().to_ascii_lowercase().replace('.', "-");
    if lower.is_empty() {
        return None;
    }
    let families = ["opus", "sonnet", "haiku"];
    for family in families {
        if let Some(pos) = lower.find(&format!("claude-{family}-")) {
            let rest = &lower[pos + format!("claude-{family}-").len()..];
            let digits: Vec<&str> = rest
                .split(['-', '_'])
                .take_while(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
                .collect();
            if let (Some(major), minor) = (digits.first(), digits.get(1)) {
                let key = match minor {
                    Some(minor) if *minor != "0" => format!("claude-{family}-{major}-{minor}"),
                    _ => format!("claude-{family}-{major}"),
                };
                return Some(key);
            }
        }
        // Legacy order: `claude-3-5-sonnet-20241022`.
        if let Some(pos) = lower.find(&format!("-{family}")) {
            let prefix = &lower[..pos];
            if let Some(version) = prefix.strip_prefix("claude-") {
                let digits: Vec<&str> = version.split(['-', '_']).collect();
                if let Some(major) = digits.first() {
                    let key = match digits.get(1) {
                        Some(minor) if *minor != "0" => format!("claude-{family}-{major}-{minor}"),
                        _ => format!("claude-{family}-{major}"),
                    };
                    return Some(key);
                }
            }
        }
    }
    None
}

/// Look up Claude pricing for a model name, if priced.
pub fn claude_pricing(model: &str) -> Option<ClaudePricing> {
    let key = normalize_claude_model(model)?;
    if let Some((_, pricing)) = claude_table().iter().find(|(name, _)| *name == key) {
        return Some(*pricing);
    }
    match key.as_str() {
        "claude-sonnet-4-5" | "claude-sonnet-4" => Some(claude_sonnet_4()),
        "claude-sonnet-3-7" | "claude-sonnet-3-5" => Some(ClaudePricing {
            rates: ClaudeRates {
                input: 3.0,
                output: 15.0,
                cache_read: 0.3,
                cache_write: 3.75,
                cache_write_1h: 6.0,
            },
            long_context: None,
        }),
        "claude-haiku-5-5" => Some(ClaudePricing {
            rates: ClaudeRates {
                input: 0.1,
                output: 0.5,
                cache_read: 0.01,
                cache_write: 0.125,
                cache_write_1h: 0.2,
            },
            long_context: Some(ClaudeLongContext {
                threshold_tokens: 100_000,
                rates: ClaudeRates {
                    input: 0.5,
                    output: 2.5,
                    cache_read: 0.05,
                    cache_write: 0.625,
                    cache_write_1h: 1.0,
                },
            }),
        }),
        "claude-haiku-4-5" => Some(ClaudePricing {
            rates: ClaudeRates {
                input: 1.0,
                output: 5.0,
                cache_read: 0.1,
                cache_write: 1.25,
                cache_write_1h: 2.0,
            },
            long_context: None,
        }),
        "claude-haiku-3-5" => Some(ClaudePricing {
            rates: ClaudeRates {
                input: 0.8,
                output: 4.0,
                cache_read: 0.08,
                cache_write: 1.0,
                cache_write_1h: 1.6,
            },
            long_context: None,
        }),
        "claude-haiku-3" => Some(ClaudePricing {
            rates: ClaudeRates {
                input: 0.25,
                output: 1.25,
                cache_read: 0.03,
                cache_write: 0.3,
                cache_write_1h: 0.5,
            },
            long_context: None,
        }),
        _ => {
            let _ = opus_4;
            None
        }
    }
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
    if lower.len() > 11 {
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

const fn codex(input: f64, cached_input: f64, output: f64) -> CodexRates {
    CodexRates {
        input,
        cached_input,
        output,
    }
}

/// Look up Codex pricing for a model name, if priced.
pub(crate) fn codex_pricing(model: &str) -> Option<CodexPricing> {
    let key = normalize_codex_model(model)?;
    let (rates, long_context) = match key.as_str() {
        "gpt-5" | "gpt-5.1" | "gpt-5.1-codex" | "gpt-5.1-codex-max" => {
            (codex(1.25, 0.125, 10.0), None)
        }
        "gpt-5.1-codex-mini" => (codex(0.25, 0.025, 2.0), None),
        "gpt-5.2" | "gpt-5.2-codex" | "gpt-5.3" | "gpt-5.3-codex" | "gpt-5.3-codex-spark" => {
            (codex(1.75, 0.175, 14.0), None)
        }
        "gpt-5.2-pro" => (codex(21.0, 21.0, 168.0), None),
        "gpt-5.4-mini" => (codex(0.75, 0.075, 4.5), None),
        "gpt-5.4-nano" => (codex(0.2, 0.02, 1.25), None),
        "gpt-5.4-pro" => (codex(30.0, 30.0, 180.0), Some(codex(60.0, 60.0, 270.0))),
        "gpt-5.4" => (codex(2.5, 0.25, 15.0), Some(codex(5.0, 0.5, 22.5))),
        "gpt-5.5-pro" => (codex(30.0, 30.0, 180.0), Some(codex(60.0, 60.0, 270.0))),
        "gpt-5.5" => (codex(5.0, 0.5, 30.0), Some(codex(10.0, 1.0, 45.0))),
        _ => return None,
    };
    Some(CodexPricing {
        rates,
        long_context,
    })
}

/// Estimated Claude request cost in USD. Returns `priced = false` for unknown models.
pub fn estimate_claude_cost(model: &str, tokens: &TokenCounts) -> CostEstimate {
    let Some(pricing) = claude_pricing(model) else {
        return CostEstimate {
            usd: 0.0,
            priced: false,
        };
    };
    let prompt = tokens.input + tokens.cache_read + tokens.cache_write;
    let long = pricing
        .long_context
        .filter(|long| prompt > long.threshold_tokens);
    let effective = long.map_or(pricing.rates, |long| long.rates);
    CostEstimate {
        usd: price_claude(effective, tokens) / 1_000_000.0,
        priced: true,
    }
}

fn price_claude(rates: ClaudeRates, tokens: &TokenCounts) -> f64 {
    let write_1h = tokens.cache_write_1h.min(tokens.cache_write);
    let write_5m = tokens.cache_write.saturating_sub(write_1h);
    tokens.input as f64 * rates.input
        + tokens.output as f64 * rates.output
        + tokens.cache_read as f64 * rates.cache_read
        + write_5m as f64 * rates.cache_write
        + write_1h as f64 * rates.cache_write_1h
}

/// Estimated Codex request cost in USD. `tokens.cache_read` is priced as cached input.
pub fn estimate_codex_cost(model: &str, tokens: &TokenCounts) -> CostEstimate {
    let Some(pricing) = codex_pricing(model) else {
        return CostEstimate {
            usd: 0.0,
            priced: false,
        };
    };
    let long = pricing
        .long_context
        .filter(|_| tokens.input + tokens.cache_read > CODEX_LONG_CONTEXT_THRESHOLD);
    let rates = long.unwrap_or(pricing.rates);
    let usd = (tokens.input as f64 * rates.input
        + tokens.cache_read as f64 * rates.cached_input
        + tokens.output as f64 * rates.output)
        / 1_000_000.0;
    CostEstimate { usd, priced: true }
}
