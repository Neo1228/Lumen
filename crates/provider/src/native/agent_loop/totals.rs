use super::*;

/// Token and cost totals across the turns of one request.
#[derive(Default)]
pub(super) struct Totals {
    pub(super) input: u64,
    pub(super) output: u64,
    pub(super) cached: u64,
    pub(super) cost: f64,
    /// Report every response as it arrives (a subagent, which may be stopped before it ends)
    /// instead of one sum at the end.
    pub(super) live: bool,
    /// Table price of the model, used when a response wrote the prompt cache and the server
    /// reported no cost of its own.
    pub(super) pricing: ModelPricing,
}

impl Totals {
    pub(super) fn add(&mut self, usage: &Value, emit: &mut dyn FnMut(ChatEvent)) {
        let numbers = usage_numbers(usage);
        let written = usage
            .pointer("/prompt_tokens_details/cache_write_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if written > 0 {
            emit(ChatEvent::CacheWrite { tokens: written });
        }
        // Every step is priced the same way: the server's own cost, else the table price with
        // the write rate. Pricing only the steps that wrote the cache would leave the others at
        // zero while the nonzero total stops the registry from pricing them.
        let cost = if numbers.cost_usd > 0.0 || written > 0 || !self.pricing.is_priced() {
            cost_with_cache_write(self.pricing, &numbers, usage)
        } else {
            self.pricing.cost_usd(
                numbers.input_tokens,
                numbers.cached_input_tokens,
                numbers.output_tokens,
            )
        };
        self.input += numbers.input_tokens;
        self.output += numbers.output_tokens;
        self.cached += numbers.cached_input_tokens;
        self.cost += cost;
        if self.live {
            emit(ChatEvent::Usage {
                input_tokens: numbers.input_tokens,
                output_tokens: numbers.output_tokens,
                cached_input_tokens: numbers.cached_input_tokens,
                cost_usd: cost,
            });
        }
    }

    /// Emit the sum, unless the server reported no usage at all.
    pub(super) fn emit(&self, emit: &mut dyn FnMut(ChatEvent)) {
        if !self.live && (self.input > 0 || self.output > 0 || self.cached > 0 || self.cost > 0.0) {
            emit(ChatEvent::Usage {
                input_tokens: self.input,
                output_tokens: self.output,
                cached_input_tokens: self.cached,
                cost_usd: self.cost,
            });
        }
    }
}

/// A chat completions request that borrows the transcript: screenshots make it large.
#[derive(Serialize)]
pub(super) struct ChatBody<'a> {
    pub(super) model: &'a str,
    pub(super) messages: &'a [Value],
    pub(super) stream: bool,
    pub(super) stream_options: StreamOptions,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tools: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tool_choice: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) prompt_cache_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) reasoning_effort: Option<&'static str>,
}
