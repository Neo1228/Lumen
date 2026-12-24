//! A per-chat spending pause: once a chat has cost more than the chosen amount, the next turn
//! waits until the person sends again. Queued follow-ups stay queued meanwhile.

use std::collections::HashMap;

use crate::State;
use crate::i18n::Arg;

/// Amounts the settings row offers, in cents; 0 turns the pause off.
pub const SPEND_LIMIT_CHOICES: [u32; 5] = [0, 100, 500, 2_000, 10_000];

#[derive(Debug, Default)]
pub(crate) struct SpendPause {
    /// Spend each chat may reach before it pauses again, in cents, once it was allowed on.
    allowed: HashMap<String, u64>,
    /// The chat that was told it is paused; its next send is the answer.
    asked: Option<String>,
}

fn dollars(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

impl State {
    pub fn set_session_spend_limit(&mut self, cents: u32) {
        self.edit_pane_prefs(|prefs| prefs.session_spend_limit_cents = cents);
    }

    /// `(chat id, spent, limit)` in cents when the chat at `index` has used up its allowance.
    fn spend_over(&self, index: usize) -> Option<(String, u64, u64)> {
        let limit = u64::from(self.pane_prefs().session_spend_limit_cents);
        if limit == 0 {
            return None;
        }
        let session = self.sessions.get(index)?;
        let cost: f64 = session.messages.iter().map(|msg| msg.cost_usd).sum();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a spend is small and never negative"
        )]
        let spent = (cost.max(0.0) * 100.0).floor() as u64;
        let allowed = self
            .spend
            .allowed
            .get(&session.id)
            .copied()
            .unwrap_or(limit);
        (spent >= allowed).then(|| (session.id.clone(), spent, limit))
    }

    /// True when the chat at `index` is paused; the first refusal says why in the transcript.
    pub(crate) fn spend_hold(&mut self, index: usize) -> bool {
        let Some((id, spent, limit)) = self.spend_over(index) else {
            return false;
        };
        if self.spend.asked.as_deref() != Some(id.as_str()) {
            self.spend.asked = Some(id);
            let text = crate::i18n::tr_args(
                "sidebar_home.spend.paused",
                &[
                    ("spent", Arg::Str(&dollars(spent))),
                    ("limit", Arg::Str(&dollars(limit))),
                ],
            );
            self.push_assistant_error(text);
        }
        true
    }

    /// The person sent again after being told: the chat may spend one more limit's worth.
    pub(crate) fn spend_confirm(&mut self, index: usize) {
        let Some((id, spent, limit)) = self.spend_over(index) else {
            return;
        };
        if self.spend.asked.as_deref() == Some(id.as_str()) {
            self.spend.asked = None;
            self.spend.allowed.insert(id, spent.saturating_add(limit));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Msg;

    #[test]
    fn a_chat_over_its_limit_waits_until_it_is_sent_again() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-spend", "pause");
        let mut state = State::new_with_data_dir(dir.join("data"));
        if state.sessions.is_empty() {
            state.new_session();
        }
        let index = state.active_index();
        let mut paid = Msg::assistant("done");
        paid.cost_usd = 1.25;
        state.sessions[index].messages.push(paid);
        assert!(!state.spend_hold(index), "off by default");

        state.set_session_spend_limit(100);
        let before = state.sessions[index].messages.len();
        assert!(state.spend_hold(index));
        assert!(state.spend_hold(index));
        assert_eq!(
            state.sessions[index].messages.len(),
            before + 1,
            "the reason is shown once"
        );
        state.spend_confirm(index);
        assert!(!state.spend_hold(index), "sending again continues");

        let mut more = Msg::assistant("done");
        more.cost_usd = 1.0;
        state.sessions[index].messages.push(more);
        assert!(state.spend_hold(index), "it pauses after another limit");
    }
}
