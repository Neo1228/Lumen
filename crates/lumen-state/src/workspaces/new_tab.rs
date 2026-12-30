//! The new-tab popover under the tab strip's plus button: a filter field, agent launch rows with
//! model submenus, create actions and recent items. Rendering lives in the view; this module
//! owns the rows, the keyboard cursor, the submenu and the actions they run.

use lumen_core::textfield::TextField;
use lumen_input::KeyInput;

use crate::State;
use crate::palette::ranker::Ask;
use crate::status::StatusMessage;

use super::dialog::{NavOverlay, edit_field, field};

/// File rows the omnibox lists at most.
const OMNIBOX_ROWS: usize = 6;

/// What activating a row runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewTabAction {
    /// Launch an installed CLI agent, optionally with a `--model` override.
    LaunchAgent(String, Option<String>),
    NewChat,
    NewTerminal,
    Browser,
    NewFile,
    NewWorkspace,
    Tasks,
    Settings,
    AgentSettings,
    Workspace(String),
    Session(String),
    /// Open a workspace file (or an already open tab) at this path.
    OpenFile(String),
    /// Open this URL in the browser panel.
    OpenUrl(String),
}

/// How a row draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewTabRowKind {
    Agent,
    Action,
    Workspace,
    Session,
    File,
    Url,
    /// A muted group caption such as "Recent"; not selectable.
    Header,
}

/// One row of the popover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTabRow {
    pub key: String,
    pub label: String,
    pub detail: String,
    pub kind: NewTabRowKind,
    /// The action Enter or a click runs; `None` on headers.
    pub action: Option<NewTabAction>,
    /// The row opens an agent launch submenu.
    pub submenu: bool,
}

/// One row of an agent's launch submenu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTabSubRow {
    pub key: String,
    pub label: String,
    pub detail: String,
    pub action: NewTabAction,
}

#[derive(Debug)]
pub(crate) struct NewTabState {
    pub(crate) query: TextField,
    cursor: usize,
    submenu: Option<String>,
    submenu_cursor: usize,
    anchor: (f32, f32),
    keyboard: bool,
}

impl Default for NewTabState {
    fn default() -> Self {
        Self {
            query: field(""),
            cursor: 0,
            submenu: None,
            submenu_cursor: 0,
            anchor: (0.0, 0.0),
            keyboard: false,
        }
    }
}

fn matches(text: &str, query: &str) -> bool {
    query.is_empty() || text.to_ascii_lowercase().contains(query)
}

impl State {
    /// Open the new-tab popover anchored under the plus button at `(x, y)`.
    pub fn open_new_tab_menu(&mut self, x: f32, y: f32) {
        self.close_context_menu();
        self.ws.nav.new_tab.query.set_text("");
        self.ws.nav.new_tab.query.move_doc_end(false);
        self.ws.nav.new_tab.cursor = 0;
        self.ws.nav.new_tab.submenu = None;
        self.ws.nav.new_tab.submenu_cursor = 0;
        self.ws.nav.new_tab.keyboard = false;
        self.ws.nav.new_tab.anchor = (x, y);
        self.ws.nav.overlay = NavOverlay::NewTab;
        self.composer.fields.kb_focus = Some("newtab.query".to_owned());
    }

    pub fn new_tab_menu_open(&self) -> bool {
        self.ws.nav.overlay == NavOverlay::NewTab
    }

    pub fn new_tab_query(&self) -> &TextField {
        &self.ws.nav.new_tab.query
    }

    pub fn new_tab_anchor(&self) -> (f32, f32) {
        self.ws.nav.new_tab.anchor
    }

    pub fn new_tab_cursor(&self) -> usize {
        self.ws.nav.new_tab.cursor
    }

    pub fn new_tab_submenu(&self) -> Option<&str> {
        self.ws.nav.new_tab.submenu.as_deref()
    }

    pub fn new_tab_submenu_cursor(&self) -> usize {
        self.ws.nav.new_tab.submenu_cursor
    }

