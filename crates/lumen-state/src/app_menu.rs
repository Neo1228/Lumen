//! In-window application menu bar: File, Edit, View, Go, Window and Help menus drawn by the
//! app, keyboard navigation, About dialog state and the persisted Open Recent list.
//!
//! Every row calls the same state action as its keymap entry or command-palette row; shortcuts
//! shown beside rows come from the keymap table, never from literals here.

use std::path::{Path, PathBuf};

use lumen_input::{KeyInput, WindowCommand};

use crate::State;
use crate::settings::{MenuBarMode, SettingsPane};
use crate::status::StatusMessage;
use lumen_keymap::menu_nav::{MenuLevels, MenuOutcome, NavConfig, NavItem, NavKey};

/// Most recent entries shown in each Open Recent section (the stored lists are longer).
const RECENT_MENU_LIMIT: usize = 10;

/// Top-level menus of the in-window menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppMenuId {
    File,
    Edit,
    View,
    Go,
    Window,
    Help,
}

impl AppMenuId {
    pub const ALL: [Self; 6] = [
        Self::File,
        Self::Edit,
        Self::View,
        Self::Go,
        Self::Window,
        Self::Help,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Edit => "Edit",
            Self::View => "View",
            Self::Go => "Go",
            Self::Window => "Window",
            Self::Help => "Help",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Edit => "edit",
            Self::View => "view",
            Self::Go => "go",
            Self::Window => "window",
            Self::Help => "help",
        }
    }
}

/// What a menu row runs. Keymap and palette rows delegate to the same dispatch as chords and
/// the command palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppMenuAction {
    /// Keymap table action id (`State::run_keymap_action_id`).
    Keymap(&'static str),
    /// Fixed key input routed through `State::handle_key`.
    Key(KeyInput),
    /// Command palette command id (`State::execute_palette_command`).
    Palette(&'static str),
    OpenWorkspace(String),
    OpenFile(String),
    /// Bring a window in the shared registry forward by its window id.
    FocusWindow(String),
    ClearRecents,
    Window(WindowCommand),
    Shortcuts,
    About,
    CheckUpdates,
    ReportCrash,
    SetupGuide,
    /// A View > Appearance toggle.
    Appearance(AppearanceToggle),
}

/// The interface parts View > Appearance shows or hides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceToggle {
    TasksButton,
    AutomationsButton,
    TitlebarAppName,
    StatusBar,
}

/// One row of an open menu (or its submenu), as the view paints it.
#[derive(Clone, Debug)]
pub struct AppMenuItem {
    pub key: String,
    pub label: String,
    pub shortcut: String,
    /// A toggle row that is on (the view draws a check mark in the shortcut column).
    pub checked: bool,
    pub enabled: bool,
    pub separator_before: bool,
    pub submenu: bool,
    pub(crate) action: Option<AppMenuAction>,
    pub children: Vec<AppMenuItem>,
}

impl NavItem for AppMenuItem {
    fn label(&self) -> &str {
        &self.label
    }

    fn enabled(&self) -> bool {
        self.enabled
    }

    fn submenu(&self) -> &[Self] {
        &self.children
    }
}

/// Open menu bar state: which menu is open, its menu levels, the About dialog and focus.
#[derive(Clone, Debug, Default)]
pub struct AppMenuState {
    pub(crate) open: Option<AppMenuId>,
    pub(crate) levels: MenuLevels,
    pub(crate) about_open: bool,
    /// The window host installed the system menu bar.
    pub(crate) native_active: bool,
    /// The window host runs the translucent window.
    pub(crate) glass_active: bool,
    /// What the window host reports about translucency on this system (`None` until it does).
    pub(crate) glass_status: Option<lumen_input::GlassStatus>,
}

struct RowSpec {
    label: &'static str,
    action: Option<AppMenuAction>,
    shortcut: Option<&'static str>,
    checked: Option<bool>,
    separator_before: bool,
    enabled: bool,
    children: Vec<AppMenuItem>,
}

impl RowSpec {
    fn row(label: &'static str, action: AppMenuAction) -> Self {
        Self {
            label,
            action: Some(action),
            shortcut: None,
            checked: None,
            separator_before: false,
            enabled: true,
            children: Vec::new(),
        }
    }

