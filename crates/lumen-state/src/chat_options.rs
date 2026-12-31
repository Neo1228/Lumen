//! The composer's mode chips and send intents: the goal objective, plan mode, steering a running
//! turn, the draft-not-saved flag and the effort slider.

use lumen_provider::{Effort, HarnessMode};

use crate::State;
use crate::status::StatusMessage;
use lumen_i18n::Arg;

/// Longest goal kept, in characters: it rides on every request's system prompt.
const GOAL_CHARS: usize = 600;

impl State {
    /// The fast switch of the selected agent: `None` when it offers no speed option.
    #[must_use]
    pub fn fast_switch(&self) -> Option<bool> {
        lumen_provider::fast_switch(&self.models.provider)
    }

    /// Run the selected agent fast, or not, from the next turn on.
    pub fn set_fast_switch(&mut self, fast: bool) {
        let provider = &self.models.provider;
        if let Err(err) = lumen_provider::set_fast_switch(&self.host.data_dir, provider, fast) {
            self.status = StatusMessage::error(lumen_i18n::error_text::localize(&err.to_string()));
        }
    }

    /// The standing objective every turn of this window works toward, if one is set.
    #[must_use]
    pub fn goal(&self) -> Option<&str> {
        self.transcript.chat_extras.goal.as_deref()
    }

    /// Set the goal (blank clears it). The text reaches the model as part of the system prompt.
    pub fn set_goal(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            self.exit_goal_mode();
            return;
        }
        let goal = lumen_core::textutil::head(text, GOAL_CHARS).to_owned();
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.goal_set",
            &[("goal", Arg::Str(&goal))],
        ));
        self.transcript.chat_extras.goal = Some(goal);
        self.reset_goal_progress();
    }

    /// Leave goal mode: the objective stops riding on requests.
    pub fn exit_goal_mode(&mut self) {
        if self.transcript.chat_extras.goal.take().is_some() {
            self.reset_goal_progress();
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.goal_cleared"));
        }
    }

    /// True while plan mode is on: the agent investigates read-only and proposes a plan first.
    #[must_use]
    pub fn plan_mode(&self) -> bool {
        self.models.mode == HarnessMode::Plan
    }

    /// Turn plan mode on, or off back to Build.
    pub fn set_plan_mode(&mut self, on: bool) {
        if on == self.plan_mode() {
            return;
        }
        self.select_mode(if on {
            HarnessMode::Plan
        } else {
            HarnessMode::Build
        });
        self.status = StatusMessage::info(lumen_i18n::tr(if on {
            "state.msg.plan_on"
        } else {
            "state.msg.plan_off"
        }));
    }

    pub(crate) fn slash_goal(&mut self, rest: &str) {
        let rest = rest.trim();
        if let Some((objective, command)) = crate::goal_loop::split_check(rest) {
            self.set_checked_goal(objective, command);
            return;
        }
        // An agent with a goal loop of its own gets `/goal`, unless Lumen's goal is up.
        if self.goal().is_none() && self.forward_native_command("/goal", rest) {
            return;
        }
        match rest {
            "" => {
                self.status = StatusMessage::info(match self.goal() {
                    Some(goal) => {
                        lumen_i18n::tr_args("state.msg.goal_current", &[("goal", Arg::Str(goal))])
                    }
                    None => lumen_i18n::tr("state.msg.goal_none"),
                });
            }
            "clear" | "off" => self.exit_goal_mode(),
            text => self.set_goal(text),
        }
    }

    pub(crate) fn slash_plan(&mut self, rest: &str) {
        let on = !matches!(rest.trim(), "off" | "exit");
        self.set_plan_mode(on);
    }

    /// Cmd+Enter in the composer. While a turn runs it steers: the draft goes first in line and
    /// the run is interrupted so it starts at once. Otherwise it is a plain send. False when
    /// there is nothing to send.
    pub fn steer_composer_draft(&mut self) -> bool {
        let raw = self.composer.draft.trim();
        if raw.is_empty() {
            return false;
        }
        let is_command = raw.starts_with('!') || lumen_core::text::is_slash_command(raw);
        if !self.turn_is_here() || is_command {
            self.submit();
            return true;
        }
        if !self.queue_composer_draft() {
            return false;
        }
        let last = self.chat.turn.queue.len().saturating_sub(1);
        let sent = self.send_queued_now(last);
        if sent {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.steering"));
        }
        sent
    }

    /// What Enter does with the current draft while a turn runs: queue it behind the run.
    #[must_use]
    pub fn enter_queues(&self) -> bool {
        self.enter_would_queue() && !self.composer.draft.trim().is_empty()
    }

    pub(crate) fn steer_chord(&mut self, chord: lumen_input::Chord) -> bool {
        use lumen_input::ChordKey;
        if !chord.is(ChordKey::Enter, false, false, true)
            || self.text_target() != crate::composer_field::TextTarget::Composer
            || self.chats.searching
            || !self.composer.preedit.is_empty()
        {
            return false;
        }
        self.steer_composer_draft()
    }

    /// True when the last attempt to write the draft to disk failed and the draft is not empty.
    #[must_use]
    pub fn draft_unsaved(&self) -> bool {
        self.store.save_stats.draft_failed.get() && !self.composer.draft.trim().is_empty()
    }

    /// Providers (agents / backends) that offer models, as `(id, label)` in list order.
    #[must_use]
    pub fn model_providers(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for model in self.models.providers.models() {
            if !out.iter().any(|(id, _)| *id == model.provider) {
                out.push((model.provider.clone(), model.provider_label.clone()));
            }
        }
        out
    }

    /// The provider the model popover is narrowed to, if any.
    #[must_use]
    pub fn provider_filter(&self) -> Option<&str> {
        self.transcript.chat_extras.provider_filter.as_deref()
    }

    /// Narrow the model list to one provider; pressing the same one again shows all.
    pub fn toggle_provider_filter(&mut self, provider: &str) {
        let same = self.provider_filter() == Some(provider);
        self.transcript.chat_extras.provider_filter = (!same).then(|| provider.to_owned());
        self.palette.picker_index = 0;
    }

    /// Efforts the selected model offers, lowest first.
    #[must_use]
    pub fn effort_stops(&self) -> Vec<Effort> {
        self.selected_model()
            .map_or_else(|| Effort::ALL.to_vec(), |model| model.efforts.clone())
    }

    /// Set the effort from the popover's slider: the popover stays open.
    pub fn set_effort_stop(&mut self, effort: Effort) {
        if !self.effort_stops().contains(&effort) {
            return;
        }
        self.models.effort = effort;
        self.save();
    }

    /// Step the slider one stop (`forward` = more effort), clamped at the ends.
    pub fn step_effort_stop(&mut self, forward: bool) {
        let stops = self.effort_stops();
        let Some(at) = stops.iter().position(|e| *e == self.models.effort) else {
            return;
        };
        let next = if forward {
            (at + 1).min(stops.len() - 1)
        } else {
            at.saturating_sub(1)
        };
        self.set_effort_stop(stops[next]);
    }
}
