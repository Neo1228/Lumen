//! Menus of workspace cards.

use super::*;

impl State {
    pub(super) fn workspace_menu_entries(&self, index: usize) -> Option<Vec<MenuEntry>> {
        let row = self.workspace_row_view(index)?;
        let path = row.path.clone();
        if self.workspace_selection_len() > 1 && self.workspace_selected(&path) {
            return Some(self.selection_menu_entries());
        }
        let hidden_reason = row.active || row.main || row.locked;
        let sleep_label = if row.sleeping {
            "Wake Workspace"
        } else {
            "Sleep"
        };
        let status_items = workspace_status_items(&path);
        let open_in_items = self
            .open_in_apps()
            .into_iter()
            .map(|app| {
                entry(
                    &app.label,
                    MenuAction::OpenWorkspaceIn {
                        path: path.clone(),
                        app: app.id.clone(),
                    },
                )
            })
            .chain(std::iter::once(entry(
                "Customize apps…",
                MenuAction::OpenSettings,
            )))
            .collect();
        let copy_items = workspace_copy_items(&path, !self.is_folder_project(Path::new(&path)));
        let lineage_items = self.lineage_menu_items(&path);
        let nested = self.workspace_descendants(&path);
        let mut rows = vec![disabled_unless(
            entry(sleep_label, MenuAction::ToggleWorkspaceSleep(path.clone())),
            !hidden_reason || row.sleeping,
        )];
        rows.splice(0..0, run_menu_entry(&row));
        if !nested.is_empty() && !row.sleeping {
            rows.push(disabled_unless(
                entry(
                    &lumen_i18n::tr("sidebar_home.menu.sleep_nested"),
                    MenuAction::SleepWorkspaceNested(path.clone()),
                ),
                self.can_sleep_any_of(
                    std::iter::once(path.as_str()).chain(nested.iter().map(String::as_str)),
                ),
            ));
        }
        rows.extend([
            disabled_unless(
                entry(
                    if row.unread {
                        "Mark Read"
                    } else {
                        "Mark Unread"
                    },
                    MenuAction::ToggleWorkspaceUnread(path.clone()),
                ),
                !row.active,
            ),
            entry(
                if row.muted {
                    "Unmute Notifications"
                } else {
                    "Mute Notifications"
                },
                MenuAction::ToggleWorkspaceMute(path.clone()),
            ),
        ]);
        rows.extend([
            after_separator(entry(
                "Edit Details…",
                MenuAction::EditWorkspaceDetails(path.clone()),
            )),
            entry(
                if row.pinned { "Unpin" } else { "Pin" },
                MenuAction::ToggleWorkspacePin(path.clone()),
            ),
            MenuEntry {
                submenu: status_items,
                ..entry("Move to Status", MenuAction::OpenStatusSubmenu)
            },
            after_separator(self.hand_to_bot_entry(&row)),
            after_separator(disabled_unless(
                MenuEntry {
                    submenu: open_in_items,
                    ..entry("Open in", MenuAction::OpenOpenInSubmenu)
                },
                !row.missing,
            )),
            MenuEntry {
                submenu: copy_items,
                ..entry("Copy", MenuAction::OpenCopySubmenu)
            },
            MenuEntry {
                submenu: lineage_items,
                ..entry("Parent & Children", MenuAction::OpenLineageSubmenu)
            },
        ]);
        // Destructive rows last, set apart, so a slip of the pointer cannot reach them.
        rows.push(MenuEntry {
            destructive: true,
            ..after_separator(disabled_unless(
                entry("Delete", MenuAction::RemoveWorkspace(path.clone())),
                !hidden_reason,
            ))
        });
        if !nested.is_empty() {
            rows.push(MenuEntry {
                destructive: true,
                ..disabled_unless(
                    entry(
                        &lumen_i18n::tr("sidebar_home.menu.delete_nested"),
                        MenuAction::RemoveWorkspaceNested(path),
                    ),
                    !row.main && !row.locked,
                )
            });
        }
        Some(rows)
    }

