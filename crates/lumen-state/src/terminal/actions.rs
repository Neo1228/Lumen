//! Terminal commands with more than one way in: the right-click menu, `/terminal`, a chord, a
//! dropped file.

use std::path::Path;

use lumen_terminal::terminal::{TerminalSession, quote_path};

use super::pointer::grid_cell;
use crate::State;
use crate::menus::{MenuAction, MenuEntry};
use crate::status::StatusMessage;
use crate::types::{FocusArea, PickerKind};
use lumen_core::tabs::TabKind;

/// Context key of the link actions menu a plain click opens.
pub(crate) const LINK_MENU_KEY: &str = "terminal.link";

/// Longest custom title kept, in chars.
pub(super) const MAX_TITLE_CHARS: usize = 40;

/// Rows of the terminal's context menu that the shared menu actions do not already cover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalAction {
    Copy,
    Paste,
    SelectAll,
    /// Quote the selected terminal text into the chat composer.
    AddToChat,
    /// The link under the pointer when the menu opened.
    OpenLink(String),
    CopyLink(String),
    Find,
    Clear,
    Reset,
    SetTitle,
    /// Copy the newest finished command's output (OSC 133 `C`..`D`).
    CopyLastOutput,
    /// Open the command history picker (finished commands from OSC 133 marks).
    History,
    /// Toggle whether this pane receives broadcast input from selected panes.
    ToggleBroadcast,
    /// Reset every split ratio to an even half.
    EqualizePanes,
    /// Draw the focused split pane over the whole dock card, or restore the split.
    ToggleExpandPane,
    /// Split the active terminal pane to the right.
    SplitRight,
    /// Split the active terminal pane below.
    SplitDown,
    /// Open or minimize the floating terminal panel.
    ToggleFloating,
    /// Open the quick-commands menu.
    QuickCommands,
    /// Remove the name given to this terminal tab.
    ClearTitle,
    /// Copy the id of this terminal tab.
    CopyTerminalId,
    /// Copy the id of this terminal pane.
    CopyPaneId,
    /// Copy the conversation id of the agent this tab runs.
    CopySessionId,
    /// Start a copy of the agent's conversation in a new terminal tab.
    ForkAgentSession,
    /// Open the agent's conversation as a chat bound to the same session.
    ContinueInChat,
}

fn row(label: &str, action: MenuAction, enabled: bool, separator_before: bool) -> MenuEntry {
    MenuEntry {
        label: label.to_owned(),
        action,
        separator_before,
        destructive: false,
        enabled,
        checked: false,
        submenu: Vec::new(),
    }
}

