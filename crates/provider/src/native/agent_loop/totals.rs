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
    pub(super) own_price: bool,
    pub(super) registry_priced: bool,
}

impl Totals {
    pub(super) fn add(&mut self, used: Used, emit: &mut dyn FnMut(ChatEvent)) {
        if used.cache_write > 0 {
            emit(ChatEvent::CacheWrite {
                tokens: used.cache_write,
            });
        }
        self.input = self.input.saturating_add(used.input);
        self.output = self.output.saturating_add(used.output);
        self.cached = self.cached.saturating_add(used.cached);
        let cost = used.cost + used.search_fees();
        self.cost += cost;
        self.own_price |= used.own_price();
        self.registry_priced |= used.registry_priced;
        if self.live {
            emit(ChatEvent::Usage {
                input_tokens: used.input,
                output_tokens: used.output,
                cached_input_tokens: used.cached,
                cost_usd: if used.registry_priced && !used.own_price() {
                    0.0
                } else {
                    cost
                },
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
                cost_usd: if self.registry_priced && !self.own_price {
                    0.0
                } else {
                    self.cost
                },
            });
        }
    }
}
