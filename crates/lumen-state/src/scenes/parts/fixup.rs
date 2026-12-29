//! Fixup: scenes for `lumen --scene <name>`.
//!
//! Only the Fixup owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("approval-delete", |state| state.scene_approval_delete()),
    ("dark-approval-delete", |state| {
        state.set_theme(true);
        state.scene_approval_delete();
    }),
    ("ko-approval-delete", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_approval_delete();
    }),
    ("turn-stalled", |state| state.scene_turn_stalled()),
    ("dark-turn-stalled", |state| {
        state.set_theme(true);
        state.scene_turn_stalled();
    }),
    ("chat-signed-out", |state| state.scene_chat_signed_out()),
    ("dark-chat-signed-out", |state| {
        state.set_theme(true);
        state.scene_chat_signed_out();
    }),
    ("chat-undo", |state| state.scene_chat_undo()),
    ("dark-chat-undo", |state| {
        state.set_theme(true);
        state.scene_chat_undo();
    }),
    ("chat-starters", |state| state.scene_chat_starters()),
    ("dark-chat-starters", |state| {
        state.set_theme(true);
        state.scene_chat_starters();
    }),
    ("chat-auto-approved", |state| {
        state.scene_chat_auto_approved()
    }),
    ("dark-chat-auto-approved", |state| {
        state.set_theme(true);
        state.scene_chat_auto_approved();
    }),
];
