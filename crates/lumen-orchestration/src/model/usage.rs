//! What an agent consumed. Money is an estimate at API list price, kept in millionths of a
//! dollar; what was not measured is never counted as nothing.

use serde::{Deserialize, Serialize};

use super::{Dispatch, DispatchStatus, Run};

/// The usage one dispatch reported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cached_input_tokens: u64,
    /// `None` when no price is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_microusd: Option<u64>,
    /// The agent was stopped: it may have used more than it reported.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
    /// The backend stopped the turn at the cap it was given.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub capped: bool,
}

/// A backend's session, to be resumed by a later dispatch of the same task.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRef {
    pub id: String,
    /// What the whole session had cost when the turn ended, where the backend says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_microusd: Option<u64>,
}

/// The usage of several dispatches together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spend {
    pub cost_microusd: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Dispatches that reported a cost.
    pub measured: u32,
    /// Ended dispatches that reported none.
    pub not_measured: u32,
    /// What counts for those, and for stopped agents, beyond what they reported: the money
    /// set aside for them. It is an assumption, not a measurement.
    pub assumed_microusd: u64,
    pub incomplete: u32,
}

impl Spend {
    /// Count one dispatch. A running one has nothing to report yet; its money is set aside,
    /// not spent.
    pub fn add(&mut self, dispatch: &Dispatch) {
        let usage = dispatch.usage.unwrap_or_default();
        self.input_tokens = self.input_tokens.saturating_add(usage.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(usage.output_tokens);
        self.incomplete += u32::from(usage.incomplete);
        let ended = dispatch.status != DispatchStatus::Running;
        if let Some(cost) = usage.cost_microusd {
            self.cost_microusd = self.cost_microusd.saturating_add(cost);
            self.measured += 1;
        } else if ended {
            self.not_measured += 1;
        }
        // An agent that did not say, or was stopped while saying, is taken to have used what
        // was set aside for it: otherwise a budget never runs out on it.
        if ended && (usage.incomplete || usage.cost_microusd.is_none()) {
            let beyond = dispatch
                .reserved_microusd
                .saturating_sub(usage.cost_microusd.unwrap_or(0));
            self.assumed_microusd = self.assumed_microusd.saturating_add(beyond);
        }
    }

    /// What counts against a budget: what was measured and what is assumed.
    #[must_use]
    pub fn charged_microusd(&self) -> u64 {
        self.cost_microusd.saturating_add(self.assumed_microusd)
    }

    /// The cost in words that claim no more than is known.
    #[must_use]
    pub fn words(&self) -> String {
        let assumed = match self.assumed_microusd {
            0 => String::new(),
            amount => format!("; {} more is assumed against the budget", usd(amount)),
        };
        if self.measured == 0 {
            return format!("not measured{assumed}");
        }
        let amount = usd(self.cost_microusd);
        let measured = match (self.not_measured, self.incomplete) {
            (0, 0) => format!("\u{2248} {amount} at API list price"),
            (0, _) => format!("\u{2265} {amount} at API list price (an agent was stopped)"),
            (missing, _) => {
                format!("\u{2265} {amount} at API list price ({missing} agents not measured)")
            }
        };
        format!("{measured}{assumed}")
    }
}

impl Run {
    /// What the run's dispatches used.
    #[must_use]
    pub fn spend(&self) -> Spend {
        let mut spend = Spend::default();
        for dispatch in self.tasks.iter().flat_map(|task| &task.dispatches) {
            spend.add(dispatch);
        }
        spend
    }
}

/// `microusd` as dollars and cents, rounded half up.
#[must_use]
pub fn usd(microusd: u64) -> String {
    let cents = microusd.saturating_add(5_000) / 10_000;
    format!("${}.{:02}", cents / 100, cents % 100)
}