impl State {
    /// Rows of the menu opened on the terminal body (copy, select all, paste, clear screen,
    /// reset terminal) plus Lumen's own.
    #[allow(clippy::too_many_lines, reason = "one data table of menu rows")]
    pub(crate) fn terminal_context_entries(&self) -> Vec<MenuEntry> {
        let session = self.terms.term.session.as_ref();
        let live = session.is_some_and(|session| !session.exited);
        let selected = session.is_some_and(TerminalSession::has_selection);
        let has_output = self
            .terminal_screen()
            .is_some_and(|(lines, ..)| lines.iter().any(|line| !line.trim().is_empty()));
        let has_last_output = session
            .and_then(TerminalSession::last_command_output)
            .is_some_and(|output| !output.is_empty());
        let action = |action| MenuAction::Terminal(action);
        // Groups follow the reference: clipboard and tools, pane layout, title and copies, close,
        // then clear and reset. Labels are Title Case source strings of the catalog.
        let mut rows = Vec::new();
        if let Some(link) = &self.terms.term.context_link {
            rows.push(row(
                "Open Link",
                action(TerminalAction::OpenLink(link.clone())),
                true,
                false,
            ));
            rows.push(row(
                "Copy Link",
                action(TerminalAction::CopyLink(link.clone())),
                true,
                false,
            ));
        }
        let first_clipboard = rows.len();
        rows.push(row("Copy", action(TerminalAction::Copy), selected, false));
        rows.push(row(
            "Add to Chat",
            action(TerminalAction::AddToChat),
            selected,
            false,
        ));
        rows.push(row(
            "Select All",
            action(TerminalAction::SelectAll),
            session.is_some(),
            false,
        ));
        rows.push(row("Paste", action(TerminalAction::Paste), live, false));
        rows.push(row(
            "Quick Commands…",
            action(TerminalAction::QuickCommands),
            true,
            false,
        ));
        rows.push(row(
            "Find…",
            action(TerminalAction::Find),
            session.is_some(),
            false,
        ));
        rows.push(row(
            "Command History…",
            action(TerminalAction::History),
            session.is_some(),
            false,
        ));
        if self.terminal_broadcast_available() {
            rows.push(row(
                if self.terms.term.broadcast {
                    "Stop Broadcast Input"
                } else {
                    "Broadcast Input to Selected Panes"
                },
                action(TerminalAction::ToggleBroadcast),
                live,
                false,
            ));
        }
        if first_clipboard > 0 {
            rows[first_clipboard].separator_before = true;
        }
        let split = self.dock().is_split();
        rows.push(row(
            "Split Terminal Right",
            action(TerminalAction::SplitRight),
            true,
            true,
        ));
        rows.push(row(
            "Split Terminal Down",
            action(TerminalAction::SplitDown),
            true,
            false,
        ));
        if split {
            rows.push(row(
                "Equalize Pane Sizes",
                action(TerminalAction::EqualizePanes),
                true,
                false,
            ));
            rows.push(row(
                if self.expanded_group().is_some() {
                    "Collapse Pane"
                } else {
                    "Expand Pane"
                },
                action(TerminalAction::ToggleExpandPane),
                true,
                false,
            ));
        }
        rows.push(row(
            if self.floating_terminal_open() {
                "Minimize Floating Terminal"
            } else {
                "Open Floating Terminal"
            },
            action(TerminalAction::ToggleFloating),
            true,
            false,
        ));
        rows.push(row(
            "Set Title…",
            action(TerminalAction::SetTitle),
            true,
            true,
        ));
        rows.push(row(
            "Clear Title",
            action(TerminalAction::ClearTitle),
            self.terms.term.title.is_some(),
            false,
        ));
        rows.push(row(
            "Copy Terminal ID",
            action(TerminalAction::CopyTerminalId),
            true,
            true,
        ));
        rows.push(row(
            "Copy Pane ID",
            action(TerminalAction::CopyPaneId),
            true,
            false,
        ));
        if self.terminal_has_agent() {
            rows.push(row(
                "Copy Session ID",
                action(TerminalAction::CopySessionId),
                true,
                false,
            ));
            rows.push(row(
                "Fork Agent Session",
                action(TerminalAction::ForkAgentSession),
                self.terminal_agent_can_fork(),
                false,
            ));
            if self.terminal_agent_can_fork() {
                rows.push(row(
                    "Continue in Chat",
                    action(TerminalAction::ContinueInChat),
                    true,
                    false,
                ));
            }
        }
        rows.push(row(
            "Copy Terminal Output",
            MenuAction::CopyTerminalOutput,
            has_output,
            true,
        ));
        rows.push(row(
            "Copy Last Command Output",
            action(TerminalAction::CopyLastOutput),
            has_last_output,
            false,
        ));
        rows.push(row(
            "Restart Terminal",
            MenuAction::RestartTerminal,
            true,
            false,
        ));
        if split {
            let mut close = row(
                "Close Pane",
                MenuAction::CloseDockGroup(self.focused_dock_group()),
                true,
                true,
            );
            close.destructive = true;
            rows.push(close);
        }
        rows.push(row(
            "Clear Screen",
            action(TerminalAction::Clear),
            live,
            true,
        ));
        rows.push(row(
            "Reset Terminal",
            action(TerminalAction::Reset),
            live,
            false,
        ));
        rows
    }

