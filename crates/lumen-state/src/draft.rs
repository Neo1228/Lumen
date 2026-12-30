//! Composer draft editing primitives. The model lives in `lumen_core::textfield`; these wrappers
//! lend it the draft (`State::edit_draft`) and keep the historic entry points other modules call.

use lumen_core::dock::PRIMARY_GROUP;

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;

/// Most sessions whose unsent draft is kept while another one is on screen.
const MAX_PARKED_DRAFTS: usize = 64;

/// The unsent input of a session that is not on screen.
pub(crate) struct ParkedDraft {
    pub(crate) session: String,
    pub(crate) text: String,
    pub(crate) cursor: usize,
    pub(crate) images: Vec<lumen_provider::ImageAttachment>,
}

impl State {
    /// Id of the session the composer writes to.
    pub(crate) fn draft_key(&self) -> String {
        self.active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default()
    }

    /// Call after the active session changed from `from`: its draft stays with it, and the
    /// composer takes the draft of the session now on screen.
    pub(crate) fn follow_draft(&mut self, from: &str) {
        let to = self.draft_key();
        if from == to {
            return;
        }
        let text = std::mem::take(&mut self.composer.draft);
        let images = std::mem::take(&mut self.composer.pending_images);
        let cursor = std::mem::take(&mut self.composer.cursor);
        self.park_draft(ParkedDraft {
            session: from.to_owned(),
            text,
            cursor,
            images,
        });
        if let Some(at) = self
            .composer
            .parked_drafts
            .iter()
            .position(|d| d.session == to)
        {
            let parked = self.composer.parked_drafts.remove(at);
            self.composer.cursor = crate::util::clamp_boundary(&parked.text, parked.cursor);
            self.composer.draft = parked.text;
            self.composer.pending_images = parked.images;
        }
        self.composer.preedit.clear();
        self.clear_draft_history();
        self.mark_dirty();
    }

    /// Keep `draft` for its session (nothing to keep: forget the older one).
    pub(crate) fn park_draft(&mut self, draft: ParkedDraft) {
        self.composer
            .parked_drafts
            .retain(|d| d.session != draft.session);
        if draft.text.is_empty() && draft.images.is_empty() {
            return;
        }
        self.composer.parked_drafts.push(draft);
        if self.composer.parked_drafts.len() > MAX_PARKED_DRAFTS {
            self.composer.parked_drafts.remove(0);
        }
    }

    pub(super) fn mark_dirty(&mut self) {
        self.composer.draft_dirty = true;
        self.composer.last_autosave = std::time::Instant::now();
    }

    /// The draft is about to be changed from outside the field (an attached path, a palette
    /// fill): end the current typing run so undo treats it as its own step.
    pub(super) fn snapshot_draft(&mut self) {
        self.edit_draft(|field| field.break_undo_group());
    }

    pub(super) fn clear_draft_history(&mut self) {
        self.composer.fields.draft.clear_history();
        self.composer.fields.recall.reset();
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
        self.composer.preedit.clear();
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
