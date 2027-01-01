//! Tool-approval gate shared by the main turn and subagents.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use lumen_provider::{
    ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalPreview, ApprovalRequest, HarnessMode,
};

use crate::State;
use crate::status::StatusMessage;
use lumen_provider::approval_risk::{ApprovalRisk, classify_request, classify_request_in};
pub use lumen_provider::{ApprovalMode, Permission};

mod companion;
mod decide;
mod gate;
mod ui;
pub(crate) use companion::{ApprovalUi, surface};
pub(crate) use gate::ApprovalExtra;
pub(crate) use gate::PendingApproval;
use gate::*;
pub(crate) use gate::{ApprovalGate, MAIN_TURN_OWNER, Owner};
pub(crate) use ui::ApprovalState;

impl State {
    /// What agents may do without asking.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        self.models.permission
    }
}

impl State {
    /// The only live work is a turn parked on a tool approval: nothing animates until
    /// the user answers, so the window may fall back to the slow idle poll.
    pub(crate) fn waiting_on_approval_only(&self) -> bool {
        self.chat.approval.gate.pending_count() > 0
            && self.active_agents() == 0
            && !self.pending_work_except("approval_gate")
    }

    /// The waiting tool calls, the chat on screen's first: the card and its keys answer the first
    /// one, which must not be another chat's while this one is asking.
    pub fn pending_approvals(&self) -> Vec<Arc<PendingApproval>> {
        let mut pending = self.chat.approval.gate.pending();
        if pending.len() > 1 {
            pending.sort_by_key(|item| {
                !self
                    .approval_session(item)
                    .is_some_and(|id| self.session_on_screen(&id))
            });
        }
        pending
    }

    /// Whether the chat on screen is the one to answer `item`. A request with no chat left to
    /// open (painted scenes, a deleted chat) is answered where it is shown.
    fn approval_is_here(&self, item: &PendingApproval) -> bool {
        self.approval_session(item).is_none_or(|id| {
            self.session_on_screen(&id) || self.chats.session_position(&id).is_none()
        })
    }

    /// The requests the card and its keys may answer: those of the chat on screen.
    #[must_use]
    pub fn visible_approvals(&self) -> Vec<Arc<PendingApproval>> {
        let mut pending = self.chat.approval.gate.pending();
        pending.retain(|item| self.approval_is_here(item));
        pending
    }

    /// Other chats waiting for an answer, as `(session id, title)`, the one asking longest first.
    #[must_use]
    pub fn foreign_approval_chats(&self) -> Vec<(String, String)> {
        let mut chats: Vec<(String, String)> = Vec::new();
        for item in self.chat.approval.gate.pending() {
            if self.approval_is_here(&item) {
                continue;
            }
            if let Some(id) = self.approval_session(&item)
                && !chats.iter().any(|(known, _)| *known == id)
                && let Some(title) = self.chats.chat_title(&id)
            {
                let title = title.to_owned();
                chats.push((id, title));
            }
        }
        chats
    }

    /// Show the chat that is waiting for an answer.
    pub fn open_waiting_chat(&mut self, session: &str) {
        if !self.open_notice_target(session) {
            self.report_missing_target();
        }
    }

    /// The chat that raised request `item`, when known.
    pub(crate) fn approval_session(&self, item: &PendingApproval) -> Option<String> {
        match item.owner {
            Owner::Turn(id) => self
                .chat
                .turn
                .turn(id)
                .map(|(session, _)| session.to_owned()),
            Owner::Agent(id) => self.fleet.chat_of(id).cloned(),
        }
        .or_else(|| self.attention.notify.approval_session(item.id))
    }

    /// The folder the caller of request `item` works in.
    pub(crate) fn approval_cwd(&self, item: &PendingApproval) -> std::path::PathBuf {
        match item.owner {
            Owner::Turn(id) => self.chat.turn.turn(id).map(|(_, run)| run.cwd.clone()),
            Owner::Agent(id) => self.fleet.folder_of(id).cloned(),
        }
        .unwrap_or_else(|| self.ws.cwd.clone())
    }

