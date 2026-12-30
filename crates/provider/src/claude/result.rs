//! The `result` line that ends a Claude Code turn: its usage, what it cost and whether it failed.

use super::*;

/// The context window of the model that did most of the reading (`modelUsage` also lists the
/// small models Claude Code uses for side work).
fn result_window(value: &Value) -> Option<u64> {
    let read = |usage: &Value| {
        [
            "inputTokens",
            "cacheReadInputTokens",
            "cacheCreationInputTokens",
        ]
        .iter()
        .filter_map(|key| usage.get(*key).and_then(Value::as_u64))
        .sum::<u64>()
    };
    value
        .get("modelUsage")?
        .as_object()?
        .values()
        .max_by_key(|usage| read(usage))?
        .get("contextWindow")?
        .as_u64()
}

impl ClaudeParser {
    /// What this result adds to the running total. A total below what was counted started
    /// over (an older Claude Code on a resumed session), so all of it is new.
    fn cost_of_turn(&mut self, total: f64) -> f64 {
        let new = if total >= self.counted_cost {
            total - self.counted_cost
        } else {
            total
        };
        self.counted_cost = total;
        new
    }
    pub(super) fn parse_result(&mut self, value: &Value, emit: &mut dyn FnMut(ChatEvent)) {
        if let Some(window) = result_window(value) {
            crate::discovery::report_context_window(PROVIDER_ID, &self.model, window);
        }
        let usage = value.get("usage").filter(|u| u.is_object());
        if let Some(usage) = usage {
            let numbers = usage_numbers(usage);
            let mut cost_usd = numbers.cost_usd;
            if cost_usd == 0.0 {
                cost_usd = self.cost_of_turn(value_f64(value.get("total_cost_usd")));
            }
            if let Some(tokens) = usage
                .get("cache_creation_input_tokens")
                .and_then(Value::as_u64)
                .filter(|tokens| *tokens > 0)
            {
                emit(ChatEvent::CacheWrite { tokens });
            }
            emit(ChatEvent::Usage {
                input_tokens: numbers.input_tokens,
                output_tokens: numbers.output_tokens,
                cached_input_tokens: numbers.cached_input_tokens,
                cost_usd,
            });
        } else if let Some(cost) = value.get("total_cost_usd") {
            let cost_usd = self.cost_of_turn(value_f64(Some(cost)));
            emit(ChatEvent::Usage {
                input_tokens: 0,
                output_tokens: 0,
                cached_input_tokens: 0,
                cost_usd,
            });
        }
        let result_text = value
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let is_error = value
            .get("is_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let terminal_reason = value
            .get("terminal_reason")
            .and_then(Value::as_str)
            .unwrap_or("");
        let subtype = value.get("subtype").and_then(Value::as_str).unwrap_or("");
        // Only structured failure fields count here: a successful answer that discusses rate
        // limits must not be turned into an error by a substring match.
        let failed = is_error || terminal_reason == "api_error" || subtype.contains("error");
        if failed {
            let message = if subtype == "error_max_budget_usd" {
                BUDGET_STOP.to_owned()
            } else if result_text.trim().is_empty() {
                let mut parts = vec!["claude reported an error".to_string()];
                if !terminal_reason.is_empty() {
                    parts.push(format!("({terminal_reason})"));
                }
                parts.join(" ")
            } else {
                truncate_chars(&result_text, ERROR_TEXT_CHARS)
            };
            self.done_emitted = true;
            self.mark_error(message, emit);
            return;
        }
        let text = if self.text.is_empty() {
            if result_text.is_empty() {
                String::new()
            } else if self.append_text(&result_text, emit) {
                result_text
            } else {
                String::new()
            }
        } else {
            self.text.clone()
        };
        self.done_emitted = true;
        emit(ChatEvent::Done { text });
    }
}

#[cfg(test)]
mod resumed_cost_tests {
    use super::*;

    #[test]
    fn a_resumed_session_is_charged_only_what_it_adds() {
        let mut parser = ClaudeParser::new();
        parser.counted_cost = 1.0;
        let mut costs = Vec::new();
        for total in [1.5, 1.75, 0.25] {
            let line = format!(
                "{{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"ok\",\"total_cost_usd\":{total}}}"
            );
            parser.parse_line(&line, &mut |event| {
                if let ChatEvent::Usage { cost_usd, .. } = event {
                    costs.push(cost_usd);
                }
            });
        }
        // The last total is below what was counted: it started over.
        assert_eq!(costs, [0.5, 0.25, 0.25]);
    }
}
