//! Quick-commands menu extras: the search query, the add/edit dialog and delete confirmation.
//!
//! The saved list itself belongs to the workspaces module; this file edits it in place and writes
//! the same JSON file.

use crate::State;
use crate::pane_prefs::{AgentPermission, supports_permission};
use crate::status::StatusMessage;
use crate::workspaces::{MAX_QUICK_COMMANDS, NavOverlay, QuickAction, QuickCommand, QuickScope};

/// Longest command or prompt the editor accepts, in bytes.
const MAX_COMMAND_BYTES: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickEditorField {
    Label,
    Command,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickEditorError {
    CommandRequired,
    TooLong,
    Full,
    Save(String),
}

/// The add/edit form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickEditor {
    /// Index in the full saved list when editing.
    pub index: Option<usize>,
    pub label: String,
    pub command: String,
    /// Press Enter after typing the command.
    pub enter: bool,
    /// Offered only in this workspace.
    pub project_scope: bool,
    pub error: Option<QuickEditorError>,
    /// Saved as an agent preset: the text is the agent's instructions.
    pub agent_prompt: bool,
    /// Agent id (empty is the default agent).
    pub agent: String,
    /// Model (empty keeps the agent's saved model).
    pub model: String,
    /// Permission mode (`None` keeps the agent's saved mode).
    pub permission: Option<AgentPermission>,
}

#[derive(Debug, Default)]
pub(crate) struct QuickExt {
    pub(crate) query: String,
    pub(crate) editor: Option<QuickEditor>,
    /// Saved index waiting for the delete confirmation.
    pub(crate) delete: Option<usize>,
    last_cursor: usize,
}

/// Whether `command` matches the typed `query` (label or command, case-insensitive).
#[must_use]
pub fn quick_matches(query: &str, label: &str, command: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || label.to_lowercase().contains(&query)
        || command.to_lowercase().contains(&query)
}

/// Validate a form into the command it saves.
pub fn build_quick_command(
    editor: &QuickEditor,
    workspace: &str,
    previous: Option<&QuickCommand>,
) -> Result<QuickCommand, QuickEditorError> {
    let command = editor.command.trim_end().to_owned();
    if command.trim().is_empty() {
        return Err(QuickEditorError::CommandRequired);
    }
    if command.len() > MAX_COMMAND_BYTES {
        return Err(QuickEditorError::TooLong);
    }
    let label = editor.label.trim();
    let label = if label.is_empty() {
        crate::util::shorten(command.lines().next().unwrap_or(&command), 32)
    } else {
        label.chars().take(60).collect()
    };
    let mut saved = previous.cloned().unwrap_or_default();
    saved.label = label;
    saved.command = command;
    saved.enter = editor.enter;
    saved.action = if editor.agent_prompt {
        QuickAction::AgentPrompt
    } else {
        QuickAction::Command
    };
    if editor.agent_prompt {
        saved.agent.clone_from(&editor.agent);
        saved.model.clone_from(&editor.model);
        saved.permission = editor.permission;
    } else {
        saved.agent.clear();
        saved.model.clear();
        saved.permission = None;
    }
    if editor.project_scope {
        saved.scope = QuickScope::Workspace;
        saved.workspace = workspace.to_owned();
    } else {
        saved.scope = QuickScope::Global;
        saved.workspace = String::new();
    }
    Ok(saved)
}

impl State {
    /// Text typed into the menu's search field.
    #[must_use]
    pub fn quick_query(&self) -> &str {
        &self.parts.terminal_browser.quick.query
    }

    pub fn quick_set_query(&mut self, text: &str) {
        self.parts.terminal_browser.quick.query = text.chars().take(120).collect();
    }

    #[must_use]
    pub fn quick_editor(&self) -> Option<&QuickEditor> {
        self.parts.terminal_browser.quick.editor.as_ref()
    }

    /// The saved index whose delete is waiting for confirmation.
    #[must_use]
    pub fn quick_delete_pending(&self) -> Option<usize> {
        self.parts.terminal_browser.quick.delete
    }

