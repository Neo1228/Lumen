//! Controls for the subagents a chat turn runs.

use lumen_provider::{ApprovalDecision, TokenBudget};

use crate::State;
use crate::status::StatusMessage;

impl State {
    /// Ask the running turn to stop the subagent call `call`; the rest of the turn goes on.
    /// The built-in agent, Claude Code and Codex can stop one subagent.
    pub fn stop_subagent(&mut self, call: &str) {
        let Some(session) = self.active_session().map(|session| session.id.clone()) else {
            return;
        };
        if self
            .chat
            .approval
            .agent_sessions
            .request_stop(&session, call)
        {
            self.status = StatusMessage::info(lumen_i18n::tr("chat_agents.subagent.stopping"));
            self.deny_subagent_approvals(&session, call);
        }
    }

    /// A stopped subagent waits on nobody: answer what it asked with a refusal.
    fn deny_subagent_approvals(&mut self, session: &str, call: &str) {
        let asked: Vec<u64> = self
            .pending_approvals()
            .into_iter()
            .filter(|item| {
                self.approval_session(item).as_deref() == Some(session)
                    && self
                        .approval_subagent(item.id)
                        .is_some_and(|who| who.call == call)
            })
            .map(|item| item.id)
            .collect();
        for id in asked {
            self.decide_approval(id, ApprovalDecision::Deny);
        }
    }

    /// The subagent that raised pending request `id`; `None` for the main agent's own.
    #[must_use]
    pub fn approval_subagent(&self, id: u64) -> Option<lumen_provider::SubagentRef> {
        self.chat.approval.gate.extra(id).context.subagent
    }

    /// Most subagents the built-in agent runs at once.
    #[must_use]
    pub fn subagent_parallel(&self) -> usize {
        self.app.settings_ui.prefs.subagent_parallel
    }

    /// Change how many subagents run at once; turns already running keep theirs.
    pub fn set_subagent_parallel(&mut self, count: usize) {
        self.app.settings_ui.prefs.subagent_parallel =
            count.clamp(1, lumen_provider::SUBAGENT_PARALLEL_MAX);
        self.save_prefs();
    }

    /// Whether the active chat's running turn can stop one subagent.
    #[must_use]
    pub fn can_stop_subagent(&self) -> bool {
        self.turn_is_here()
            && self
                .active_session()
                .is_some_and(|session| self.chat.approval.agent_sessions.stoppable(&session.id))
    }

    /// The token cap of each subagent; 0 is no cap.
    #[must_use]
    pub fn subagent_token_budget(&self) -> u64 {
        self.app.settings_ui.prefs.subagent_token_budget
    }

    /// Change the token cap of each subagent; turns already running keep theirs.
    pub fn set_subagent_token_budget(&mut self, tokens: u64) {
        self.app.settings_ui.prefs.subagent_token_budget = tokens;
        self.save_prefs();
    }

    /// The caps of a chat turn: it is not a subagent, the ones it starts are.
    pub(crate) fn turn_token_budget(&self) -> TokenBudget {
        TokenBudget {
            own: 0,
            subagent: self.subagent_token_budget(),
            parallel: self.subagent_parallel(),
            cost_microusd: 0,
        }
    }

    /// The caps of a `/agent` run, which is itself a subagent.
    pub(crate) fn agent_run_token_budget(&self) -> TokenBudget {
        TokenBudget {
            own: self.subagent_token_budget(),
            subagent: self.subagent_token_budget(),
            parallel: self.subagent_parallel(),
            cost_microusd: 0,
        }
    }
}
