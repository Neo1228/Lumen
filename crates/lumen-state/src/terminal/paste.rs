//! Multi-line paste safety: a paste containing a line break waits for confirmation before
//! it reaches the shell, showing the line count and a short preview. Single-line pastes go
//! through immediately. Confirmed text is sanitised and bracketed per session as usual and
//! follows the input broadcast selection.

use lumen_input::KeyInput;

use super::view::PastePromptView;
use crate::{State, status::StatusMessage};

/// First characters of the pending text shown in the prompt.
const PREVIEW_CHARS: usize = 160;

pub(crate) struct PendingPaste {
    pub(super) text: String,
}

impl State {
    /// Ask before a multi-line paste reaches the shell.
    pub(crate) fn terminal_request_paste(&mut self, text: &str) {
        if !text.contains(['\n', '\r']) {
            self.terminal_paste_now(text);
            return;
        }
        self.terms.term.history.open = false;
        self.terms.term.paste_prompt = Some(PendingPaste {
            text: text.to_owned(),
        });
    }

    /// Paste `text` into the active terminal (and selected broadcast panes), sanitised and
    /// bracketed when the program asked for it.
    pub(super) fn terminal_paste_now(&mut self, text: &str) {
        self.sync_terminal_pane();
        if let Some(session) = self
            .terms
            .term
            .session
            .as_mut()
            .filter(|session| !session.exited)
        {
            session.paste(text);
        }
        if self.terms.term.broadcast {
            for pane in self.terms.term_panes.values_mut() {
                if pane.broadcast
                    && let Some(session) = pane.session.as_mut().filter(|session| !session.exited)
                {
                    session.paste(text);
                }
            }
        }
    }

    pub fn terminal_confirm_paste(&mut self) {
        let Some(pending) = self.terms.term.paste_prompt.take() else {
            return;
        };
        self.terminal_paste_now(&pending.text);
        self.terms.term.dirty = true;
    }

    pub fn terminal_cancel_paste(&mut self) {
        if self.terms.term.paste_prompt.take().is_some() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.paste_cancelled"));
        }
    }

    /// Keys while the paste prompt is open: Enter confirms, Escape cancels, everything else
    /// is held so a stray character cannot reach the shell behind the prompt.
    pub(crate) fn terminal_paste_key(&mut self, key: &KeyInput) -> bool {
        if self.terms.term.paste_prompt.is_none() {
            return false;
        }
        match key {
            KeyInput::Enter => self.terminal_confirm_paste(),
            KeyInput::Escape => self.terminal_cancel_paste(),
            _ => {}
        }
        true
    }

    /// The confirmation prompt for the view.
    pub(super) fn terminal_paste_view(&self) -> Option<PastePromptView> {
        let pending = self.terms.term.paste_prompt.as_ref()?;
        let lines = pending.text.lines().count().max(1);
        let preview: String = pending
            .text
            .chars()
            .filter(|ch| !ch.is_control() || *ch == '\n')
            .take(PREVIEW_CHARS)
            .collect();
        Some(PastePromptView {
            lines,
            preview,
            truncated: pending.text.chars().count() > PREVIEW_CHARS,
        })
    }
}
