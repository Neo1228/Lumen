//! The reply line inside an approval or plan card: words that go with the decline ("Or tell the
//! agent what to do instead"), and the typed answer of a question card. Both are fields the
//! runtime edits (caret, selection, IME); this module keeps their text per pending request.

use lumen_provider::ApprovalDecision;

use crate::State;

/// Key of the reply field of an approval or plan card.
pub const APPROVAL_REPLY_KEY: &str = "approval.reply";
/// Prefix of the typed-answer field key of a question card (`agent.question.typed.<id>`).
pub const QUESTION_TYPED_PREFIX: &str = "agent.question.typed.";
/// Longest reply the card takes, in characters (the agent protocol caps a decline reason).
pub(crate) const APPROVAL_REPLY_MAX_CHARS: usize = 16 * 1024;

impl State {
    /// Words typed on the reply line of pending request `id`.
    #[must_use]
    pub fn approval_reply(&self, id: u64) -> String {
        self.chat
            .approval
            .ui
            .replies
            .get(&id)
            .cloned()
            .unwrap_or_default()
    }

    /// Replace the reply text of request `id` (an empty text drops it).
    pub fn set_approval_reply(&mut self, id: u64, text: &str) {
        let text: String = text.chars().take(APPROVAL_REPLY_MAX_CHARS).collect();
        if text.is_empty() {
            self.chat.approval.ui.replies.remove(&id);
        } else {
            self.chat.approval.ui.replies.insert(id, text);
        }
    }

    /// Whether a reply field of a card holds keyboard focus.
    #[must_use]
    pub fn approval_field_focused(&self) -> bool {
        self.composer
            .fields
            .kb_focus
            .as_deref()
            .is_some_and(|key| key == APPROVAL_REPLY_KEY || key.starts_with(QUESTION_TYPED_PREFIX))
    }

    /// Whether the reply field has focus and holds words (Escape clears them first).
    #[must_use]
    pub(crate) fn approval_reply_focused_with_words(&self) -> bool {
        self.composer.fields.kb_focus.as_deref() == Some(APPROVAL_REPLY_KEY)
            && self
                .visible_approvals()
                .first()
                .is_some_and(|item| !self.approval_reply(item.id).is_empty())
    }

    /// Esc on the reply line: drop the typed words and keep the card.
    pub(crate) fn clear_approval_reply_focused(&mut self) {
        if let Some(item) = self.visible_approvals().first() {
            self.chat.approval.ui.replies.remove(&item.id);
        }
    }

    /// Send the typed words with the decline of request `id`. Nothing typed: nothing happens.
    pub fn send_approval_reply(&mut self, id: u64) {
        let words = self.approval_reply(id);
        let words = words.trim();
        if words.is_empty() {
            return;
        }
        // A tool call's words steer, so an agent that hears none with a denial gets them next.
        if self.approval_summary(id).is_some() {
            let words = words.to_owned();
            self.decline_with_words(id, words.clone(), Some(words));
            return;
        }
        let decision = ApprovalDecision::DenyWith(words.to_owned());
        self.decide_approval(id, decision);
    }

    /// Esc/Cancel note: drop the words of request `id`.
    pub fn clear_approval_reply(&mut self, id: u64) {
        self.chat.approval.ui.replies.remove(&id);
    }

    /// Typed answer of question `index` of card `id` (the field text).
    pub fn set_question_typed(&mut self, id: u64, text: &str) {
        let questions = self.approval_questions(id);
        let current = self.question_ui(id).current;
        let Some(question) = questions.get(current) else {
            return;
        };
        let multi = question.multi_select;
        self.chat.approval.ui.advance = None;
        let Some(ui) = self.question_ui_mut(id) else {
            return;
        };
        let text: String = text.chars().take(APPROVAL_REPLY_MAX_CHARS).collect();
        let has_words = !text.trim().is_empty();
        ui.other[current] = text;
        if has_words && !multi {
            ui.picks[current].clear();
        }
    }
}