    fn sep(mut self) -> Self {
        self.separator_before = true;
        self
    }

    fn submenu(label: &'static str, children: Vec<AppMenuItem>) -> Self {
        Self {
            label,
            action: None,
            shortcut: None,
            checked: None,
            separator_before: false,
            enabled: true,
            children,
        }
    }
}

fn row(label: &'static str, action: AppMenuAction) -> RowSpec {
    RowSpec::row(label, action)
}

fn keymap(id: &'static str) -> AppMenuAction {
    AppMenuAction::Keymap(id)
}

fn palette(id: &'static str) -> AppMenuAction {
    AppMenuAction::Palette(id)
}

impl State {
    /// Whether the in-window menu bar is drawn: the `InWindow` mode, or `Native` where no system
    /// menu bar was installed (other platforms, headless runs). `Hidden` never draws it.
    pub fn menu_bar_visible(&self) -> bool {
        match self.app.settings_ui.prefs().menu_bar_mode {
            MenuBarMode::InWindow => true,
            MenuBarMode::Native => !self.frame.menu.app_menu.native_active,
            MenuBarMode::Hidden => false,
        }
    }

    /// The open top-level menu, if any.
    pub fn app_menu_open(&self) -> Option<AppMenuId> {
        self.frame.menu.app_menu.open
    }

    /// Keyboard-active row of the open menu's root level.
    pub fn app_menu_active(&self) -> Option<usize> {
        self.frame.menu.app_menu.levels.root_active()
    }

    /// Keyboard-active row of the open submenu, if a submenu is open.
    pub fn app_menu_sub_active(&self) -> Option<usize> {
        (self.frame.menu.app_menu.levels.depth() > 1)
            .then(|| self.frame.menu.app_menu.levels.cursor().active(1))
            .flatten()
    }

    /// True when the Open Recent submenu is open.
    pub fn app_menu_submenu_open(&self) -> bool {
        self.frame.menu.app_menu.levels.depth() > 1
    }

    /// True when the About dialog is open.
    pub fn about_dialog_open(&self) -> bool {
        self.frame.menu.app_menu.about_open
    }

    /// Open the About dialog (same entry as Help > About Lumen and the palette command).
    pub fn open_about_dialog(&mut self) {
        self.close_app_menu();
        self.frame.menu.app_menu.about_open = true;
    }

    pub fn close_about_dialog(&mut self) {
        self.frame.menu.app_menu.about_open = false;
    }

    /// Toggle a top-level menu: clicking the open title closes it.
    pub fn toggle_app_menu_title(&mut self, id: AppMenuId) {
        if self.frame.menu.app_menu.open == Some(id) {
            self.close_app_menu();
        } else {
            self.frame.menu.app_menu.open = Some(id);
            self.frame.menu.app_menu.levels = MenuLevels::default();
        }
    }

    pub fn close_app_menu(&mut self) {
        self.frame.menu.app_menu.open = None;
        self.frame.menu.app_menu.levels = MenuLevels::default();
    }

    /// Rows of `id`, with shortcuts read from the keymap table and the Open Recent submenu
    /// built from the persisted recent lists.
    pub fn app_menu_items(&self, id: AppMenuId) -> Vec<AppMenuItem> {
        let specs = self.menu_specs(id);
        specs
            .into_iter()
            .enumerate()
            .map(|(index, spec)| {
                let shortcut = match spec.shortcut {
                    Some(action_id) => self.shortcut_label(action_id),
                    None => match &spec.action {
                        Some(AppMenuAction::Keymap(action_id)) => self.shortcut_label(action_id),
                        _ => String::new(),
                    },
                };
                let children: Vec<AppMenuItem> = spec
                    .children
                    .into_iter()
                    .enumerate()
                    .map(|(sub_index, mut child)| {
                        child.key = format!("appmenu.sub.{index}.{sub_index}");
                        child
                    })
                    .collect();
                AppMenuItem {
                    key: format!("appmenu.item.{}.{index}", id.slug()),
                    label: lumen_i18n::tr_source(spec.label),
                    shortcut,
                    checked: spec.checked == Some(true),
                    enabled: spec.enabled && self.menu_row_enabled(spec.action.as_ref()),
                    separator_before: spec.separator_before,
                    submenu: !children.is_empty(),
                    action: spec.action,
                    children,
                }
            })
            .collect()
    }

