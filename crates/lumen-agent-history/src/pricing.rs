//! Estimated cost of external agents' sessions, from the shared price table.
//!
//! Unknown model versions stay unpriced and are reported as such instead of guessed.

use lumen_core::pricing::{Billable, price};
pub use lumen_core::pricing::{normalize_claude_model, normalize_codex_model};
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

/// Cost estimate for one model/token tuple.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CostEstimate {
    pub usd: f64,
    /// False when the model is not in the price table.
    pub priced: bool,
}

const UNPRICED: CostEstimate = CostEstimate {
    usd: 0.0,
    priced: false,
};

fn billable(tokens: &TokenCounts) -> Billable {
    Billable {
        input: tokens.input,
        output: tokens.output,
        cache_read: tokens.cache_read,
        cache_write: tokens.cache_write,
        cache_write_1h: tokens.cache_write_1h,
    }
}

pub use estimate_cost as estimate_claude_cost;
pub use estimate_cost as estimate_codex_cost;

/// Estimated cost of one request in USD. Returns `priced = false` for unknown models.
pub fn estimate_cost(model: &str, tokens: &TokenCounts) -> CostEstimate {
    price(model).map_or(UNPRICED, |pricing| CostEstimate {
        usd: pricing.transcript_cost_usd(&billable(tokens)),
        priced: true,
    })
}

/// [`estimate_cost`] for totals summed over many requests: no long-prompt tier, which applies
/// to one request.
pub(crate) fn estimate_total_cost(model: &str, tokens: &TokenCounts) -> CostEstimate {
    price(model).map_or(UNPRICED, |pricing| CostEstimate {
        usd: pricing
            .without_long_context()
            .transcript_cost_usd(&billable(tokens)),
        priced: true,
    })
}