    pub fn quick_editor_new(&mut self) {
        self.parts.terminal_browser.quick.editor = Some(QuickEditor {
            index: None,
            label: String::new(),
            command: String::new(),
            enter: true,
            project_scope: false,
            error: None,
            agent_prompt: false,
            agent: String::new(),
            model: String::new(),
            permission: None,
        });
        self.layout.pending_focus_key = Some("quick.edit.label".to_owned());
    }

    pub fn quick_editor_edit(&mut self, index: usize) {
        let Some(saved) = self.quick_commands().get(index) else {
            return;
        };
        let editor = QuickEditor {
            index: Some(index),
            label: saved.label.clone(),
            command: saved.command.clone(),
            enter: saved.enter,
            project_scope: saved.scope == QuickScope::Workspace,
            error: None,
            agent_prompt: saved.is_agent_prompt(),
            agent: saved.agent.clone(),
            model: saved.model.clone(),
            permission: saved.permission,
        };
        self.parts.terminal_browser.quick.editor = Some(editor);
        self.layout.pending_focus_key = Some("quick.edit.label".to_owned());
    }

    pub fn quick_editor_close(&mut self) {
        self.parts.terminal_browser.quick.editor = None;
    }

    pub fn quick_editor_set(&mut self, field: QuickEditorField, text: &str) {
        let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() else {
            return;
        };
        editor.error = None;
        match field {
            QuickEditorField::Label => editor.label = text.chars().take(60).collect(),
            QuickEditorField::Command => editor.command = text.replace(['\r', '\n'], " "),
        }
    }

    pub fn quick_editor_toggle_enter(&mut self) {
        if let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() {
            editor.enter = !editor.enter;
        }
    }

    pub fn quick_editor_toggle_agent(&mut self) {
        if let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() {
            editor.agent_prompt = !editor.agent_prompt;
            editor.error = None;
        }
    }