    /// The actions of a plain click on a link: open it or copy it.
    pub(crate) fn terminal_link_menu_entries(&self) -> Vec<MenuEntry> {
        let Some(link) = &self.terms.term.context_link else {
            return Vec::new();
        };
        vec![
            row(
                "Open Link",
                MenuAction::Terminal(TerminalAction::OpenLink(link.clone())),
                true,
                false,
            ),
            row(
                "Copy Link",
                MenuAction::Terminal(TerminalAction::CopyLink(link.clone())),
                true,
                false,
            ),
        ]
    }

    /// Show the link actions menu at window (`x`, `y`) for `link`.
    pub(crate) fn terminal_open_link_menu(&mut self, x: f32, y: f32, link: String) {
        self.terms.term.context_link = Some(link);
        self.open_context_menu_at(x, y, LINK_MENU_KEY);
    }

    /// The context menu opened at window (`x`, `y`): remember the link under the pointer so the
    /// menu can offer it.
    pub(crate) fn terminal_context_opened(&mut self, x: f32, y: f32, key: Option<&str>) {
        self.terms.term.context_link = None;
        if !key.is_some_and(|key| key.contains("terminal.")) {
            return;
        }
        let Some(grid) = self.reported_terminal_grid() else {
            return;
        };
        if !grid.area().contains(x, y) {
            return;
        }
        let hit = grid_cell(&grid, x, y);
        let (Ok(row), Some(session)) = (u16::try_from(hit.row), self.terms.term.session.as_ref())
        else {
            return;
        };
        self.terms.term.context_link = session.link_at(row, hit.col).map(|link| link.target);
    }

    /// A secondary press on the terminal grid pastes the clipboard when "Right-click to paste" is
    /// on. True when it did, so the context menu stays closed.
    pub(crate) fn terminal_right_click_paste(&mut self, x: f32, y: f32, key: Option<&str>) -> bool {
        if !self.pane_prefs().terminal_right_click_paste
            || !key.is_some_and(|key| key.contains("terminal."))
        {
            return false;
        }
        let Some(grid) = self.reported_terminal_grid() else {
            return false;
        };
        if !grid.area().contains(x, y) {
            return false;
        }
        self.terminal_paste_clipboard();
        true
    }

    pub(crate) fn run_terminal_action(&mut self, action: TerminalAction) {
        match action {
            TerminalAction::Copy => self.terminal_copy_selection(),
            TerminalAction::Paste => self.terminal_paste_clipboard(),
            TerminalAction::SelectAll => self.terminal_select_all(),
            TerminalAction::AddToChat => self.terminal_add_selection_to_chat(),
            TerminalAction::OpenLink(target) => self.terminal_open_link(&target),
            TerminalAction::CopyLink(target) => {
                self.status = StatusMessage::from(if self.clipboard_set(&target) {
                    crate::i18n::tr("state.msg.copied_link")
                } else {
                    crate::status::copy_failed().to_owned()
                });
            }
            TerminalAction::Find => {
                self.focus_terminal();
                self.terminal_search_open();
            }
            TerminalAction::Clear => self.terminal_clear(),
            TerminalAction::Reset => self.terminal_reset_modes(),
            TerminalAction::SetTitle => self.terminal_rename_open(),
            TerminalAction::EqualizePanes => self.equalize_pane_sizes(),
            TerminalAction::ToggleExpandPane => self.toggle_expand_pane(),
            TerminalAction::CopyLastOutput => self.terminal_copy_last_output(),
            TerminalAction::History => {
                self.focus_terminal();
                self.terminal_history_open();
            }
            TerminalAction::ToggleBroadcast => self.terminal_toggle_broadcast(),
            TerminalAction::SplitRight => self.split_terminal_right(),
            TerminalAction::SplitDown => self.split_terminal_down(),
            TerminalAction::ToggleFloating => self.toggle_floating_terminal(),
            TerminalAction::QuickCommands => self.open_quick_menu(),
            TerminalAction::ClearTitle => self.terminal_clear_title(),
            TerminalAction::CopyTerminalId => self.terminal_copy_terminal_id(),
            TerminalAction::CopyPaneId => self.terminal_copy_pane_id(),
            TerminalAction::CopySessionId => self.terminal_copy_agent_session_id(),
            TerminalAction::ForkAgentSession => self.terminal_fork_agent_session(),
            TerminalAction::ContinueInChat => self.continue_terminal_in_chat(),
        }
    }