    /// True once an arrow key moved the cursor, so the highlight stays hidden on a fresh open.
    pub fn new_tab_keyboard(&self) -> bool {
        self.ws.nav.new_tab.keyboard
    }

    pub fn close_new_tab_menu(&mut self) {
        if self.ws.nav.overlay == NavOverlay::NewTab {
            self.ws.nav.overlay = NavOverlay::None;
        }
    }

    /// Rows of the popover for the current query.
    #[allow(
        clippy::too_many_lines,
        reason = "one linear sequence of steps; splitting would hide the order"
    )]
    pub fn new_tab_rows(&self) -> Vec<NewTabRow> {
        let query = self.ws.nav.new_tab.query.text().trim().to_ascii_lowercase();
        let mut rows: Vec<NewTabRow> = Vec::new();
        let agents: Vec<_> = self
            .agent_clis()
            .iter()
            .filter(|cli| cli.status.installed())
            .collect();
        if query.is_empty() {
            return self.idle_new_tab_rows(&agents);
        }
        // Typed query: agents first, then create actions, then matching workspaces and sessions.
        for cli in &agents {
            let models_match = cli.models.iter().any(|model| matches(model, &query));
            if matches(cli.name, &query) || matches(cli.id, &query) || models_match {
                rows.push(NewTabRow {
                    key: format!("newtab.agent.{}", cli.id),
                    label: cli.name.to_owned(),
                    detail: String::new(),
                    kind: NewTabRowKind::Agent,
                    action: Some(NewTabAction::LaunchAgent(cli.id.to_owned(), None)),
                    submenu: true,
                });
            }
        }
        let actions: [(NewTabAction, &str, &str); 8] = [
            (NewTabAction::NewChat, "shell.newtab.new_chat", "newchat"),
            (
                NewTabAction::NewTerminal,
                "shell.newtab.new_terminal",
                "newterminal",
            ),
            (NewTabAction::Browser, "shell.newtab.new_browser", "browser"),
            (NewTabAction::NewFile, "shell.newtab.new_file", "newfile"),
            (
                NewTabAction::NewWorkspace,
                "shell.newtab.new_workspace",
                "newworkspace",
            ),
            (NewTabAction::Tasks, "shell.newtab.tasks", "tasks"),
            (NewTabAction::Settings, "shell.newtab.settings", "settings"),
            (
                NewTabAction::AgentSettings,
                "shell.newtab.agent_settings",
                "agentsettings",
            ),
        ];
        for (action, key, id) in actions {
            let label = lumen_i18n::tr(key);
            // "New session" was "New chat": both words still find it.
            let former = action == NewTabAction::NewChat && matches("new chat", &query);
            if former || matches(&label, &query) {
                rows.push(NewTabRow {
                    key: format!("newtab.action.{id}"),
                    label,
                    detail: String::new(),
                    kind: NewTabRowKind::Action,
                    action: Some(action),
                    submenu: false,
                });
            }
        }
        self.push_omnibox_rows(&query, &mut rows);
        if let Some(url) = self.browser_search_url(self.ws.nav.new_tab.query.text()) {
            rows.push(NewTabRow {
                key: "newtab.websearch".to_owned(),
                label: lumen_i18n::tr_args(
                    "shell.newtab.search_web",
                    &[(
                        "query",
                        lumen_i18n::Arg::Str(self.ws.nav.new_tab.query.text().trim()),
                    )],
                ),
                detail: url.clone(),
                kind: NewTabRowKind::Url,
                action: Some(NewTabAction::OpenUrl(url)),
                submenu: false,
            });
        }
        for row in self.new_tab_recent_items() {
            let hay = format!("{} {}", row.label, row.detail);
            if matches(&hay, &query) {
                rows.push(row);
            }
        }
        rows
    }

    /// What the menu offers before anything is typed.
    fn idle_new_tab_rows(&self, agents: &[&crate::agent_launch::AgentCli]) -> Vec<NewTabRow> {
        let mut rows: Vec<NewTabRow> = Vec::new();
        if agents.is_empty() && self.fleet.agent_launch.detecting {
            rows.push(NewTabRow {
                key: "newtab.checking".to_owned(),
                label: lumen_i18n::tr("shell.newtab.checking_agents"),
                detail: String::new(),
                kind: NewTabRowKind::Header,
                action: None,
                submenu: false,
            });
        } else if agents.is_empty() {
            rows.push(NewTabRow {
                key: "newtab.empty".to_owned(),
                label: lumen_i18n::tr("shell.newtab.no_agents"),
                detail: String::new(),
                kind: NewTabRowKind::Header,
                action: None,
                submenu: false,
            });
        }
        for cli in agents {
            rows.push(NewTabRow {
                key: format!("newtab.agent.{}", cli.id),
                label: cli.name.to_owned(),
                detail: String::new(),
                kind: NewTabRowKind::Agent,
                action: Some(NewTabAction::LaunchAgent(cli.id.to_owned(), None)),
                submenu: true,
            });
        }
        rows.push(NewTabRow {
            key: "newtab.agent_settings".to_owned(),
            label: lumen_i18n::tr("shell.newtab.agent_settings"),
            detail: String::new(),
            kind: NewTabRowKind::Action,
            action: Some(NewTabAction::AgentSettings),
            submenu: false,
        });
        let recents = self.new_tab_recent_items();
        if !recents.is_empty() {
            rows.push(NewTabRow {
                key: "newtab.recent".to_owned(),
                label: lumen_i18n::tr("shell.newtab.recent"),
                detail: String::new(),
                kind: NewTabRowKind::Header,
                action: None,
                submenu: false,
            });
            for row in recents {
                rows.push(row);
            }
        }
        rows
    }

    /// Open tabs, files and visited pages that match the query.
    fn push_omnibox_rows(&self, query: &str, rows: &mut Vec<NewTabRow>) {
        // Unified omnibox: open tabs first (an existing tab wins over a duplicate file row).
        let mut seen_paths: Vec<String> = Vec::new();
        for (index, tab) in self.editor_tabs().iter().enumerate() {
            let hay = format!("{} {}", tab.title, tab.path).to_ascii_lowercase();
            if hay.contains(query) || matches(&tab.title, query) {
                seen_paths.push(tab.path.clone());
                rows.push(NewTabRow {
                    key: format!("newtab.tab.{index}"),
                    label: tab.title.clone(),
                    detail: parent_dir(&tab.path),
                    kind: NewTabRowKind::Session,
                    action: Some(NewTabAction::OpenFile(tab.path.clone())),
                    submenu: false,
                });
            }
        }
        for (index, path) in self.omnibox_files(query).into_iter().enumerate() {
            if seen_paths.iter().any(|known| known == &path) {
                continue;
            }
            let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            rows.push(NewTabRow {
                key: format!("newtab.file.{index}"),
                label: name,
                detail: parent_dir(&path),
                kind: NewTabRowKind::File,
                action: Some(NewTabAction::OpenFile(path)),
                submenu: false,
            });
        }
        for (index, entry) in self
            .preview
            .browser_ui
            .history
            .iter()
            .filter(|entry| {
                entry.url.to_ascii_lowercase().contains(query)
                    || entry.title.to_ascii_lowercase().contains(query)
            })
            .take(4)
            .enumerate()
        {
            let label = if entry.title.is_empty() {
                entry.url.clone()
            } else {
                entry.title.clone()
            };
            rows.push(NewTabRow {
                key: format!("newtab.link.{index}"),
                label,
                detail: entry.url.clone(),
                kind: NewTabRowKind::Url,
                action: Some(NewTabAction::OpenUrl(entry.url.clone())),
                submenu: false,
            });
        }
    }

    /// Files matching an omnibox query: from the quick index, else the recently opened ones
    /// until the index is built.
    fn omnibox_files(&self, query: &str) -> Vec<String> {
        let location = lumen_workspace::quick::parse_location(query);
        let path_query = location.query.to_ascii_lowercase();
        if path_query.is_empty() {
            return Vec::new();
        }
        let root = self.real_cwd();
        if self.palette.quick_root.as_deref() == Some(root.as_path()) {
            return self
                .palette
                .omnibox_rank
                .rows(Ask {
                    root: &root,
                    index: &self.palette.quick_index,
                    query: &location.query,
                    recent: &self.ws.recent_files,
                    limit: OMNIBOX_ROWS,
                })
                .rows;
        }
        self.ws
            .recent_files
            .iter()
            .filter(|path| path.to_ascii_lowercase().contains(&path_query))
            .take(OMNIBOX_ROWS / 2)
            .cloned()
            .collect()
    }

    /// Build the file index off the UI thread when the omnibox has none for this workspace.
    fn ensure_omnibox_index(&mut self) {
        let root = self.real_cwd();
        if self.palette.quick_root.as_deref() != Some(root.as_path()) {
            self.start_quick_job(&root, false);
        }
    }

    fn new_tab_recent_items(&self) -> Vec<NewTabRow> {
        let mut out = Vec::new();
        let view = self.workspace_list_view();
        let mut rows: Vec<_> = view
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .filter(|row| !row.archived && !row.sleeping)
            .collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.activity.unwrap_or(0)));
        for (index, row) in rows.into_iter().take(4).enumerate() {
            out.push(NewTabRow {
                key: format!("newtab.ws.{index}"),
                label: row.name.clone(),
                detail: row.branch.clone(),
                kind: NewTabRowKind::Workspace,
                action: Some(NewTabAction::Workspace(row.path.clone())),
                submenu: false,
            });
        }
        if out.is_empty() {
            for (index, session) in self.sessions().iter().take(4).enumerate() {
                out.push(NewTabRow {
                    key: format!("newtab.session.{index}"),
                    label: session.title.clone(),
                    detail: lumen_i18n::tr("shell.newtab.session"),
                    kind: NewTabRowKind::Session,
                    action: Some(NewTabAction::Session(session.id.clone())),
                    submenu: false,
                });
            }
        }
        out
    }

    /// The launch variants of an agent's submenu: the default, then its model choices.
    pub fn new_tab_submenu_rows(&self, agent_id: &str) -> Vec<NewTabSubRow> {
        let Some(cli) = self.agent_cli(agent_id) else {
            return Vec::new();
        };
        let mut rows = vec![NewTabSubRow {
            key: format!("newtab.sub.{agent_id}.0"),
            label: lumen_i18n::tr_args(
                "shell.newtab.launch_agent",
                &[("name", lumen_i18n::Arg::Str(cli.name))],
            ),
            detail: cli.version_detail(),
            action: NewTabAction::LaunchAgent(cli.id.to_owned(), None),
        }];
        if cli.model_flag.is_some() {
            for (index, model) in cli.models.iter().enumerate() {
                rows.push(NewTabSubRow {
                    key: format!("newtab.sub.{agent_id}.{}", index + 1),
                    label: lumen_i18n::tr_args(
                        "shell.newtab.launch_model",
                        &[
                            ("name", lumen_i18n::Arg::Str(cli.name)),
                            ("model", lumen_i18n::Arg::Str(model)),
                        ],
                    ),
                    detail: String::new(),
                    action: NewTabAction::LaunchAgent(cli.id.to_owned(), Some((*model).to_owned())),
                });
            }
        }
        rows.push(NewTabSubRow {
            key: format!("newtab.sub.{agent_id}.settings"),
            label: lumen_i18n::tr("shell.newtab.agent_settings"),
            detail: String::new(),
            action: NewTabAction::AgentSettings,
        });
        rows
    }

    /// Selectable rows only (headers are skipped).
    fn new_tab_selectable(&self, rows: &[NewTabRow]) -> Vec<usize> {
        rows.iter()
            .enumerate()
            .filter(|(_, row)| row.action.is_some())
            .map(|(index, _)| index)
            .collect()
    }

    fn clamp_new_tab_cursor(&mut self, rows: &[NewTabRow]) {
        let selectable = self.new_tab_selectable(rows);
        if selectable.is_empty() {
            self.ws.nav.new_tab.cursor = 0;
            return;
        }
        if !selectable.contains(&self.ws.nav.new_tab.cursor) {
            self.ws.nav.new_tab.cursor = selectable[0];
        }
    }

    fn step_new_tab_cursor(&mut self, rows: &[NewTabRow], delta: i64) {
        let selectable = self.new_tab_selectable(rows);
        let Some(pos) = selectable
            .iter()
            .position(|index| *index == self.ws.nav.new_tab.cursor)
        else {
            self.ws.nav.new_tab.cursor = selectable.first().copied().unwrap_or(0);
            return;
        };
        if selectable.is_empty() {
            return;
        }
        let len = selectable.len() as i64;
        let next = ((pos as i64 + delta).rem_euclid(len)) as usize;
        self.ws.nav.new_tab.cursor = selectable[next];
    }

    /// Run a popover action and close the overlay.
    pub fn new_tab_run(&mut self, action: NewTabAction) {
        self.close_nav_overlay();
        match action {
            NewTabAction::LaunchAgent(id, model) => {
                let ok = self.open_agent(&id, model.as_deref(), None);
                if ok {
                    let name = self.agent_cli_name(&id);
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "shell.newtab.launched",
                        &[("name", lumen_i18n::Arg::Str(&name))],
                    ));
                }
            }
            NewTabAction::NewChat => self.new_session(),
            NewTabAction::NewTerminal => {
                self.run_menu_action(crate::menus::MenuAction::OpenTerminalTab)
            }
            NewTabAction::Browser => {
                self.run_menu_action(crate::menus::MenuAction::OpenBrowserPanel)
            }
            NewTabAction::NewFile => {
                self.show_files();
                self.start_inline_new("", false);
            }
            NewTabAction::NewWorkspace => {
                self.run_menu_action(crate::menus::MenuAction::NewWorkspace)
            }
            NewTabAction::Tasks => self.run_menu_action(crate::menus::MenuAction::OpenTasks),
            NewTabAction::Settings => self.run_menu_action(crate::menus::MenuAction::OpenSettings),
            NewTabAction::AgentSettings => self.open_agent_catalog(),
            NewTabAction::Workspace(path) => self.open_workspace_row(&path),
            NewTabAction::Session(id) => {
                if let Some(index) = self.sessions().iter().position(|session| session.id == id) {
                    self.select_session(index);
                }
            }
            NewTabAction::OpenFile(path) => self.open_file(&path),
            NewTabAction::OpenUrl(url) => {
                self.browser_navigate_to(&url);
                self.browser_show_panel();
            }
        }
    }

    pub(crate) fn agent_cli_name(&self, id: &str) -> String {
        self.agent_cli(id)
            .map(|cli| cli.name.to_owned())
            .unwrap_or_else(|| id.to_owned())
    }

    /// Keys while the new-tab popover is open.
    pub(crate) fn new_tab_key(&mut self, key: &KeyInput) {
        let rows = self.new_tab_rows();
        self.clamp_new_tab_cursor(&rows);
        if let Some(agent_id) = self.ws.nav.new_tab.submenu.clone() {
            let sub = self.new_tab_submenu_rows(&agent_id);
            match key {
                KeyInput::Escape | KeyInput::Left => {
                    self.ws.nav.new_tab.submenu = None;
                }
                KeyInput::Up => {
                    let len = sub.len();
                    if len > 0 {
                        self.ws.nav.new_tab.submenu_cursor =
                            (self.ws.nav.new_tab.submenu_cursor + len - 1) % len;
                    }
                }
                KeyInput::Down => {
                    let len = sub.len();
                    if len > 0 {
                        self.ws.nav.new_tab.submenu_cursor =
                            (self.ws.nav.new_tab.submenu_cursor + 1) % len;
                    }
                }
                KeyInput::Enter => {
                    if let Some(row) = sub.get(self.ws.nav.new_tab.submenu_cursor).cloned() {
                        self.new_tab_run(row.action);
                    }
                }
                KeyInput::Text(_)
                | KeyInput::Preedit(_)
                | KeyInput::Backspace
                | KeyInput::Delete => {
                    self.ws.nav.new_tab.submenu = None;
                    let before = self.ws.nav.new_tab.query.text().to_owned();
                    if edit_field(&mut self.ws.nav.new_tab.query, key)
                        && self.ws.nav.new_tab.query.text() != before
                    {
                        self.ws.nav.new_tab.cursor = 0;
                    }
                }
                _ => {}
            }
            return;
        }
        match key {
            KeyInput::Escape => self.close_new_tab_menu(),
            KeyInput::Up => {
                self.ws.nav.new_tab.keyboard = true;
                self.step_new_tab_cursor(&rows, -1);
            }
            KeyInput::Down => {
                self.ws.nav.new_tab.keyboard = true;
                self.step_new_tab_cursor(&rows, 1);
            }
            KeyInput::Right => {
                self.ws.nav.new_tab.keyboard = true;
                if let Some(row) = rows.get(self.ws.nav.new_tab.cursor)
                    && row.submenu
                    && let Some(NewTabAction::LaunchAgent(id, _)) = &row.action
                {
                    self.ws.nav.new_tab.submenu = Some(id.clone());
                    self.ws.nav.new_tab.submenu_cursor = 0;
                }
            }
            KeyInput::Enter => {
                if let Some(row) = rows.get(self.ws.nav.new_tab.cursor) {
                    // A file row of an earlier query is never opened.
                    if row.kind == NewTabRowKind::File && self.palette.omnibox_rank.outdated() {
                    } else if row.submenu {
                        if let Some(NewTabAction::LaunchAgent(id, _)) = &row.action {
                            self.ws.nav.new_tab.submenu = Some(id.clone());
                            self.ws.nav.new_tab.submenu_cursor = 0;
                        }
                    } else if let Some(action) = row.action.clone() {
                        self.new_tab_run(action);
                    }
                } else if self.ws.nav.new_tab.query.text().trim().is_empty() {
                    self.new_tab_run(NewTabAction::NewTerminal);
                }
            }
            KeyInput::Text(_) | KeyInput::Preedit(_) | KeyInput::Backspace | KeyInput::Delete => {
                let before = self.ws.nav.new_tab.query.text().to_owned();
                if edit_field(&mut self.ws.nav.new_tab.query, key)
                    && self.ws.nav.new_tab.query.text() != before
                {
                    self.ensure_omnibox_index();
                    self.ws.nav.new_tab.keyboard = false;
                    let rows = self.new_tab_rows();
                    self.ws.nav.new_tab.cursor =
                        self.new_tab_selectable(&rows).first().copied().unwrap_or(0);
                }
            }
            _ => {}
        }
    }

    /// Click a row (or its chevron): agent rows open their submenu, other rows run.
    pub fn new_tab_click_row(&mut self, key: &str) {
        let rows = self.new_tab_rows();
        let Some(index) = rows.iter().position(|row| row.key == key) else {
            return;
        };
        let row = &rows[index];
        if row.submenu {
            self.ws.nav.new_tab.cursor = index;
            self.ws.nav.new_tab.keyboard = false;
            if let Some(NewTabAction::LaunchAgent(id, _)) = &row.action {
                let id = id.clone();
                if self.ws.nav.new_tab.submenu.as_deref() == Some(id.as_str()) {
                    self.ws.nav.new_tab.submenu = None;
                } else {
                    self.ws.nav.new_tab.submenu = Some(id);
                    self.ws.nav.new_tab.submenu_cursor = 0;
                }
            }
            return;
        }
        if let Some(action) = row.action.clone() {
            self.new_tab_run(action);
        }
    }

    pub fn new_tab_click_sub(&mut self, key: &str) {
        if let Some(agent_id) = self.ws.nav.new_tab.submenu.clone() {
            let sub = self.new_tab_submenu_rows(&agent_id);
            if let Some(row) = sub.into_iter().find(|row| row.key == key) {
                self.new_tab_run(row.action);
            }
        }
    }
}

fn parent_dir(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((parent, _)) if !parent.is_empty() => parent.to_owned(),
        _ => String::new(),
    }
}
