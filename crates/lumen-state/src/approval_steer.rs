//! Declining a tool call by steering: "Try another way" and "Skip this step" (the plain Deny),
//! with an optional note. Built-in, Claude Code and Codex turns hear words with the denial; an
//! ACP permission answer carries no text, so its words follow as the next message.

use lumen_provider::ApprovalDecision;

use crate::State;
use crate::approvals::PendingApproval;

/// Sent to the agent, so never translated.
const TRY_ANOTHER_WAY: &str =
    "Do not do it this way. Find another way to reach the same goal, and say what you chose.";
const SKIP_STEP: &str = "Skip this step. Do not retry it; continue with the rest of the task.";

impl State {
    /// The words typed for request `id`: on its reply line, else in the composer (which is
    /// then emptied).
    fn take_steering_note(&mut self, id: u64) -> String {
        let reply = self.approval_reply(id).trim().to_owned();
        if !reply.is_empty() {
            return reply;
        }
        let draft = self.composer.draft.trim().to_owned();
        if !draft.is_empty() {
            self.composer.draft.clear();
            self.composer.cursor = 0;
            self.composer.preedit.clear();
            self.clear_draft_history();
        }
        draft
    }

    /// Decline request `id` and ask for another approach, the note saying which.
    pub fn try_another_way(&mut self, id: u64) {
        let note = self.take_steering_note(id);
        let words = if note.is_empty() {
            TRY_ANOTHER_WAY.to_owned()
        } else {
            note
        };
        self.decline_with_words(id, words.clone(), Some(words));
    }

    /// Say no to request `id`. Alone that is the plain denial the Deny key and a phone give; a
    /// note goes with it as "skip this step".
    pub fn skip_step(&mut self, id: u64) {
        let note = self.take_steering_note(id);
        if note.is_empty() {
            self.decide_approval(id, ApprovalDecision::Deny);
        } else {
            self.decline_with_words(id, format!("{SKIP_STEP}\n{note}"), Some(note));
        }
    }

    /// Deny `id` with `words`; `follow_up` is what an agent that cannot take words with a
    /// denial gets as its next message.
    pub(crate) fn decline_with_words(&mut self, id: u64, words: String, follow_up: Option<String>) {
        let asked = self
            .chat
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|item| item.id == id);
        self.decide_approval(id, ApprovalDecision::DenyWith(words));
        if let Some(asked) = asked
            && let Some(text) = follow_up
            && !self.chat.approval.gate.pending().iter().any(|p| p.id == id)
        {
            self.follow_up_after_denial(&asked, text);
        }
    }

    fn follow_up_after_denial(&mut self, asked: &PendingApproval, text: String) {
        let crate::approvals::Owner::Turn(turn) = asked.owner else {
            return;
        };
        let Some((session, run)) = self.chat.turn.turn(turn) else {
            return;
        };
        if !run.provider.starts_with("acp-") {
            return;
        }
        let session = session.to_owned();
        self.queue_prompt(text, Some(session), Vec::new());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;
    use std::time::Duration;

    use lumen_provider::ApprovalRequest;

    use super::*;

    type Asked = (
        State,
        u64,
        mpsc::Receiver<ApprovalDecision>,
        lumen_core::testutil::TestDir,
    );

    /// A turn on `provider` with a tool call waiting; the channel yields the answer.
    fn asked(provider: &str) -> Asked {
        let data = lumen_core::testutil::TestDir::with_prefix("lumen-steer", provider);
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.new_session();
        let mut run = crate::turn_machine::Run::new(
            None,
            Arc::new(AtomicBool::new(false)),
            state.ws.cwd.clone(),
            usize::MAX,
        );
        run.id = state.chat.turn.next_id();
        run.provider = provider.to_owned();
        let session = state.active_session_id();
        let _ = state.chat.turn.begin(&session, run);
        let owner = state.turn_owner();
        let hook = state.approval_hook(owner).expect("hook");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(hook(ApprovalRequest::tool("run_command", "cargo test")));
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while state.pending_approvals().is_empty() && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        let id = state.pending_approvals()[0].id;
        (state, id, rx, data)
    }

    fn answer(rx: &mpsc::Receiver<ApprovalDecision>) -> ApprovalDecision {
        rx.recv_timeout(Duration::from_secs(10)).expect("answer")
    }

    #[test]
    fn steer_choices_send_their_words_with_the_denial() {
        let (mut state, id, rx, _data) = asked("claude-cli");
        state.try_another_way(id);
        assert_eq!(
            answer(&rx),
            ApprovalDecision::DenyWith(TRY_ANOTHER_WAY.into())
        );
        assert!(state.chat.turn.queue.is_empty());

        let (mut state, id, rx, _data) = asked("codex-cli");
        state.set_approval_reply(id, "use the script");
        state.skip_step(id);
        assert_eq!(
            answer(&rx),
            ApprovalDecision::DenyWith(format!("{SKIP_STEP}\nuse the script"))
        );
    }

    #[test]
    fn steer_on_an_acp_agent_queues_the_words_it_cannot_carry() {
        let (mut state, id, rx, _data) = asked("acp-omp");
        state.composer.draft = "read the docs first".into();
        state.try_another_way(id);
        assert!(matches!(answer(&rx), ApprovalDecision::DenyWith(_)));
        assert!(state.composer.draft.is_empty());
        assert_eq!(state.chat.turn.queue.len(), 1);
        assert_eq!(state.chat.turn.queue[0].text, "read the docs first");

        let (mut state, id, rx, _data) = asked("acp-gemini");
        state.skip_step(id);
        assert_eq!(answer(&rx), ApprovalDecision::Deny, "the key's own answer");
        assert!(state.chat.turn.queue.is_empty());
    }
}