    /// The Allow and Deny keys answer only while the composer is empty; otherwise Enter sends.
    #[must_use]
    pub fn approval_keys_answer(&self) -> bool {
        self.composer.draft.is_empty()
    }

    /// Why pending request `id` deserves a second look. Plans and questions never do.
    #[must_use]
    pub fn approval_risk(&self, id: u64) -> Option<ApprovalRisk> {
        let extra = self.chat.approval.gate.extra(id);
        if extra.kind != ApprovalKind::Tool {
            return None;
        }
        let pending = self.chat.approval.gate.pending();
        let item = pending.iter().find(|item| item.id == id)?;
        // Another computer's folder says nothing here.
        let cwd = (!self.approval_is_remote(item)).then(|| self.approval_cwd(item));
        classify_request_in(
            &item.tool,
            &item.detail,
            item.preview.as_ref(),
            &extra.context,
            cwd.as_deref(),
        )
    }

    /// Whether the call of request `item` runs on another computer.
    pub(crate) fn approval_is_remote(&self, item: &PendingApproval) -> bool {
        match item.owner {
            Owner::Turn(turn) => self
                .chat
                .turn
                .turn(turn)
                .is_some_and(|(session, _)| self.remote_chat(session).is_some()),
            Owner::Agent(_) => false,
        }
    }

    /// Where pending request `id` runs, when that is not obvious: another workspace than the one on
    /// screen, or a linked worktree. `None` means the visible main checkout.
    #[must_use]
    pub fn approval_location(&self, id: u64) -> Option<String> {
        let pending = self.chat.approval.gate.pending();
        let item = pending.iter().find(|item| item.id == id)?;
        let cwd = &self.approval_cwd(item);
        let path = cwd.to_string_lossy();
        let row = self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.path == path);
        match row {
            Some(row) if row.main && *cwd == self.ws.cwd => None,
            Some(row) if row.branch.is_empty() => Some(row.name),
            Some(row) => Some(format!("{} · {}", row.name, row.branch)),
            None => (*cwd != self.ws.cwd).then(|| crate::attention::folder_name(cwd)),
        }
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    fn state_with_reply(tag: &str) -> (State, lumen_common::testutil::TestDir) {
        let data = lumen_common::testutil::TestDir::with_prefix("lumen-audit", tag);
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.new_session();
        if let Some(session) = state.active_session_mut() {
            session.messages = vec![
                lumen_core::session::Msg::user("go"),
                lumen_core::session::Msg::assistant(""),
            ];
        }
        let index = state.active_index();
        state.simulate_turn(Some((index, 1)));
        (state, data)
    }

