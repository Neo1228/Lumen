//! SettingsB: scenes for `lumen --scene <name>`.
//!
//! Only the SettingsB owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;
use crate::State;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("settings-browser-profile", |state| {
        state.scene_settings_browser_dialog("profile", false)
    }),
    ("light-settings-browser-profile", |state| {
        state.scene_settings_browser_dialog("profile", true)
    }),
    ("settings-browser-cookies", |state| {
        state.scene_settings_browser_dialog("cookies", false)
    }),
    ("light-settings-browser-cookies", |state| {
        state.scene_settings_browser_dialog("cookies", true)
    }),
    ("settings-browser-permissions", |state| {
        state.scene_settings_browser_dialog("permissions", false)
    }),
    ("light-settings-browser-permissions", |state| {
        state.scene_settings_browser_dialog("permissions", true)
    }),
    ("ko-settings-browser-profile", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_browser_dialog("profile", false)
    }),
    ("ko-settings-browser-cookies", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_browser_dialog("cookies", false)
    }),
    ("ko-settings-browser-permissions", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_browser_dialog("permissions", false)
    }),
];

impl State {
    fn scene_settings_browser_dialog(&mut self, kind: &str, light: bool) {
        if light {
            self.set_theme(false);
        }
        self.show_settings_pane(crate::SettingsPane::Browser);
        if kind == "permissions" {
            self.edit_pane_prefs(|p| {
                p.browser_site_permissions
                    .insert("https://docs.lumen.test".to_owned(), "Allow".to_owned());
                p.browser_site_permissions
                    .insert("https://linear.app".to_owned(), "Block".to_owned());
            });
        }
        if kind == "profile" {
            self.edit_pane_prefs(|p| {
                p.browser_profiles = vec!["Work".to_owned()];
            });
        }
        self.browser_dialog_open(kind);
    }
}
