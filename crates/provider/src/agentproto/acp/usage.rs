//! The tokens a turn used, as the answer to `session/prompt` states them: `usage` (unstable in
//! ACP) or `_meta.quota.token_count`, which adapters spell in snake or camel case.

use serde_json::Value;

/// Measured tokens. `input` includes `cached`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Tokens {
    pub(super) input: u64,
    pub(super) output: u64,
    pub(super) cached: u64,
}

impl Tokens {
    pub(super) fn add(self, other: Self) -> Self {
        Self {
            input: self.input.saturating_add(other.input),
            output: self.output.saturating_add(other.output),
            cached: self.cached.saturating_add(other.cached),
        }
    }
}

/// The tokens `response` states; `None` when the agent did not measure the turn.
pub(super) fn measured(response: &Value) -> Option<Tokens> {
    response.get("usage").and_then(read).or_else(|| {
        let quota = response.pointer("/_meta/quota")?;
        quota
            .get("token_count")
            .or_else(|| quota.get("tokenCount"))
            .and_then(read)
    })
}

/// One set of counters. Agents disagree on whether cached input is part of the input count (and
/// thoughts part of the output count), so the total they state decides it.
fn read(counts: &Value) -> Option<Tokens> {
    let field = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| counts.get(*name).and_then(Value::as_u64))
    };
    let input = field(&["inputTokens", "input_tokens"]);
    let output = field(&["outputTokens", "output_tokens"]);
    if input.is_none() && output.is_none() {
        return None;
    }
    let (input, output) = (input.unwrap_or(0), output.unwrap_or(0));
    let cached = field(&[
        "cachedReadTokens",
        "cached_read_tokens",
        "cachedInputTokens",
        "cached_input_tokens",
    ])
    .unwrap_or(0);
    let written = field(&[
        "cachedWriteTokens",
        "cached_write_tokens",
        "cacheWriteInputTokens",
        "cache_write_input_tokens",
    ])
    .unwrap_or(0);
    let thought = field(&[
        "thoughtTokens",
        "thought_tokens",
        "reasoningOutputTokens",
        "reasoning_output_tokens",
    ])
    .unwrap_or(0);
    let cache = cached.saturating_add(written);
    // What the total holds beyond input and output was counted on its own.
    let extra = field(&["totalTokens", "total_tokens"])
        .map(|total| total.saturating_sub(input.saturating_add(output)));
    let (cache_apart, thought_apart) = match extra {
        Some(extra) if cache > 0 && extra == cache => (true, false),
        Some(extra) if cache > 0 && thought > 0 && extra == cache.saturating_add(thought) => {
            (true, true)
        }
        Some(extra) if thought > 0 && extra == thought => (false, true),
        // Without a telling total: cached tokens above the input cannot be part of it.
        _ => (cache > input, false),
    };
    Some(Tokens {
        input: if cache_apart {
            input.saturating_add(cache)
        } else {
            input
        },
        output: if thought_apart {
            output.saturating_add(thought)
        } else {
            output
        },
        cached,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tokens(input: u64, output: u64, cached: u64) -> Option<Tokens> {
        Some(Tokens {
            input,
            output,
            cached,
        })
    }

    // Every response here is composed after the adapter's source, not recorded from a run.

    #[test]
    fn cache_counted_apart_is_added_to_the_input() {
        // claude-agent-acp: the total is all four counters.
        let claude = json!({"usage": {"inputTokens": 3, "outputTokens": 200,
            "cachedReadTokens": 23801, "cachedWriteTokens": 294, "totalTokens": 24298}});
        assert_eq!(measured(&claude), tokens(24098, 200, 23801));
        // codex-acp v1 sends fresh input the same way, with reasoning inside the output.
        let codex = json!({"usage": {"inputTokens": 3, "outputTokens": 200, "thoughtTokens": 50,
            "cachedReadTokens": 23801, "cachedWriteTokens": 294, "totalTokens": 24298}});
        assert_eq!(measured(&codex), tokens(24098, 200, 23801));
    }

    #[test]
    fn cache_inside_the_input_is_not_added_again() {
        // gemini-cli: input includes the cache, and the total is input plus output.
        let gemini = json!({"usage": {"inputTokens": 1000, "outputTokens": 100,
            "cachedReadTokens": 800, "thoughtTokens": 40, "totalTokens": 1100}});
        assert_eq!(measured(&gemini), tokens(1000, 100, 800));
        // opencode counts cache and reasoning apart.
        let apart = json!({"usage": {"inputTokens": 200, "outputTokens": 100,
            "cachedReadTokens": 800, "thoughtTokens": 40, "totalTokens": 1140}});
        assert_eq!(measured(&apart), tokens(1000, 140, 800));
    }

    #[test]
    fn the_quota_is_read_in_both_spellings() {
        let snake = json!({"_meta": {"quota": {"token_count":
            {"input_tokens": 12, "output_tokens": 3}}}});
        assert_eq!(measured(&snake), tokens(12, 3, 0));
        let camel = json!({"_meta": {"quota": {"tokenCount":
            {"inputTokens": 3, "cachedInputTokens": 9, "outputTokens": 2, "totalTokens": 14}}}});
        assert_eq!(measured(&camel), tokens(12, 2, 9));
    }

    #[test]
    fn neither_field_is_not_measured() {
        for response in [
            json!({"stopReason": "end_turn"}),
            json!({"usage": null, "_meta": {"quota": {"token_count": null}}}),
            json!({"usage": {}}),
        ] {
            assert_eq!(measured(&response), None, "{response}");
        }
    }
}
