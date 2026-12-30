//! What a deleted chat leaves on disk. Its stored shaken texts, the `@file` text moved out of the
//! transcript among them, go as soon as the delete can no longer be taken back; images and inline
//! `@file` text leave with the transcript.

use lumen_core::session::ToolRound;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lumen_core::shake;
use lumen_provider::spill;

use crate::State;
use crate::chat::SPILL_DIR;
use crate::model::{Msg, Session};

/// How long a stored text outlives its last use.
const SPILL_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3_600);

/// Drop, once per run, the stored texts nothing has used for a while. Call off the UI thread.
pub(crate) fn collect_old_spills() {
    static COLLECTED: std::sync::Once = std::sync::Once::new();
    COLLECTED.call_once(|| {
        spill::collect_garbage(SPILL_MAX_AGE);
    });
}

/// The stored texts that stand in for attached files of `msg`: the store has the only copy.
fn attachment_ids(msg: &Msg) -> Vec<String> {
    let Some(id) = &msg.attached_ref else {
        return Vec::new();
    };
    let mut ids = shake::stored_ids(msg.attached.as_deref().unwrap_or_default());
    ids.push(id.clone());
    ids
}

/// The stored texts the recorded calls name.
fn round_refs(rounds: &[ToolRound]) -> impl Iterator<Item = String> {
    rounds
        .iter()
        .flat_map(|round| &round.calls)
        .flat_map(|call| {
            let mut ids = shake::stored_ids(&call.result);
            ids.extend(shake::stored_ids(&call.arguments));
            ids
        })
}

/// Every id a request built from `session` can have stored a text under: each of its blocks and
/// tool logs, whether or not it is marked now (an undone shake leaves the text behind).
fn spill_ids(session: &Session) -> Vec<String> {
    let mut ids = Vec::new();
    for msg in &session.messages {
        ids.extend(attachment_ids(msg));
        let text = msg.attached.as_deref().unwrap_or(&msg.text);
        ids.extend(
            shake::blocks(text)
                .into_iter()
                .map(|block| spill::id_of(&text[block.span])),
        );
        if !msg.tools.is_empty() {
            ids.push(spill::id_of(&shake::tool_spill_text(&msg.tools)));
            ids.extend(msg.tools.iter().map(|tool| spill::id_of(&tool.result)));
        }
        if !msg.rounds.is_empty() {
            // What a shake cuts from the rounds, and what recording them already stored.
            let replaced = shake::shake_rounds(&msg.rounds, &spill::id_of).1;
            ids.extend(replaced.iter().map(|text| spill::id_of(text)));
            ids.extend(round_refs(&msg.rounds));
            ids.push(spill::id_of(&shake::tool_spill_text(
                msg.unrecorded_tools(),
            )));
        }
    }
    ids
}

impl State {
    /// From `tick`: collect old texts when the app starts, not only when a turn runs, and purge
    /// a delete whose undo window has closed.
    pub(crate) fn purge_tick(&mut self) {
        static STARTED: AtomicBool = AtomicBool::new(false);
        if !STARTED.swap(true, Ordering::Relaxed) {
            spill::set_root(&self.host.data_dir.join(SPILL_DIR));
            std::thread::spawn(collect_old_spills);
        }
        if self.deleted_transcripts().next().is_some() && !self.can_undo_session_delete() {
            self.evidence_purge_deleted();
            self.purge_deleted_chats(true);
        }
    }

    /// Give up the deleted chats kept for undo and drop what they stored. `background` keeps the
    /// disk work off the UI thread; at exit it has to finish first.
    pub(crate) fn purge_deleted_chats(&mut self, background: bool) {
        let given_up = self.give_up_deleted();
        if given_up.is_empty() {
            return;
        }
        self.purge_from_disk(given_up.iter().map(|session| session.id.clone()));
        for session in &given_up {
            // A cleared chat lives on under its id.
            if !self.chats.sessions.iter().any(|kept| kept.id == session.id) {
                self.set_shake_held(&session.id, false);
            }
        }
        spill::set_root(&self.host.data_dir.join(SPILL_DIR));
        let mut ids: BTreeSet<String> = given_up.iter().flat_map(spill_ids).collect();
        // A running turn may be about to read a text with the same content. Any other chat
        // writes what it names again before its next request, except attached files it no
        // longer holds: those stay.
        for session in &self.chats.sessions {
            for id in session.messages.iter().flat_map(attachment_ids) {
                ids.remove(&id);
            }
            if self.chat.turn.busy_in(&session.id) {
                for id in spill_ids(session) {
                    ids.remove(&id);
                }
            }
        }
        let remove = move || {
            for id in &ids {
                spill::remove(id);
            }
        };
        if background {
            std::thread::spawn(remove);
        } else {
            remove();
        }
    }
}

#[cfg(test)]
#[path = "tests/chat_edge.rs"]
mod tests;
