//! Controls for the subagents a chat turn runs.

use crate::State;
use crate::status::StatusMessage;

impl State {
    /// Ask the running turn to stop the subagent call `call`; the rest of the turn goes on.
    /// Only Claude Code can stop one subagent.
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
        self.busy()
            && self
                .active_session()
                .is_some_and(|session| self.approval.agent_sessions.stoppable(&session.id))
    }
}
