//! Menus of chat messages.

use super::*;

impl State {
    /// `msg.hit.<index>.<session id>.…` / `msg.act.<index>.<session id>.…` of the active session.
    pub(super) fn message_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let rest = key
            .strip_prefix("msg.hit.")
            .or_else(|| key.strip_prefix("msg.act."))?;
        let (number, tail) = rest.split_once('.')?;
        let index: usize = number.parse().ok()?;
        let session = self.active_session()?;
        tail.strip_prefix(session.id.as_str())
            .filter(|after| after.starts_with('.'))?;
        let message = session.messages.get(index)?;
        let has_text = !message.text.trim().is_empty();
        let user = message.role == RoleKind::User;
        let assistant = message.role == RoleKind::Assistant;
        let mut rows = Vec::new();
        if self.has_chat_selection() {
            rows.push(entry(
                "Add selection to chat",
                MenuAction::QuoteChatSelection,
            ));
        }
        rows.extend([
            disabled_unless(
                entry("Copy message", MenuAction::CopyMessage(index)),
                has_text,
            ),
            disabled_unless(entry("Reply", MenuAction::ReplyToMessage(index)), has_text),
            after_separator(disabled_unless(
                entry("Rewind to here", MenuAction::RewindToMessage(index)),
                user,
            )),
            disabled_unless(
                entry(
                    "Fork from this response",
                    MenuAction::ForkFromMessage(index),
                ),
                assistant,
            ),
        ]);
        Some(rows)
    }
}
