//! Quick commands: saved terminal snippets. A menu under the terminal header (or the palette)
//! types one into the active terminal; a dialog adds and removes them. They live in
//! `<data dir>/quick-commands.json`.

use std::path::{Path, PathBuf};

use lumen_core::textfield::TextField;
use lumen_input::KeyInput;
use serde::{Deserialize, Serialize};

use super::create::FieldView;
use super::dialog::{NavOverlay, edit_field, field};
use crate::State;
use crate::status::StatusMessage;

const FILE: &str = "quick-commands.json";
const MAX_BYTES: u64 = 256 * 1024;
/// Most saved commands.
pub const MAX_QUICK_COMMANDS: usize = 40;

/// Where a quick command is offered: everywhere or only in the workspace that saved it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuickScope {
    #[default]
    Global,
    Workspace,
}

impl QuickScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Global => "Global",
            Self::Workspace => "Workspace",
        }
    }

    fn toggled(self) -> Self {
        match self {
            Self::Global => Self::Workspace,
            Self::Workspace => Self::Global,
        }
    }
}

/// What a quick command does: type a shell command or start an agent with a prompt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QuickAction {
    #[default]
    Command,
    AgentPrompt,
}

impl QuickAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Command => "Terminal command",
            Self::AgentPrompt => "Agent prompt",
        }
    }

    fn toggled(self) -> Self {
        match self {
            Self::Command => Self::AgentPrompt,
            Self::AgentPrompt => Self::Command,
        }
    }
}

/// A saved terminal snippet or agent prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickCommand {
    pub label: String,
    pub command: String,
    /// Press Enter after typing it.
    #[serde(default = "enter_by_default")]
    pub enter: bool,
    /// Offered in every workspace or only in the one that saved it.
    #[serde(default)]
    pub scope: QuickScope,
    /// Shell command or agent prompt.
    #[serde(default)]
    pub action: QuickAction,
    /// Agent id for an agent-prompt command (empty uses the default agent).
    #[serde(default)]
    pub agent: String,
    /// Run in a fresh terminal tab instead of the active shell.
    #[serde(default)]
    pub new_tab: bool,
    /// Canonical workspace path that owns a workspace-scoped command.
    #[serde(default)]
    pub workspace: String,
}

impl QuickCommand {
    pub fn is_agent_prompt(&self) -> bool {
        self.action == QuickAction::AgentPrompt
    }

    /// Body shown in menus and lists: the shell command or the agent prompt.
    pub fn body(&self) -> &str {
        &self.command
    }
}

fn enter_by_default() -> bool {
    true
}

/// A control of the manage dialog, in tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickField {
    Label,
    Command,
    Enter,
    List,
}

impl QuickField {
    fn next(self) -> Self {
        match self {
            Self::Label => Self::Command,
            Self::Command => Self::Enter,
            Self::Enter => Self::List,
            Self::List => Self::Label,
        }
    }

    fn prev(self) -> Self {
        match self {
            Self::Label => Self::List,
            Self::Command => Self::Label,
            Self::Enter => Self::Command,
            Self::List => Self::Enter,
        }
    }
}

/// What the manage dialog draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickManageView {
    pub commands: Vec<QuickCommand>,
    pub cursor: usize,
    pub label: FieldView,
    pub command: FieldView,
    pub enter: bool,
    pub focus: QuickField,
    pub error: Option<String>,
    pub scope: QuickScope,
    pub action: QuickAction,
    pub agent: String,
    pub new_tab: bool,
}

#[derive(Debug)]
pub(crate) struct QuickState {
    pub(crate) commands: Vec<QuickCommand>,
    pub(crate) path: PathBuf,
    pub(crate) label: TextField,
    pub(crate) command: TextField,
    pub(crate) enter: bool,
    pub(crate) focus: QuickField,
    pub(crate) scope: QuickScope,
    pub(crate) action: QuickAction,
    pub(crate) agent: String,
    pub(crate) new_tab: bool,
    /// The highlighted row of the menu or the dialog's list.
    cursor: usize,
    error: Option<String>,
}

impl QuickState {
    pub(crate) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let commands = if std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_BYTES) {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<Vec<QuickCommand>>(&text).ok())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        Self {
            commands: commands.into_iter().take(MAX_QUICK_COMMANDS).collect(),
            path,
            label: field(""),
            command: field(""),
            enter: true,
            focus: QuickField::Label,
            scope: QuickScope::Global,
            action: QuickAction::Command,
            agent: String::new(),
            new_tab: false,
            cursor: 0,
            error: None,
        }
    }

    fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&self.commands).map_err(|err| err.to_string())?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        lumen_core::fsutil::write_atomic(&self.path, text).map_err(|err| err.to_string())
    }
}

