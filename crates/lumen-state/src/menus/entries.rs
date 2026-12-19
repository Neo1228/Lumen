//! Menu content per element key.

use lumen_core::dock::SplitAxis;
use lumen_core::tabs::TabKind;

use crate::State;
use crate::model::RoleKind;
use crate::tabs::{parse_dock_tab_key, tab_id_from_kind};
use crate::workspaces::TabAction;

use super::{MenuAction, MenuEntry, after_separator, disabled_unless, entry};

impl State {
    /// Rows of the menu opened on the element key `key`: `session.<index>`, `file.<path>`,
    /// `dir.<path>`, tab keys (`tab.*`, `dock.<n>.tab.*`), message keys (`msg.hit.*`,
    /// `msg.act.*`), terminal and inbox keys, and the app menu for everything else.
    pub fn context_menu_entries(&self, key: &str) -> Vec<MenuEntry> {
        if let Some(rows) = self.keyed_menu_entries(key) {
            return rows;
        }
        app_menu()
    }

    fn keyed_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        if key == "files.toolbar" {
            return Some(super::file_menu::toolbar_menu_entries(self));
        }
        if let Some(index) = key
            .strip_prefix("session.")
            .and_then(|text| text.parse::<usize>().ok())
        {
            return self.session_menu_entries(index);
        }
        if let Some(rows) = self.scm_menu_entries(key) {
            return Some(rows);
        }
        if let Some(path) = key.strip_prefix("file.") {
            return Some(super::file_menu::path_menu_entries(self, path, false));
        }
        if let Some(path) = key.strip_prefix("dir.") {
            return Some(super::file_menu::path_menu_entries(self, path, true));
        }
        if let Some(rows) = self.tab_menu_entries(key) {
            return Some(rows);
        }
        if let Some(index) = workspace_card_index(key) {
            return self.workspace_menu_entries(index);
        }
        if let Some(rows) = self.message_menu_entries(key) {
            return Some(rows);
        }
        // The terminal and inbox bodies repeat inside a dock pane as `dock.<n>.<key>`.
        let local = strip_dock_prefix(key);
        if local.starts_with("terminal.") {
            return Some(self.terminal_menu_entries());
        }
        local
            .strip_prefix("inbox.entry.")
            .and_then(|text| text.parse::<usize>().ok())
            .and_then(|index| self.inbox_menu_entries(index))
    }

    fn session_menu_entries(&self, index: usize) -> Option<Vec<MenuEntry>> {
        let session = self.sessions.get(index)?;
        let read_label = if session.unread {
            "Mark Read"
        } else {
            "Mark Unread"
        };
        Some(vec![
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
        ])
    }

    /// Context menu of a workspace card: worktree actions (open, rename, copy path, open
    /// in terminal, sleep, archive, remove) instead of hover-only card buttons.
    fn workspace_menu_entries(&self, index: usize) -> Option<Vec<MenuEntry>> {
        let row = self.workspace_row_view(index)?;
        let path = row.path.clone();
        let hidden_reason = row.active || row.main || row.locked;
        let sleep_label = if row.sleeping {
            "Wake Workspace"
        } else {
            "Sleep Workspace"
        };
        let archive_label = if row.archived {
            "Restore Workspace"
        } else {
            "Archive Workspace"
        };
        Some(vec![
            disabled_unless(
                entry("Open", MenuAction::OpenWorkspace(path.clone())),
                !row.missing,
            ),
            entry("Rename…", MenuAction::RenameWorkspace(path.clone())),
            entry("Copy Path", MenuAction::CopyWorkspacePath(path.clone())),
            disabled_unless(
                entry(
                    "Open in Terminal",
                    MenuAction::OpenWorkspaceTerminal(path.clone()),
                ),
                !row.missing,
            ),
            after_separator(disabled_unless(
                entry(sleep_label, MenuAction::ToggleWorkspaceSleep(path.clone())),
                !hidden_reason || row.sleeping,
            )),
            disabled_unless(
                entry(
                    archive_label,
                    MenuAction::ToggleWorkspaceArchive(path.clone()),
                ),
                !hidden_reason || row.archived,
            ),
            MenuEntry {
                destructive: true,
                ..after_separator(disabled_unless(
                    entry("Remove Workspace", MenuAction::RemoveWorkspace(path)),
                    !hidden_reason,
                ))
            },
        ])
    }

    /// `msg.hit.<index>.<session id>.…` / `msg.act.<index>.<session id>.…` of the active session.
    fn message_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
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
        Some(vec![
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
        ])
    }

    fn terminal_menu_entries(&self) -> Vec<MenuEntry> {
        self.terminal_context_entries()
    }

    fn inbox_menu_entries(&self, index: usize) -> Option<Vec<MenuEntry>> {
        let item = self.inbox.get(index)?;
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

/// `dock.<n>.rest` -> `rest`; any other key unchanged.
fn strip_dock_prefix(key: &str) -> &str {
    key.strip_prefix("dock.")
        .and_then(|rest| rest.split_once('.'))
        .filter(|(group, _)| group.parse::<u32>().is_ok())
        .map_or(key, |(_, rest)| rest)
}

/// "Open in split horizontally / vertically" for the tab keyed `key`.
fn split_rows(key: &str) -> [MenuEntry; 2] {
    [
        entry(
            "Open in split horizontally",
            MenuAction::SplitTab {
                key: key.to_owned(),
                axis: SplitAxis::Horizontal,
            },
        ),
        entry(
            "Open in split vertically",
            MenuAction::SplitTab {
                key: key.to_owned(),
                axis: SplitAxis::Vertical,
            },
        ),
    ]
}

impl State {
    /// The tab menu of the tab keyed `key`: close, the strip actions (rename, move, close
    /// others, close all, reopen), splits and, in a split pane, the pane rows.
    fn tab_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let (group, kind) = parse_dock_tab_key(key)?;
        let close = if key.starts_with("dock.") {
            MenuAction::CloseGroupTab {
                group,
                kind: kind.clone(),
            }
        } else {
            MenuAction::CloseTab(tab_id_from_kind(&kind))
        };
        let (index, count) = self.tab_position(group, &kind).unwrap_or((0, 1));
        let tab = |action| MenuAction::Tab(action);
        let mut rows = Vec::new();
        if matches!(kind, TabKind::Session(_)) && group == lumen_core::dock::PRIMARY_GROUP {
            rows.push(entry(
                "Rename",
                tab(TabAction::Rename {
                    group,
                    kind: kind.clone(),
                }),
            ));
        }
        rows.push(entry("Close tab", close));
        rows.push(disabled_unless(
            entry(
                "Close other tabs",
                tab(TabAction::CloseOthers {
                    group,
                    kind: kind.clone(),
                }),
            ),
            count > 1,
        ));
        rows.push(entry("Close all tabs", tab(TabAction::CloseAll { group })));
        rows.push(after_separator(disabled_unless(
            entry(
                "Move left",
                tab(TabAction::Move {
                    group,
                    kind: kind.clone(),
                    delta: -1,
                }),
            ),
            index > 0,
        )));
        rows.push(disabled_unless(
            entry(
                "Move right",
                tab(TabAction::Move {
                    group,
                    kind: kind.clone(),
                    delta: 1,
                }),
            ),
            index + 1 < count,
        ));
        rows.push(disabled_unless(
            entry("Reopen closed tab", tab(TabAction::Reopen)),
            self.can_reopen_closed_tab(),
        ));
        let [horizontal, vertical] = split_rows(key);
        rows.push(after_separator(horizontal));
        rows.push(vertical);
        if key.starts_with("dock.") {
            rows.push(entry(
                "Move to primary pane",
                MenuAction::MoveTabToPrimary(kind),
            ));
            rows.push(entry("Close pane", MenuAction::CloseDockGroup(group)));
        } else {
            rows.push(entry("Split with terminal", MenuAction::SplitWithTerminal));
            rows.push(entry(
                crate::model::NEW_SESSION_TITLE,
                MenuAction::NewSession,
            ));
        }
        Some(rows)
    }
}

fn app_menu() -> Vec<MenuEntry> {
    vec![
        entry(crate::model::NEW_SESSION_TITLE, MenuAction::NewSession),
        entry("Toggle sidebar", MenuAction::ToggleSidebar),
        entry("Toggle inspector", MenuAction::ToggleInspector),
        entry("Split with terminal", MenuAction::SplitWithTerminal),
        entry("Settings", MenuAction::OpenSettings),
    ]
}

/// Flat workspace row index behind a card key (`ws.card.<n>`, `ws.open.<n>`, ...).
fn workspace_card_index(key: &str) -> Option<usize> {
    ["ws.card.", "ws.open.", "ws.sleep.", "ws.archive.", "ws.pr."]
        .iter()
        .find_map(|prefix| key.strip_prefix(prefix))
        .and_then(|index| index.parse().ok())
}