    fn menu_specs(&self, id: AppMenuId) -> Vec<RowSpec> {
        match id {
            AppMenuId::File => vec![
                row("New Session", keymap("session.new")),
                row("New Terminal Tab", keymap("tab.newTerminal")),
                row("New Window", keymap("window.new")),
                row("New Workspace…", palette("new_workspace")),
                row("Open Folder…", keymap("project.openFolder")).sep(),
                RowSpec::submenu("Open Recent", self.recent_menu_items()).sep(),
                row("Go to File…", keymap("palette.quickOpen")).sep(),
                row("Open Settings", keymap("app.settings")),
                row("Close Tab", keymap("tab.close")).sep(),
            ],
            AppMenuId::Edit => vec![
                row("Undo", AppMenuAction::Key(KeyInput::Undo)).shortcut("edit.undo"),
                row("Redo", AppMenuAction::Key(KeyInput::Redo)).shortcut("edit.redo"),
                row("Cut", AppMenuAction::Key(KeyInput::Cut))
                    .shortcut("edit.cut")
                    .sep(),
                row("Copy", AppMenuAction::Key(KeyInput::Copy)).shortcut("edit.copy"),
                row("Paste", AppMenuAction::Key(KeyInput::Paste)).shortcut("edit.paste"),
                row("Select All", AppMenuAction::Key(KeyInput::SelectAll))
                    .shortcut("edit.selectAll"),
                row("Find in Chat, Editor or Terminal", keymap("find")).sep(),
            ],
            AppMenuId::View => vec![
                row("Command Palette", keymap("palette.commands")),
                row("Show Files", palette("files")).sep(),
                row("Toggle Sidebar", keymap("sidebar.toggle")),
                row("Toggle Inspector", keymap("inspector.toggle")),
                row("Toggle Terminal", palette("toggle_terminal")),
                row("Split Terminal Right", keymap("terminal.splitRight")),
                row("Split Terminal Down", keymap("terminal.splitDown")),
                row("Toggle Dark / Light Theme", palette("theme")).sep(),
                RowSpec::submenu("Appearance", self.appearance_menu_items()),
                row("Zoom In", keymap("zoom.in")).sep(),
                row("Zoom Out", keymap("zoom.out")),
                row("Reset Zoom", keymap("zoom.reset")),
            ],
            AppMenuId::Go => vec![
                row("Go to File…", keymap("palette.quickOpen")),
                row("Jump to Session or Workspace", keymap("palette.jump")),
                row("Search Workspace", keymap("sidebar.search.toggle")).sep(),
                row(
                    "Show Source Control",
                    keymap("sidebar.sourceControl.toggle"),
                ),
                row("Next Tab", keymap("tab.next")).sep(),
                row("Previous Tab", keymap("tab.previous")),
                row("Next Session", keymap("workspace.next")).sep(),
                row("Previous Session", keymap("workspace.previous")),
            ],
            AppMenuId::Window => vec![
                row("New Window", keymap("window.new")),
                row(
                    "Move Workspace to New Window",
                    palette("window_move_workspace"),
                )
                .sep(),
                row("Minimize", AppMenuAction::Window(WindowCommand::Minimize)),
                row(
                    "Toggle Maximize",
                    AppMenuAction::Window(WindowCommand::ToggleMaximize),
                ),
                row(
                    "Toggle Full Screen",
                    AppMenuAction::Window(WindowCommand::ToggleFullscreen),
                ),
                RowSpec::submenu("Open Windows", self.window_menu_items()).sep(),
                row("Close Window", AppMenuAction::Window(WindowCommand::Close)).sep(),
            ],
            AppMenuId::Help => vec![
                row("Report Crash…", AppMenuAction::ReportCrash),
                row("Getting Started with Lumen", AppMenuAction::SetupGuide).sep(),
                row("Help / Commands", palette("help")).sep(),
                row("Keyboard Shortcuts", AppMenuAction::Shortcuts),
                row("Check for Updates", AppMenuAction::CheckUpdates),
                row("About Lumen", AppMenuAction::About).sep(),
            ],
        }
    }

