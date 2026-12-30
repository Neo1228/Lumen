//! Undo and rewind requests from the UI and slash commands.

use super::*;

impl State {
    /// Ask to take back what `turn_id` (and any later turn) changed; requires confirmation.
    pub fn request_undo_turn_files(&mut self, turn_id: u64) -> bool {
        self.checkpoint_commit_stopping();
        let Some(session) = self.active_session() else {
            return false;
        };
        let session_id = session.id.clone();
        match self
            .chat
            .checkpoints
            .request_turn_undo(&session_id, turn_id)
        {
            Ok(count) => {
                let text = lumen_i18n::tr_args(
                    "ui_polish.undo.confirm_status",
                    &[("n", lumen_i18n::Arg::Usize(count))],
                );
                self.status = StatusMessage::info(self.with_restore_warning(text));
                self.save();
                true
            }
            Err(message) => {
                self.status = StatusMessage::info(message);
                false
            }
        }
    }

    /// Pending file restore waiting for confirmation.
    pub fn pending_file_rewind(&self) -> Option<&PendingFileRewind> {
        self.chat.checkpoints.pending_rewind()
    }

    pub fn cancel_file_rewind(&mut self) -> bool {
        let cancelled = self.chat.checkpoints.cancel_rewind();
        if cancelled {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.file_restore_cancelled"));
        }
        cancelled
    }

    /// `/rewind files [n]`: restore the workspace to the latest turn (or `n` turns back), confirming.
    pub(crate) fn slash_rewind_files(&mut self, arg: &str) {
        let back = match arg.trim() {
            "" => 1,
            other => match other.parse::<usize>() {
                Ok(n) if n > 0 => n,
                _ => {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("state.msg.usage_rewind_files_n"));
                    return;
                }
            },
        };
        self.checkpoint_commit_stopping();
        let Some(session) = self.active_session() else {
            return;
        };
        let session_id = session.id.clone();
        match self.chat.checkpoints.request_back(&session_id, back) {
            Ok(count) => {
                let text = lumen_i18n::tr_args(
                    "ui_polish.restore.back_status",
                    &[
                        ("n", lumen_i18n::Arg::Usize(count)),
                        ("back", lumen_i18n::Arg::Usize(back)),
                    ],
                );
                self.status = StatusMessage::info(self.with_restore_warning(text));
                self.save();
            }
            Err(message) => self.status = StatusMessage::info(message),
        }
    }

    pub(crate) fn slash_rewind_confirm(&mut self) {
        if self.pending_file_rewind().is_none() {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.no_file_restore_is_waiting_for_confirmation",
            ));
            return;
        }
        self.confirm_file_rewind();
    }

    pub(crate) fn slash_rewind_cancel(&mut self) {
        if !self.cancel_file_rewind() {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.no_file_restore_is_waiting_for_confirmation",
            ));
        }
    }
}