impl State {
    /// The saved commands, in menu order.
    pub fn quick_commands(&self) -> &[QuickCommand] {
        &self.nav.quick.commands
    }

    /// Canonical path of the workspace the app shows; workspace-scoped commands compare to it.
    fn quick_workspace_key(&self) -> String {
        std::fs::canonicalize(&self.cwd)
            .unwrap_or_else(|_| self.cwd.clone())
            .to_string_lossy()
            .into_owned()
    }

    /// Saved commands offered in the current workspace, with their index in the full list.
    pub fn visible_quick_commands(&self) -> Vec<(usize, &QuickCommand)> {
        let workspace = self.quick_workspace_key();
        self.nav
            .quick
            .commands
            .iter()
            .enumerate()
            .filter(|(_, command)| {
                command.scope == QuickScope::Global
                    || (command.scope == QuickScope::Workspace
                        && (command.workspace.is_empty() || command.workspace == workspace))
            })
            .collect()
    }

    /// The highlighted row of the menu.
    pub fn quick_menu_cursor(&self) -> usize {
        self.nav.quick.cursor
    }

    /// Open the menu that types a saved command (or the manage dialog while none is saved).
    pub fn open_quick_menu(&mut self) {
        if self.nav.quick.commands.is_empty() {
            self.open_quick_manage();
            return;
        }
        self.nav.quick.cursor = 0;
        self.nav.overlay = NavOverlay::QuickMenu;
    }

    pub fn open_quick_manage(&mut self) {
        let quick = &mut self.nav.quick;
        quick.label = field("");
        quick.command = field("");
        quick.enter = true;
        quick.focus = QuickField::Label;
        quick.scope = QuickScope::Global;
        quick.action = QuickAction::Command;
        quick.agent = String::new();
        quick.new_tab = false;
        quick.cursor = 0;
        quick.error = None;
        self.nav.overlay = NavOverlay::QuickManage;
    }

    pub fn quick_manage_view(&self) -> Option<QuickManageView> {
        if self.nav.overlay != NavOverlay::QuickManage {
            return None;
        }
        let quick = &self.nav.quick;
        Some(QuickManageView {
            commands: quick.commands.clone(),
            cursor: quick.cursor.min(quick.commands.len().saturating_sub(1)),
            label: FieldView::of(&quick.label),
            command: FieldView::of(&quick.command),
            enter: quick.enter,
            focus: quick.focus,
            error: quick.error.clone(),
            scope: quick.scope,
            action: quick.action,
            agent: quick.agent.clone(),
            new_tab: quick.new_tab,
        })
    }

    pub fn quick_manage_focus(&mut self, focus: QuickField) {
        self.nav.quick.focus = focus;
    }

    pub fn quick_manage_toggle_enter(&mut self) {
        self.nav.quick.enter = !self.nav.quick.enter;
    }

    /// Switch the next saved command between global and workspace scope.
    pub fn quick_manage_toggle_scope(&mut self) {
        self.nav.quick.scope = self.nav.quick.scope.toggled();
    }

    /// Switch the next saved command between a shell command and an agent prompt.
    pub fn quick_manage_toggle_action(&mut self) {
        self.nav.quick.action = self.nav.quick.action.toggled();
    }

    /// Switch the next saved command between the active terminal and a new tab.
    pub fn quick_manage_toggle_new_tab(&mut self) {
        self.nav.quick.new_tab = !self.nav.quick.new_tab;
    }

    /// Choose the agent for an agent-prompt command; empty means the default (`claude`).
    pub fn quick_manage_set_agent(&mut self, agent: &str) {
        self.nav.quick.agent = if agent.trim().eq_ignore_ascii_case("default") {
            String::new()
        } else {
            agent.trim().to_owned()
        };
    }

    /// Save the form as a new command.
    pub fn add_quick_command(&mut self) {
        let workspace_key = self.quick_workspace_key();
        let quick = &mut self.nav.quick;
        let command = quick.command.text().trim_end().to_owned();
        if command.trim().is_empty() {
            quick.error = Some(
                if quick.action == QuickAction::AgentPrompt {
                    "Prompt is required"
                } else {
                    "Command is required"
                }
                .to_owned(),
            );
            quick.focus = QuickField::Command;
            return;
        }
        if quick.commands.len() >= MAX_QUICK_COMMANDS {
            quick.error = Some(format!("At most {MAX_QUICK_COMMANDS} quick commands"));
            return;
        }
        let label = quick.label.text().trim();
        let label = if label.is_empty() {
            crate::util::shorten(command.lines().next().unwrap_or(&command), 32)
        } else {
            label.to_owned()
        };
        let workspace = if quick.scope == QuickScope::Workspace {
            workspace_key
        } else {
            String::new()
        };
        quick.commands.push(QuickCommand {
            label,
            command,
            enter: quick.enter,
            scope: quick.scope,
            action: quick.action,
            agent: if quick.action == QuickAction::AgentPrompt {
                quick.agent.clone()
            } else {
                String::new()
            },
            new_tab: quick.new_tab,
            workspace,
        });
        quick.label = field("");
        quick.command = field("");
        quick.error = None;
        quick.focus = QuickField::Label;
        quick.cursor = quick.commands.len() - 1;
        self.save_quick_commands();
    }