    /// Rows of the Window menu's Open Windows submenu: every live window, oldest first,
    /// with the current window disabled and marked.
    pub(crate) fn window_menu_items(&self) -> Vec<AppMenuItem> {
        // A window with no folder is about to close; it is not offered.
        let mut entries = self.window_entries();
        entries.retain(|entry| !entry.workspace.is_empty());
        if entries.is_empty() {
            return vec![AppMenuItem {
                key: String::new(),
                label: lumen_i18n::tr_source("No open windows"),
                shortcut: String::new(),
                checked: false,
                enabled: false,
                separator_before: false,
                submenu: false,
                action: None,
                children: Vec::new(),
            }];
        }
        let current = self.current_window_id();
        entries
            .into_iter()
            .map(|entry| {
                let is_current = current.as_deref() == Some(entry.id.as_str());
                let label = if entry.workspace.is_empty() {
                    entry.label()
                } else {
                    format!("{} — {}", entry.label(), entry.workspace)
                };
                AppMenuItem {
                    key: String::new(),
                    label: if is_current {
                        format!("{label} {}", lumen_i18n::tr_source("(Current Window)"))
                    } else {
                        label
                    },
                    shortcut: String::new(),
                    checked: false,
                    enabled: !is_current,
                    separator_before: false,
                    submenu: false,
                    action: Some(AppMenuAction::FocusWindow(entry.id)),
                    children: Vec::new(),
                }
            })
            .collect()
    }

    fn recent_menu_items(&self) -> Vec<AppMenuItem> {
        let mut rows = Vec::new();
        let workspaces: Vec<&String> = self
            .ws
            .recent_workspaces
            .iter()
            .take(RECENT_MENU_LIMIT)
            .collect();
        let files: Vec<&String> = self
            .ws
            .recent_files
            .iter()
            .take(RECENT_MENU_LIMIT)
            .collect();
        let had_workspaces = !workspaces.is_empty();
        if workspaces.is_empty() && files.is_empty() {
            return vec![AppMenuItem {
                key: String::new(),
                label: lumen_i18n::tr("korean.menu.no_recent_items"),
                shortcut: String::new(),
                checked: false,
                enabled: false,
                separator_before: false,
                submenu: false,
                action: None,
                children: Vec::new(),
            }];
        }
        for path in workspaces {
            rows.push(AppMenuItem {
                key: String::new(),
                label: (*path).clone(),
                shortcut: String::new(),
                checked: false,
                enabled: Path::new(path).is_dir(),
                separator_before: false,
                submenu: false,
                action: Some(AppMenuAction::OpenWorkspace((*path).clone())),
                children: Vec::new(),
            });
        }
        for (index, path) in files.iter().enumerate() {
            let resolved = if Path::new(path).is_absolute() {
                PathBuf::from(path)
            } else {
                self.ws.cwd.join(path)
            };
            rows.push(AppMenuItem {
                key: String::new(),
                label: (*path).clone(),
                shortcut: String::new(),
                checked: false,
                enabled: resolved.is_file(),
                separator_before: had_workspaces && index == 0,
                submenu: false,
                action: Some(AppMenuAction::OpenFile((*path).clone())),
                children: Vec::new(),
            });
        }
        rows.push(AppMenuItem {
            key: String::new(),
            label: lumen_i18n::tr("korean.menu.clear_recently_opened"),
            shortcut: String::new(),
            checked: false,
            enabled: true,
            separator_before: true,
            submenu: false,
            action: Some(AppMenuAction::ClearRecents),
            children: Vec::new(),
        });
        rows
    }

    /// Pointer press on a menu row at `path` (root index or root then submenu index).
    pub fn app_menu_click(&mut self, path: &[usize]) {
        let Some(open) = self.frame.menu.app_menu.open else {
            return;
        };
        let items = self.app_menu_items(open);
        let Some(item) = item_at(&items, path) else {
            return;
        };
        if path.len() == 1 && !item.children.is_empty() {
            self.app_menu_open_submenu(path[0]);
            return;
        }
        if !item.enabled {
            return;
        }
        let action = item.action.clone();
        self.close_app_menu();
        if let Some(action) = action {
            self.run_app_menu_action(action);
        }
    }

