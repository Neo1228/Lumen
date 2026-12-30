//! Context menus: content per element key (`entries`), the shared keyboard model
//! (`lumen_keymap::menu_nav`) and the actions a row runs (`run_menu_action`). The view renders
//! [`MenuEntry`] rows from here and calls [`State::run_menu_action`]; it owns no menu content.
//!
//! Row order is fixed per surface (the tab and message menus, the explorer and workspace
//! menus).

pub(super) mod entries;
pub(crate) mod file_menu;
pub(crate) mod file_ops;
mod row_menu;
mod scm_menu;
mod session;

pub use self::row_menu::{Pick, RowOp, RowTarget};
pub use self::scm_menu::{ScmCommitOp, ScmRowOp};
pub(crate) use self::session::MenuSession;

use lumen_core::dock::SplitAxis;
use lumen_core::tabs::TabKind;
use lumen_input::KeyInput;

use crate::State;
use crate::terminal::TerminalAction;
use crate::types::FocusArea;
use lumen_keymap::menu_nav::NavItem;

use crate::status::StatusMessage;

/// What a menu row does. Session indices are `State::chats.sessions` positions at the time the menu
/// opened; message and inbox indices are positions in the active transcript and the inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction {
    /// The row only opens its submenu.
    OpenSubmenu,
    /// Cut, Copy, Paste or Select All of the focused text field.
    TextField(EditorMenuAction),
    /// Submenu triggers that draw their own glyph.
    OpenStatusSubmenu,
    OpenOpenInSubmenu,
    OpenCopySubmenu,
    OpenLineageSubmenu,
    /// Fold or unfold the project group rooted at this path.
    ToggleWorkspaceGroup(String),
    /// Rail buttons that fold into the More menu in a short window.
    OpenAutomations,
    OpenArtifacts,
    OpenSkills,
    OpenPlugins,
    OpenMobile,
    RevealCurrentWorkspace,
    ToggleUsagePanel,
    /// Turn the title-bar app name off.
    HideTitlebarAppName,
    /// Dashboard "Move to…" menu: put the card of the workspace at `path` into `lane`.
    MoveDashboardCard {
        path: String,
        lane: crate::dashboard::DashboardLane,
    },
    /// Back to the lane the live agent state derives.
    ResetDashboardCard(String),
    /// Open the workspace of a dashboard card.
    OpenDashboardCard(String),
    /// A command of a list row's overflow menu.
    Row(RowTarget, RowOp),
    /// A choice from a filter or "New" button.
    Pick(Pick),
    OpenSession(usize),
    CopySessionPath(usize),
    CopySessionTitle(usize),
    ToggleSessionRead(usize),
    ForkSession(usize),
    RenameSession(usize),
    DeleteSession(usize),
    NewFile(String),
    NewFolder(String),
    CopyPath(String),
    CopyRelativePath(String),
    /// Copy the file itself to the OS clipboard as a file item.
    CopyFileToClipboard(String),
    DuplicateFile(String),
    OpenInTerminal(String),
    ViewFile(String),
    /// An action on a Source Control row (`scm_menu`).
    ScmRow {
        area: lumen_git::scm::ScmArea,
        path: String,
        op: ScmRowOp,
    },
    /// An action on a History commit row (`scm.commit.<id>`).
    ScmCommit {
        id: String,
        op: ScmCommitOp,
    },
    OpenMarkdownPreview(String),
    CollapseFolder(String),
    RevealInFileManager(String),
    FindInFolder(String),
    RenamePath(String),
    /// Rename a note (by file name in `.lumen/notes`).
    RenameNote(String),
    DeletePath {
        path: String,
        is_dir: bool,
    },
    /// Delete the whole selection (or the row) through the Trash, with undo.
    DeleteTargets {
        path: String,
        is_dir: bool,
    },
    /// Open a row in an app of the Open in registry (`app` is its id; `path` is relative to the workspace).
    OpenIn {
        app: String,
        path: String,
    },
    /// Open the worktree at `path` in an app of the Open in registry.
    OpenWorkspaceIn {
        path: String,
        app: String,
    },
    ToggleFileDotfiles,
    ToggleFileIgnored,
    UndoFileOp,
    RedoFileOp,
    /// Tab id as `State::close_tab` takes it.
    CloseTab(String),
    /// Element key of the tab (`tab.session.<id>`, `dock.<n>.tab.settings`, ...).
    SplitTab {
        key: String,
        axis: SplitAxis,
    },
    CloseGroupTab {
        group: u32,
        kind: TabKind,
    },
    MoveTabToPrimary(TabKind),
    CloseDockGroup(u32),
    /// A tab-strip row: rename, move, close others, close all, reopen.
    Tab(crate::workspaces::TabAction),
    /// Editor tab strip rows (`editor.tab.N`): pin/unpin, close, close others, reopen.
    TogglePinEditorTab(usize),
    CloseEditorTab(usize),
    CloseOtherEditorTabs(usize),
    ReopenClosedEditorTab,
    /// Workspace card rows (path of the worktree).
    OpenWorkspace(String),
    RenameWorkspace(String),
    ToggleWorkspacePin(String),
    /// Start or stop the worktree's run script.
    ToggleWorkspaceRun(String),
    ToggleWorkspaceUnread(String),
    ToggleWorkspaceMute(String),
    /// Edit Details: name, notes and accent colour.
    EditWorkspaceDetails(String),
    CopyWorkspacePath(String),
    CopyWorkspaceName(String),
    CopyWorkspaceBranch(String),
    SetWorkspaceStatus {
        path: String,
        status: String,
    },
    OpenWorkspaceTerminal(String),
    ToggleWorkspaceSleep(String),
    /// Floating terminal trigger menu: back to the default position and size.
    ResetFloatingTerminalLayout,
    /// Floating terminal trigger menu: turn the floating terminal off.
    HideFloatingTerminal,
    /// Put the worktree and every worktree nested below it to sleep.
    SleepWorkspaceNested(String),
    ToggleWorkspaceArchive(String),
    RemoveWorkspace(String),
    /// Delete the worktree and every worktree nested below it, children first.
    RemoveWorkspaceNested(String),
    /// Batch actions on the multi-selected workspaces.
    SetSelectionStatus(String),
    RemoveSelection,
    ClearSelection,
    /// Nest the worktree at `path` under `parent`, or clear its parent with `None`.
    SetWorkspaceParent {
        path: String,
        parent: Option<String>,
    },
    /// Open the New workspace dialog for a worktree nested under the one at this path.
    NewChildWorkspace(String),
    OpenParentWorkspace(String),
    /// Project header rows (root of the repository).
    NewWorkspaceInProject(String),
    RemoveProject(String),
    RestoreProject(String),
    /// Move a project up (`-1`) or down (`1`) in the sidebar.
    MoveProject {
        root: String,
        delta: i32,
    },
    /// Open the Add Project dialog.
    AddProject,
    /// Fold the child worktrees away from the list, or show them again.
    ToggleChildWorkspaces,
    SplitWithTerminal,
    NewSession,
    OpenTerminalTab,
    OpenBrowserPanel,
    NewWorkspace,
    OpenTasks,
    OpenAgentCatalog,
    /// Hand the workspace at `path` to a bot; without one, open the Bots pane to make one.
    HandToBot {
        bot: Option<String>,
        path: String,
        name: String,
    },
    ToggleSidebar,
    ToggleInspector,
    /// A tab of the inspector's activity bar that did not fit in it.
    ShowInspectorTab(crate::InspectorTab),
    ShowInspectorChecks,
    OpenSettings,
    OpenSetupGuide,
    OpenShortcutsSheet,
    OpenHelp,
    ShowOnboarding,
    ToggleRailTasks,
    ToggleRailAutomations,
    ToggleRailArtifacts,
    ToggleRailSkills,
    ToggleRailPlugins,
    ToggleRailMobile,
    ToggleRailAutoHide,
    CopyMessage(usize),
    ReplyToMessage(usize),
    /// Quote the selected chat text into the composer.
    QuoteChatSelection,
    /// Quote the editor selection (or viewer line `line`) into the composer.
    AddSelectionToChat {
        line: Option<usize>,
    },
    /// Resume the agent session behind a chat in a terminal tab.
    ContinueInTerminal(usize),
    RewindToMessage(usize),
    ForkFromMessage(usize),
    CopyTerminalOutput,
    RestartTerminal,
    /// A row of the terminal's own context menu.
    Terminal(TerminalAction),
    /// A row of the live page's context menu.
    Browser(crate::browser::BrowserMenuAction),
    OpenInboxEntry(usize),
    ToggleInboxRead(usize),
    DismissInboxEntry(usize),
    MarkAllInboxRead,
    /// A context-menu command a plugin contributed, with the clicked target.
    PluginCommand {
        plugin: String,
        command: String,
        target: String,
        path: String,
    },
    /// A terminal profile a plugin contributed.
    PluginTerminal {
        plugin: String,
        profile: String,
    },
    /// A row of the file editor body's context menu.
    Editor(EditorMenuAction),
}

