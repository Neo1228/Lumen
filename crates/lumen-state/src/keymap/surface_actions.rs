//! Keymap actions outside the chat: workspace delete, the sidebar toggles, markdown and agent tabs,
//! browser address/element tools, editor context and change navigation, file explorer operations,
//! terminal panes and bot items.

use lumen_core::dock::PRIMARY_GROUP;

use crate::State;
use crate::status::StatusMessage;
use crate::terminal::TerminalAction;
use crate::types::FocusArea;
use crate::workspaces::ViewFilter;

impl State {
    /// Run a surface action by its keymap id. `false` when the id is not one of them.
    pub(crate) fn run_surface_action(&mut self, id: &str) -> bool {
        match id {
            "workspace.delete" => {
                let path = self.ws.cwd.to_string_lossy().into_owned();
                self.open_confirm_delete_workspace(&path);
            }
            "sidebar.checks.toggle" => self.toggle_checks_panel(),
            "sidebar.sleepingWorkspaces.toggle" => {
                let next = if self.workspace_list_view().view == ViewFilter::Sleeping {
                    ViewFilter::Active
                } else {
                    ViewFilter::Sleeping
                };
                self.layout.sidebar_open = true;
                self.set_workspace_view(next);
            }
            "sidebar.childWorkspaces.toggle" => {
                self.layout.sidebar_open = true;
                self.toggle_child_workspaces();
            }
            "sidebar.focusWorktreeList" => self.focus_workspace_list(),
            "app.forceReload" => self.force_reload(),
            "sourceControl.sendReviewNotes" => self.notes_send(),
            "page.search" => self.find_in_view(),
            "tab.newAgent" => self.new_default_agent_tab(),
            "tab.newMarkdown" => {
                self.new_note();
            }
            "tab.openMarkdown" => self.show_notes(),
            "tab.newBrowserSplitRight" => {
                self.browser_show_panel();
                let browser = lumen_core::tabs::TabKind::Browser;
                if self.layout.bench.group_of(&browser) == Some(PRIMARY_GROUP) {
                    self.open_tab_in_split(browser, lumen_core::dock::SplitAxis::Horizontal);
                }
            }
            "browser.focusAddressBar" => {
                self.preview.browser_ui.page_focused = false;
                self.request_focus_key("browser.address");
            }
            "browser.grabElement" => self.browser_start_pick(crate::browser::PickMode::Grab),
            "browser.annotateElement" => {
                self.browser_start_pick(crate::browser::PickMode::Annotate)
            }
            "editor.copyContext" => self.editor_copy_context(),
            "editor.nextChange" => self.diff_go_to_change(true),
            "editor.previousChange" => self.diff_go_to_change(false),
            "editor.addReviewNote" => {
                self.note_open_selected();
            }
            "editor.toggleChangesView" => self.toggle_changes_view(),
            "editor.navigateBack" => self.editor_navigate(false),
            "editor.navigateForward" => self.editor_navigate(true),
            "editor.goToSymbolInWorkspace" => self.lsp_workspace_symbols(""),
            "fileExplorer.undo" => self.undo_file_op(),
            "fileExplorer.redo" => self.redo_file_op(),
            "fileExplorer.delete" => {
                let paths = self.menu_selection_or_cursor();
                self.delete_file_paths(&paths);
            }
            "fileExplorer.toggleDotfiles" => self.toggle_file_dotfiles(),
            "terminal.closePane" => self.close_terminal_pane(),
            "terminal.focusNextPane" => self.focus_pane_step(1),
            "terminal.focusPreviousPane" => self.focus_pane_step(-1),
            "terminal.search" => self.run_terminal_action(TerminalAction::Find),
            "terminal.setTitle" => self.run_terminal_action(TerminalAction::SetTitle),
            "terminal.copySelection" => self.run_terminal_action(TerminalAction::Copy),
            "terminal.paste" => self.run_terminal_action(TerminalAction::Paste),
            "terminal.selectAll" => self.run_terminal_action(TerminalAction::SelectAll),
            "botItem.back" => self.bots_back_to_items(),
            "botItem.previous" => self.bots_step_item(-1),
            "botItem.next" => self.bots_step_item(1),
            _ => return false,
        }
        true
    }

    /// The accessibility key currently holding keyboard focus (for focus-within styles).
    #[must_use]
    pub fn keyboard_focused_key(&self) -> Option<&str> {
        self.composer.fields.kb_focus.as_deref()
    }

    /// Ask the window to focus the element with this key on the next frame.
    pub fn request_focus_key(&mut self, key: &str) {
        self.layout.pending_focus_key = Some(key.to_owned());
    }

