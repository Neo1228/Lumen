//! Menus of inbox entries.

use super::*;

impl State {
    pub(super) fn inbox_menu_entries(&self, index: usize) -> Option<Vec<MenuEntry>> {
        let item = self.attention.inbox.get(index)?;
        let read_label = if item.read {
            "Mark unread"
        } else {
            "Mark read"
        };
        Some(vec![
            entry("Open", MenuAction::OpenInboxEntry(index)),
            entry(read_label, MenuAction::ToggleInboxRead(index)),
            disabled_unless(
                after_separator(entry("Mark all read", MenuAction::MarkAllInboxRead)),
                self.unread_count() > 0,
            ),
            MenuEntry {
                destructive: true,
                ..after_separator(entry("Dismiss", MenuAction::DismissInboxEntry(index)))
            },
        ])
    }
}

pub(super) const INBOX_ID_KEY: &str = "inbox.id.";