/// Actions of the file editor body's context menu (`edit.*`, `split.line.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorMenuAction {
    Cut,
    Copy,
    Paste,
    SelectAll,
    Format,
    Find,
    GoToDefinition,
    CopyRemoteUrl,
    CommandPalette,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub label: String,
    pub action: MenuAction,
    /// Draw a separator line above this row.
    pub separator_before: bool,
    pub destructive: bool,
    /// Disabled rows are dimmed, skipped by the keyboard and never run.
    pub enabled: bool,
    /// The row is the current choice of a set (drawn with a check mark).
    pub checked: bool,
    /// Rows of the submenu this row opens (empty for a plain row).
    pub submenu: Vec<MenuEntry>,
}

impl NavItem for MenuEntry {
    fn label(&self) -> &str {
        &self.label
    }
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn submenu(&self) -> &[Self] {
        &self.submenu
    }
}

fn entry(label: &str, action: MenuAction) -> MenuEntry {
    MenuEntry {
        label: label.to_owned(),
        action,
        separator_before: false,
        destructive: false,
        enabled: true,
        checked: false,
        submenu: Vec::new(),
    }
}

fn after_separator(mut row: MenuEntry) -> MenuEntry {
    row.separator_before = true;
    row
}

fn disabled_unless(mut row: MenuEntry, enabled: bool) -> MenuEntry {
    row.enabled = enabled;
    row
}

