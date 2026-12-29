//! A running turn that has gone quiet, and the way out of it.
//!
//! Quiet means the provider reported nothing for [`STALL_AFTER`] while no tool call or subagent
//! runs and nothing waits for the user: a long command is slow, not stalled.

use std::time::Duration;

use lumen_core::session::ToolStatus;

use crate::State;
use crate::status::StatusMessage;
use crate::turn_machine::PhaseKind;

/// Long enough for a model to think before it first speaks; short of the 120 s after which
/// Lumen's own streams drop a silent connection, so the person hears first.
const STALL_AFTER: Duration = Duration::from_secs(90);

impl State {
    /// Whether the on-screen chat's turn waits for an answer from the user.
    #[must_use]
    pub fn turn_waits_for_you(&self) -> bool {
        let id = self.active_session_id();
        self.chat
            .turn
            .chat(&id)
            .is_some_and(|machine| machine.kind() == PhaseKind::AwaitingApproval)
            || !self.visible_approvals().is_empty()
    }

    /// Whole seconds the on-screen chat's turn has been quiet, once that is long enough to be
    /// worth saying.
    #[must_use]
    pub fn turn_stalled_secs(&self) -> Option<u64> {
        let id = self.active_session_id();
        let machine = self.chat.turn.chat(&id).filter(|machine| machine.busy())?;
        let quiet = self.store.clock.since(machine.progressed()?);
        if quiet < STALL_AFTER || self.turn_waits_for_you() || self.active_agents() > 0 {
            return None;
        }
        let tool_running = self
            .turn_slot(&id)
            .and_then(|(session, message)| self.chats.sessions.get(session)?.messages.get(message))
            .is_some_and(|msg| {
                msg.tools
                    .iter()
                    .any(|tool| tool.status == ToolStatus::Running.to_string())
            });
        (!tool_running).then_some(quiet.as_secs())
    }

    /// "Steer" on a stalled turn: send the draft into it, or ask for one.
    pub fn steer_stalled_turn(&mut self) {
        if !self.steer_composer_draft() {
            self.focus_composer();
            self.status = StatusMessage::info(lumen_i18n::tr("ui_polish.stall.steer_hint"));
        }
    }
}

#[cfg(test)]
mod tests {
    use lumen_core::session::ToolNote;

    use super::*;
    use crate::model::Msg;

    fn running(tool: Option<&str>) -> (State, lumen_common::testutil::TestDir) {
        let data = lumen_common::testutil::TestDir::with_prefix("lumen-stall", "turn");
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.new_session();
        let mut reply = Msg::assistant("");
        if let Some(status) = tool {
            reply.tools = vec![ToolNote {
                id: "1".into(),
                parent: String::new(),
                name: "run_command".into(),
                detail: "cargo test".into(),
                status: status.into(),
                result: String::new(),
            }];
        }
        if let Some(session) = state.active_session_mut() {
            session.messages = vec![Msg::user("go"), reply];
        }
        let index = state.active_index();
        state.simulate_turn(Some((index, 1)));
        (state, data)
    }

    fn quiet_for(state: &mut State, secs: u64) {
        let id = state.active_session_id();
        state.store.clock.freeze();
        if let Some(machine) = state.chat.turn.chat_mut(&id) {
            machine.backdate_progress(Duration::from_secs(secs));
        }
    }

    #[test]
    fn steer_is_offered_only_after_a_quiet_spell() {
        let (mut state, _data) = running(None);
        assert_eq!(state.turn_stalled_secs(), None);
        quiet_for(&mut state, 91);
        assert!(state.turn_stalled_secs().is_some_and(|secs| secs >= 91));
        let id = state.active_session_id();
        if let Some(machine) = state.chat.turn.chat_mut(&id) {
            machine.provider_spoke();
        }
        assert_eq!(state.turn_stalled_secs(), None, "it spoke again");
    }

    #[test]
    fn steer_is_not_offered_while_a_tool_call_runs() {
        let (mut state, _data) = running(Some("running"));
        quiet_for(&mut state, 600);
        assert_eq!(state.turn_stalled_secs(), None);
        let (mut state, _data) = running(Some("completed"));
        quiet_for(&mut state, 600);
        assert!(state.turn_stalled_secs().is_some());
    }
}
