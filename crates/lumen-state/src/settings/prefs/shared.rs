//! Picking up what another window saved to the settings files.

use crate::persist::SharedSettings;
use std::sync::atomic::Ordering;

use crate::State;

impl State {
    /// Take over settings another window saved. True when something changed.
    pub(crate) fn poll_shared_settings(&mut self) -> bool {
        // Scenes pin their settings.
        if self.host.scene_fixed {
            return false;
        }
        let dir = self.host.data_dir.clone();
        let ui = &mut self.app.settings_ui;
        let prefs = ui.prefs.refresh(&dir);
        let other = ui.workflow.refresh(&dir) | ui.general_file.refresh(&dir);
        if prefs {
            ui.os_follow_theme
                .store(ui.prefs.follow_system_theme, Ordering::Relaxed);
            lumen_i18n::set_current(self.lang());
        }
        let panes = self.fleet.agent_launch.prefs.refresh(&dir);
        if panes {
            self.fleet.agent_launch.prefs.apply_runtime(&dir);
            self.sync_agent_tools();
            self.reload_catalog();
        }
        prefs || other || panes
    }
}
