//! Queued-prompt cards: the rows listed above the composer while prompts wait behind a running
//! turn, and the per-row actions (send now, edit, move, remove).

use crate::State;
use crate::status::StatusMessage;

/// Longest first line shown on a queue card.
const CARD_PREVIEW_CHARS: usize = 120;

/// One queued prompt as the queue panel draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedCard {
    /// First non-empty line, shortened.
    pub preview: String,
    /// Further non-empty lines the prompt carries (the card says "+N lines").
    pub extra_lines: usize,
    /// The whole prompt, for the hover tooltip.
    pub full: String,
}

impl State {
    /// The queued prompts, first to send first.
    #[must_use]
    pub fn chat_queue_cards(&self) -> Vec<QueuedCard> {
        self.turn
            .queue
            .iter()
            .map(|pending| {
                let mut lines = pending
                    .text
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty());
                let first = lines.next().unwrap_or("");
                let mut preview: String = first.chars().take(CARD_PREVIEW_CHARS).collect();
                if first.chars().count() > CARD_PREVIEW_CHARS {
                    preview.push('…');
                }
                QueuedCard {
                    preview,
                    extra_lines: lines.count(),
                    full: pending.text.clone(),
                }
            })
            .collect()
    }

    /// Drop queued prompt `index`. False when there is no such row.
    pub fn remove_queued(&mut self, index: usize) -> bool {
        if self.turn.queue.remove(index).is_none() {
            return false;
        }
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.queued_message_removed"));
        true
    }

    /// Move queued prompt `index` one place earlier (`up`) or later. False at either end.
    pub fn move_queued(&mut self, index: usize, up: bool) -> bool {
        let target = if up {
            match index.checked_sub(1) {
                Some(target) => target,
                None => return false,
            }
        } else {
            index + 1
        };
        if index >= self.turn.queue.len() || target >= self.turn.queue.len() {
            return false;
        }
        self.turn.queue.swap(index, target);
        true
    }

    /// Send queued prompt `index` as soon as possible: it jumps to the front and a running turn
    /// is stopped so the prompt starts at once. False when there is no such row.
    pub fn send_queued_now(&mut self, index: usize) -> bool {
        let Some(pending) = self.turn.queue.remove(index) else {
            return false;
        };
        self.turn.queue.push_front(pending);
        // Stopping holds the queue; this row is the one the person asked for.
        // "Send now" is the person's answer to the spending pause.
        let index = self.active_index();
        self.spend_confirm(index);
        let was_busy = self.busy();
        if was_busy {
            self.stop();
        }
        if let Some(front) = self.turn.queue.front_mut() {
            front.held = false;
        }
        if !was_busy {
            self.drain_pending_prompt();
        }
        true
    }

    /// Pull queued prompt `index` back into the composer for editing (an existing draft stays,
    /// after the pulled text). False when there is no such row.
    pub fn edit_queued(&mut self, index: usize) -> bool {
        let Some(pending) = self.turn.queue.remove(index) else {
            return false;
        };
        let mut text = pending.text;
        if !self.draft.trim().is_empty() {
            text.push_str("\n\n");
            text.push_str(&self.draft);
        }
        self.cursor = text.len();
        self.draft = text;
        self.preedit.clear();
        self.draft_dirty = true;
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.queued_message_moved_to_the_composer",
        ));
        true
    }
}
