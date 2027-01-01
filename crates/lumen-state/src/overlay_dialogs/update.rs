//! The update dialog and popover.

use super::*;

/// Update available / release notes dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateDialog {
    pub open: bool,
    /// Opened as the 320px top/start popover from the sidebar pill instead of the full dialog.
    pub popover: bool,
    pub dismissed: String,
}

impl State {
    // ---- update available ----------------------------------------------------------

    pub fn open_update_dialog(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.update.open = true;
        self.app.overlay_dialogs.update.popover = false;
    }

    /// Open the 320px top/start update popover from the sidebar pill.
    pub fn open_update_popover(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.update.open = true;
        self.app.overlay_dialogs.update.popover = true;
    }

    /// True while the sidebar update popover (not the full card) is showing.
    pub fn update_dialog_popover(&self) -> bool {
        self.app.overlay_dialogs.update.open && self.app.overlay_dialogs.update.popover
    }

    /// Close the popover without dismissing the version (outside press / Escape).
    pub fn close_update_popover(&mut self) {
        self.app.overlay_dialogs.update.open = false;
        self.app.overlay_dialogs.update.popover = false;
    }

    /// Close the update dialog; an available release that was dismissed is remembered.
    pub fn close_update_dialog(&mut self) {
        self.app.overlay_dialogs.update.open = false;
        self.app.overlay_dialogs.update.popover = false;
        if let crate::UpdateStatus::Available { latest, .. } = self.update_status().clone()
            && self.app.overlay_dialogs.persisted.update_dismissed != latest
        {
            self.app.overlay_dialogs.persisted.update_dismissed = latest.clone();
            self.app.overlay_dialogs.update.dismissed = latest;
            self.app.overlay_dialogs.save();
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn update_dialog_open(&self) -> bool {
        self.app.overlay_dialogs.update.open
    }

    pub fn update_dismissed_version(&self) -> &str {
        &self.app.overlay_dialogs.persisted.update_dismissed
    }

    /// Open the release URL in the system browser from the update dialog.
    pub fn update_open_release_notes(&mut self) {
        if let crate::UpdateStatus::Available { url, .. } = self.update_status().clone()
            && !url.is_empty()
        {
            if crate::os::open_in_browser(&url) {
                self.status = StatusMessage::info(tr("overlay.update.opened_browser"));
            } else {
                self.status = StatusMessage::error(tr("overlay.update.could_not_open"));
            }
        }
    }

    pub(super) fn update_dialog_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape if self.update_dialog_popover() => self.close_update_popover(),
            KeyInput::Escape => self.close_update_dialog(),
            KeyInput::Enter => {
                if matches!(self.update_status(), crate::UpdateStatus::Available { .. }) {
                    // What the main button does.
                    let verified = self
                        .update_assurance()
                        .is_some_and(|a| a != crate::Assurance::None);
                    if verified
                        && matches!(
                            self.update_stage(),
                            crate::UpdateStage::None | crate::UpdateStage::Failed(_)
                        )
                    {
                        self.download_update();
                    } else {
                        self.update_open_release_notes();
                    }
                } else {
                    self.check_for_updates();
                }
            }
            _ => {}
        }
        true
    }
}
