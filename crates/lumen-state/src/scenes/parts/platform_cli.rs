//! PlatformCli: scenes for `lumen --scene <name>`.
//!
//! Only the PlatformCli owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("settings-import-preview", |state| {
        state.set_theme(true);
        state.scene_settings_import();
    }),
    ("light-settings-import-preview", |state| {
        state.set_theme(false);
        state.scene_settings_import();
    }),
    ("settings-editor-import", |state| {
        state.set_theme(true);
        state.scene_editor_import();
    }),
    ("light-settings-editor-import", |state| {
        state.set_theme(false);
        state.scene_editor_import();
    }),
    ("settings-remove-data", |state| {
        state.set_theme(true);
        state.scene_remove_data();
    }),
    ("light-settings-remove-data", |state| {
        state.set_theme(false);
        state.scene_remove_data();
    }),
    ("safe-mode", |state| {
        state.set_theme(true);
        state.scene_safe_mode();
    }),
    ("light-safe-mode", |state| {
        state.set_theme(false);
        state.scene_safe_mode();
    }),
];