    /// Open the submenu of root row `index` (the Open Recent row).
    pub fn app_menu_open_submenu(&mut self, index: usize) {
        let Some(open) = self.frame.menu.app_menu.open else {
            return;
        };
        let items = self.app_menu_items(open);
        if items.get(index).is_none_or(|item| item.children.is_empty()) {
            return;
        }
        self.frame.menu.app_menu.levels.set_active_at(0, index);
        let now = self.store.clock.now();
        let _ = self
            .frame
            .menu
            .app_menu
            .levels
            .press(NavKey::Right, &items, NavConfig::MENU, now);
    }

    fn step_app_menu(&mut self, delta: i32) {
        let Some(open) = self.frame.menu.app_menu.open else {
            return;
        };
        let index = AppMenuId::ALL
            .iter()
            .position(|id| *id == open)
            .unwrap_or(0) as i32;
        let count = AppMenuId::ALL.len() as i32;
        let next = (index + delta).rem_euclid(count) as usize;
        self.frame.menu.app_menu.open = Some(AppMenuId::ALL[next]);
        self.frame.menu.app_menu.levels = MenuLevels::default();
    }

    pub(crate) fn run_app_menu_action(&mut self, action: AppMenuAction) {
        match action {
            AppMenuAction::Keymap(id) => self.run_keymap_action_id(id),
            AppMenuAction::Key(KeyInput::Paste) => {
                if let Some(text) = self.host.clipboard.text() {
                    self.handle_key(KeyInput::Text(text));
                } else {
                    self.paste_clipboard_image();
                }
            }
            AppMenuAction::Key(key) => self.handle_key(key),
            AppMenuAction::Palette(id) => self.execute_palette_command(id),
            AppMenuAction::OpenWorkspace(path) => self.open_recent_workspace(&path),
            AppMenuAction::OpenFile(path) => self.open_recent_file(&path),
            AppMenuAction::FocusWindow(id) => self.focus_window(&id),
            AppMenuAction::ClearRecents => {
                // Same action as Settings > Privacy > Clear recent files; the menu row is an
                // explicit choice, so clear without leaving a confirmation armed.
                self.app.settings_ui.confirm = None;
                self.clear_recent_history();
                self.clear_recent_history();
            }
            AppMenuAction::Window(command) => self.request_window_command(command),
            AppMenuAction::Shortcuts => self.show_settings_pane(SettingsPane::Shortcuts),
            AppMenuAction::About => self.open_about_dialog(),
            AppMenuAction::CheckUpdates => {
                self.close_app_menu();
                self.execute_palette_command("check_updates");
            }
            AppMenuAction::ReportCrash => {
                self.close_app_menu();
                self.open_latest_crash_report();
            }
            AppMenuAction::SetupGuide => {
                self.close_app_menu();
                self.open_setup_guide();
            }
            AppMenuAction::Appearance(toggle) => {
                let prefs = self.pane_prefs();
                match toggle {
                    AppearanceToggle::TasksButton => {
                        self.set_show_tasks_button(!prefs.show_tasks_button);
                    }
                    AppearanceToggle::AutomationsButton => {
                        self.set_show_automations_button(!prefs.show_automations_button);
                    }
                    AppearanceToggle::TitlebarAppName => {
                        self.set_show_titlebar_app_name(!prefs.show_titlebar_app_name);
                    }
                    AppearanceToggle::StatusBar => {
                        self.set_status_bar_visible(!prefs.status_bar_visible);
                    }
                }
                self.close_app_menu();
            }
        }
    }

    /// The View > Appearance rows, each with the current on/off state.
    fn appearance_menu_items(&self) -> Vec<AppMenuItem> {
        let prefs = self.pane_prefs();
        let rows = [
            (
                "Show Tasks Button",
                AppearanceToggle::TasksButton,
                prefs.show_tasks_button,
            ),
            (
                "Show Automations Button",
                AppearanceToggle::AutomationsButton,
                prefs.show_automations_button,
            ),
            (
                "Show App Name in Title Bar",
                AppearanceToggle::TitlebarAppName,
                prefs.show_titlebar_app_name,
            ),
            (
                "Show Status Bar",
                AppearanceToggle::StatusBar,
                prefs.status_bar_visible,
            ),
        ];
        rows.into_iter()
            .map(|(label, toggle, on)| AppMenuItem {
                key: String::new(),
                label: label.to_owned(),
                shortcut: String::new(),
                checked: on,
                enabled: true,
                separator_before: false,
                submenu: false,
                action: Some(AppMenuAction::Appearance(toggle)),
                children: Vec::new(),
            })
            .collect()
    }