impl State {
    /// Run a row of the file editor body's context menu.
    fn run_editor_menu_action(&mut self, action: EditorMenuAction) {
        match action {
            EditorMenuAction::Cut => self.handle_key(KeyInput::Cut),
            EditorMenuAction::Copy => self.handle_key(KeyInput::Copy),
            EditorMenuAction::Paste => {
                if let Some(text) = self.host.clipboard.text() {
                    self.handle_key(KeyInput::Text(text));
                } else {
                    self.paste_clipboard_image();
                }
            }
            EditorMenuAction::SelectAll => self.handle_key(KeyInput::SelectAll),
            EditorMenuAction::Format => self.format_editor_buffer(),
            EditorMenuAction::Find => self.open_editor_bar(crate::editor::BarKind::Find),
            EditorMenuAction::GoToDefinition => self.lsp_definition(),
            EditorMenuAction::CopyRemoteUrl => self.copy_remote_line_url(),
            EditorMenuAction::CommandPalette => self.set_picker(crate::types::PickerKind::Commands),
        }
    }
}

impl State {
    /// Run a menu row and close the menu.
    #[allow(
        clippy::too_many_lines,
        reason = "one scene fixture / exhaustive menu router and fixture data"
    )]
    pub fn run_menu_action(&mut self, action: MenuAction) {
        self.close_context_menu();
        let action = match file_menu::run_action(self, action) {
            Ok(()) => return,
            Err(action) => action,
        };
        let action = match scm_menu::run_action(self, action) {
            Ok(()) => return,
            Err(action) => action,
        };
        let action = match self.run_workspace_menu_action(action) {
            Ok(()) => return,
            Err(action) => action,
        };
        match action {
            MenuAction::Editor(action) => self.run_editor_menu_action(action),
            MenuAction::TextField(action) => self.queue_text_edit(action),
            MenuAction::OpenSession(index) => self.select_session(index),
            MenuAction::CopySessionPath(_) => {
                let path = self.ws.cwd.display().to_string();
                self.copy_text(&path, "path");
            }
            MenuAction::CopySessionTitle(index) => {
                if let Some(title) = self.chats.sessions.get(index).map(|s| s.title.clone()) {
                    self.copy_text(&title, "title");
                }
            }
            MenuAction::ToggleSessionRead(index) => self.toggle_session_read(index),
            MenuAction::ForkSession(index) => {
                self.select_session(index);
                self.fork_session(None);
            }
            MenuAction::RenameSession(index) => {
                self.select_session(index);
                let title = self
                    .chats
                    .sessions
                    .get(index)
                    .map(|s| s.title.clone())
                    .unwrap_or_default();
                self.prefill_composer(&format!("/rename {title}"));
            }
            MenuAction::DeleteSession(index) => self.delete_session_at(index),
            MenuAction::CloseTab(id) => self.close_tab(&id),
            MenuAction::SplitTab { key, axis } => self.split_tab_by_key(&key, axis),
            MenuAction::CloseGroupTab { group, kind } => self.close_group_tab(group, &kind),
            MenuAction::MoveTabToPrimary(kind) => self.move_tab_to_group(&kind, 0),
            MenuAction::CloseDockGroup(group) => self.close_dock_group(group),
            MenuAction::Tab(action) => self.run_tab_action(action),
            MenuAction::TogglePinEditorTab(index) => self.toggle_pin_editor_tab(index),
            MenuAction::CloseEditorTab(index) => self.close_editor_tab(index),
            MenuAction::CloseOtherEditorTabs(index) => self.close_other_editor_tabs(index),
            MenuAction::ReopenClosedEditorTab => {
                self.reopen_closed_buffer();
            }
            MenuAction::OpenWorkspace(path) => self.open_workspace_row(&path),
            MenuAction::SplitWithTerminal => self.toggle_split_terminal(),
            MenuAction::NewSession => self.new_session(),
            MenuAction::OpenTerminalTab => self.run_keymap_action_id("tab.newTerminal"),
            MenuAction::OpenBrowserPanel => self.browser_show_panel(),
            MenuAction::NewWorkspace => self.open_new_workspace(),
            MenuAction::OpenTasks => self.open_tasks(),
            MenuAction::OpenAgentCatalog => self.open_agent_catalog(),
            MenuAction::HandToBot {
                bot: Some(bot),
                path,
                name,
            } => {
                if self.bots_take_over_workspace(&bot, &name, &path) {
                    self.bots_open(Some(&bot));
                }
            }
            MenuAction::HandToBot { bot: None, .. } => self.bots_open(None),
            MenuAction::ToggleSidebar => self.toggle_sidebar(),
            MenuAction::ToggleInspector => self.toggle_inspector(),
            MenuAction::ShowInspectorTab(tab) => self.set_inspector_tab(tab),
            MenuAction::ShowInspectorChecks => self.show_checks_tab(),
            MenuAction::OpenSettings => self.show_settings(),
            MenuAction::OpenSetupGuide => self.open_setup_guide(),
            MenuAction::MoveDashboardCard { path, lane } => {
                self.dashboard_move_to(&path, lane);
            }
            MenuAction::ResetDashboardCard(path) => {
                self.dashboard_reset_card(&path);
            }
            MenuAction::OpenDashboardCard(path) => {
                self.dashboard_open(&path);
            }
            MenuAction::Row(target, op) => self.run_row_action(target, op),
            MenuAction::Pick(pick) => self.run_pick(pick),
            MenuAction::OpenShortcutsSheet => self.open_shortcuts_sheet(),
            MenuAction::OpenHelp => self.show_help(),
            MenuAction::ShowOnboarding => self.open_onboarding(),
            MenuAction::ToggleRailTasks => {
                let next = !self.pane_prefs().show_tasks_button;
                self.set_show_tasks_button(next);
            }
            MenuAction::ToggleRailAutomations => {
                let next = !self.pane_prefs().show_automations_button;
                self.set_show_automations_button(next);
            }
            MenuAction::ToggleRailArtifacts => {
                let next = !self.pane_prefs().show_artifacts_button;
                self.set_show_artifacts_button(next);
            }
            MenuAction::ToggleRailSkills => {
                let next = !self.pane_prefs().show_skills_button;
                self.set_show_skills_button(next);
            }
            MenuAction::ToggleRailPlugins => {
                let next = !self.pane_prefs().show_plugins_button;
                self.set_show_plugins_button(next);
            }
            MenuAction::ToggleRailMobile => {
                let next = !self.pane_prefs().show_mobile_button;
                self.set_show_mobile_button(next);
            }
            MenuAction::ToggleRailAutoHide => self.toggle_rail_auto_hide(),
            MenuAction::CopyMessage(index) => {
                if let Some(text) = self
                    .active_session()
                    .and_then(|session| session.messages.get(index))
                    .map(|message| message.text.clone())
                {
                    self.copy_text(&text, "message");
                }
            }
            MenuAction::QuoteChatSelection => {
                if self.quote_chat_selection() {
                    self.focus_composer();
                }
            }
            MenuAction::AddSelectionToChat { line } => {
                if let (Some(line), Some(viewer)) = (line, self.preview.viewer.as_mut()) {
                    viewer.selected_line = Some(line);
                }
                self.editor_add_selection_to_chat();
            }
            MenuAction::ContinueInTerminal(index) => self.continue_chat_in_terminal(index),
            MenuAction::ReplyToMessage(index) => {
                if self.reply_to_message(index) {
                    self.focus_composer();
                }
            }
            MenuAction::RewindToMessage(index) => {
                if self.rewind_to_message(index) {
                    self.focus_composer();
                }
            }
            MenuAction::ForkFromMessage(index) => {
                if self.fork_session_at(index) {
                    self.focus_composer();
                }
            }
            MenuAction::CopyTerminalOutput => self.terminal_copy(),
            MenuAction::RestartTerminal => self.terminal_restart(),
            MenuAction::Terminal(action) => self.run_terminal_action(action),
            MenuAction::Browser(action) => self.run_browser_menu_action(action),
            MenuAction::OpenInboxEntry(index) => self.select_inbox_entry(index),
            MenuAction::ToggleInboxRead(index) => self.toggle_inbox_unread(index),
            MenuAction::DismissInboxEntry(index) => {
                self.clear_inbox_entry(index);
            }
            MenuAction::MarkAllInboxRead => self.mark_all_inbox_read(),
            MenuAction::PluginCommand {
                plugin,
                command,
                target,
                path,
            } => self.run_plugin_menu_command(&plugin, &command, &target, &path),
            MenuAction::PluginTerminal { plugin, profile } => {
                self.open_plugin_terminal_profile(&plugin, &profile);
            }
            _ => {}
        }
    }

    /// Copy the display name (or branch) of the workspace row at `path`; empty values copy nothing.
    fn copy_workspace_field(&mut self, path: &str, branch: bool) {
        let row = self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.path == path);
        let Some(row) = row else { return };
        let (text, label) = if branch {
            (row.branch, "branch")
        } else {
            (row.name, "name")
        };
        if !text.is_empty() {
            self.copy_text(&text, label);
        }
    }

    /// Serial of the last composer glow, when text was handed to the composer.
    pub const fn composer_glow(&self) -> Option<u64> {
        self.frame.composer_glow
    }

    /// Put `text` in the composer (cursor at the end) and focus it.
    pub(super) fn prefill_composer(&mut self, text: &str) {
        self.composer.draft = text.to_owned();
        self.composer.caret_to_end();
        self.frame.composer_glow = Some(self.frame.composer_glow.unwrap_or(0).wrapping_add(1));
        self.focus_composer();
        self.set_focus(FocusArea::Chat);
        self.status = StatusMessage::info(lumen_i18n::tr(
            "state.msg.edit_the_command_then_press_enter",
        ));
    }

    fn toggle_session_read(&mut self, index: usize) {
        if let Some(session) = self.chats.sessions.get_mut(index) {
            session.unread = !session.unread;
            self.save();
        }
    }

    /// Delete session `index` without moving the active session (unless it is the active one).
    /// A session that is still answering asks first; every delete can be undone.
    pub fn delete_session_at(&mut self, index: usize) {
        if self
            .chats
            .sessions
            .get(index)
            .is_some_and(|session| self.chat.turn.busy_in(&session.id))
        {
            self.open_confirm_delete_session(index);
            return;
        }
        self.delete_session_now(index, false);
    }
}

