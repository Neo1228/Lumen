//! Git: scenes for `lumen --scene <name>`.
//!
//! Only the Git owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;
use crate::State;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("light-settings-git-ai", |state| {
        state.scene_settings_git_ai(false, false)
    }),
    ("ko-settings-git-ai", |state| {
        state.scene_settings_git_ai(false, true)
    }),
];

impl State {
    fn scene_settings_git_ai(&mut self, light: bool, ko: bool) {
        if light {
            self.set_theme(false);
        }
        if ko {
            self.set_language(crate::Lang::Ko);
        }
        self.show_settings_pane(crate::SettingsPane::Git);
    }
}
