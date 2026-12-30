//! Menus of chat sessions and the selection.

use super::*;

impl State {
    /// Menu of the tab strip's new-tab button: create actions first, then the workspace views.
    pub(super) fn new_tab_menu_entries(&self) -> Vec<MenuEntry> {
        let mut rows = vec![
            entry("New session", MenuAction::NewSession),
            entry("New terminal", MenuAction::OpenTerminalTab),
            entry("Open browser", MenuAction::OpenBrowserPanel),
            after_separator(entry("New workspace", MenuAction::NewWorkspace)),
            after_separator(entry("Tasks", MenuAction::OpenTasks)),
            entry("Settings", MenuAction::OpenSettings),
        ];
        let profiles = self.plugin_terminal_rows();
        if !profiles.is_empty() {
            let at = rows.len().saturating_sub(3);
            rows.splice(at..at, profiles);
        }
        rows
    }

    pub(super) fn session_menu_entries(&self, index: usize) -> Option<Vec<MenuEntry>> {
        let session = self.chats.sessions.get(index)?;
        let read_label = if session.unread {
            "Mark Read"
        } else {
            "Mark Unread"
        };
        let mut rows = vec![
            entry("Open", MenuAction::OpenSession(index)),
            after_separator(entry("Copy Path", MenuAction::CopySessionPath(index))),
            entry("Copy Title", MenuAction::CopySessionTitle(index)),
            after_separator(entry(read_label, MenuAction::ToggleSessionRead(index))),
            entry("Fork Session", MenuAction::ForkSession(index)),
            entry("Rename", MenuAction::RenameSession(index)),
            MenuEntry {
                destructive: true,
                ..after_separator(entry("Delete Session", MenuAction::DeleteSession(index)))
            },
        ];
        if self.chat_has_agent_session(&session.id) {
            rows.insert(
                5,
                entry(
                    "Continue in Terminal",
                    MenuAction::ContinueInTerminal(index),
                ),
            );
        }
        Some(rows)
    }

    /// Context menu of a workspace card, in the reference order: status, read/mute, delete,
    /// details, pin, workflow workbench rows, then the Open in / Copy / lineage submenus.
    /// The menu of a multi-selection: status, delete and clear for all of it.
    pub(super) fn selection_menu_entries(&self) -> Vec<MenuEntry> {
        let count = self.workspace_selection_len();
        let status = workspace_status_items("")
            .into_iter()
            .map(|mut item| {
                if let MenuAction::SetWorkspaceStatus { status, .. } = item.action {
                    item.action = MenuAction::SetSelectionStatus(status);
                }
                item
            })
            .collect();
        vec![
            MenuEntry {
                submenu: status,
                ..entry("Move to Status", MenuAction::OpenStatusSubmenu)
            },
            entry(
                &lumen_i18n::tr("sidebar_home.menu.clear_selection"),
                MenuAction::ClearSelection,
            ),
            MenuEntry {
                destructive: true,
                ..after_separator(entry(
                    &lumen_i18n::tr_args(
                        "sidebar_home.menu.delete_selected",
                        &[("n", lumen_i18n::Arg::Usize(count))],
                    ),
                    MenuAction::RemoveSelection,
                ))
            },
        ]
    }
}

/// Menu keys that name a chat or an inbox entry by identity, not by row.
pub(super) const SESSION_ID_KEY: &str = "session.id.";
