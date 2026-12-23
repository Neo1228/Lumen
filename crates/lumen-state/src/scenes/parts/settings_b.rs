//! SettingsB: scenes for `lumen --scene <name>`.
//!
//! Only the SettingsB owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;
use crate::State;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("settings-browser-cookies", |state| {
        state.scene_settings_browser_dialog(false)
    }),
    ("light-settings-browser-cookies", |state| {
        state.scene_settings_browser_dialog(true)
    }),
    ("ko-settings-browser-cookies", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_browser_dialog(false)
    }),
];

impl State {
    fn scene_settings_browser_dialog(&mut self, light: bool) {
        if light {
            self.set_theme(false);
        }
        self.show_settings_pane(crate::SettingsPane::Browser);
        self.browser_dialog_open("cookies");
    }
}
