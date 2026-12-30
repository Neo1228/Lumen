//! Workspace details in the rename dialog: colour, links and emoji.

use super::*;

/// The extra fields of the workspace Edit Details dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceDetails {
    pub notes: String,
    pub notes_cursor: usize,
    /// `#rrggbb`, or empty for no colour.
    pub color: String,
    /// Reviews and tasks attached to the workspace.
    pub links: Vec<WorkspaceLink>,
    /// Text of the reference search field and its caret.
    pub link_query: String,
    pub link_cursor: usize,
    pub link_tab: LinkTab,
    pub link_error: Option<String>,
    /// The emoji and colour popover beside the display name.
    pub emoji_open: bool,
}

/// Accent colours the Edit Details dialog offers (`#rrggbb`).
pub const WORKSPACE_COLORS: [&str; 8] = [
    "#ef4444", "#f97316", "#eab308", "#22c55e", "#14b8a6", "#3b82f6", "#8b5cf6", "#ec4899",
];

impl State {
    /// Pick the accent colour of the open Edit Details dialog (`""` clears it).
    pub fn confirm_set_color(&mut self, color: &str) {
        if let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
        {
            details.color = color.to_owned();
        }
    }

    /// Add the typed reference to the open Edit Details dialog.
    pub fn confirm_link_add(&mut self) {
        let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
        else {
            return;
        };
        if details.link_query.trim().is_empty() {
            return;
        }
        let added = parse_reference(&details.link_query, details.link_tab)
            .and_then(|link| append_link(&mut details.links, link));
        match added {
            Ok(()) => {
                details.link_query.clear();
                details.link_cursor = 0;
                details.link_error = None;
            }
            Err(message) => details.link_error = Some(lumen_i18n::error_text::localize(&message)),
        }
    }

    /// Unlink the reference at `index` in the open Edit Details dialog.
    pub fn confirm_link_remove(&mut self, index: usize) {
        if let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
            && index < details.links.len()
        {
            details.links.remove(index);
        }
    }

    /// Pick the source tab above the reference field.
    pub fn confirm_set_link_tab(&mut self, tab: LinkTab) {
        if let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
        {
            details.link_tab = tab;
        }
        self.confirm_set_focus(ConfirmFocus::Link);
    }

    /// Open or close the emoji and colour popover of the display name.
    pub fn confirm_toggle_emoji(&mut self) {
        if let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
        {
            details.emoji_open = !details.emoji_open;
        }
    }

    /// Insert `emoji` at the end of the display name and close the popover.
    pub fn confirm_insert_emoji(&mut self, emoji: &str) {
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut() {
            if let Some(input) = confirm.input.as_mut() {
                input.push_str(emoji);
                confirm.input_cursor = input.len();
            }
            if let Some(details) = confirm.details.as_mut() {
                details.emoji_open = false;
            }
        }
    }
}
