//! The workspace board: every worktree of every known repository in one list with its agent
//! state, branch, pull request and CI status, last commit activity and quick actions (open, run a
//! prompt, sleep or wake).

use std::path::{Path, PathBuf};

use lumen_input::KeyInput;

use super::cleanup::age_label;
use super::create::FieldView;
use super::dialog::NavOverlay;
use super::pr::WorkspacePr;
use crate::State;
use crate::status::StatusMessage;

/// Rows the board draws at once.
pub const BOARD_VISIBLE_ROWS: usize = 8;

/// One workspace row of the board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardRowView {
    pub path: String,
    pub name: String,
    pub repo: String,
    pub branch: String,
    pub main: bool,
    pub active: bool,
    pub sleeping: bool,
    pub archived: bool,
    /// `2 agents`, `Agent working`, `Idle` or the hidden state.
    pub agent_state: String,
    pub agent_busy: bool,
    /// The checkpoint status and comment of the workspace; empty when none is set.
    pub status: String,
    pub comment: String,
    pub pr: Option<WorkspacePr>,
    /// CI summary (`CI passing`, ...); empty when the forge has no check status.
    pub ci: String,
    /// Unix seconds of the newest commit.
    pub last_activity: Option<u64>,
    /// `3d ago` or `no commits`.
    pub activity_label: String,
    pub dirty: usize,
    pub ahead: usize,
    pub behind: usize,
    pub cursor: bool,
}

/// What the board draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardView {
    /// The visible window of rows (scrolled to keep the cursor in view).
    pub rows: Vec<BoardRowView>,
    pub total: usize,
    pub offset: usize,
    pub cursor: usize,
    pub prompt: FieldView,
    /// Keyboard keys act on the rows; `false` means the prompt field has them.
    pub rows_focus: bool,
    pub error: Option<String>,
    pub scanning: bool,
}

#[derive(Debug)]
pub(crate) struct BoardState {
    pub(crate) prompt: lumen_core::textfield::TextField,
    pub(crate) cursor: usize,
    pub(crate) rows_focus: bool,
    pub(crate) error: Option<String>,
}

impl Default for BoardState {
    fn default() -> Self {
        Self {
            prompt: super::dialog::field(""),
            cursor: 0,
            rows_focus: false,
            error: None,
        }
    }
}

fn dir_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn agent_state(row: &super::WorkspaceRowView) -> (String, bool) {
    if row.agents > 0 {
        let noun = if row.agents == 1 { "agent" } else { "agents" };
        (format!("{} {noun}", row.agents), true)
    } else if row.busy {
        ("Agent working".to_owned(), true)
    } else if row.archived {
        ("Archived".to_owned(), false)
    } else if row.sleeping {
        (lumen_i18n::tr("state.lane.sleeping"), false)
    } else {
        (lumen_i18n::tr("state.lane.idle"), false)
    }
}

impl State {
    /// Open the workspace board over the window.
    pub fn open_board(&mut self) {
        self.ws.nav.overlay = NavOverlay::Board;
        self.ws.nav.board.error = None;
        self.ws.nav.board.rows_focus = false;
        self.request_workspace_scan();
        let total = self.board_rows().len();
        self.ws.nav.board.cursor = self.ws.nav.board.cursor.min(total.saturating_sub(1));
    }

    fn board_rows(&self) -> Vec<BoardRowView> {
        let active = self.active_worktree().map(Path::to_path_buf);
        let now = lumen_core::timeutil::now_secs();
        let mut rows = Vec::new();
        let context = self.row_context();
        for repo in &self.ws.nav.list.repos {
            let repo_name = dir_name(&repo.root);
            for item in &repo.items {
                let row = self.row_view(repo, item, active.as_deref(), &context);
                let (agent_state, agent_busy) = agent_state(&row);
                let pr = row.pr.clone();
                let ci = pr.as_ref().map(WorkspacePr::ci_label).unwrap_or_default();
                rows.push(BoardRowView {
                    path: row.path.clone(),
                    name: row.name.clone(),
                    repo: repo_name.clone(),
                    branch: row.branch.clone(),
                    main: row.main,
                    active: row.active,
                    sleeping: row.sleeping,
                    archived: row.archived,
                    agent_state,
                    agent_busy,
                    status: row.status,
                    comment: row.comment,
                    pr,
                    ci,
                    last_activity: row.last_commit,
                    activity_label: row
                        .last_commit
                        .map(|time| age_label(now, time))
                        .unwrap_or_else(|| "no commits".to_owned()),
                    dirty: row.dirty,
                    ahead: row.ahead,
                    behind: row.behind,
                    cursor: false,
                });
            }
        }
        rows
    }

    /// The board as drawn; `None` while it is closed.
    pub fn board_view(&self) -> Option<BoardView> {
        if self.ws.nav.overlay != NavOverlay::Board {
            return None;
        }
        let mut rows = self.board_rows();
        let total = rows.len();
        let cursor = self.ws.nav.board.cursor.min(total.saturating_sub(1));
        let offset = if cursor >= BOARD_VISIBLE_ROWS {
            cursor + 1 - BOARD_VISIBLE_ROWS
        } else {
            0
        };
        for (index, row) in rows.iter_mut().enumerate() {
            row.cursor = index == cursor;
        }
        let window: Vec<BoardRowView> = rows
            .into_iter()
            .skip(offset)
            .take(BOARD_VISIBLE_ROWS)
            .collect();
        Some(BoardView {
            rows: window,
            total,
            offset,
            cursor,
            prompt: FieldView::of(&self.ws.nav.board.prompt),
            rows_focus: self.ws.nav.board.rows_focus,
            error: self.ws.nav.board.error.clone(),
            scanning: self.ws.nav.list.scanning(),
        })
    }