    /// A path that differs between data folders, for what the view keeps per folder.
    #[must_use]
    pub fn data_folder_mark(&self) -> &std::path::Path {
        &self.store.path
    }

    /// The focus request a shortcut left, once.
    pub fn take_focus_key(&mut self) -> Option<String> {
        self.layout.pending_focus_key.take()
    }

    /// Show or hide the checks panel; reopening uses the last selector, else the branch here.
    fn toggle_checks_panel(&mut self) {
        if self.forge.checks.open {
            self.close_forge_checks();
            return;
        }
        self.show_checks_tab();
    }

    /// Show the checks panel for the last selector, else the branch here.
    pub fn show_checks_tab(&mut self) {
        let mut selector = self.forge.checks.selector.clone();
        if selector.trim().is_empty() {
            let path = self.ws.cwd.to_string_lossy().into_owned();
            selector = self.jump_workspace_facts(&path).branch;
        }
        self.open_forge_checks(&selector);
    }

    /// Open the sidebar and move keyboard focus onto the active workspace row.
    fn focus_workspace_list(&mut self) {
        self.layout.sidebar_open = true;
        let view = self.workspace_list_view();
        let mut index = 0usize;
        let mut target = 0usize;
        for group in &view.groups {
            for row in &group.rows {
                if row.active {
                    target = index;
                }
                index += 1;
            }
        }
        self.request_focus_key(&format!("ws.open.{target}"));
    }

    /// Read the workspace again: file tree and source control.
    fn force_reload(&mut self) {
        self.refresh_files();
        self.scm_refresh_now();
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.workspace_reloaded"));
    }

    /// Start the default agent in a tab of its own, or show the agent catalog when none is installed.
    fn new_default_agent_tab(&mut self) {
        match self.default_agent_id().map(str::to_owned) {
            Some(id) => {
                self.launch_agent_cli(&id);
            }
            None => self.open_agent_catalog(),
        }
    }

    /// Copy `path:line` with the selected text (or the caret line) of the open file.
    fn editor_copy_context(&mut self) {
        let Some(path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        else {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.no_open_file"));
            return;
        };
        let text = match self.code.editor.as_ref() {
            Some(editor) => {
                let (from, to) = match editor.anchor {
                    Some(anchor) if anchor != editor.cursor => {
                        (anchor.min(editor.cursor), anchor.max(editor.cursor))
                    }
                    _ => (editor.cursor, editor.cursor),
                };
                let (first, _) = (
                    lumen_core::textfield::boundary::line_of(&editor.text, from),
                    0,
                );
                let (last, _) = (
                    lumen_core::textfield::boundary::line_of(&editor.text, to),
                    0,
                );
                let selected = editor
                    .text
                    .get(from..to)
                    .filter(|piece| !piece.is_empty())
                    .map(str::to_owned);
                let place = if last > first {
                    format!("{path}:{}-{}", first + 1, last + 1)
                } else {
                    format!("{path}:{}", first + 1)
                };
                match selected {
                    Some(piece) => format!("{place}\n{piece}"),
                    None => place,
                }
            }
            None => match self
                .preview
                .viewer
                .as_ref()
                .and_then(|viewer| viewer.selected_line)
            {
                Some(line) => format!("{path}:{}", line + 1),
                None => path,
            },
        };
        self.copy_text(&text, &lumen_i18n::tr("state.msg.editor_context"));
    }

    /// Switch between the diff of the open file and the file itself.
    fn toggle_changes_view(&mut self) {
        if self.scm.diff.is_some() && self.diff_has_focus() {
            self.close_diff();
        } else {
            self.handle_command("/diff");
        }
    }

    /// Close the focused pane: a split pane closes with its tabs, the main strip closes its tab.
    fn close_terminal_pane(&mut self) {
        let group = self.focused_dock_group();
        if group == PRIMARY_GROUP {
            self.run_keymap_action_id("tab.close");
        } else {
            self.close_dock_group(group);
        }
    }

    /// Move focus to the next or previous split pane, wrapping around.
    fn focus_pane_step(&mut self, delta: i32) {
        let groups = self.dock().leaf_groups();
        if groups.len() < 2 {
            return;
        }
        let current = self.focused_dock_group();
        let at = groups
            .iter()
            .position(|group| *group == current)
            .unwrap_or(0);
        let len = i32::try_from(groups.len()).unwrap_or(1);
        let next = (i32::try_from(at).unwrap_or(0) + delta).rem_euclid(len);
        let Some(group) = usize::try_from(next)
            .ok()
            .and_then(|i| groups.get(i))
            .copied()
        else {
            return;
        };
        self.focus_pane(group);
        if self.group_has_terminal(group) {
            self.set_focus(FocusArea::Terminal);
        }
    }
}