    /// Open the terminal's more menu under the current pointer (toolbar overflow button).
    pub fn open_terminal_more_menu(&mut self) {
        let (x, y) = self.input().pointer;
        self.handle_context(x, y, Some("terminal.more".to_owned()));
    }

    /// Split the active terminal pane to the right, starting or moving its shell there.
    pub fn split_terminal_right(&mut self) {
        self.split_active_terminal(
            crate::terminal::FLOATING_GROUP,
            lumen_core::dock::DockEdge::Right,
        );
    }

    /// Split the active terminal pane downward.
    pub fn split_terminal_down(&mut self) {
        self.split_active_terminal(
            crate::terminal::FLOATING_GROUP,
            lumen_core::dock::DockEdge::Bottom,
        );
    }

    fn split_active_terminal(&mut self, floating_group: u32, edge: lumen_core::dock::DockEdge) {
        self.sync_terminal_pane();
        let group = self.active_terminal_group();
        if group == floating_group {
            self.status =
                StatusMessage::info(crate::i18n::tr("terminal.floating_split_unavailable"));
            return;
        }
        self.open_tab_in_split_at(TabKind::Terminal, group, edge);
    }

    /// Whether more than one terminal pane can exchange broadcast input.
    pub fn terminal_broadcast_available(&self) -> bool {
        let active =
            usize::from(self.terms.term.session.is_some() || !self.terms.term.tabs.is_empty());
        let others = self
            .terms
            .term_panes
            .values()
            .filter(|pane| pane.session.is_some() || !pane.tabs.is_empty())
            .count();
        active + others > 1
    }

    /// Whether this pane is selected for broadcast input.
    pub fn terminal_broadcast(&self) -> bool {
        self.terms.term.broadcast
    }

    /// Select or unselect this pane for broadcast input. When selected, input typed in a
    /// selected pane is also written to every other selected terminal pane.
    pub fn terminal_toggle_broadcast(&mut self) {
        self.sync_terminal_pane();
        self.terms.term.broadcast = !self.terms.term.broadcast;
        self.terms.term.dirty = true;
        self.status = StatusMessage::info(if self.terms.term.broadcast {
            crate::i18n::tr("state.msg.broadcast_input_on_for_this_terminal_pane")
        } else {
            crate::i18n::tr("state.msg.broadcast_input_off_for_this_terminal_pane")
        });
    }

