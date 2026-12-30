//! Deleting a chat session is undoable for a short while: the removed sessions are kept and a
//! card offers to put them back.

use std::time::Duration;

use lumen_core::tabs::TabKind;

use crate::State;
use crate::chat::PendingPrompt;
use crate::model::Session;
use crate::notify::ToastKind;
use crate::status::StatusMessage;
use lumen_i18n::{Arg, tr, tr_args};

/// How long a deleted session can be brought back.
pub(crate) const UNDO_WINDOW: Duration = Duration::from_secs(10);

pub(crate) struct DeletedSessions {
    /// Sessions with the index they held, in removal order.
    removed: Vec<(usize, Session)>,
    at: std::time::Instant,
    /// Their queued prompts: they leave and come back with them.
    queued: Vec<PendingPrompt>,
}

impl State {
    /// Remove and return the prompts queued for chat `id`.
    fn take_queued(&mut self, id: &str) -> Vec<PendingPrompt> {
        let mut taken = Vec::new();
        let mut kept = std::collections::VecDeque::new();
        for pending in std::mem::take(&mut self.chat.turn.queue) {
            if pending.terminal.is_none() && pending.session.as_deref() == Some(id) {
                taken.push(pending);
            } else {
                kept.push_back(pending);
            }
        }
        self.chat.turn.queue = kept;
        taken
    }

    /// Keep `session` for undo. `batch` adds to the previous removal (bulk delete).
    pub(crate) fn keep_deleted(&mut self, index: usize, session: Session, batch: bool) {
        let now = self.store.clock.now();
        let queued = self.take_queued(&session.id);
        if !batch {
            self.evidence_purge_deleted();
            // The delete this one replaces can no longer be undone.
            self.purge_deleted_chats(true);
        }
        self.evidence_trash(&session.id);
        match self.chats.deleted_sessions.as_mut() {
            Some(kept) if batch => {
                kept.removed.push((index, session));
                kept.queued.extend(queued);
                kept.at = now;
            }
            _ => {
                self.chats.deleted_sessions = Some(DeletedSessions {
                    removed: vec![(index, session)],
                    at: now,
                    queued,
                });
            }
        }
        self.attention.notify.drop_toasts(ToastKind::Deleted);
        let title = self
            .chats
            .deleted_sessions
            .as_ref()
            .map(|kept| match kept.removed.as_slice() {
                [(_, only)] => only.title.clone(),
                many => tr_args(
                    "session.undo.count",
                    &[("count", Arg::Str(&many.len().to_string()))],
                ),
            })
            .unwrap_or_default();
        self.push_toast(
            ToastKind::Deleted,
            &tr("state.msg.session_deleted"),
            &title,
            "",
            None,
        );
    }

    /// True while the latest delete can still be taken back.
    pub fn can_undo_session_delete(&self) -> bool {
        self.chats.deleted_sessions.as_ref().is_some_and(|kept| {
            self.store.clock.now().saturating_duration_since(kept.at) < UNDO_WINDOW
        })
    }

    /// Put the sessions of the latest delete back where they were.
    pub fn undo_session_delete(&mut self) -> bool {
        if !self.can_undo_session_delete() {
            return false;
        }
        let Some(kept) = self.chats.deleted_sessions.take() else {
            return false;
        };
        for (index, session) in kept.removed.into_iter().rev() {
            self.evidence_restore(&session.id);
            // Clearing the only session keeps its row; put the transcript back into it.
            if let Some(cleared) = self.chats.sessions.iter_mut().find(|s| s.id == session.id) {
                *cleared = session;
                continue;
            }
            let index = index.min(self.chats.sessions.len());
            self.chats.sessions.insert(index, session);
            if index <= self.chats.active {
                self.chats.active += 1;
            }
        }
        self.chat.turn.queue.extend(kept.queued);
        self.attention.notify.drop_toasts(ToastKind::Deleted);
        self.sync_open_tabs();
        self.status = StatusMessage::success(tr("session.undo.restored"));
        self.save();
        true
    }

    /// End the undo of the latest delete and hand over the chats it was keeping.
    pub(crate) fn give_up_deleted(&mut self) -> Vec<Session> {
        self.chats
            .deleted_sessions
            .take()
            .into_iter()
            .flat_map(|kept| kept.removed)
            .map(|(_, session)| session)
            .collect()
    }

    /// Sessions that can still be brought back.
    pub(crate) fn deleted_transcripts(&self) -> impl Iterator<Item = &Session> {
        self.chats
            .deleted_sessions
            .iter()
            .flat_map(|kept| kept.removed.iter().map(|(_, session)| session))
    }

    /// Delete the session at `index` even when it is answering (already confirmed).
    pub(crate) fn delete_session_now(&mut self, index: usize, batch: bool) {
        if index >= self.chats.sessions.len() {
            return;
        }
        let id = self.chats.sessions[index].id.clone();
        // Undo must get the transcript back: the save below removes the spill file.
        self.hydrate_session(&id);
        if self.chat.turn.busy_in(&id) {
            self.stop_chat_turn(&id);
            self.halt_goal_check(&id);
        }
        if index == self.active_index() {
            self.delete_current_now(batch);
            return;
        }
        let removed = self.chats.sessions.remove(index);
        self.layout
            .bench
            .close(&TabKind::Session(removed.id.clone()));
        if index < self.chats.active {
            self.chats.active -= 1;
        }
        self.keep_deleted(index, removed, batch);
        self.sync_open_tabs();
        self.status = StatusMessage::info(tr("state.msg.session_deleted"));
        self.save();
    }
}
