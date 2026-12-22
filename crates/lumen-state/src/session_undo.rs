//! Deleting a chat session is undoable for a short while: the removed sessions are kept and a
//! card offers to put them back.

use std::time::Duration;

use lumen_core::tabs::TabKind;

use crate::State;
use crate::i18n::{Arg, tr, tr_args};
use crate::model::Session;
use crate::notify::ToastKind;
use crate::status::StatusMessage;

/// How long a deleted session can be brought back.
pub(crate) const UNDO_WINDOW: Duration = Duration::from_secs(10);

pub(crate) struct DeletedSessions {
    /// Sessions with the index they held, in removal order.
    removed: Vec<(usize, Session)>,
    at: std::time::Instant,
}

impl State {
    /// Keep `session` for undo. `batch` adds to the previous removal (bulk delete).
    pub(crate) fn keep_deleted(&mut self, index: usize, session: Session, batch: bool) {
        let now = self.store.clock.now();
        match self.deleted_sessions.as_mut() {
            Some(kept) if batch => {
                kept.removed.push((index, session));
                kept.at = now;
            }
            _ => {
                self.deleted_sessions = Some(DeletedSessions {
                    removed: vec![(index, session)],
                    at: now,
                });
            }
        }
        self.drop_toasts(ToastKind::Deleted);
        let title = self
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
        self.deleted_sessions.as_ref().is_some_and(|kept| {
            self.store.clock.now().saturating_duration_since(kept.at) < UNDO_WINDOW
        })
    }

    /// Put the sessions of the latest delete back where they were.
    pub fn undo_session_delete(&mut self) -> bool {
        if !self.can_undo_session_delete() {
            return false;
        }
        let Some(kept) = self.deleted_sessions.take() else {
            return false;
        };
        for (index, session) in kept.removed.into_iter().rev() {
            // Clearing the only session keeps its row; put the transcript back into it.
            if let Some(cleared) = self.sessions.iter_mut().find(|s| s.id == session.id) {
                *cleared = session;
                continue;
            }
            let index = index.min(self.sessions.len());
            self.sessions.insert(index, session);
            if index <= self.active {
                self.active += 1;
            }
            if let Some(slot) = self.turn.slot_mut()
                && slot.0 >= index
            {
                slot.0 += 1;
            }
        }
        self.drop_toasts(ToastKind::Deleted);
        self.sync_open_tabs();
        self.status = StatusMessage::success(tr("session.undo.restored"));
        self.save();
        true
    }

    /// Delete the session at `index` even when it is answering (already confirmed).
    pub(crate) fn delete_session_now(&mut self, index: usize, batch: bool) {
        if index >= self.sessions.len() {
            return;
        }
        if self
            .turn
            .slot()
            .is_some_and(|(session, _)| session == index)
        {
            self.stop();
        }
        if index == self.active_index() {
            self.delete_current_now(batch);
            return;
        }
        let removed = self.sessions.remove(index);
        self.bench.close(&TabKind::Session(removed.id.clone()));
        if index < self.active {
            self.active -= 1;
        }
        if let Some(slot) = self.turn.slot_mut()
            && slot.0 > index
        {
            slot.0 -= 1;
        }
        self.keep_deleted(index, removed, batch);
        self.sync_open_tabs();
        self.status = StatusMessage::info(tr("state.msg.session_deleted"));
        self.save();
    }
}
