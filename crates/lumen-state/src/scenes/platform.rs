//! Window, app menu, update, mobile and privacy scenes.

use super::*;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("toasts", |state| state.scene_toasts()),
    // A fresh scene home never consented, so the switch opens the dialog and writes nothing.
    ("hook-consent", |state| {
        state.agent_status_toggle_hooks(true)
    }),
    ("mobile-page", |state| state.open_mobile_page()),
    ("light-mobile-page", |state| {
        state.set_theme(false);
        state.open_mobile_page();
    }),
    ("about", |state| {
        state.show_settings_pane(crate::SettingsPane::About)
    }),
    ("light-toasts", |state| {
        state.set_theme(false);
        state.scene_toasts();
    }),
    ("light-about", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::About);
    }),
    ("app-menu", |state| {
        state.toggle_app_menu_title(crate::AppMenuId::File);
    }),
    ("app-menu-recent", |state| {
        state.scene_app_menu_recent();
    }),
    ("about-dialog", |state| {
        state.open_about_dialog();
    }),
    // Window translucency: the chrome carries alpha and the snapshot keeps it (PNG with alpha).
    ("glass", |state| {
        state.set_window_translucency(true);
        state.home();
    }),
    ("glass-light", |state| {
        state.set_theme(false);
        state.set_window_translucency(true);
        state.home();
    }),
    ("whats-new", |state| state.scene_whats_new()),
    ("update-dialog", |state| state.scene_update_dialog()),
    // ---- platform services scenes ----
    ("update-ready", |state| state.scene_update_ready()),
    ("update-downloading", |state| {
        state.scene_update_downloading()
    }),
    ("update-pill", |state| {
        state.scene_update_pill();
        // Shut the dialog without dismissing the version: dismissing also hides the pill.
        state.app.overlay_dialogs.update.open = false;
    }),
    ("telemetry-consent", |state| state.scene_telemetry_consent()),
    ("telemetry-log", |state| state.scene_telemetry_log()),
    ("crash-dialog", |state| state.scene_crash_dialog()),
    // ---- end platform services scenes ----
    ("trust-dialog", |state| state.scene_trust_dialog()),
    ("notification-setup", |state| {
        state.scene_notification_setup()
    }),
    ("large-paste", |state| state.scene_large_paste()),
    ("mobile-emulator", |state| state.scene_emulator_screen()),
    ("ko-mobile-emulator", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_emulator_screen();
    }),
    ("light-mobile-emulator", |state| {
        state.set_theme(false);
        state.scene_emulator_screen();
    }),
    ("ko-trust-dialog", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_trust_dialog();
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

impl State {
    pub(crate) fn scene_app_menu_recent(&mut self) {
        if self.ws.recent_workspaces.is_empty() {
            self.ws
                .recent_workspaces
                .push(self.ws.cwd.to_string_lossy().into_owned());
        }
        if self.ws.recent_files.is_empty() {
            self.ws
                .recent_files
                .push("crates/framework/src/lib.rs".into());
        }
        self.toggle_app_menu_title(crate::AppMenuId::File);
        self.app_menu_open_submenu(3);
    }
}
