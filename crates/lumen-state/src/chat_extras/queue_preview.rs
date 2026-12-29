use super::*;

impl State {
    /// Prompts waiting behind the running turn (from this composer or the CLI queue).
    pub fn chat_queued_count(&self) -> usize {
        self.chat.turn.queue.len()
    }

    /// First queued prompt's text, shortened for the indicator chip.
    pub fn chat_queued_preview(&self) -> Option<String> {
        let first = self.chat.turn.queue.front()?;
        let line = first.text.lines().next().unwrap_or("").trim();
        if line.is_empty() {
            return Some(lumen_i18n::tr("korean.msg.queued_message"));
        }
        let mut out: String = line.chars().take(QUEUED_PREVIEW_CHARS).collect();
        if line.chars().count() > QUEUED_PREVIEW_CHARS {
            out.push('…');
        }
        Some(out)
    }

    /// A typed draft that is waiting while a turn runs (Enter will queue it).
    pub fn chat_draft_pending(&self) -> bool {
        self.enter_would_queue() && !self.composer.draft.trim().is_empty()
    }

    /// Whether the chat on screen cannot start a turn now, so a plain send waits in line.
    #[must_use]
    pub fn enter_would_queue(&self) -> bool {
        self.turn_admission(&self.active_session_id(), None)
            .is_err()
    }

    /// Queue the composer's draft behind the running turn. The composer clears and the status
    /// says where it went. Returns false when nothing was queued.
    pub(crate) fn queue_composer_draft(&mut self) -> bool {
        let raw = self.composer.draft.trim().to_owned();
        if raw.is_empty() {
            return false;
        }
        if self.chats.sessions.is_empty() {
            return false;
        }
        let session = self.active_session().map(|s| s.id.clone());
        if !self.queue_prompt(raw, session, Vec::new()) {
            return false;
        }
        self.composer.draft.clear();
        self.composer.cursor = 0;
        self.composer.preedit.clear();
        self.clear_draft_history();
        self.composer.draft_dirty = true;
        let count = self.chat.turn.queue.len();
        self.status = StatusMessage::info(if count == 1 {
            lumen_i18n::tr("state.msg.message_queued_sends_when_this_turn_ends")
        } else {
            lumen_i18n::tr_args(
                "a11y_i18n.plural.state.msg.count_messages_queued",
                &[(
                    "count",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&count)),
                )],
            )
        });
        true
    }

    /// New messages arrived while the transcript is scrolled up (0 at the bottom). View-driven:
    /// seeing the bottom marks the transcript read.
    pub fn chat_unread_count(&self) -> usize {
        let Some(session) = self.active_session() else {
            return 0;
        };
        let len = session.messages.len();
        if self.transcript.scroll_up + self.transcript.chat_scroll_extra.get() <= 0.5 {
            let mut seen = self.transcript.chat_extras.seen.borrow_mut();
            *seen = (session.id.clone(), len);
            return 0;
        }
        let mut seen = self.transcript.chat_extras.seen.borrow_mut();
        if seen.0 != session.id {
            *seen = (session.id.clone(), len);
            return 0;
        }
        len.saturating_sub(seen.1)
    }
}
