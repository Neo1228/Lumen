//! Menu content per element key.

use std::path::Path;

use lumen_core::dock::SplitAxis;
use lumen_core::tabs::TabKind;

use crate::State;
use crate::dashboard::DashboardLane;
use crate::model::RoleKind;
use crate::tabs::{parse_dock_tab_key, tab_id_from_kind};
use crate::workspaces::TabAction;

use super::{MenuAction, MenuEntry, after_separator, disabled_unless, entry};

/// Key prefix of the menu listing the inspector tabs that did not fit the activity bar.
pub(super) const INSPECTOR_TABS_MENU: &str = "inspector.tabs.more:";

impl State {
    /// Rows of the menu opened on the element key `key`: `session.<index>`, `file.<path>`,
    /// `dir.<path>`, tab keys (`tab.*`, `dock.<n>.tab.*`), message keys (`msg.hit.*`,
    /// `msg.act.*`), terminal and inbox keys, and the app menu for everything else.
    pub fn context_menu_entries(&self, key: &str) -> Vec<MenuEntry> {
        if key.starts_with(crate::input::layers::TEXT_MENU) {
            return text_menu_entries();
        }
        if let Some(mut rows) = self.keyed_menu_entries(key) {
            rows.extend(self.plugin_context_rows(key));
            return rows;
        }
        app_menu()
    }