    pub fn remove_quick_command(&mut self, index: usize) {
        let quick = &mut self.nav.quick;
        if index < quick.commands.len() {
            quick.commands.remove(index);
            quick.cursor = quick.cursor.min(quick.commands.len().saturating_sub(1));
            self.save_quick_commands();
        }
    }

    fn save_quick_commands(&mut self) {
        if let Err(err) = self.nav.quick.save() {
            self.nav.quick.error = Some(format!("Could not save: {err}"));
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_save_quick_commands_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
        }
    }

    /// Run saved command `index`: type it into the active shell or start a new tab, and for an
    /// agent prompt launch the chosen agent with the prompt.
    pub fn run_quick_command(&mut self, index: usize) {
        let Some(saved) = self.nav.quick.commands.get(index).cloned() else {
            return;
        };
        self.close_nav_overlay();
        if !self.terminal_visible_live() {
            self.open_terminal();
        }
        if saved.is_agent_prompt() {
            let agent = if saved.agent.trim().is_empty() {
                "claude"
            } else {
                saved.agent.trim()
            };
            if saved.new_tab {
                self.terminal_new_tab();
            }
            if self.launch_agent_cli_with(agent, None, Some(&saved.command)) {
                self.term.title = Some(saved.label.clone());
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.ran_quick_command_arg0",
                    &[(
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&saved.label)),
                    )],
                ));
            }
            return;
        }
        if saved.new_tab {
            self.terminal_new_tab();
            self.term.title = Some(saved.label.clone());
        } else if self
            .term
            .session
            .as_ref()
            .is_some_and(|session| session.exited)
        {
            self.terminal_restart();
        }
        if self.term.session.is_none() {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.no_terminal_to_type_into"));
            return;
        }
        self.terminal_text(&saved.command);
        if saved.enter {
            self.terminal_send(b"\r");
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.ran_quick_command_arg0",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(saved.label))),
            )],
        ));
    }

    fn quick_menu_key(&mut self, key: &KeyInput) {
        let count = self.visible_quick_commands().len();
        // The last row opens the manage dialog.
        let rows = count + 1;
        match key {
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Up => {
                self.nav.quick.cursor = (self.nav.quick.cursor + rows - 1) % rows;
            }
            KeyInput::Down | KeyInput::Tab => {
                self.nav.quick.cursor = (self.nav.quick.cursor + 1) % rows;
            }
            KeyInput::Home => self.nav.quick.cursor = 0,
            KeyInput::End => self.nav.quick.cursor = rows - 1,
            KeyInput::Enter => {
                let cursor = self.nav.quick.cursor;
                if cursor < count {
                    let index = self
                        .visible_quick_commands()
                        .get(cursor)
                        .map(|(index, _)| *index)
                        .unwrap_or(cursor);
                    self.run_quick_command(index);
                } else {
                    self.open_quick_manage();
                }
            }
            _ => {}
        }
    }

    fn quick_manage_key(&mut self, key: &KeyInput) {
        let quick = &mut self.nav.quick;
        match key {
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Tab => quick.focus = quick.focus.next(),
            KeyInput::BackTab => quick.focus = quick.focus.prev(),
            KeyInput::Enter => self.add_quick_command(),
            _ => match (quick.focus, key) {
                (QuickField::Label, _) => {
                    edit_field(&mut quick.label, key);
                    quick.error = None;
                }
                (QuickField::Command, _) => {
                    edit_field(&mut quick.command, key);
                    quick.error = None;
                }
                (QuickField::Enter, KeyInput::Text(text)) if text == " " => {
                    quick.enter = !quick.enter;
                }
                (QuickField::Enter, KeyInput::Left | KeyInput::Right) => quick.enter = !quick.enter,
                (QuickField::List, KeyInput::Up) => quick.cursor = quick.cursor.saturating_sub(1),
                (QuickField::List, KeyInput::Down) => {
                    quick.cursor = (quick.cursor + 1).min(quick.commands.len().saturating_sub(1));
                }
                (QuickField::List, KeyInput::Delete | KeyInput::Backspace) => {
                    let index = quick.cursor;
                    self.remove_quick_command(index);
                }
                _ => {}
            },
        }
    }

    /// Keys while the quick menu or dialog is open.
    pub(super) fn quick_key(&mut self, key: &KeyInput) {
        if self.nav.overlay == NavOverlay::QuickMenu {
            self.quick_menu_key(key);
        } else {
            self.quick_manage_key(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_commands_default_to_pressing_enter() {
        let parsed: Result<Vec<QuickCommand>, _> =
            serde_json::from_str(r#"[{"label":"t","command":"ls"}]"#);
        assert_eq!(
            parsed.ok(),
            Some(vec![QuickCommand {
                label: "t".to_owned(),
                command: "ls".to_owned(),
                enter: true,
                ..QuickCommand::default()
            }])
        );
    }

    #[test]
    fn oversized_files_and_extra_rows_are_bounded() {
        let dir = std::env::temp_dir().join(format!(
            "lumen-quick-{}-{}",
            std::process::id(),
            lumen_core::timeutil::now_secs()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(FILE);
        let _ = std::fs::write(&path, "x".repeat((MAX_BYTES + 10) as usize));
        assert!(QuickState::load(&dir).commands.is_empty());
        let rows: Vec<QuickCommand> = (0..(MAX_QUICK_COMMANDS + 12))
            .map(|n| QuickCommand {
                label: format!("c{n}"),
                command: format!("echo {n}"),
                enter: false,
                ..QuickCommand::default()
            })
            .collect();
        let _ = std::fs::write(&path, serde_json::to_string(&rows).unwrap_or_default());
        let loaded = QuickState::load(&dir);
        assert_eq!(loaded.commands.len(), MAX_QUICK_COMMANDS);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    fn state(name: &str) -> (PathBuf, State) {
        let root =
            std::env::temp_dir().join(format!("lumen-quick-scope-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let first = root.join("first");
        let second = root.join("second");
        std::fs::create_dir_all(&first).ok();
        std::fs::create_dir_all(&second).ok();
        let mut state = State::new_with_data_dir(root.join("data"));
        state.set_terminal_shell("/bin/sh");
        state.handle_resize(1400.0, 900.0);
        state.set_workspace(&first);
        (root, state)
    }

    #[test]
    fn scopes_filter_by_workspace_and_survive_reload() {
        let (root, mut state) = state("filter");
        state.open_quick_manage();
        state.handle_key(KeyInput::Tab);
        state.handle_key(KeyInput::Text("echo GLOBAL".into()));
        state.handle_key(KeyInput::Enter);
        state.handle_key(KeyInput::Text("Here".into()));
        state.quick_manage_toggle_scope();
        state.quick_manage_focus(QuickField::Command);
        state.handle_key(KeyInput::Text("echo HERE".into()));
        state.handle_key(KeyInput::Enter);
        assert_eq!(state.quick_commands().len(), 2);
        assert_eq!(state.quick_commands()[0].scope, QuickScope::Global);
        assert_eq!(state.quick_commands()[1].scope, QuickScope::Workspace);
        assert!(state.quick_commands()[1].workspace.ends_with("first"));
        let visible: Vec<&str> = state
            .visible_quick_commands()
            .into_iter()
            .map(|(_, command)| command.label.as_str())
            .collect();
        assert_eq!(visible, ["echo GLOBAL", "Here"]);
        state.set_workspace(&root.join("second"));
        let visible: Vec<&str> = state
            .visible_quick_commands()
            .into_iter()
            .map(|(_, command)| command.label.as_str())
            .collect();
        assert_eq!(visible, ["echo GLOBAL"]);
        let reloaded = State::new_with_data_dir(root.join("data"));
        assert_eq!(reloaded.quick_commands().len(), 2);
        assert_eq!(reloaded.quick_commands()[1].scope, QuickScope::Workspace);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn agent_prompt_and_new_tab_flags_are_stored() {
        let (root, mut state) = state("agent");
        state.open_quick_manage();
        state.quick_manage_toggle_action();
        state.quick_manage_toggle_new_tab();
        state.quick_manage_set_agent("codex");
        state.handle_key(KeyInput::Text("Review".into()));
        state.handle_key(KeyInput::Tab);
        state.handle_key(KeyInput::Text("Review the diff".into()));
        state.handle_key(KeyInput::Enter);
        let saved = &state.quick_commands()[0];
        assert_eq!(saved.action, QuickAction::AgentPrompt);
        assert!(saved.new_tab);
        assert_eq!(saved.agent, "codex");
        assert_eq!(saved.command, "Review the diff");
        let json =
            std::fs::read_to_string(root.join("data/quick-commands.json")).unwrap_or_default();
        assert!(json.contains("\"agent-prompt\""), "{json}");
        assert!(json.contains("\"new_tab\": true"), "{json}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
