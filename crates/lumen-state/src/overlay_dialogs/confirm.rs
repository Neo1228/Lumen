//! Confirm and rename dialogs.

use super::*;

/// Confirmation dialog variants: session/workspace rename and delete, and discarding edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmKind {
    /// By id: the list can change while the question is up.
    DeleteSession {
        id: String,
    },
    /// Close a pinned tab after asking: key is a tab strip element key (`editor.tab.N`,
    /// `tab.<id>`, `dock.<n>.tab.<kind>`), label the tab title shown in the dialog.
    PinnedTabClose {
        key: String,
        label: String,
    },
    /// Move the skill or command at `path` to the Trash.
    RemoveSkill {
        path: String,
    },
    /// Delete the MCP server `name` from the user's configuration.
    RemoveMcpServer {
        name: String,
    },
    /// Delete the provider profile `id` and its saved keys.
    RemoveAccount {
        id: String,
    },
    /// Forget a CLI sign-in and delete its folder.
    RemoveCliAccount {
        kind: crate::CliKind,
        id: String,
    },
    RenameSession {
        id: String,
    },
    /// Name a tab of a strip (an empty name restores the tab's own).
    RenameTab {
        group: u32,
        kind: lumen_core::tabs::TabKind,
    },
    DeleteWorkspace {
        path: String,
    },
    /// Delete a worktree together with every worktree nested below it.
    DeleteWorkspaceTree {
        path: String,
    },
    RenameWorkspace {
        path: String,
    },
    /// Deleting would destroy git-ignored files that exist nowhere else.
    DeleteWorkspaceIgnored {
        path: String,
        /// Delete the worktrees nested below `path` too.
        tree: bool,
        files: Vec<String>,
    },
    DiscardChanges {
        path: String,
    },
    /// Quit or window close with unsaved editor buffers: save all, discard, or stay.
    QuitUnsaved,
    /// Quit while a shell that would not survive runs a command.
    QuitBusy,
    /// Switching workspace with unsaved editor buffers: save all, discard, or stay.
    SwitchUnsaved {
        path: PathBuf,
    },
    /// Run the command line a plugin sent.
    PluginSlash {
        line: String,
    },
    /// The per-plugin consent dialog for a format-2 plugin.
    PluginConsent {
        id: String,
    },
}

impl ConfirmKind {
    /// Whether the dialog offers "Save all" beside its two buttons.
    pub fn has_save_all(&self) -> bool {
        matches!(self, Self::QuitUnsaved | Self::SwitchUnsaved { .. })
    }
}

/// Which footer/field control holds the confirmation's focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfirmFocus {
    #[default]
    Cancel,
    Confirm,
    /// The second action of a three-way dialog (Save all, when quitting).
    Alt,
    Input,
    /// The notes field of the Edit Details dialog.
    Notes,
    /// The reference search field of the Edit Details dialog.
    Link,
    DontAsk,
    /// The emoji button of the Edit Details name field.
    Emoji,
    /// The remove button of one linked reference in the Edit Details dialog.
    Unlink(usize),
    /// The close button in the corner of the Edit Details dialog.
    Close,
}

/// One open confirmation dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmState {
    pub kind: ConfirmKind,
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub destructive: bool,
    /// Editable text for the rename variants; `None` for delete/discard.
    pub input: Option<String>,
    pub input_cursor: usize,
    pub focus: ConfirmFocus,
    pub error: Option<String>,
    /// One-line warning above the footer (delete workspace).
    pub warning: Option<String>,
    /// "Don't ask again" checkbox state, when shown.
    pub dont_ask: bool,
    pub show_dont_ask: bool,
    /// Notes and accent colour of the Edit Details dialog; `None` for the other dialogs.
    pub details: Option<WorkspaceDetails>,
}

/// Controls of the open dialog in Tab order.
pub(super) fn confirm_focus_order(
    has_input: bool,
    links: Option<&[usize]>,
    has_dont_ask: bool,
) -> Vec<ConfirmFocus> {
    let mut order = Vec::with_capacity(5);
    if has_input {
        order.push(ConfirmFocus::Input);
    }
    if let Some(links) = links {
        order.push(ConfirmFocus::Emoji);
        order.push(ConfirmFocus::Link);
        order.extend(links.iter().copied().map(ConfirmFocus::Unlink));
        order.push(ConfirmFocus::Notes);
    }
    order.push(ConfirmFocus::Cancel);
    order.push(ConfirmFocus::Confirm);
    if links.is_some() {
        order.push(ConfirmFocus::Close);
    }
    if has_dont_ask {
        order.push(ConfirmFocus::DontAsk);
    }
    order
}

