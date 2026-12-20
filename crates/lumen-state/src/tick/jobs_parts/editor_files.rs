//! EditorFiles: background jobs and pollers. See [`super`] for the format.
//!
//! Only the EditorFiles owner edits this file. Add `slot("name", &["Struct.field"], &["poll_x"],
//! Some(x_pending), poll_x, true)` rows and the wrapper functions they name.

use super::{JobSlot, slot};
use crate::State;

pub(super) const SLOTS: &[JobSlot] = &[
    slot(
        "background_buffers",
        &[],
        &["poll_background_buffers"],
        None,
        poll_background_buffers,
        false,
    ),
    slot(
        "media_player",
        &[],
        &["poll_media_player"],
        None,
        poll_media_player,
        false,
    ),
];

fn poll_media_player(state: &mut State) -> bool {
    state.poll_media_player()
}

fn poll_background_buffers(state: &mut State) -> bool {
    state.poll_background_buffers()
}
