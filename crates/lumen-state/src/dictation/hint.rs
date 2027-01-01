//! What the status line says while a recording runs.

use crate::State;
use crate::status::StatusMessage;
use lumen_i18n::{Arg, tr, tr_args};

impl State {
    /// The status line of a recording, with the chord that stops it.
    pub(super) fn announce_recording(&mut self) {
        let keys = self.shortcut_label("chat.dictation");
        let hint = if keys.is_empty() {
            tr("state.dictation.recording_hint_unbound")
        } else {
            tr_args(
                "state.dictation.recording_hint",
                &[("shortcut", Arg::Str(&keys))],
            )
        };
        self.status = StatusMessage::info(hint);
    }
}
