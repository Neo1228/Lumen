use super::*;

impl State {
    /// Resend the user prompt of the failed turn: drops the failed answer and sends the prompt
    /// again as it was sent. The Retry button and `/retry` both come here.
    pub fn retry_last_turn(&mut self) -> bool {
        if !self.turn_is_here() && !self.can_retry_last_turn() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.nothing_to_retry"));
            return false;
        }
        let Some(prompt_at) = self.active_session().and_then(|session| {
            session
                .messages
                .iter()
                .rposition(|m| m.role == RoleKind::User)
        }) else {
            return false;
        };
        self.retry_from_user_prompt(prompt_at)
    }

    /// Resend the prompt that produced assistant message `index`: drops that response and
    /// everything after it, then sends the user prompt again. False when `index` is not an
    /// assistant message with a user prompt before it or a turn is running.
    #[cfg(test)]
    pub fn retry_message(&mut self, index: usize) -> bool {
        let Some(session) = self.active_session() else {
            return false;
        };
        let Some(msg) = session.messages.get(index) else {
            return false;
        };
        if msg.role != RoleKind::Assistant {
            return false;
        }
        let Some(prompt_at) = session
            .messages
            .iter()
            .take(index)
            .rposition(|m| m.role == RoleKind::User)
        else {
            return false;
        };
        self.retry_from_user_prompt(prompt_at)
    }

    fn retry_from_user_prompt(&mut self, prompt_at: usize) -> bool {
        if self.turn_is_here() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.busy_stop_or_wait_first"));
            return false;
        }
        let index = self.active_index();
        let Some(session) = self.chats.sessions.get_mut(index) else {
            return false;
        };
        let Some(prompt) = session.messages.get(prompt_at) else {
            return false;
        };
        let raw = prompt.text.clone();
        // The prompt's own images go again; what is staged in the composer stays there.
        let images = crate::attachments::load_message_images(&self.host.data_dir, prompt);
        let removed = session.messages.split_off(prompt_at);
        self.transcript_cut(prompt_at);
        if !self.start_chat_with_images(index, raw, images) {
            // Nothing was sent: put the turn back as it was and say why in the status line.
            let mut reason = None;
            if let Some(session) = self.chats.sessions.get_mut(index) {
                reason = session
                    .messages
                    .drain(prompt_at.min(session.messages.len())..)
                    .rfind(|m| m.error)
                    .map(|m| m.text);
                session.messages.extend(removed);
            }
            self.save();
            self.refresh_chat_find(false);
            let reason =
                reason.unwrap_or_else(|| lumen_i18n::tr("state.msg.retry_could_not_start_a_turn"));
            self.status = StatusMessage::error(reason);
            return false;
        }
        true
    }

    /// Edit-and-resend: move user message `index` (and everything after it) out of the
    /// transcript back into the composer, focused and ready to send.
    #[cfg(test)]
    pub fn edit_and_resend(&mut self, index: usize) -> bool {
        let is_user = self
            .active_session()
            .and_then(|session| session.messages.get(index))
            .is_some_and(|message| message.role == RoleKind::User);
        if !is_user || !self.rewind_to_message(index) {
            return false;
        }
        self.focus_composer();
        self.status = StatusMessage::info(lumen_i18n::tr(
            "state.msg.edit_the_message_and_press_enter_to_resend",
        ));
        true
    }

    /// Whether assistant message `index` can be retried (has a user prompt before it).
    #[cfg(test)]
    pub fn can_retry_message(&self, index: usize) -> bool {
        if self.turn_is_here() {
            return false;
        }
        let Some(session) = self.active_session() else {
            return false;
        };
        session
            .messages
            .get(index)
            .is_some_and(|msg| msg.role == RoleKind::Assistant)
            && session.messages[..index]
                .iter()
                .any(|m| m.role == RoleKind::User)
    }
}
