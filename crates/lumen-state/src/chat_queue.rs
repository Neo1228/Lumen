//! Queued-prompt cards: the rows listed above the composer while prompts wait behind a running
//! turn, and the per-row actions (send now, edit, move, remove).

use std::path::Path;

use crate::State;
use crate::status::StatusMessage;
use crate::turn_machine::{Blocked, MAX_CONCURRENT_TURNS};
use crate::util::shorten;
use lumen_i18n::Arg;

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
    /// The chat the prompt is for, when that is not the one on screen.
    pub chat: Option<String>,
    /// Send now stops this chat's own running turn first.
    pub interrupts: bool,
    /// Why the prompt waits besides its own chat: another chat in the folder, or the cap.
    pub waiting: Option<String>,
}

impl State {
    /// The queued prompts, first to send first.
    #[must_use]
    pub fn chat_queue_cards(&self) -> Vec<QueuedCard> {
        let active = self.active_session_id();
        self.chat
            .turn
            .queue
            .iter()
            .map(|pending| {
                let agent = pending.terminal.as_deref().map(|pane| {
                    self.pane_agent_name(pane)
                        .map_or_else(|| lumen_i18n::tr("korean.msg.the_agent"), str::to_owned)
                });
                let mut lines = pending
                    .text
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty());
                let first = lines.next().unwrap_or("");
                let mut preview: String = first.chars().take(CARD_PREVIEW_CHARS).collect();
                if first.chars().count() > CARD_PREVIEW_CHARS {
                    preview.push_str("...");
                }
                let id = pending.session.as_deref().unwrap_or(&active);
                let folder = pending.workspace.as_deref().map(Path::new);
                let waiting =
                    self.turn_admission(id, folder)
                        .err()
                        .and_then(|blocked| match blocked {
                            Blocked::Folder(other) => Some(lumen_i18n::tr_args(
                                "chat.queue.after_chat",
                                &[(
                                    "title",
                                    Arg::Str(&shorten(
                                        self.chats.chat_title(&other).unwrap_or_default(),
                                        24,
                                    )),
                                )],
                            )),
                            Blocked::Full => Some(lumen_i18n::tr_args(
                                "chat.queue.running_cap",
                                &[("n", Arg::Usize(MAX_CONCURRENT_TURNS))],
                            )),
                            Blocked::Busy | Blocked::Stopping | Blocked::NoAgent => None,
                        });
                let extra_lines = lines.count();
                if let Some(agent) = agent {
                    return QueuedCard {
                        preview,
                        extra_lines,
                        full: pending.text.clone(),
                        waiting: Some(lumen_i18n::tr_args(
                            "chat.queue.after_agent",
                            &[("agent", Arg::Str(&agent))],
                        )),
                        chat: Some(agent),
                        interrupts: false,
                    };
                }
                QueuedCard {
                    preview,
                    extra_lines,
                    full: pending.text.clone(),
                    chat: (id != active)
                        .then(|| self.chats.chat_title(id))
                        .flatten()
                        .map(|title| shorten(title, 24)),
                    interrupts: self.chat.turn.busy_in(id),
                    waiting,
                }
            })
            .collect()
    }

    /// Drop queued prompt `index`. False when there is no such row.
    pub fn remove_queued(&mut self, index: usize) -> bool {
        if self.chat.turn.queue.remove(index).is_none() {
            return false;
        }
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.queued_message_removed"));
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
        if index >= self.chat.turn.queue.len() || target >= self.chat.turn.queue.len() {
            return false;
        }
        self.chat.turn.queue.swap(index, target);
        true
    }

    /// Send queued prompt `index` as soon as possible: it jumps to the front, and the running
    /// turn of its own chat is stopped so it starts at once. Other chats are never stopped; a
    /// prompt that has to wait for one says so. False when there is no such row.
    pub fn send_queued_now(&mut self, index: usize) -> bool {
        // A terminal agent is never interrupted or typed at while busy.
        if let Some(pane) = self
            .chat
            .turn
            .queue
            .get(index)
            .and_then(|pending| pending.terminal.clone())
        {
            if let Some(pending) = self.chat.turn.queue.get_mut(index) {
                pending.held = false;
            }
            if self.pane_agent_ready(&pane) {
                self.deliver_queued_to_terminal(index);
            } else {
                let agent = self.pane_agent_name(&pane).unwrap_or_default();
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "review_loop.queued.agent_busy",
                    &[("agent", Arg::Str(agent))],
                ));
            }
            return true;
        }
        let Some(pending) = self.chat.turn.queue.remove(index) else {
            return false;
        };
        let id = pending
            .session
            .clone()
            .unwrap_or_else(|| self.active_session_id());
        let folder = pending.workspace.clone();
        self.chat.turn.queue.push_front(pending);
        // Stopping holds the chat's queue; this row is the one the person asked for.
        // "Send now" is the person's answer to the spending pause.
        let target = self
            .chats
            .session_position(&id)
            .unwrap_or_else(|| self.active_index());
        self.spend_confirm(target);
        let was_busy = self.chat.turn.busy_in(&id);
        if was_busy {
            self.stop_chat_turn(&id);
            self.save();
        }
        if let Some(front) = self.chat.turn.queue.front_mut() {
            front.held = false;
        }
        match self.turn_admission(&id, folder.as_deref().map(Path::new)) {
            Ok(()) if !was_busy => {
                self.drain_pending_prompt();
            }
            Ok(()) => {}
            Err(blocked) => {
                if let Some(reason) = self.blocked_reason(&blocked) {
                    self.status = StatusMessage::info(reason);
                }
            }
        }
        true
    }

    /// Pull queued prompt `index` back into the composer for editing (an existing draft stays,
    /// after the pulled text). False when there is no such row.
    pub fn edit_queued(&mut self, index: usize) -> bool {
        let Some(pending) = self.chat.turn.queue.remove(index) else {
            return false;
        };
        let mut text = pending.text;
        if !self.composer.draft.trim().is_empty() {
            text.push_str("\n\n");
            text.push_str(&self.composer.draft);
        }
        self.composer.cursor = text.len();
        self.composer.draft = text;
        self.composer.preedit.clear();
        self.composer.draft_dirty = true;
        self.status = StatusMessage::info(lumen_i18n::tr(
            "state.msg.queued_message_moved_to_the_composer",
        ));
        true
    }
}