    /// "Hand to bot…": one row per bot in its submenu.
    fn hand_to_bot_entry(&self, row: &crate::workspaces::WorkspaceRowView) -> MenuEntry {
        let action = |bot: Option<&str>| MenuAction::HandToBot {
            bot: bot.map(str::to_owned),
            path: row.path.clone(),
            name: row.name.clone(),
        };
        let menu = MenuEntry {
            submenu: self
                .bots_list()
                .iter()
                .map(|bot| entry(&bot.name, action(Some(&bot.id))))
                .collect(),
            ..entry("Hand to bot…", action(None))
        };
        disabled_unless(menu, self.bots_enabled() && !row.missing)
    }

    /// Rows of the Parent & Children submenu of the worktree at `path`.
    pub(super) fn lineage_menu_items(&self, path: &str) -> Vec<MenuEntry> {
        let parent_candidates = self.workspace_parent_candidates(path);
        let has_candidates = !parent_candidates.is_empty();
        let parent_items: Vec<MenuEntry> = parent_candidates
            .into_iter()
            .map(|(candidate, name)| {
                entry(
                    &name,
                    MenuAction::SetWorkspaceParent {
                        path: path.to_owned(),
                        parent: Some(candidate),
                    },
                )
            })
            .collect();
        let mut rows = vec![
            disabled_unless(
                entry(
                    "New Child Worktree…",
                    MenuAction::NewChildWorkspace(path.to_owned()),
                ),
                !self.is_folder_project(Path::new(path)),
            ),
            disabled_unless(
                MenuEntry {
                    submenu: parent_items,
                    ..entry("Set Parent Worktree…", MenuAction::OpenSubmenu)
                },
                has_candidates,
            ),
        ];
        rows.push(entry(
            if self.child_workspaces_hidden() {
                "Show Child Worktrees"
            } else {
                "Hide Child Worktrees"
            },
            MenuAction::ToggleChildWorkspaces,
        ));
        if self.workspace_parent(path).is_some() {
            rows.push(entry(
                "Open Parent Worktree",
                MenuAction::OpenParentWorkspace(path.to_owned()),
            ));
            rows.push(entry(
                "Remove from Parent",
                MenuAction::SetWorkspaceParent {
                    path: path.to_owned(),
                    parent: None,
                },
            ));
        }
        rows
    }
}

/// Flat workspace row index behind a card key (`ws.card.<n>`, `ws.open.<n>`, ...).
pub(super) fn workspace_card_index(key: &str) -> Option<usize> {
    [
        "ws.card.",
        "ws.open.",
        "ws.sleep.",
        "ws.archive.",
        "ws.pr.",
        "ws.run.",
    ]
    .iter()
    .find_map(|prefix| key.strip_prefix(prefix))
    .and_then(|index| index.parse().ok())
}

/// "Move to Status" submenu rows of the workspace at `path`.
pub(super) fn workspace_status_items(path: &str) -> Vec<MenuEntry> {
    ["Todo", "In progress", "In review", "Done"]
        .into_iter()
        .map(|label| {
            entry(
                label,
                MenuAction::SetWorkspaceStatus {
                    path: path.to_owned(),
                    status: label.to_lowercase().replace(' ', "-"),
                },
            )
        })
        .collect()
}

/// "Copy" submenu rows of the workspace at `path`.
pub(super) fn workspace_copy_items(path: &str, git: bool) -> Vec<MenuEntry> {
    let mut rows = vec![
        entry("Path", MenuAction::CopyWorkspacePath(path.to_owned())),
        entry(
            "Worktree Name",
            MenuAction::CopyWorkspaceName(path.to_owned()),
        ),
    ];
    if git {
        rows.push(entry(
            "Branch",
            MenuAction::CopyWorkspaceBranch(path.to_owned()),
        ));
    }
    rows
}
