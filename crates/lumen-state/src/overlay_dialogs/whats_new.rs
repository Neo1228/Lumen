//! The What's New dialog.

use super::*;

impl State {
    // ---- what's new ----------------------------------------------------------------

    pub fn open_whats_new(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.whats_new = true;
    }

    pub fn close_whats_new(&mut self) {
        self.app.overlay_dialogs.whats_new = false;
        let version = crate::updates::current_version().to_owned();
        if self.app.overlay_dialogs.persisted.whats_new_seen != version {
            self.app.overlay_dialogs.persisted.whats_new_seen = version;
            self.app.overlay_dialogs.save();
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn whats_new_open(&self) -> bool {
        self.app.overlay_dialogs.whats_new
    }

    pub(super) fn whats_new_key(&mut self, key: &KeyInput) -> bool {
        if matches!(key, KeyInput::Escape | KeyInput::Enter) {
            self.close_whats_new();
        }
        true
    }
}