    /// Move the board cursor.
    pub fn board_move(&mut self, delta: i32) {
        let total = self.board_rows().len();
        if total == 0 {
            self.ws.nav.board.cursor = 0;
            return;
        }
        let last = total as i32 - 1;
        self.ws.nav.board.cursor =
            (self.ws.nav.board.cursor as i32 + delta).clamp(0, last) as usize;
        self.ws.nav.board.error = None;
    }

    /// Put the board cursor on the row of `path` (a click).
    pub fn board_select_path(&mut self, path: &str) {
        if let Some(index) = self.board_rows().iter().position(|row| row.path == path) {
            self.ws.nav.board.cursor = index;
            self.ws.nav.board.error = None;
        }
    }

    /// Focus the prompt field (`rows = false`) or the row list (`rows = true`).
    pub fn board_focus_rows(&mut self, rows: bool) {
        self.ws.nav.board.rows_focus = rows;
    }

    pub(crate) fn board_path_at(&self, index: usize) -> Option<String> {
        self.board_rows().into_iter().nth(index).map(|row| row.path)
    }

    /// Open the workspace at `path` and close the board.
    pub fn board_open_path(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        self.ws.nav.overlay = NavOverlay::None;
        self.open_workspace_row(path);
    }

    /// Sleep or wake the workspace at `path`; the board stays open.
    pub fn board_sleep_path(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        let archived = self
            .board_rows()
            .iter()
            .find(|row| row.path == path)
            .is_some_and(|row| row.archived);
        self.ws.nav.board.cursor = self
            .board_rows()
            .iter()
            .position(|row| row.path == path)
            .unwrap_or(self.ws.nav.board.cursor);
        if archived {
            self.toggle_workspace_archive(path);
        } else {
            self.toggle_workspace_sleep(path);
        }
    }

    /// Run the board prompt in the workspace at `path`: switch to it, start a new session and
    /// send the prompt. Closes the board when the prompt is sent.
    pub fn board_run_prompt_path(&mut self, path: &str) {
        let prompt = self.ws.nav.board.prompt.text().trim().to_owned();
        if prompt.is_empty() {
            self.ws.nav.board.error = Some(lumen_i18n::tr("korean.msg.type_a_prompt_to_run"));
            return;
        }
        let target = PathBuf::from(path);
        if !target.is_dir() {
            self.ws.nav.board.error = Some(format!("Folder missing: {path}"));
            return;
        }
        self.ws.nav.overlay = NavOverlay::None;
        self.open_workspace_row(path);
        let wanted = lumen_common::paths::canonicalize(&target).unwrap_or(target);
        let current =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        if current != wanted {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_switch_to_path",
                &[(
                    "path",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
                )],
            ));
            return;
        }
        self.new_session();
        let sent = self.send_prompt_text(&prompt);
        if sent {
            self.ws.nav.board.prompt.set_text("");
            self.ws.nav.board.prompt.move_doc_end(false);
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.prompt_sent_from_the_workspace_board",
            ));
        }
    }

    /// Run the prompt on the selected row.
    pub fn board_run_selected_prompt(&mut self) {
        if let Some(path) = self.board_path_at(self.ws.nav.board.cursor) {
            self.board_run_prompt_path(&path);
        }
    }

    /// Open the selected row.
    pub fn board_open_selected(&mut self) {
        if let Some(path) = self.board_path_at(self.ws.nav.board.cursor) {
            self.board_open_path(&path);
        }
    }

    /// Sleep or wake the selected row.
    pub fn board_sleep_selected(&mut self) {
        if let Some(path) = self.board_path_at(self.ws.nav.board.cursor) {
            self.board_sleep_path(&path);
        }
    }

    /// Keys while the board is open; always consumed.
    pub(super) fn board_key(&mut self, key: &KeyInput) {
        match key {
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Tab | KeyInput::BackTab => {
                self.ws.nav.board.rows_focus = !self.ws.nav.board.rows_focus;
            }
            KeyInput::Up => self.board_move(-1),
            KeyInput::Down => self.board_move(1),
            KeyInput::PageUp => self.board_move(-(BOARD_VISIBLE_ROWS as i32)),
            KeyInput::PageDown => self.board_move(BOARD_VISIBLE_ROWS as i32),
            KeyInput::Enter => {
                if self.ws.nav.board.rows_focus {
                    self.board_open_selected();
                } else {
                    self.board_run_selected_prompt();
                }
            }
            KeyInput::Text(text) if self.ws.nav.board.rows_focus && text == "s" => {
                self.board_sleep_selected();
            }
            KeyInput::Text(text) if self.ws.nav.board.rows_focus && text == "r" => {
                self.ws.nav.board.rows_focus = false;
            }
            _ => {
                if !self.ws.nav.board.rows_focus {
                    super::dialog::edit_field(&mut self.ws.nav.board.prompt, key);
                    self.ws.nav.board.error = None;
                }
            }
        }
    }
}
