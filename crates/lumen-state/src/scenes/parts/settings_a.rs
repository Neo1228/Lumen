//! SettingsA: scenes for `lumen --scene <name>`.
//!
//! Only the SettingsA owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;
use crate::State;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("settings-mcp-add", |state| {
        state.scene_settings_mcp_add(false)
    }),
    ("light-settings-mcp-add", |state| {
        state.scene_settings_mcp_add(true)
    }),
];

impl State {
    fn scene_settings_mcp_add(&mut self, light: bool) {
        use crate::SettingsField as F;
        if light {
            self.set_theme(false);
        }
        self.show_settings_pane(crate::SettingsPane::Mcp);
        for (name, target, args) in [
            ("files", "npx", "-y @scope/files-server"),
            ("docs", "https://mcp.invalid/docs", ""),
        ] {
            self.mcp_form_open(None);
            self.settings_set_text(F::McpName, name);
            self.settings_set_text(F::McpTarget, target);
            self.settings_set_text(F::McpArgs, args);
            self.mcp_form_submit();
        }
        self.mcp_set_enabled("docs", false);
        self.mcp_form_close();
        self.mcp_catalog_open();
    }
}