impl State {
    /// Rows of the workspace card, project header, rail More and title-bar menus; any other
    /// action comes back for the caller.
    fn run_workspace_menu_action(&mut self, action: MenuAction) -> Result<(), MenuAction> {
        match action {
            MenuAction::OpenSubmenu
            | MenuAction::OpenStatusSubmenu
            | MenuAction::OpenOpenInSubmenu
            | MenuAction::OpenCopySubmenu
            | MenuAction::OpenLineageSubmenu => {}
            MenuAction::ToggleWorkspaceGroup(root) => self.toggle_workspace_group(&root),
            MenuAction::OpenAutomations => self.open_automations_page(),
            MenuAction::OpenArtifacts => self.open_artifacts_page(),
            MenuAction::OpenSkills => self.open_skills_page(),
            MenuAction::OpenPlugins => {
                self.show_settings_pane(crate::SettingsPane::Plugins);
            }
            MenuAction::OpenMobile => self.open_mobile_page(),
            MenuAction::RevealCurrentWorkspace => self.reveal_active_workspace(),
            MenuAction::ToggleUsagePanel => self.toggle_usage_panel(),
            MenuAction::HideTitlebarAppName => self.set_show_titlebar_app_name(false),
            MenuAction::RenameWorkspace(path) => self.rename_workspace_row(&path),
            MenuAction::ToggleWorkspacePin(path) => self.toggle_workspace_pin(&path),
            MenuAction::ToggleWorkspaceRun(path) => self.toggle_worktree_run(&path),
            MenuAction::ToggleWorkspaceUnread(path) => self.toggle_workspace_unread(&path),
            MenuAction::ToggleWorkspaceMute(path) => self.toggle_workspace_mute(&path),
            MenuAction::EditWorkspaceDetails(path) => self.open_confirm_rename_workspace(&path),
            MenuAction::CopyWorkspacePath(path) => self.copy_text(&path, "path"),
            MenuAction::CopyWorkspaceName(path) => self.copy_workspace_field(&path, false),
            MenuAction::CopyWorkspaceBranch(path) => self.copy_workspace_field(&path, true),
            MenuAction::OpenWorkspaceTerminal(path) => self.open_workspace_terminal(&path),
            MenuAction::OpenWorkspaceIn { path, app } => self.open_workspace_in(&path, &app),
            MenuAction::ToggleWorkspaceSleep(path) => self.toggle_workspace_sleep(&path),
            MenuAction::ToggleWorkspaceArchive(path) => self.toggle_workspace_archive(&path),
            MenuAction::ResetFloatingTerminalLayout => self.reset_floating_terminal_layout(),
            MenuAction::HideFloatingTerminal => self.hide_floating_terminal(),
            MenuAction::SleepWorkspaceNested(path) => self.sleep_workspace_with_nested(&path),
            MenuAction::RemoveWorkspace(path) => self.open_confirm_delete_workspace(&path),
            MenuAction::RemoveWorkspaceNested(path) => {
                self.open_confirm_delete_workspace_nested(&path);
            }
            MenuAction::SetSelectionStatus(status) => self.set_selection_status(&status),
            MenuAction::RemoveSelection => self.remove_selected_workspaces(),
            MenuAction::ClearSelection => self.clear_workspace_selection(),
            MenuAction::SetWorkspaceParent { path, parent } => {
                self.set_workspace_parent(&path, parent.as_deref());
            }
            MenuAction::NewChildWorkspace(path) => self.new_child_workspace(&path),
            MenuAction::OpenParentWorkspace(path) => self.open_parent_workspace(&path),
            MenuAction::NewWorkspaceInProject(root) => self.new_workspace_in_project(&root),
            MenuAction::RemoveProject(root) => self.remove_project(&root),
            MenuAction::RestoreProject(root) => self.restore_project(&root),
            MenuAction::MoveProject { root, delta } => self.move_project(&root, delta),
            MenuAction::AddProject => self.open_add_repo(),
            MenuAction::ToggleChildWorkspaces => self.toggle_child_workspaces(),
            other => return Err(other),
        }
        Ok(())
    }
}