/// Tab and Shift+Tab: move to the next or previous control of the open dialog.
pub(super) fn move_confirm_focus(confirm: &mut ConfirmState, forward: bool) {
    // Reviews are listed above issues and tasks.
    let links = confirm.details.as_ref().map(|details| {
        let mut links: Vec<usize> = (0..details.links.len()).collect();
        links.sort_by_key(|&index| !details.links[index].is_review());
        links
    });
    let has_input = confirm.input.is_some();
    let mut order = confirm_focus_order(has_input, links.as_deref(), confirm.show_dont_ask);
    if confirm.kind.has_save_all() {
        order.push(ConfirmFocus::Alt);
    }
    let at = order
        .iter()
        .position(|focus| *focus == confirm.focus)
        .unwrap_or(0);
    let step = if forward { 1 } else { order.len() - 1 };
    confirm.focus = order[(at + step) % order.len()];
}

pub(super) fn fresh_field(text: &str) -> (String, usize) {
    let text = text.chars().take(120).collect::<String>();
    let cursor = text.len();
    (text, cursor)
}

pub(super) fn previous_boundary(text: &str, cursor: usize) -> usize {
    text[..cursor.min(text.len())]
        .char_indices()
        .next_back()
        .map_or(0, |(index, _)| index)
}

pub(super) fn next_boundary(text: &str, cursor: usize) -> usize {
    let cursor = cursor.min(text.len());
    text[cursor..]
        .char_indices()
        .nth(1)
        .map_or(text.len(), |(index, _)| cursor + index)
}

/// Edit a rename input by one key. Returns true when the key was an editing key.
pub(super) fn edit_confirm_input(input: &mut String, cursor: &mut usize, key: &KeyInput) -> bool {
    let len = input.len();
    *cursor = (*cursor).min(len);
    match key {
        KeyInput::Backspace => {
            if *cursor > 0 {
                let start = previous_boundary(input, *cursor);
                input.replace_range(start..*cursor, "");
                *cursor = start;
            }
            true
        }
        KeyInput::Delete => {
            if *cursor < len {
                let end = next_boundary(input, *cursor);
                input.replace_range(*cursor..end, "");
            }
            true
        }
        KeyInput::Left => {
            *cursor = previous_boundary(input, *cursor);
            true
        }
        KeyInput::Right => {
            *cursor = next_boundary(input, *cursor);
            true
        }
        KeyInput::Home => {
            *cursor = 0;
            true
        }
        KeyInput::End => {
            *cursor = len;
            true
        }
        KeyInput::SelectAll => {
            *cursor = len;
            true
        }
        KeyInput::Text(text) if !text.chars().any(char::is_control) => {
            if len < 240 {
                input.insert_str(*cursor, text);
                *cursor += text.len();
            }
            true
        }
        _ => false,
    }
}

impl State {
    // ---- confirmations -------------------------------------------------------------