    /// Whether element `key` has a menu of its own.
    pub(super) fn has_keyed_menu(&self, key: &str) -> bool {
        self.keyed_menu_entries(key).is_some()
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one scene fixture / exhaustive menu router and fixture data"
    )]
    fn keyed_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        if let Some(rows) = self.row_menu_entries(key) {
            return Some(rows);
        }
        if let Some(rows) = self.pick_menu_entries(key) {
            return Some(rows);
        }
        if key == crate::browser::PAGE_MENU_KEY {
            return Some(self.page_menu_entries());
        }
        if key == crate::terminal::LINK_MENU_KEY {
            return Some(self.terminal_link_menu_entries());
        }
        if let Some(file) = key.strip_prefix("notes.row.") {
            let path = format!("{}/{file}", crate::notes::NOTES_DIR);
            return Some(vec![
                entry("Rename", MenuAction::RenameNote(file.to_owned())),
                MenuEntry {
                    destructive: true,
                    ..after_separator(entry(
                        "Move Note to Trash",
                        MenuAction::DeleteTargets {
                            path,
                            is_dir: false,
                        },
                    ))
                },
            ]);
        }
        if key == "files.toolbar" {
            return Some(super::file_menu::toolbar_menu_entries(self));
        }
        if let Some(hidden) = key.strip_prefix(INSPECTOR_TABS_MENU) {
            return Some(hidden.split(',').filter_map(inspector_tab_entry).collect());
        }
        // The floating terminal's trigger: the status bar button and the terminal toolbar toggle.
        if key == "status.floating" || key.ends_with("terminal.floating") {
            return Some(vec![
                entry(
                    &crate::i18n::tr("terminal_browser.floating.reset_layout"),
                    MenuAction::ResetFloatingTerminalLayout,
                ),
                after_separator(entry(
                    &crate::i18n::tr("terminal_browser.floating.hide"),
                    MenuAction::HideFloatingTerminal,
                )),
            ]);
        }
        if key == "tab.new" {
            return Some(self.new_tab_menu_entries());
        }
        if let Some(path) = key.strip_prefix(crate::dashboard::LANE_MENU_PREFIX) {
            return self.dashboard_lane_menu_entries(path);
        }
        if key == "titlebar.drag" || key == "titlebar.app_name" {
            return Some(vec![entry(
                "Hide App Name",
                MenuAction::HideTitlebarAppName,
            )]);
        }
        if let Some(rows) = self.repo_header_menu_entries(key) {
            return Some(rows);
        }
        if key == "section.workspaces.toggle" {
            return Some(self.projects_section_menu_entries());
        }
        if key == "rail.account" {
            let (done, total) = self.setup_guide_progress();
            return Some(vec![
                entry(
                    &crate::i18n::tr_args(
                        "korean.menu.milestones",
                        &[
                            ("done", crate::i18n::Arg::Usize(done)),
                            ("total", crate::i18n::Arg::Usize(total)),
                        ],
                    ),
                    MenuAction::OpenSetupGuide,
                ),
                after_separator(entry("Settings", MenuAction::OpenSettings)),
                after_separator(entry("Keyboard shortcuts", MenuAction::OpenShortcutsSheet)),
                entry("Help", MenuAction::OpenHelp),
                entry("Show onboarding", MenuAction::ShowOnboarding),
            ]);
        }
        if key == "rail.more" {
            let shown = self.rail_shown(self.sidebar_height());
            let prefs = self.pane_prefs();
            let mut rows = Vec::new();
            if prefs.show_tasks_button && !shown[0] {
                rows.push(entry("Tasks", MenuAction::OpenTasks));
            }
            if prefs.show_automations_button && !shown[1] {
                rows.push(entry("Automations", MenuAction::OpenAutomations));
            }
            if prefs.show_artifacts_button && !shown[2] {
                rows.push(entry("Artifacts", MenuAction::OpenArtifacts));
            }
            if prefs.show_skills_button && !shown[3] {
                rows.push(entry("Skills", MenuAction::OpenSkills));
            }
            if prefs.show_plugins_button && !shown[4] {
                rows.push(entry("Plugins", MenuAction::OpenPlugins));
            }
            if prefs.show_mobile_button && !shown[5] {
                rows.push(entry("Mobile", MenuAction::OpenMobile));
            }
            if !shown[6] {
                rows.push(entry(
                    "Reveal current workspace",
                    MenuAction::RevealCurrentWorkspace,
                ));
            }
            rows.push(entry("Usage", MenuAction::ToggleUsagePanel));
            let toggle_label = |on: bool, name: &str| {
                let id = if on {
                    "korean.menu.hide_2"
                } else {
                    "korean.menu.show"
                };
                let name = crate::i18n::tr_source(name);
                crate::i18n::tr_args(id, &[("name", crate::i18n::Arg::Str(&name))])
            };
            rows.push(after_separator(entry(
                &toggle_label(prefs.show_tasks_button, "Tasks"),
                MenuAction::ToggleRailTasks,
            )));
            rows.push(entry(
                &toggle_label(prefs.show_automations_button, "Automations"),
                MenuAction::ToggleRailAutomations,
            ));
            rows.push(entry(
                &toggle_label(prefs.show_artifacts_button, "Artifacts"),
                MenuAction::ToggleRailArtifacts,
            ));
            rows.push(entry(
                &toggle_label(prefs.show_skills_button, "Skills"),
                MenuAction::ToggleRailSkills,
            ));
            rows.push(entry(
                &toggle_label(prefs.show_plugins_button, "Plugins"),
                MenuAction::ToggleRailPlugins,
            ));
            rows.push(entry(
                &toggle_label(prefs.show_mobile_button, "Mobile"),
                MenuAction::ToggleRailMobile,
            ));
            rows.push(entry(
                &toggle_label(prefs.rail_auto_hide, "auto-hide rail"),
                MenuAction::ToggleRailAutoHide,
            ));
            if let Some(first) = rows.first_mut() {
                first.separator_before = false;
            }
            let mut tail = vec![
                entry("New terminal", MenuAction::OpenTerminalTab),
                entry("New workspace", MenuAction::NewWorkspace),
                after_separator(entry("Launch agent", MenuAction::OpenAgentCatalog)),
                after_separator(entry("Settings", MenuAction::OpenSettings)),
            ];
            if !rows.is_empty() {
                tail[0].separator_before = true;
            }
            rows.extend(tail);
            if let Some(first) = rows.first_mut() {
                first.separator_before = false;
            }
            return Some(rows);
        }
        if let Some(index) = key
            .strip_prefix("session.")
            .and_then(|text| text.parse::<usize>().ok())
        {
            return self.session_menu_entries(index);
        }
        if let Some(id) = key.strip_prefix(SESSION_ID_KEY) {
            // A chat that is gone leaves an empty menu rather than another chat's rows.
            return self.session_menu_entries(self.chats.session_position(id)?);
        }
        if let Some(rows) = self.scm_menu_entries(key) {
            return Some(rows);
        }
        if key.starts_with("edit.") || key.starts_with("split.line.") {
            return Some(editor_body_menu_entries());
        }
        if let Some(line) = key
            .strip_prefix("viewline.")
            .and_then(|text| text.parse::<usize>().ok())
        {
            return Some(vec![entry(
                "Add to Chat",
                MenuAction::AddSelectionToChat { line: Some(line) },
            )]);
        }
        if key.starts_with("viewer.page") {
            return Some(vec![disabled_unless(
                entry("Add selection to chat", MenuAction::QuoteChatSelection),
                self.has_chat_selection(),
            )]);
        }
        if let Some(path) = key.strip_prefix("file.") {
            return Some(super::file_menu::path_menu_entries(self, path, false));
        }
        if let Some(path) = key.strip_prefix("dir.") {
            return Some(super::file_menu::path_menu_entries(self, path, true));
        }
        if let Some(rows) = self.editor_tab_menu_entries(key) {
            return Some(rows);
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
        if let Some(id) = local.strip_prefix(INBOX_ID_KEY) {
            let index = self
                .attention
                .inbox
                .iter()
                .position(|item| item.id.to_string() == id)?;
            return self.inbox_menu_entries(index);
        }
        local
            .strip_prefix("inbox.entry.")
            .and_then(|text| text.parse::<usize>().ok())
            .and_then(|index| self.inbox_menu_entries(index))
    }

    /// Rows that shift under an open menu (a phone prompt inserts a chat on top) are keyed by
    /// identity from the moment the menu opens.
    pub(crate) fn stable_menu_key(&self, key: &str) -> String {
        if let Some(session) = key
            .strip_prefix("session.")
            .and_then(|text| text.parse::<usize>().ok())
            .and_then(|index| self.chats.sessions.get(index))
        {
            return format!("{SESSION_ID_KEY}{}", session.id);
        }
        if let Some(item) = strip_dock_prefix(key)
            .strip_prefix("inbox.entry.")
            .and_then(|text| text.parse::<usize>().ok())
            .and_then(|index| self.attention.inbox.get(index))
        {
            return format!("{INBOX_ID_KEY}{}", item.id);
        }
        key.to_owned()
    }

    /// "Move to…" rows of a dashboard card: the other lanes, then back to the live state.
    fn dashboard_lane_menu_entries(&self, path: &str) -> Option<Vec<MenuEntry>> {
        let card = self
            .dashboard_cards()
            .into_iter()
            .find(|card| card.path == path)?;
        let mut rows: Vec<MenuEntry> = DashboardLane::ALL
            .into_iter()
            .map(|lane| {
                let label = crate::i18n::tr(&format!("dashboard.lane.{}", lane.key()));
                let action = MenuAction::MoveDashboardCard {
                    path: card.path.clone(),
                    lane,
                };
                disabled_unless(entry(&label, action), lane != card.lane)
            })
            .collect();
        if card.moved {
            rows.push(after_separator(entry(
                &crate::i18n::tr("dashboard.reset"),
                MenuAction::ResetDashboardCard(card.path),
            )));
        }
        Some(rows)
    }

    /// Menu of a project header (`workspaces.repo.<n>`): new workspace, fold, settings.
    fn repo_header_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let index: usize = key.strip_prefix("workspaces.repo.")?.parse().ok()?;
        let group = self.workspace_list_view().groups.into_iter().nth(index)?;
        let root = group.root.clone();
        let groups = self.workspace_list_view().groups;
        let (first, last) = (index == 0, index + 1 >= groups.len());
        Some(vec![
            disabled_unless(
                entry(
                    "New workspace",
                    MenuAction::NewWorkspaceInProject(root.clone()),
                ),
                !self.is_folder_project(Path::new(&root)),
            ),
            entry(
                if group.collapsed {
                    "Expand"
                } else {
                    "Collapse"
                },
                MenuAction::ToggleWorkspaceGroup(group.root),
            ),
            disabled_unless(
                after_separator(entry(
                    "Move Project Up",
                    MenuAction::MoveProject {
                        root: root.clone(),
                        delta: -1,
                    },
                )),
                !first,
            ),
            disabled_unless(
                entry(
                    "Move Project Down",
                    MenuAction::MoveProject {
                        root: root.clone(),
                        delta: 1,
                    },
                ),
                !last,
            ),
            after_separator(entry(
                "Copy Path",
                MenuAction::CopyWorkspacePath(root.clone()),
            )),
            entry(
                super::file_ops::reveal_label(),
                MenuAction::RevealInFileManager(root.clone()),
            ),
            after_separator(entry("Settings", MenuAction::OpenSettings)),
            MenuEntry {
                destructive: true,
                ..entry("Remove Project", MenuAction::RemoveProject(root))
            },
        ])
    }

    /// Menu of the Projects section header: add a project, create a workspace and restore the
    /// projects removed from the sidebar.
    fn projects_section_menu_entries(&self) -> Vec<MenuEntry> {
        let mut rows = vec![
            entry("Add project", MenuAction::AddProject),
            entry("New workspace", MenuAction::NewWorkspace),
        ];
        for (index, (root, name)) in self.removed_projects().into_iter().enumerate() {
            let label = crate::i18n::tr_args(
                "sidebar_home.menu.restore_project",
                &[(
                    "name",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                )],
            );
            let row = entry(&label, MenuAction::RestoreProject(root));
            rows.push(if index == 0 {
                after_separator(row)
            } else {
                row
            });
        }
        rows
    }

    /// Menu of the tab strip's new-tab button: create actions first, then the workspace views.
    fn new_tab_menu_entries(&self) -> Vec<MenuEntry> {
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

    fn session_menu_entries(&self, index: usize) -> Option<Vec<MenuEntry>> {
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
    fn selection_menu_entries(&self) -> Vec<MenuEntry> {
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
                &crate::i18n::tr("sidebar_home.menu.clear_selection"),
                MenuAction::ClearSelection,
            ),
            MenuEntry {
                destructive: true,
                ..after_separator(entry(
                    &crate::i18n::tr_args(
                        "sidebar_home.menu.delete_selected",
                        &[("n", crate::i18n::Arg::Usize(count))],
                    ),
                    MenuAction::RemoveSelection,
                ))
            },
        ]
    }

    fn workspace_menu_entries(&self, index: usize) -> Option<Vec<MenuEntry>> {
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
                    &crate::i18n::tr("sidebar_home.menu.sleep_nested"),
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
            after_separator(entry("Hand to bot…", MenuAction::OpenAgentCatalog)),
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
                        &crate::i18n::tr("sidebar_home.menu.delete_nested"),
                        MenuAction::RemoveWorkspaceNested(path.clone()),
                    ),
                    !row.main && !row.locked,
                )
            });
        }
        Some(rows)
    }

    /// Rows of the Parent & Children submenu of the worktree at `path`.
    fn lineage_menu_items(&self, path: &str) -> Vec<MenuEntry> {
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

    fn terminal_menu_entries(&self) -> Vec<MenuEntry> {
        self.terminal_context_entries()
    }

    fn inbox_menu_entries(&self, index: usize) -> Option<Vec<MenuEntry>> {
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

/// Menu keys that name a chat or an inbox entry by identity, not by row.
const SESSION_ID_KEY: &str = "session.id.";
const INBOX_ID_KEY: &str = "inbox.id.";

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
    /// Context menu of an editor tab (`editor.tab.N`): pin/unpin, close, close others, reopen.
    fn editor_tab_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let index: usize = key.strip_prefix("editor.tab.")?.parse().ok()?;
        let tabs = self.editor_tabs();
        let tab = tabs.iter().find(|tab| tab.index == index)?;
        let pinned = tab.pinned;
        let count = tabs.len();
        let mut rows = vec![entry(
            if pinned { "Unpin Tab" } else { "Pin Tab" },
            MenuAction::TogglePinEditorTab(index),
        )];
        rows.push(after_separator(entry(
            "Close",
            MenuAction::CloseEditorTab(index),
        )));
        rows.push(disabled_unless(
            entry("Close other tabs", MenuAction::CloseOtherEditorTabs(index)),
            count > 1,
        ));
        rows.push(disabled_unless(
            entry("Reopen closed tab", MenuAction::ReopenClosedEditorTab),
            self.can_reopen_editor_buffer(),
        ));
        Some(rows)
    }

    /// The rows that name, colour, identify and fork the tab `kind`.
    fn push_tab_identity_rows(&self, rows: &mut Vec<MenuEntry>, group: u32, kind: &TabKind) {
        let tab = |action| MenuAction::Tab(action);
        rows.push(entry(
            "Rename",
            tab(TabAction::Rename {
                group,
                kind: kind.clone(),
            }),
        ));
        let current_color = self
            .layout
            .bench
            .group(group)
            .and_then(|m| m.color_of(kind));
        let mut color_rows = vec![disabled_unless(
            entry(
                "No Colour",
                tab(TabAction::SetColor {
                    group,
                    kind: kind.clone(),
                    color: None,
                }),
            ),
            current_color.is_some(),
        )];
        for (index, name) in crate::terminal::TAB_COLOR_NAMES.iter().enumerate() {
            color_rows.push(disabled_unless(
                entry(
                    name,
                    tab(TabAction::SetColor {
                        group,
                        kind: kind.clone(),
                        color: u8::try_from(index).ok(),
                    }),
                ),
                u8::try_from(index).ok() != current_color,
            ));
        }
        rows.push(MenuEntry {
            submenu: color_rows,
            ..entry("Tab Colour", MenuAction::OpenSubmenu)
        });
        rows.push(entry(
            "Copy Tab ID",
            tab(TabAction::CopyId { kind: kind.clone() }),
        ));
        if let TabKind::Session(id) = kind
            && let Some(index) = self
                .chats
                .sessions
                .iter()
                .position(|session| &session.id == id)
        {
            rows.push(entry("Fork", MenuAction::ForkSession(index)));
            if self.chat_has_agent_session(id) {
                rows.push(entry(
                    "Continue in Terminal",
                    MenuAction::ContinueInTerminal(index),
                ));
            }
        }
        if *kind == TabKind::Terminal && self.terms.term.group == group && self.terminal_has_agent()
        {
            if self.terminal_agent_can_fork() {
                rows.push(entry(
                    "Continue in Chat",
                    MenuAction::Terminal(crate::terminal::TerminalAction::ContinueInChat),
                ));
            }
            rows.push(disabled_unless(
                entry(
                    "Fork Agent Session",
                    MenuAction::Terminal(crate::terminal::TerminalAction::ForkAgentSession),
                ),
                self.terminal_agent_can_fork(),
            ));
        }
    }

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
        let is_pinned = self
            .layout
            .bench
            .group(group)
            .is_some_and(|model| model.is_pinned(&kind));
        rows.push(entry(
            if is_pinned { "Unpin Tab" } else { "Pin Tab" },
            tab(TabAction::Pin {
                group,
                kind: kind.clone(),
            }),
        ));
        self.push_tab_identity_rows(&mut rows, group, &kind);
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
        rows.push(disabled_unless(
            entry(
                "Close tabs to the left",
                tab(TabAction::CloseBefore {
                    group,
                    kind: kind.clone(),
                }),
            ),
            index > 0,
        ));
        rows.push(disabled_unless(
            entry(
                "Close tabs to the right",
                tab(TabAction::CloseAfter {
                    group,
                    kind: kind.clone(),
                }),
            ),
            index + 1 < count,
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
        if !key.starts_with("dock.") && self.feature_enabled(crate::FeatureFlag::MultiWindow) {
            rows.push(after_separator(entry(
                "Move to new window",
                tab(TabAction::TearOff { kind: kind.clone() }),
            )));
        }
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

/// The row of the overflow menu for the tab stored as `name` (`checks` is the checks panel).
fn inspector_tab_entry(name: &str) -> Option<MenuEntry> {
    use crate::InspectorTab;
    if name == "checks" {
        return Some(entry(
            &crate::i18n::tr("forge.checks.checks"),
            MenuAction::ShowInspectorChecks,
        ));
    }
    let tab = InspectorTab::parse(name)?;
    let label = crate::i18n::tr(match tab {
        InspectorTab::Files => "scm.tab.files",
        InspectorTab::Agents => "agents.continue_session",
        InspectorTab::SourceControl => "scm.tab.source_control",
        InspectorTab::Search => "scm.tab.search",
        InspectorTab::Notes => "scm.tab.notes",
        InspectorTab::Plugins => "scm.tab.plugins",
    });
    Some(entry(&label, MenuAction::ShowInspectorTab(tab)))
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

/// Chrome elements with no context menu of their own: right-clicking them opens nothing instead
/// of the generic app menu.
pub(super) fn is_menu_free_chrome(key: &str) -> bool {
    const PREFIXES: [&str; 6] = [
        "section.",
        "nav.",
        "sidebar.checklist.",
        "rail.",
        "status.",
        "workspaces.new",
    ];
    key != "rail.more"
        && key != "rail.account"
        && PREFIXES.iter().any(|prefix| key.starts_with(prefix))
}

/// The edit menu of a text field.
fn text_menu_entries() -> Vec<MenuEntry> {
    use super::EditorMenuAction;
    vec![
        entry("Cut", MenuAction::TextField(EditorMenuAction::Cut)),
        entry("Copy", MenuAction::TextField(EditorMenuAction::Copy)),
        entry("Paste", MenuAction::TextField(EditorMenuAction::Paste)),
        after_separator(entry(
            "Select All",
            MenuAction::TextField(EditorMenuAction::SelectAll),
        )),
    ]
}

/// Right-click menu of the file editor body: clipboard, formatting, find, definition and the
/// command palette.
fn editor_body_menu_entries() -> Vec<MenuEntry> {
    use super::{EditorMenuAction, MenuAction};
    vec![
        entry("Cut", MenuAction::Editor(EditorMenuAction::Cut)),
        entry("Copy", MenuAction::Editor(EditorMenuAction::Copy)),
        entry("Paste", MenuAction::Editor(EditorMenuAction::Paste)),
        entry(
            "Select All",
            MenuAction::Editor(EditorMenuAction::SelectAll),
        ),
        entry("Add to Chat", MenuAction::AddSelectionToChat { line: None }),
        after_separator(entry(
            "Format Document",
            MenuAction::Editor(EditorMenuAction::Format),
        )),
        after_separator(entry("Find", MenuAction::Editor(EditorMenuAction::Find))),
        entry(
            "Go to Definition",
            MenuAction::Editor(EditorMenuAction::GoToDefinition),
        ),
        entry(
            &crate::i18n::tr("editor_files.editor.copy_remote_url"),
            MenuAction::Editor(EditorMenuAction::CopyRemoteUrl),
        ),
        after_separator(entry(
            "Command Palette",
            MenuAction::Editor(EditorMenuAction::CommandPalette),
        )),
    ]
}

/// Run or Stop for a card whose repository has a run script.
fn run_menu_entry(row: &crate::workspaces::WorkspaceRowView) -> Option<MenuEntry> {
    let label = if row.running {
        "review_loop.run.stop"
    } else {
        "review_loop.run.start"
    };
    row.runnable.then(|| {
        entry(
            &crate::i18n::tr(label),
            MenuAction::ToggleWorkspaceRun(row.path.clone()),
        )
    })
}

/// "Move to Status" submenu rows of the workspace at `path`.
fn workspace_status_items(path: &str) -> Vec<MenuEntry> {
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
fn workspace_copy_items(path: &str, git: bool) -> Vec<MenuEntry> {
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