    /// The agent a preset without an explicit one starts.
    #[must_use]
    pub fn quick_preset_agent<'a>(&self, agent: &'a str) -> &'a str {
        if agent.is_empty() { "claude" } else { agent }
    }

    /// Agents a preset can start: the installed, enabled CLIs (`claude` always), as
    /// `(id, name)`.
    #[must_use]
    pub fn quick_agent_options(&self) -> Vec<(String, String)> {
        self.agent_clis()
            .iter()
            .filter(|row| row.status.path().is_some() || row.id == "claude")
            .filter(|row| self.pane_prefs().agent_enabled(row.id))
            .map(|row| (row.id.to_owned(), row.name.to_owned()))
            .collect()
    }

    /// `(agent, model, permission)` of the open preset editor.
    #[must_use]
    pub fn quick_editor_preset(&self) -> Option<(String, String, Option<AgentPermission>)> {
        self.parts
            .terminal_browser
            .quick
            .editor
            .as_ref()
            .map(|editor| {
                (
                    editor.agent.clone(),
                    editor.model.clone(),
                    editor.permission,
                )
            })
    }

    /// Choose the preset's agent; its model and mode start over.
    pub fn quick_editor_set_agent(&mut self, agent: &str) {
        if let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() {
            editor.agent = agent.to_owned();
            editor.model.clear();
            editor.permission = None;
        }
    }

    /// The preset agent's saved model (empty) and its suggested ones.
    #[must_use]
    pub fn quick_editor_model_options(&self) -> Vec<String> {
        let Some(editor) = self.parts.terminal_browser.quick.editor.as_ref() else {
            return Vec::new();
        };
        let mut choices = vec![String::new()];
        if let Some(row) = self.agent_cli(self.quick_preset_agent(&editor.agent)) {
            choices.extend(row.models.iter().map(|model| (*model).to_owned()));
        }
        choices
    }

    pub fn quick_editor_set_model(&mut self, model: &str) {
        if let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() {
            editor.model = model.to_owned();
        }
    }

    /// The saved mode (`None`) and the permission modes the preset's agent has a flag for.
    #[must_use]
    pub fn quick_editor_permission_options(&self) -> Vec<Option<AgentPermission>> {
        let Some(editor) = self.parts.terminal_browser.quick.editor.as_ref() else {
            return Vec::new();
        };
        let agent = self.quick_preset_agent(&editor.agent);
        std::iter::once(None)
            .chain(
                AgentPermission::ALL
                    .into_iter()
                    .filter(|mode| supports_permission(agent, *mode))
                    .map(Some),
            )
            .collect()
    }

    pub fn quick_editor_set_permission(&mut self, mode: Option<AgentPermission>) {
        if let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() {
            editor.permission = mode;
        }
    }

    /// Step the preset to the next installed agent; its model and mode start over.
    pub fn quick_editor_next_agent(&mut self) {
        let choices: Vec<String> = self
            .quick_agent_options()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() else {
            return;
        };
        let current = if editor.agent.is_empty() {
            "claude"
        } else {
            editor.agent.as_str()
        };
        let next = choices
            .iter()
            .position(|id| id == current)
            .map_or(0, |at| (at + 1) % choices.len().max(1));
        if let Some(id) = choices.get(next) {
            editor.agent.clone_from(id);
            editor.model.clear();
            editor.permission = None;
        }
    }

    /// Step through the agent's suggested models, ending at its saved model.
    pub fn quick_editor_next_model(&mut self) {
        let Some(editor) = self.parts.terminal_browser.quick.editor.as_ref() else {
            return;
        };
        let current = editor.model.clone();
        let choices = self.quick_editor_model_options();
        let next = choices
            .iter()
            .position(|model| *model == current)
            .map_or(0, |at| (at + 1) % choices.len());
        if let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() {
            editor.model.clone_from(&choices[next]);
        }
    }

    /// Step through the permission modes the agent has a flag for.
    pub fn quick_editor_next_permission(&mut self) {
        let Some(editor) = self.parts.terminal_browser.quick.editor.as_ref() else {
            return;
        };
        let current = editor.permission;
        let choices = self.quick_editor_permission_options();
        let next = choices
            .iter()
            .position(|mode| *mode == current)
            .map_or(0, |at| (at + 1) % choices.len());
        if let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() {
            editor.permission = choices[next];
        }
    }

    pub fn quick_editor_toggle_scope(&mut self) {
        if let Some(editor) = self.parts.terminal_browser.quick.editor.as_mut() {
            editor.project_scope = !editor.project_scope;
        }
    }

    /// Validate and save the form.
    pub fn quick_editor_submit(&mut self) {
        let Some(editor) = self.parts.terminal_browser.quick.editor.clone() else {
            return;
        };
        let workspace = lumen_common::paths::canonicalize(&self.ws.cwd)
            .unwrap_or_else(|_| self.ws.cwd.clone())
            .to_string_lossy()
            .into_owned();
        let previous = editor
            .index
            .and_then(|index| self.ws.nav.quick.commands.get(index).cloned());
        let result =
            build_quick_command(&editor, &workspace, previous.as_ref()).and_then(|saved| {
                let commands = &mut self.ws.nav.quick.commands;
                match editor.index {
                    Some(index) if index < commands.len() => commands[index] = saved,
                    _ if commands.len() >= MAX_QUICK_COMMANDS => {
                        return Err(QuickEditorError::Full);
                    }
                    _ => commands.push(saved),
                }
                self.write_quick_commands()
                    .map_err(|err| QuickEditorError::Save(lumen_i18n::error_text::localize(&err)))
            });
        match result {
            Ok(()) => self.parts.terminal_browser.quick.editor = None,
            Err(error) => {
                if let Some(open) = self.parts.terminal_browser.quick.editor.as_mut() {
                    open.error = Some(error);
                }
            }
        }
    }

    fn write_quick_commands(&self) -> Result<(), String> {
        let quick = &self.ws.nav.quick;
        let text = serde_json::to_string_pretty(&quick.commands).map_err(|err| err.to_string())?;
        if let Some(parent) = quick.path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        lumen_core::fsutil::write_atomic(&quick.path, text).map_err(|err| err.to_string())
    }

    pub fn quick_delete_ask(&mut self, index: usize) {
        if index < self.quick_commands().len() {
            self.parts.terminal_browser.quick.delete = Some(index);
        }
    }

    pub fn quick_delete_cancel(&mut self) {
        self.parts.terminal_browser.quick.delete = None;
    }

    pub fn quick_delete_confirm(&mut self) {
        if let Some(index) = self.parts.terminal_browser.quick.delete.take() {
            self.remove_quick_command(index);
        }
    }

    /// Copy the command text of saved command `index`.
    pub fn quick_copy(&mut self, index: usize) {
        let Some(text) = self.quick_commands().get(index).map(|c| c.command.clone()) else {
            return;
        };
        self.clipboard_set(&text);
        self.status = StatusMessage::info(lumen_i18n::tr("terminal_browser.ports.copied"));
    }

    /// Run the first saved command that matches the query (Enter in the search field).
    pub fn quick_run_first_match(&mut self) {
        let query = self.parts.terminal_browser.quick.query.clone();
        let first = self
            .visible_quick_commands()
            .into_iter()
            .find(|(_, c)| quick_matches(&query, &c.label, &c.command))
            .map(|(index, _)| index);
        if let Some(index) = first {
            self.run_quick_command(index);
        }
    }

    /// Move the menu cursor to row `target` with the keys that normally drive it.
    fn set_quick_cursor(&mut self, target: usize) {
        use lumen_input::KeyInput;
        self.nav_key(&KeyInput::Home);
        for _ in 0..target {
            self.nav_key(&KeyInput::Down);
        }
    }

    /// Keep the menu cursor on a row the search leaves visible, and drop form state once the menu
    /// closed. Called every tick.
    pub(crate) fn sync_quick_menu(&mut self) {
        if self.ws.nav.overlay != NavOverlay::QuickMenu {
            self.parts.terminal_browser.quick = QuickExt::default();
            return;
        }
        let query = self.parts.terminal_browser.quick.query.clone();
        if query.trim().is_empty() {
            return;
        }
        let rows: Vec<bool> = self
            .visible_quick_commands()
            .iter()
            .map(|(_, c)| quick_matches(&query, &c.label, &c.command))
            .collect();
        let cursor = self.quick_menu_cursor();
        let last = self.parts.terminal_browser.quick.last_cursor;
        // The footer row follows the visible rows and always stays reachable.
        let at = |from: usize, forward: bool| {
            if forward {
                (from..rows.len()).find(|i| rows[*i])
            } else {
                (0..=from.min(rows.len().saturating_sub(1)))
                    .rev()
                    .find(|i| rows[*i])
            }
        };
        if cursor < rows.len() && !rows[cursor] {
            let target = if cursor < last {
                at(cursor, false).or_else(|| at(0, true))
            } else {
                at(cursor, true).or_else(|| at(0, false))
            };
            if let Some(target) = target {
                self.set_quick_cursor(target);
            }
        }
        self.parts.terminal_browser.quick.last_cursor = self.quick_menu_cursor();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(label: &str, command: &str, project: bool) -> QuickEditor {
        QuickEditor {
            index: None,
            label: label.into(),
            command: command.into(),
            enter: true,
            project_scope: project,
            agent_prompt: false,
            agent: String::new(),
            model: String::new(),
            permission: None,
            error: None,
        }
    }

    #[test]
    fn forms_become_commands_or_errors() {
        let ws = "/work/app";
        let saved = build_quick_command(&editor("", "pnpm dev  ", true), ws, None);
        let saved = saved.ok();
        assert_eq!(saved.as_ref().map(|c| c.label.as_str()), Some("pnpm dev"));
        assert_eq!(saved.as_ref().map(|c| c.scope), Some(QuickScope::Workspace));
        assert_eq!(saved.as_ref().map(|c| c.workspace.as_str()), Some(ws));
        let global = build_quick_command(&editor("Dev", "ls", false), ws, saved.as_ref()).ok();
        assert_eq!(global.as_ref().map(|c| c.workspace.as_str()), Some(""));
        assert_eq!(
            build_quick_command(&editor("x", "  ", false), ws, None),
            Err(QuickEditorError::CommandRequired)
        );
        let long = "a".repeat(MAX_COMMAND_BYTES + 1);
        assert_eq!(
            build_quick_command(&editor("x", &long, false), ws, None),
            Err(QuickEditorError::TooLong)
        );
    }

    #[test]
    fn search_matches_label_or_command_ignoring_case() {
        for (query, want) in [
            ("", true),
            ("DEV", true),
            ("pnpm", true),
            ("zzz", false),
            (" ", true),
        ] {
            assert_eq!(
                quick_matches(query, "Start dev server", "pnpm dev"),
                want,
                "{query:?}"
            );
        }
    }
}
