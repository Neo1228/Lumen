//! Composer draft editing primitives. The model lives in `lumen_core::textfield`; these wrappers
//! lend it the draft (`State::edit_draft`) and keep the historic entry points other modules call.

use lumen_core::dock::PRIMARY_GROUP;

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;

impl State {
    pub(super) fn mark_dirty(&mut self) {
        self.draft_dirty = true;
        self.last_autosave = std::time::Instant::now();
    }

    /// The draft is about to be changed from outside the field (an attached path, a palette
    /// fill): end the current typing run so undo treats it as its own step.
    pub(super) fn snapshot_draft(&mut self) {
        self.edit_draft(|field| field.break_undo_group());
    }

    pub(super) fn clear_draft_history(&mut self) {
        self.fields.draft.clear_history();
        self.fields.recall.reset();
    }

    pub(super) fn draft_undo_action(&mut self) {
        if !self.edit_draft(|field| field.undo()) {
            self.status = StatusMessage::info(crate::status::nothing_to_undo());
            return;
        }
        self.focus_chat_after_history();
    }

    pub(super) fn draft_redo_action(&mut self) {
        if !self.edit_draft(|field| field.redo()) {
            self.status = StatusMessage::info(crate::status::nothing_to_redo());
            return;
        }
        self.focus_chat_after_history();
    }

    fn focus_chat_after_history(&mut self) {
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.preedit.clear();
    }

    /// Type or paste `text` at the caret, replacing the selection.
    pub(super) fn insert_draft(&mut self, text: &str) {
        self.edit_draft(|field| field.insert(text));
    }

    pub(super) fn backspace_draft(&mut self) {
        self.edit_draft(|field| field.backspace());
    }

    pub(super) fn delete_draft(&mut self) {
        self.edit_draft(|field| field.delete_forward());
    }
}
