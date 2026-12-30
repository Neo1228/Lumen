//! Notification policy, in-app toast stack, quiet hours, inbox filters and desktop status.
//!
//! The inbox keeps the durable record; toasts are the transient in-app card stack. Native desktop
//! banners go through [`os`] only when Lumen is in the background and the user's event, workspace,
//! do-not-disturb and quiet-hours settings allow it. All host processes run on worker threads.

mod filter;
pub use filter::InboxFilter;
mod toast;
pub use toast::{Toast, ToastKind};
mod delivery;
use delivery::*;
pub use delivery::{
    DeliveryBlock, DeliveryDecision, format_minutes_of_day, format_quiet_window,
    minutes_in_quiet_window, parse_minutes_of_day,
};
pub(crate) use delivery::{
    deliver_desktop, host_delivery_allowed, local_utc_offset_minutes, local_utc_offset_minutes_at,
};
mod state;
pub use state::NotificationStatus;
use state::*;
pub(crate) use state::{LastDelivery, NotifyState};

mod clock;

use lumen_platform::desktop_notify as os;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lumen_core::timeutil::now_secs;
#[cfg(target_os = "macos")]
use lumen_platform::notifier;
use lumen_provider::ApprovalDecision;

use crate::State;
use crate::approvals::{MAIN_TURN_OWNER, PendingApproval};
use crate::settings::NotifySound;
use crate::status::StatusMessage;
use crate::types::InboxEntry;
use crate::util::shorten;

/// Whether this machine has a player for notification sounds.
pub(crate) fn sound_supported() -> bool {
    os::sound_supported()
}

/// Minutes since midnight for the default quiet-hours window (22:00 to 07:00).
pub const QUIET_HOURS_DEFAULT_START: u16 = 22 * 60;
pub const QUIET_HOURS_DEFAULT_END: u16 = 7 * 60;

#[cfg(test)]
mod tool_name_tests {
    #[test]
    fn notifications_name_tools_in_words_not_ids() {
        assert_eq!(super::tool_display_name("my_own_tool"), "My own tool");
        assert_ne!(super::tool_display_name("run_command"), "run_command");
        assert_ne!(
            super::tool_display_name("replace_in_file"),
            "replace_in_file"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_window_handles_same_day_and_midnight_wrap() {
        assert!(minutes_in_quiet_window(22 * 60, 7 * 60, 23 * 60));
        assert!(minutes_in_quiet_window(22 * 60, 7 * 60, 6 * 60));
        assert!(!minutes_in_quiet_window(22 * 60, 7 * 60, 12 * 60));
        assert!(minutes_in_quiet_window(9 * 60, 17 * 60, 9 * 60));
        assert!(!minutes_in_quiet_window(9 * 60, 17 * 60, 17 * 60));
        assert!(!minutes_in_quiet_window(600, 600, 600));
    }

    #[test]
    fn minutes_of_day_format_and_parse() {
        assert_eq!(format_minutes_of_day(22 * 60), "22:00");
        assert_eq!(format_minutes_of_day(7 * 60 + 5), "07:05");
        assert_eq!(parse_minutes_of_day("22:00"), Some(1320));
        assert_eq!(parse_minutes_of_day("7:05"), Some(425));
        assert_eq!(parse_minutes_of_day("7"), Some(420));
        assert_eq!(parse_minutes_of_day("24:00"), None);
        assert_eq!(parse_minutes_of_day("12:60"), None);
    }

    #[test]
    fn a_banner_handed_to_the_system_is_never_reported_as_sent() {
        let dir = lumen_common::testutil::TestDir::new("notify-unconfirmed");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.attention.notifications = true;
        state.send_test_notification();
        let status = state.notification_status();
        if status.desktop_supported {
            assert_eq!(
                status.last_delivery.as_deref(),
                Some("test · handed to the system, not confirmed")
            );
        }
        assert!(!status.last_delivery.unwrap_or_default().contains("sent"));
    }
}