    fn reasons(state: &State) -> Vec<String> {
        state
            .active_session()
            .and_then(|session| session.messages.get(1))
            .map(|msg| msg.decisions.iter().filter_map(|d| d.by.clone()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn approvals_given_without_asking_are_kept_with_their_reason() {
        let (mut state, _data) = state_with_reply("auto");
        state.models.permission = Permission::Auto;
        let hook = state.approval_hook(state.turn_owner()).expect("hook");
        assert_eq!(
            hook(ApprovalRequest::tool("run_command", "cargo test")),
            ApprovalDecision::Approve
        );
        assert!(state.record_auto_approvals());
        assert_eq!(reasons(&state), ["auto_mode"]);
        assert!(!state.record_auto_approvals(), "written once");
    }

    #[test]
    fn only_the_ask_hook_answers_a_contained_command_itself() {
        let (mut state, _data) = state_with_reply("contained");
        for (permission, approved) in [(Permission::Ask, true), (Permission::Refuse, false)] {
            state.models.permission = permission;
            let hook = state.approval_hook(state.turn_owner()).expect("hook");
            let mut request = ApprovalRequest::tool("run_command", "run_command ls");
            request.context.contained = true;
            assert_eq!(hook(request).is_approved(), approved, "{permission:?}");
        }
        assert!(state.pending_approvals().is_empty());
        assert!(state.record_auto_approvals());
        assert_eq!(reasons(&state), ["sandbox"]);
    }

    #[test]
    fn a_call_the_mode_ran_is_listed_with_the_mode() {
        let (mut state, _data) = state_with_reply("full");
        let id = state.active_session_id();
        let slot = Some((state.active_index(), 1));
        state.record_auto_approved_call(&id, slot, "run_command", "cargo test\n-q", "full_access");
        assert_eq!(reasons(&state), ["full_access"]);
    }

    #[test]
    fn approving_a_plan_approves_no_later_tool_call() {
        let (mut state, _data) = state_with_reply("plan");
        let hook = state.approval_hook(state.turn_owner()).expect("hook");
        let ask = |request: ApprovalRequest| {
            let hook = Arc::clone(&hook);
            std::thread::spawn(move || hook(request))
        };
        let wait = |state: &State| {
            lumen_common::testutil::wait_for("a card", || !state.pending_approvals().is_empty());
            state.pending_approvals()[0].id
        };
        let mut plan = ApprovalRequest::tool("exit_plan_mode", "1. edit");
        plan.kind = ApprovalKind::PlanReview {
            markdown: "1. edit".into(),
        };
        let planned = ask(plan);
        let id = wait(&state);
        state.decide_approval(id, ApprovalDecision::Approve);
        assert_eq!(planned.join().ok(), Some(ApprovalDecision::Approve));

        let tool = ask(ApprovalRequest::tool("run_command", "cargo test"));
        let id = wait(&state);
        state.decide_approval(id, ApprovalDecision::Deny);
        assert_eq!(tool.join().ok(), Some(ApprovalDecision::Deny));
        assert!(reasons(&state).is_empty());
    }
}

#[cfg(test)]
mod withdrawal_tests {
    use super::*;

    #[test]
    fn allow_after_folding_the_choices_away_leaves_the_skipped_parts_out() {
        let (mut state, _dir) = crate::tests::support::fresh_state("approval-parts");
        let old: String = (0..13).map(|n| format!("line {n}\n")).collect();
        let new = old
            .replace("line 0\n", "zero\n")
            .replace("line 12\n", "twelve\n");
        let preview = lumen_provider::text_diff_preview("a.txt", Some(&old), Some(&new));
        let hunks: Vec<String> = preview.files[0]
            .hunks
            .iter()
            .map(|hunk| hunk.id.clone())
            .collect();
        assert_eq!(hunks.len(), 2);
        let hook = state.approval_hook(MAIN_TURN_OWNER).expect("hook");
        let asked = std::thread::spawn(move || {
            hook(ApprovalRequest {
                preview: Some(preview),
                ..ApprovalRequest::tool("edit", "a.txt")
            })
        });
        while state.pending_approvals().is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let item = state.pending_approvals().remove(0);
        let id = item.id;
        // The card has drawn the whole diff.
        let (key, _) = state.approval_diff_key(id, item.diff().expect("diff"));
        state.note_approval_cut(key, false);
        assert!(!state.approval_unread(id));
        state.toggle_approval_parts(id);
        state.set_approval_hunk_denied(id, &hunks[0], true);
        state.toggle_approval_parts(id);
        assert!(!state.approval_chooses_parts(id));
        state.approve_selected_approval(id);
        assert_eq!(
            asked.join().ok(),
            Some(ApprovalDecision::ApproveHunks(vec![hunks[1].clone()]))
        );
    }

    #[test]
    fn a_withdrawn_request_takes_its_card_with_it() {
        let gate = Arc::new(ApprovalGate::new());
        let mark = lumen_provider::Withdrawal::default();
        let mut request = ApprovalRequest::tool("run_command", "ls");
        request.context.withdrawn = Some(mark.clone());
        let asking = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || asking.request(MAIN_TURN_OWNER, request));
        let deadline = Instant::now() + Duration::from_secs(10);
        while gate.pending_count() == 0 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(gate.pending_count(), 1);
        // Every reader shares one card: its diff is not copied per frame.
        assert!(Arc::ptr_eq(&gate.pending()[0], &gate.pending()[0]));
        mark.withdraw();
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
        assert_eq!(gate.pending_count(), 0);
    }
}
