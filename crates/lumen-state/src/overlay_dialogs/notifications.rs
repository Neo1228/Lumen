//! The notification setup card.

use super::*;

/// Notification permission / test card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationCard {
    pub open: bool,
    pub result: Option<String>,
}

impl State {
    // ---- notification setup --------------------------------------------------------

    pub fn open_notification_setup(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.notifications.open = true;
        self.app.overlay_dialogs.notifications.result = None;
    }

    pub fn close_notification_setup(&mut self) {
        self.app.overlay_dialogs.notifications.open = false;
    }

    pub fn notification_toggle(&mut self) {
        let next = !self.attention.notifications;
        self.set_notifications(next);
        // The card's heading already says whether notifications are on.
        self.app.overlay_dialogs.notifications.result = None;
    }

    pub fn notification_send_test(&mut self) {
        self.send_test_notification();
        self.app.overlay_dialogs.notifications.result = Some(self.status.text().to_owned());
    }

    pub fn notification_open_settings(&mut self) {
        self.app.overlay_dialogs.notifications.open = false;
        self.show_settings_pane(SettingsPane::Notifications);
    }

    pub(super) fn notifications_key(&mut self, key: &KeyInput) -> bool {
        if matches!(key, KeyInput::Escape | KeyInput::Enter) {
            self.close_notification_setup();
        }
        true
    }
}