    fn open_recent_workspace(&mut self, path: &str) {
        let target = PathBuf::from(path);
        if target.is_dir() {
            self.set_workspace(&target);
        } else {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.workspace_not_found_path",
                &[(
                    "path",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
                )],
            ));
            self.ws.recent_workspaces.retain(|entry| entry != path);
            self.save();
        }
    }

    fn open_recent_file(&mut self, path: &str) {
        let candidate = if Path::new(path).is_absolute() {
            PathBuf::from(path)
        } else {
            self.ws.cwd.join(path)
        };
        if candidate.is_file() {
            self.open_file(path);
            self.reveal_inspector();
        } else {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.file_not_found_path",
                &[(
                    "path",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
                )],
            ));
            self.ws.recent_files.retain(|entry| entry != path);
            self.save();
        }
    }

    /// Keys while the About dialog or a menu is open. Returns true when consumed.
    pub(crate) fn app_menu_key(&mut self, key: &KeyInput) -> bool {
        if self.frame.menu.app_menu.about_open {
            if matches!(key, KeyInput::Escape | KeyInput::Enter | KeyInput::Newline) {
                self.close_about_dialog();
            }
            return true;
        }
        let Some(open) = self.frame.menu.app_menu.open else {
            return false;
        };
        let nav_keys = NavKey::from_input(key);
        if nav_keys.is_empty() {
            self.close_app_menu();
            return swallowed_by_menu(key);
        }
        let items = self.app_menu_items(open);
        let now = self.store.clock.now();
        for nav_key in nav_keys {
            if self.frame.menu.app_menu.levels.depth() == 1
                && matches!(nav_key, NavKey::Left | NavKey::Right)
            {
                let active = self.frame.menu.app_menu.levels.root_active();
                let has_submenu = active
                    .and_then(|index| items.get(index))
                    .is_some_and(|item| !item.children.is_empty());
                if nav_key == NavKey::Left {
                    self.step_app_menu(-1);
                    return true;
                }
                if !has_submenu {
                    self.step_app_menu(1);
                    return true;
                }
            }
            match self
                .frame
                .menu
                .app_menu
                .levels
                .press(nav_key, &items, NavConfig::MENU, now)
            {
                MenuOutcome::Close => {
                    self.close_app_menu();
                    return true;
                }
                MenuOutcome::Activate(path) => {
                    if let Some(item) = item_at(&items, &path)
                        && item.enabled
                    {
                        let action = item.action.clone();
                        self.close_app_menu();
                        if let Some(action) = action {
                            self.run_app_menu_action(action);
                        }
                    }
                    return true;
                }
                MenuOutcome::Moved | MenuOutcome::Unchanged => {}
            }
        }
        true
    }

    /// Close or consume app-level chord handling while a menu or the About dialog is open.
    pub(crate) fn app_menu_chord(&mut self) {
        if self.frame.menu.app_menu.about_open {
            self.close_about_dialog();
        }
        if self.frame.menu.app_menu.open.is_some() {
            self.close_app_menu();
        }
    }
}

fn item_at<'a>(items: &'a [AppMenuItem], path: &[usize]) -> Option<&'a AppMenuItem> {
    let (first, rest) = path.split_first()?;
    let item = items.get(*first)?;
    if rest.is_empty() {
        Some(item)
    } else {
        item_at(&item.children, rest)
    }
}

pub(crate) fn swallowed_by_menu(key: &KeyInput) -> bool {
    matches!(
        key,
        KeyInput::Backspace
            | KeyInput::Delete
            | KeyInput::Newline
            | KeyInput::Preedit(_)
            | KeyInput::Copy
            | KeyInput::Cut
            | KeyInput::Undo
            | KeyInput::Redo
            | KeyInput::SelectAll
            | KeyInput::Paste
    )
}

impl RowSpec {
    fn shortcut(mut self, action_id: &'static str) -> Self {
        self.shortcut = Some(action_id);
        self
    }
}
