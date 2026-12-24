//! Controls for the subagents a chat turn runs.

use lumen_provider::TokenBudget;

use crate::State;
use crate::status::StatusMessage;

impl State {
    /// Ask the running turn to stop the subagent call `call`; the rest of the turn goes on.
    /// Claude Code and Codex can stop one subagent.
    pub fn stop_subagent(&mut self, call: &str) {
        let Some(session) = self.active_session().map(|session| session.id.clone()) else {
            return;
        };
        if self.approval.agent_sessions.request_stop(&session, call) {
            self.status = StatusMessage::info(crate::i18n::tr("chat_agents.subagent.stopping"));
        }
    }

    /// Whether the active chat's running turn can stop one subagent.
    #[must_use]
    pub fn can_stop_subagent(&self) -> bool {
        self.turn_is_here()
            && self
                .active_session()
                .is_some_and(|session| self.approval.agent_sessions.stoppable(&session.id))
    }

    /// The token cap of each subagent; 0 is no cap.
    #[must_use]
    pub fn subagent_token_budget(&self) -> u64 {
        self.settings_ui.prefs.subagent_token_budget
    }

    /// Change the token cap of each subagent; turns already running keep theirs.
    pub fn set_subagent_token_budget(&mut self, tokens: u64) {
        self.settings_ui.prefs.subagent_token_budget = tokens;
        self.save_prefs();
    }

    /// The caps of a chat turn: it is not a subagent, the ones it starts are.
    pub(crate) fn turn_token_budget(&self) -> TokenBudget {
        TokenBudget {
            own: 0,
            subagent: self.subagent_token_budget(),
        }
    }

    /// The caps of a `/agent` run, which is itself a subagent.
    pub(crate) fn agent_run_token_budget(&self) -> TokenBudget {
        TokenBudget {
            own: self.subagent_token_budget(),
            subagent: self.subagent_token_budget(),
        }
    }
}
