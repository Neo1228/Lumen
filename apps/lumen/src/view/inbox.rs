//! The Inbox page: notification rows with read/clear actions.

mod page;
mod paired;
mod rows;

pub(super) use page::inbox_page;

use crate::icons::AppIcon;

/// Bucket of an inbox entry: 0 = needs you (unread approval/error), 1 = unread, 2 = read.
fn inbox_bucket(entry: &crate::state::InboxEntry) -> u8 {
    if entry.read {
        2
    } else if matches!(entry.kind.as_str(), "approval" | "error") {
        0
    } else {
        1
    }
}

fn inbox_icon(kind: &str) -> AppIcon {
    match kind {
        "agent" => AppIcon::Bot,
        "approval" => AppIcon::ShieldQuestion,
        "error" => AppIcon::CircleAlert,
        "job" => AppIcon::SquareTerminal,
        "test" => AppIcon::Inbox,
        _ => AppIcon::MessageSquare,
    }
}

/// The built-in titles are stored in English; any other title is the user's or the agent's text.
pub(in crate::view) fn shown_title(title: &str) -> String {
    use crate::state::ToastKind;
    let built_in = [
        ToastKind::Turn,
        ToastKind::Agent,
        ToastKind::Approval,
        ToastKind::Error,
        ToastKind::Job,
        ToastKind::Test,
    ]
    .iter()
    .any(|kind| kind.label() == title);
    // The one built-in title that is not a toast kind.
    let failed_job = "Background command failed"; // i18n-ignore
    if built_in || title == failed_job {
        // i18n-ignore
        lumen_i18n::tr_source(title)
    } else {
        title.to_owned()
    }
}