    /// Ask before deleting a session.
    pub fn open_confirm_delete_session(&mut self, index: usize) {
        let Some(session) = self.chats.sessions.get(index) else {
            return;
        };
        let title = session.title.clone();
        // Delete the last remaining session would reset to a blank one; still confirm, it clears
        // the transcript the user sees.
        let body = tr_args(
            "overlay.confirm.delete_session.body",
            &[("title", Arg::Str(&title))],
        );
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::DeleteSession {
                id: session.id.clone(),
            },
            title: tr("overlay.confirm.delete_session.title"),
            body,
            confirm_label: tr("overlay.action.delete"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask for the new title of a session.
    pub fn open_confirm_rename_session(&mut self, index: usize) {
        let Some(session) = self.chats.sessions.get(index) else {
            return;
        };
        let (input, input_cursor) = fresh_field(&session.title);
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::RenameSession {
                id: session.id.clone(),
            },
            title: tr("overlay.confirm.rename_session.title"),
            body: tr("overlay.confirm.rename_session.body"),
            confirm_label: tr("overlay.action.save"),
            destructive: false,
            input: Some(input),
            input_cursor,
            focus: ConfirmFocus::Input,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask for the name of a tab that is not a session.
    pub fn open_confirm_rename_tab(&mut self, group: u32, kind: &lumen_core::tabs::TabKind) {
        let current = self
            .layout
            .bench
            .group(group)
            .and_then(|model| model.title_of(kind))
            .map(str::to_owned)
            .unwrap_or_else(|| self.tab_label(kind));
        let (input, input_cursor) = fresh_field(&current);
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::RenameTab {
                group,
                kind: kind.clone(),
            },
            title: tr("automation_dash.rename_tab.title"),
            body: tr("automation_dash.rename_tab.body"),
            confirm_label: tr("overlay.action.save"),
            destructive: false,
            input: Some(input),
            input_cursor,
            focus: ConfirmFocus::Input,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask before removing a workspace from the list.
    pub fn open_confirm_delete_workspace(&mut self, path: &str) {
        if self.app.overlay_dialogs.persisted.skip_remove_workspace {
            self.remove_workspace_row(path);
            return;
        }
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let body = tr_args(
            "overlay.confirm.delete_workspace.body",
            &[("name", Arg::Str(&name)), ("path", Arg::Str(path))],
        );
        let title = tr_args(
            "overlay.confirm.delete_workspace.title",
            &[("name", Arg::Str(&name))],
        );
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::DeleteWorkspace {
                path: path.to_owned(),
            },
            title,
            body,
            confirm_label: tr("overlay.action.delete"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: Some(tr("overlay.confirm.delete_workspace.warning")),
            dont_ask: false,
            show_dont_ask: true,
            details: None,
        });
    }

    /// Ask before removing a worktree and every worktree nested below it. This one always asks:
    /// it names how many worktrees go, so the "don't ask again" choice does not cover it.
    pub fn open_confirm_delete_workspace_nested(&mut self, path: &str) {
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let count = self.workspace_descendants(path).len();
        let title = tr_args(
            "sidebar_home.workspaces.delete_tree_title",
            &[("name", Arg::Str(&name))],
        );
        let body = tr_args(
            "sidebar_home.workspaces.delete_tree_body",
            &[("name", Arg::Str(&name)), ("n", Arg::Usize(count))],
        );
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::DeleteWorkspaceTree {
                path: path.to_owned(),
            },
            title,
            body,
            confirm_label: tr("overlay.action.delete"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask before deleting ignored files with their worktree. "Don't ask again" never covers it.
    pub(crate) fn open_confirm_delete_ignored(
        &mut self,
        path: &str,
        tree: bool,
        files: Vec<String>,
    ) {
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        self.set_confirm(ConfirmState {
            title: tr_args("git.ignored.title", &[("name", Arg::Str(&name))]),
            body: tr_args("git.ignored.body", &[("name", Arg::Str(&name))]),
            kind: ConfirmKind::DeleteWorkspaceIgnored {
                path: path.to_owned(),
                tree,
                files,
            },
            confirm_label: tr("git.ignored.confirm"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    pub(crate) fn workspace_removal_skips_confirm(&self) -> bool {
        self.app.overlay_dialogs.persisted.skip_remove_workspace
    }

    pub(crate) fn set_workspace_removal_skips_confirm(&mut self, skip: bool) {
        if self.app.overlay_dialogs.persisted.skip_remove_workspace != skip {
            self.app.overlay_dialogs.persisted.skip_remove_workspace = skip;
            self.app.overlay_dialogs.save();
        }
    }

    /// Ask for the new display name of a workspace.
    pub fn open_confirm_rename_workspace(&mut self, path: &str) {
        let current = self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.path == path || row.path.ends_with(path))
            .map(|row| row.name)
            .filter(|name| !name.is_empty())
            .or_else(|| {
                std::path::Path::new(path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        let (input, input_cursor) = fresh_field(&current);
        let prefs = &self.nav_prefs_for_details();
        let notes = prefs.0.get(path).cloned().unwrap_or_default();
        let details = WorkspaceDetails {
            notes_cursor: notes.len(),
            notes,
            color: prefs.1.get(path).cloned().unwrap_or_default(),
            links: self.workspace_links(path),
            ..WorkspaceDetails::default()
        };
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::RenameWorkspace {
                path: path.to_owned(),
            },
            title: tr("overlay.details.title"),
            body: tr("overlay.details.description"),
            confirm_label: tr("overlay.action.save"),
            destructive: false,
            input: Some(input),
            input_cursor,
            focus: ConfirmFocus::Notes,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: Some(details),
        });
    }

    /// Ask before dropping the editor's unsaved edits.
    pub fn open_confirm_discard_changes(&mut self) {
        let Some(editor) = self.code.editor.as_ref().filter(|editor| editor.dirty) else {
            self.status = StatusMessage::info(tr("overlay.discard.nothing_to_discard"));
            return;
        };
        let path = editor.path.clone();
        let body = tr_args("overlay.confirm.discard.body", &[("path", Arg::Str(&path))]);
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::DiscardChanges { path },
            title: tr("overlay.confirm.discard.title"),
            body,
            confirm_label: tr("overlay.action.discard"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask before closing a pinned tab.
    pub(crate) fn open_confirm_close_pinned_tab(&mut self, key: &str, label: &str) {
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::PinnedTabClose {
                key: key.to_owned(),
                label: label.to_owned(),
            },
            title: tr("overlay.confirm.close_pinned.title"),
            body: tr("overlay.confirm.close_pinned.body"),
            confirm_label: tr("overlay.action.close"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: true,
            details: None,
        });
    }

    pub(crate) fn set_confirm(&mut self, confirm: ConfirmState) {
        self.close_other_modals();
        self.app.overlay_dialogs.confirm = Some(confirm);
    }

    pub fn confirm_state(&self) -> Option<&ConfirmState> {
        self.app.overlay_dialogs.confirm.as_ref()
    }

    pub fn confirm_cancel(&mut self) {
        self.app.overlay_dialogs.confirm = None;
    }

    /// Test hook: the open confirmation reports `error`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_confirm_error(&mut self, error: &str) {
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut() {
            confirm.error = Some(error.to_owned());
        }
    }

    pub(super) fn set_confirm_close_pinned_after_prompt(&mut self, on: bool) {
        self.app.settings_ui.prefs.confirm_close_pinned = on;
        self.save_prefs();
    }

    /// Point the confirmation focus at a control (used by pointer and keyboard).
    pub fn confirm_set_focus(&mut self, focus: ConfirmFocus) {
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut()
            && (focus != ConfirmFocus::Input || confirm.input.is_some())
            && (!matches!(focus, ConfirmFocus::Notes | ConfirmFocus::Link)
                || confirm.details.is_some())
            && (focus != ConfirmFocus::DontAsk || confirm.show_dont_ask)
        {
            confirm.focus = focus;
        }
    }

    /// Flip the "Don't ask again" checkbox of the open confirmation.
    pub fn confirm_toggle_dont_ask(&mut self) {
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut()
            && confirm.show_dont_ask
        {
            confirm.dont_ask = !confirm.dont_ask;
        }
    }

    /// Run the confirmation's action.
    pub fn confirm_accept(&mut self) {
        let Some(confirm) = self.app.overlay_dialogs.confirm.take() else {
            return;
        };
        match confirm.kind {
            ConfirmKind::PinnedTabClose { key, .. } => {
                if confirm.dont_ask {
                    self.set_confirm_close_pinned_after_prompt(false);
                }
                self.close_pinned_tab_key(&key);
            }
            ConfirmKind::DeleteSession { id } => {
                if let Some(index) = self.chats.session_position(&id) {
                    self.delete_session_now(index, false);
                }
            }
            ConfirmKind::RemoveSkill { path } => {
                if let Err(message) = self.skills_remove_path(&path) {
                    self.status = StatusMessage::error(message);
                }
            }
            ConfirmKind::RemoveMcpServer { name } => self.mcp_remove_confirmed(&name),
            ConfirmKind::RemoveAccount { id } => self.accounts_remove_confirmed(&id),
            ConfirmKind::RemoveCliAccount { kind, id } => {
                self.cli_account_forget(kind, &id);
            }
            ConfirmKind::RenameSession { ref id } => {
                let index = self.chats.session_position(id);
                let title = confirm.input.as_deref().unwrap_or("").trim().to_owned();
                if title.is_empty() {
                    self.app.overlay_dialogs.confirm = Some(ConfirmState {
                        error: Some(tr("overlay.confirm.rename_empty")),
                        ..confirm
                    });
                    return;
                }
                if let Some(session) = index.and_then(|index| self.chats.sessions.get_mut(index)) {
                    session.title = title.clone();
                    session.updated = lumen_core::timeutil::now_secs();
                }
                self.status = StatusMessage::success(tr_args(
                    "state.msg.renamed_session_to_arg0",
                    &[("arg0", Arg::Str(&title))],
                ));
                self.save();
            }
            ConfirmKind::RenameTab { group, kind } => {
                let title = confirm.input.as_deref().unwrap_or("").trim().to_owned();
                self.set_tab_title(group, &kind, &title);
            }
            ConfirmKind::DeleteWorkspace { path } => {
                if confirm.dont_ask && !self.app.overlay_dialogs.persisted.skip_remove_workspace {
                    self.app.overlay_dialogs.persisted.skip_remove_workspace = true;
                    self.app.overlay_dialogs.save();
                }
                self.remove_workspace_row(&path);
            }
            ConfirmKind::DeleteWorkspaceTree { path } => self.remove_workspace_tree(&path),
            ConfirmKind::DeleteWorkspaceIgnored { path, tree, files } => {
                if tree {
                    self.remove_workspace_tree_allowing(&path, files);
                } else {
                    self.remove_workspace_row_allowing(&path, files);
                }
            }
            ConfirmKind::RenameWorkspace { path } => {
                let title = confirm.input.as_deref().unwrap_or("").trim().to_owned();
                let (notes, color, links) = confirm
                    .details
                    .as_ref()
                    .map(|details| {
                        (
                            details.notes.clone(),
                            details.color.clone(),
                            details.links.clone(),
                        )
                    })
                    .unwrap_or_default();
                self.set_workspace_details(&path, &title, &notes, &color);
                self.set_workspace_links(&path, links);
            }
            ConfirmKind::DiscardChanges { .. } => self.reload_editor(),
            ConfirmKind::QuitUnsaved | ConfirmKind::QuitBusy => self.quit_discarding(),
            ConfirmKind::SwitchUnsaved { path } => self.switch_discarding(&path),
            ConfirmKind::PluginConsent { id } => self.grant_plugin_consent(&id),
            ConfirmKind::PluginSlash { line } => self.run_confirmed_slash(&line),
        }
    }

    pub(super) fn confirm_key(&mut self, key: &KeyInput) -> bool {
        let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut() else {
            return false;
        };
        match key {
            KeyInput::Escape
                if confirm
                    .details
                    .as_ref()
                    .is_some_and(|details| details.emoji_open) =>
            {
                if let Some(details) = confirm.details.as_mut() {
                    details.emoji_open = false;
                }
                return true;
            }
            KeyInput::Escape
                if confirm.focus == ConfirmFocus::Link
                    && confirm
                        .details
                        .as_ref()
                        .is_some_and(|details| !details.link_query.is_empty()) => {}
            KeyInput::Escape => {
                self.app.overlay_dialogs.confirm = None;
                return true;
            }
            KeyInput::Tab | KeyInput::BackTab => {
                move_confirm_focus(confirm, matches!(key, KeyInput::Tab));
                return true;
            }
            _ => {}
        }
        if confirm.focus == ConfirmFocus::Link {
            if matches!(key, KeyInput::Enter) {
                self.confirm_link_add();
                return true;
            }
            if let Some(details) = confirm.details.as_mut() {
                if matches!(key, KeyInput::Escape) {
                    details.link_query.clear();
                    details.link_cursor = 0;
                } else {
                    edit_confirm_input(&mut details.link_query, &mut details.link_cursor, key);
                }
                details.link_error = None;
            }
            return true;
        }
        if confirm.focus == ConfirmFocus::Notes {
            if matches!(key, KeyInput::Enter) {
                self.confirm_accept();
                return true;
            }
            if let Some(details) = confirm.details.as_mut() {
                edit_confirm_input(&mut details.notes, &mut details.notes_cursor, key);
            }
            return true;
        }
        if confirm.focus == ConfirmFocus::Input {
            if matches!(key, KeyInput::Enter) {
                self.confirm_accept();
                return true;
            }
            if let Some(input) = confirm.input.as_mut() {
                edit_confirm_input(input, &mut confirm.input_cursor, key);
            }
            confirm.error = None;
            return true;
        }
        if confirm.focus == ConfirmFocus::DontAsk {
            if matches!(key, KeyInput::Enter) || matches!(key, KeyInput::Text(text) if text == " ")
            {
                confirm.dont_ask = !confirm.dont_ask;
            } else if matches!(key, KeyInput::Left) {
                confirm.focus = ConfirmFocus::Confirm;
            }
            return true;
        }
        let activate_confirm =
            matches!(key, KeyInput::Enter) || matches!(key, KeyInput::Text(text) if text == " ");
        if activate_confirm {
            match confirm.focus {
                ConfirmFocus::Emoji => {
                    self.confirm_toggle_emoji();
                    return true;
                }
                ConfirmFocus::Unlink(index) => {
                    self.confirm_link_remove(index);
                    self.confirm_set_focus(ConfirmFocus::Link);
                    return true;
                }
                _ => {}
            }
            if confirm.focus == ConfirmFocus::Alt {
                if confirm.kind == ConfirmKind::QuitUnsaved {
                    self.quit_saving_all();
                } else {
                    self.switch_saving_all();
                }
            } else if confirm.focus == ConfirmFocus::Confirm {
                self.confirm_accept();
            } else {
                self.app.overlay_dialogs.confirm = None;
            }
            return true;
        }
        if matches!(key, KeyInput::Left | KeyInput::Right) {
            confirm.focus = if confirm.focus == ConfirmFocus::Confirm {
                ConfirmFocus::Cancel
            } else {
                ConfirmFocus::Confirm
            };
        }
        true
    }
}