    /// Copy the selection (the menu's Copy row; Cmd+C also interrupts, see
    /// [`Self::terminal_copy_or_interrupt`]).
    fn terminal_copy_selection(&mut self) {
        let Some(text) = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(TerminalSession::selected_text)
        else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.nothing_selected"));
            return;
        };
        let text = self.terminal_copy_payload(text);
        let count = text.chars().count();
        self.status = StatusMessage::from(if self.clipboard_set(&text) {
            crate::i18n::tr_args(
                "a11y_i18n.plural.state.msg.copied_count_characters",
                &[(
                    "count",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                )],
            )
        } else {
            crate::status::copy_failed().to_owned()
        });
    }

    /// Quote the selection into the composer draft as a Markdown block quote and focus it.
    fn terminal_add_selection_to_chat(&mut self) {
        let Some(text) = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(TerminalSession::selected_text)
            .filter(|text| !text.trim().is_empty())
        else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.nothing_selected"));
            return;
        };
        let mut quote = String::new();
        for line in text.trim_end().lines() {
            quote.push_str("> ");
            quote.push_str(line);
            quote.push('\n');
        }
        quote.push('\n');
        self.focus_composer();
        self.insert_draft(&quote);
    }

    /// Paste the clipboard into the shell (bracketed when the program asked for it). A
    /// multi-line paste asks for confirmation first.
    pub fn terminal_paste_clipboard(&mut self) {
        let Some(text) = self.host.clipboard.text().filter(|text| !text.is_empty()) else {
            if self.terminal_input_active() && !self.terminal_exited() {
                self.start_terminal_image_paste();
            } else {
                self.status = StatusMessage::info(crate::i18n::tr("state.msg.clipboard_is_empty"));
            }
            return;
        };
        if self
            .terms
            .term
            .session
            .as_ref()
            .is_none_or(|session| session.exited)
        {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.terminal_is_not_running"));
            return;
        }
        self.terminal_request_paste(&text);
    }

    /// Recent pasted image chips for the terminal header (newest first, up to 4).
    #[must_use]
    pub fn terminal_recent_images(&self) -> &[super::images::TerminalImageChip] {
        &self.terms.term.recent_images
    }

    /// Open a pasted image chip's file in the viewer.
    pub fn terminal_open_recent_image(&mut self, index: usize) {
        let Some(chip) = self.terms.term.recent_images.get(index).cloned() else {
            return;
        };
        let display = chip.path.display().to_string();
        self.open_file(&display);
    }

    /// Save pasted image bytes to the temp folder, paste the quoted path and add a chip.
    pub fn terminal_paste_image_bytes(&mut self, bytes: &[u8], label: &str) -> bool {
        if !self.terminal_input_active() || self.terminal_exited() {
            return false;
        }
        let data_dir = self.host.data_dir.clone();
        match super::images::save_pasted_image(&data_dir, bytes) {
            Ok(path) => {
                self.terms.term.recent_images.insert(
                    0,
                    super::images::TerminalImageChip {
                        path: path.clone(),
                        label: label.to_owned(),
                    },
                );
                self.terms
                    .term
                    .recent_images
                    .truncate(super::images::MAX_RECENT_IMAGES);
                // A remote shell cannot read this computer's path: copy the file there first.
                if let Some(remote) = self.terminal_remote() {
                    self.upload_to_remote_terminal(remote, path);
                    return true;
                }
                let typed = format!("{} ", quote_path(&path.to_string_lossy()));
                self.terminal_send(typed.as_bytes());
                self.status = StatusMessage::success(crate::i18n::tr(
                    "state.msg.pasted_image_path_typed_in_the_terminal",
                ));
                true
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.image_paste_failed_reason",
                    &[(
                        "reason",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                false
            }
        }
    }

    /// Erase the screen and the scrollback; a shell at its prompt redraws it.
    pub fn terminal_clear(&mut self) {
        self.sync_terminal_pane();
        let Some(session) = self
            .terms
            .term
            .session
            .as_mut()
            .filter(|session| !session.exited)
        else {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.terminal_is_not_running"));
            return;
        };
        session.clear();
        self.terms.term.hover = None;
        self.terms.term.dirty = true;
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.terminal_cleared"));
        self.refresh_terminal_search(true);
    }

    /// Switch off the input modes a crashed program left on, keeping the shell and its text.
    pub fn terminal_reset_modes(&mut self) {
        let Some(session) = self
            .terms
            .term
            .session
            .as_mut()
            .filter(|session| !session.exited)
        else {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.terminal_is_not_running"));
            return;
        };
        session.reset_input_modes();
        self.terms.term.pointer.drag = None;
        self.terms.term.hover = None;
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.terminal_input_modes_reset"));
    }

    /// `/terminal rename <title>`: name the terminal tab. An empty title restores "Terminal".
    pub fn terminal_set_title(&mut self, title: &str) {
        let title: String = title
            .chars()
            .filter(|ch| !ch.is_control())
            .collect::<String>()
            .trim()
            .chars()
            .take(MAX_TITLE_CHARS)
            .collect();
        if title.is_empty() {
            self.terms.term.title = None;
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.terminal_title_cleared"));
        } else {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.terminal_renamed_to_title",
                &[(
                    "title",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&title)),
                )],
            ));
            self.terms.term.title = Some(title);
        }
        self.mark_dirty();
    }

    /// The terminal tab's label: the name the user set, else "Terminal".
    pub fn terminal_tab_label(&self) -> String {
        self.terms
            .term
            .title
            .clone()
            .unwrap_or_else(|| crate::i18n::tr("tab.terminal"))
    }

    /// A file dropped on the window while the terminal has the keyboard types its path (quoted)
    /// at the prompt instead of attaching it to the composer. True when it was typed.
    pub(crate) fn terminal_drop_path(&mut self, path: &Path) -> bool {
        if !self.terminal_input_active() || self.terminal_exited() {
            return false;
        }
        if let Some(remote) = self.terminal_remote() {
            self.upload_to_remote_terminal(remote, path.to_path_buf());
            return true;
        }
        let typed = format!("{} ", quote_path(&path.to_string_lossy()));
        self.terminal_send(typed.as_bytes());
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.dropped_path_typed_in_the_terminal",
        ));
        true
    }

    /// The `/terminal` words that act on a running terminal. False for anything else.
    pub(crate) fn terminal_subcommand(&mut self, rest: &str) -> bool {
        let (word, argument) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        match word {
            "clear" if argument.is_empty() => self.terminal_clear(),
            "reset" if argument.is_empty() => self.terminal_reset_modes(),
            "rename" => self.terminal_set_title(argument),
            "new" if argument.is_empty() => {
                self.terminal_new_tab();
            }
            "next" if argument.is_empty() => self.terminal_cycle_tab(1),
            "prev" | "previous" if argument.is_empty() => self.terminal_cycle_tab(-1),
            "history" if argument.is_empty() => self.terminal_history_open(),
            "broadcast" => match argument.trim() {
                "" | "toggle" => self.terminal_toggle_broadcast(),
                "on" => {
                    if !self.terms.term.broadcast {
                        self.terminal_toggle_broadcast();
                    }
                }
                "off" => {
                    if self.terms.term.broadcast {
                        self.terminal_toggle_broadcast();
                    }
                }
                _ => return false,
            },
            "tab" => match argument.trim() {
                "new" => {
                    self.terminal_new_tab();
                }
                "next" => self.terminal_cycle_tab(1),
                "prev" | "previous" => self.terminal_cycle_tab(-1),
                "close" => self.terminal_close_active_tab(),
                _ => return false,
            },
            "cwd" if argument.is_empty() => {
                self.status = match self.terminal_cwd_label() {
                    Some(cwd) => StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.terminal_directory_cwd",
                        &[(
                            "cwd",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&cwd)),
                        )],
                    )),
                    None => StatusMessage::info(crate::i18n::tr(
                        "state.msg.terminal_directory_not_known_yet",
                    )),
                };
            }
            _ => return false,
        }
        true
    }

    /// Run `program` with `args` and `env` in a terminal tab (a CLI the app launches for the
    /// user): the tab is shown, a running shell or program keeps its tab and a new one opens,
    /// and `title` names the tab until the next restart. The program's exit shows like a
    /// shell's ([`Self::terminal_exit_info`]).
    pub fn open_terminal_program(
        &mut self,
        program: &str,
        args: &[String],
        env: &[(String, String)],
        title: &str,
    ) -> Result<(), String> {
        let cwd = self.ws.cwd.clone();
        self.open_terminal_program_in(&cwd, program, args, env, title)
    }

    /// Like [`Self::open_terminal_program`], launched in `cwd` (for resuming a session that
    /// recorded its own working directory).
    pub fn open_terminal_program_in(
        &mut self,
        cwd: &Path,
        program: &str,
        args: &[String],
        env: &[(String, String)],
        title: &str,
    ) -> Result<(), String> {
        self.sync_terminal_pane();
        let (rows, cols) = self.terminal_grid_size();
        let run = self.fleet.agent_launch.hibernate.pending_run.take();
        // Only an exited shell or the sleeping agent being woken gives up its tab.
        let sleeper = self
            .terms
            .term
            .agent
            .as_ref()
            .filter(|agent| agent.sleeping.is_some())
            .map(|agent| agent.id);
        let new_tab = self
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|session| !session.exited)
            || sleeper.is_some_and(|id| run != Some(id));
        let pane_key = match run {
            Some(run) => self.agent_run_key(run),
            None if new_tab => format!("pane:{}", self.terms.term.group),
            None => self.terminal_pane_key(),
        };
        // The worktree's port block and project variables first: the caller's own win.
        let mut env: Vec<(String, String)> =
            lumen_workspace::worktree_env::env_for(&self.host.data_dir, cwd)
                .into_iter()
                .chain(env.iter().cloned())
                .collect();
        for key in [
            "LUMEN_AGENT_HOOK_PORT",
            "LUMEN_AGENT_HOOK_TOKEN",
            "LUMEN_AGENT_HOOK_ENV",
            "LUMEN_AGENT_HOOK_VERSION",
            "LUMEN_AGENT_HOOK_TRANSPORT",
            "LUMEN_AGENT_HOOK_ENDPOINT",
            "LUMEN_PANE_KEY",
        ] {
            env.retain(|(existing, _)| existing != key);
        }
        env.extend(self.fleet.agent_status.hook_env(&pane_key));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let env: Vec<(&str, &str)> = env
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let config = self.app.settings_ui.prefs().terminal_config();
        let launch = lumen_terminal::daemon::Program {
            cwd,
            program,
            args: &args,
            env: &env,
            rows,
            cols,
        };
        let mut session = match self.spawn_program_session(&launch, !new_tab, config) {
            Ok(session) => session,
            Err(err) => {
                self.terms.terminal_error = Some(crate::error_text::localize(&err));
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.terminal_failed_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                return Err(err);
            }
        };
        session.set_remote(is_remote_program(program));
        let (predict, style) = self.terminal_prediction();
        session.set_prediction(predict, style);
        let background = self.fleet.agent_launch.background;
        if !background {
            self.exit_edit_mode();
            self.show_tab(TabKind::Terminal);
            self.palette.picker = PickerKind::None;
            self.chats.searching = false;
        }
        if new_tab {
            self.stash_into_new_tab();
        }
        if let Some(mut old) = self.terms.term.session.replace(session) {
            old.kill();
        }
        self.terms.term.forget_restored();
        self.terms.term.remote = None;
        self.terms.term.run_of = None;
        self.terms.terminal_error = None;
        self.terms.term.grid = (rows, cols);
        self.terms.term.dirty = true;
        self.terms.term.hover = None;
        self.terms.term.pointer = Default::default();
        self.terms.term.title = (!title.trim().is_empty()).then(|| title.trim().to_owned());
        // A program that is not an agent run replaces whatever agent the tab held.
        match run {
            Some(_) => self.fleet.agent_launch.hibernate.spawned_run = run,
            None if self
                .terms
                .term
                .agent
                .as_ref()
                .is_some_and(|a| a.sleeping.is_some()) => {}
            None => self.terms.term.agent = None,
        }
        self.fleet.agent_status.note_pane_workspace(&pane_key, cwd);
        if !background {
            self.set_focus(FocusArea::Terminal);
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.terminal_program",
            &[(
                "program",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&program)),
            )],
        ));
        self.mark_dirty();
        Ok(())
    }

    /// How the program in the terminal ended, once it has.
    pub fn terminal_exit_info(&self) -> Option<&lumen_terminal::terminal::ExitInfo> {
        self.terms
            .term
            .session
            .as_ref()
            .and_then(TerminalSession::exit_info)
    }
}

/// Whether `program` opens a session on another machine (`ssh`, `mosh`), by file name.
fn is_remote_program(program: &str) -> bool {
    let name = Path::new(program)
        .file_stem()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(name.as_str(), "ssh" | "mosh" | "mosh-client")
}

#[cfg(test)]
mod remote_program_tests {
    use super::is_remote_program;

    #[test]
    fn ssh_and_mosh_are_remote() {
        assert!(is_remote_program("ssh"));
        assert!(is_remote_program("/usr/bin/ssh"));
        assert!(is_remote_program("ssh.exe"));
        assert!(is_remote_program("mosh"));
        assert!(!is_remote_program("zsh"));
        assert!(!is_remote_program("sshfs-helper"));
    }
}
