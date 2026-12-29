//! UiPolish: the builders of the scenes that show what a person who does not code sees of an
//! agent at work (approvals, a quiet turn, a failure, undo, the first run). Their rows are in
//! [`super::fixup::SCENES`].

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::State;
use crate::approvals::{MAIN_TURN_OWNER, PendingApproval};
use crate::model::Msg;

impl State {
    pub(super) fn scene_approval_delete(&mut self) {
        self.new_session();
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![
                Msg::user("Clean up the old build output."),
                Msg::assistant("I will remove the build folder."),
            ];
        }
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            let id = self
                .chat
                .approval
                .gate
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                + 1;
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "run_command".into(),
                preview: None,
                detail: "rm -rf build dist".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        self.simulate_turn(None);
    }

    pub(super) fn scene_turn_stalled(&mut self) {
        self.new_session();
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![
                Msg::user("Add a dark mode switch to the settings page."),
                Msg::assistant("Looking at how the settings page is built."),
            ];
        }
        let slot = (self.active_index(), 1);
        self.simulate_turn(Some(slot));
        self.store.clock.freeze();
        let id = self.active_session_id();
        if let Some(machine) = self.chat.turn.chat_mut(&id) {
            machine.backdate(Duration::from_secs(160));
            machine.backdate_progress(Duration::from_secs(100));
        }
    }

    pub(super) fn scene_chat_signed_out(&mut self) {
        self.new_session();
        let failure =
            lumen_provider::Failure::from_text("API error: HTTP 401: authentication_error");
        let mut failed = Msg::assistant(crate::errors::friendly_error(&failure, "OpenGateway"));
        failed.error = true;
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![Msg::user("Explain this project."), failed];
        }
    }

    pub(super) fn scene_chat_undo(&mut self) {
        self.scene_chat_rollup();
        let session = self.active_session_id();
        if let Some(turn) = self.turn_checkpoint(&session, 1).map(|turn| turn.id) {
            self.request_undo_turn_files(turn);
        }
    }

    pub(super) fn scene_chat_starters(&mut self) {
        // A first launch with its folder listed: seeded projects, nothing ever sent.
        self.scene_workspaces();
        self.fleet.agents.clear();
        self.chats.sessions.clear();
        self.new_session();
    }

    pub(super) fn scene_chat_auto_approved(&mut self) {
        self.new_session();
        let mut reply = Msg::assistant("The tests pass.");
        reply.decisions = [
            (
                "replace_in_file",
                "replace_in_file src/backoff.rs",
                "accept_edits",
            ),
            ("run_command", "run_command cargo test", "saved_rule"),
        ]
        .into_iter()
        .map(|(tool, detail, by)| lumen_core::session::Decision {
            tool: tool.into(),
            detail: detail.into(),
            allowed: true,
            by: Some(by.into()),
        })
        .collect();
        let id = self.active_session_id();
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![Msg::user("Fix the retry delay."), reply];
        }
        self.toggle_details(format!("{id}:1:auto"));
    }
}
