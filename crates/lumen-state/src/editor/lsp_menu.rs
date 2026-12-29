//! The list a language-server answer opens under the caret: references, several definitions,
//! implementations, the document outline, workspace symbol search and the code action menu.

use std::path::PathBuf;

use lumen_editor::lsp::Kind;
use lumen_editor::lsp::actions::CodeAction;
use lumen_editor::lsp::signature::SignatureHelp;
use lumen_input::KeyInput;

use super::intel::line_col_of;
use super::lsp_edit::ApplyJob;
use super::lsp_servers::ParkedServer;
use crate::State;

/// Rows the menu shows at once.
pub const MENU_ROWS: usize = 10;

/// What the menu lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuKind {
    Definitions,
    TypeDefinitions,
    Implementations,
    References,
    Outline,
    Symbols,
    Actions,
}

impl MenuKind {
    /// Typing narrows the list (outline and the location lists) or searches (workspace symbols).
    fn takes_text(self) -> bool {
        !matches!(self, Self::Actions)
    }
}

/// What accepting a row does.
#[derive(Clone, Debug)]
pub(crate) enum MenuTarget {
    Location {
        path: PathBuf,
        line: u32,
        character: u32,
    },
    /// Index into [`LspMenu::actions`].
    Action(usize),
}

#[derive(Clone, Debug)]
pub(crate) struct MenuItem {
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) tag: String,
    pub(crate) indent: usize,
    pub(crate) target: MenuTarget,
}

/// The open list.
#[derive(Clone, Debug)]
pub(crate) struct LspMenu {
    pub(crate) kind: MenuKind,
    pub(crate) title: String,
    pub(crate) items: Vec<MenuItem>,
    /// Indices into `items` that match the typed text.
    visible: Vec<usize>,
    selected: usize,
    pub(crate) query: String,
    /// The code actions behind [`MenuTarget::Action`] rows.
    pub(crate) actions: Vec<CodeAction>,
    /// Why the list is empty (shown instead of rows): searching, nothing found.
    pub(crate) note: Option<String>,
    line: usize,
    col: usize,
}

impl LspMenu {
    pub(crate) fn new(
        kind: MenuKind,
        title: String,
        items: Vec<MenuItem>,
        caret: (usize, usize),
    ) -> Self {
        let mut menu = Self {
            kind,
            title,
            items,
            visible: Vec::new(),
            selected: 0,
            query: String::new(),
            actions: Vec::new(),
            note: None,
            line: caret.0,
            col: caret.1,
        };
        menu.refilter();
        menu
    }

    /// Replace the rows (a newer search answer) and keep the typed text.
    pub(crate) fn set_items(&mut self, items: Vec<MenuItem>) {
        self.items = items;
        self.selected = 0;
        self.refilter();
    }

    fn refilter(&mut self) {
        let typed = self.query.to_lowercase();
        // Workspace symbols are filtered by the server: every row it sent stays.
        let local = self.kind != MenuKind::Symbols && !typed.is_empty();
        self.visible = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                !local || {
                    let label = item.label.to_lowercase();
                    label.contains(&typed) || is_subsequence(&typed, &label)
                }
            })
            .map(|(i, _)| i)
            .collect();
        self.selected = self.selected.min(self.visible.len().saturating_sub(1));
    }

    pub(crate) fn selected_item(&self) -> Option<&MenuItem> {
        self.visible.get(self.selected).map(|&i| &self.items[i])
    }
}

/// What the view paints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LspMenuView {
    pub title: String,
    pub rows: Vec<LspMenuRow>,
    /// The typed text, when the menu takes text (shown on its input line).
    pub query: Option<String>,
    pub total: usize,
    /// Shown when there are no rows.
    pub note: Option<String>,
    pub line: usize,
    pub col: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LspMenuRow {
    pub label: String,
    pub detail: String,
    pub tag: String,
    pub indent: usize,
    pub selected: bool,
}

/// The signature popup: the label split around the active parameter, plus documentation.
#[derive(Clone, Debug)]
pub struct SignaturePopup {
    pub before: String,
    pub active: String,
    pub after: String,
    pub index: usize,
    pub count: usize,
    pub documentation: Vec<lumen_editor::lsp::markdown::Block>,
    pub line: usize,
    pub col: usize,
}

impl SignaturePopup {
    pub(crate) fn from_help(help: &SignatureHelp, caret: (usize, usize)) -> Self {
        let (before, active, after) = match &help.active {
            Some(range) => (
                help.label[..range.start].to_owned(),
                help.label[range.clone()].to_owned(),
                help.label[range.end..].to_owned(),
            ),
            None => (help.label.clone(), String::new(), String::new()),
        };
        let mut documentation = help.parameter_documentation.clone();
        if !documentation.is_empty() && !help.documentation.is_empty() {
            documentation.push(lumen_editor::lsp::markdown::Block::Rule);
        }
        documentation.extend(help.documentation.iter().cloned());
        Self {
            before,
            active,
            after,
            index: help.index,
            count: help.count,
            documentation,
            line: caret.0,
            col: caret.1,
        }
    }
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = haystack.chars();
    needle.chars().all(|n| chars.any(|h| h == n))
}

/// Everything the editor keeps about the extra language-server features.
#[derive(Default)]
pub(crate) struct LspExtras {
    pub(crate) menu: Option<LspMenu>,
    pub(crate) signature: Option<SignaturePopup>,
    pub(crate) apply: Option<ApplyJob>,
    /// Servers of other languages, kept running while another language is edited.
    pub(crate) parked: Vec<ParkedServer>,
    /// A code action waiting for the server to resolve its edit.
    pub(crate) resolving: Option<usize>,
    /// Inlay hints and semantic tokens of the open buffer.
    pub(crate) decor: super::lsp_more::DecorState,
    /// Set when a restarted server finishes initialize: the ready status says "restarted".
    pub(crate) restart_pending: bool,
}

impl State {
    pub fn editor_lsp_menu(&self) -> Option<LspMenuView> {
        let menu = self.code.tools.lsp_x.menu.as_ref()?;
        let first = menu
            .selected
            .saturating_sub(MENU_ROWS - 1)
            .min(menu.selected.saturating_sub(MENU_ROWS / 2));
        let rows = menu
            .visible
            .iter()
            .enumerate()
            .skip(first)
            .take(MENU_ROWS)
            .map(|(row, &i)| {
                let item = &menu.items[i];
                LspMenuRow {
                    label: item.label.clone(),
                    detail: item.detail.clone(),
                    tag: item.tag.clone(),
                    indent: item.indent,
                    selected: row == menu.selected,
                }
            })
            .collect();
        Some(LspMenuView {
            title: menu.title.clone(),
            rows,
            query: menu.kind.takes_text().then(|| menu.query.clone()),
            total: menu.visible.len(),
            note: menu.note.clone(),
            line: menu.line,
            col: menu.col,
        })
    }

    pub fn editor_signature(&self) -> Option<&SignaturePopup> {
        self.code.tools.lsp_x.signature.as_ref()
    }

    pub(crate) fn lsp_open_menu(&mut self, menu: LspMenu) {
        self.code.tools.completion = None;
        self.code.tools.hover = None;
        self.code.tools.lsp_x.signature = None;
        self.code.tools.lsp_x.menu = Some(menu);
    }

    pub(crate) fn caret_line_col(&self) -> (usize, usize) {
        self.code
            .editor
            .as_ref()
            .map_or((0, 0), |e| line_col_of(&e.text, e.cursor))
    }

    /// Keys while the menu is open. Returns whether the key was consumed.
    pub(super) fn lsp_menu_key(&mut self, key: &KeyInput) -> bool {
        let Some(menu) = self.code.tools.lsp_x.menu.as_mut() else {
            return false;
        };
        let last = menu.visible.len().saturating_sub(1);
        match key {
            KeyInput::Down => {
                menu.selected = if menu.selected >= last {
                    0
                } else {
                    menu.selected + 1
                };
            }
            KeyInput::Up => {
                menu.selected = if menu.selected == 0 {
                    last
                } else {
                    menu.selected - 1
                };
            }
            KeyInput::PageDown => menu.selected = (menu.selected + MENU_ROWS).min(last),
            KeyInput::PageUp => menu.selected = menu.selected.saturating_sub(MENU_ROWS),
            KeyInput::Tab | KeyInput::Enter => self.lsp_menu_accept(),
            KeyInput::Escape => self.close_lsp_menu(),
            KeyInput::Text(text) if menu.kind.takes_text() => {
                menu.query.push_str(text);
                menu.selected = 0;
                menu.refilter();
                self.lsp_menu_query_changed();
            }
            KeyInput::Backspace if menu.kind.takes_text() => {
                menu.query.pop();
                menu.selected = 0;
                menu.refilter();
                self.lsp_menu_query_changed();
            }
            // Other typing goes nowhere while a list without a text field is open.
            KeyInput::Text(_)
            | KeyInput::Backspace
            | KeyInput::Delete
            | KeyInput::Preedit(_)
            | KeyInput::Left
            | KeyInput::Right => {}
            _ => {
                self.close_lsp_menu();
                return false;
            }
        }
        true
    }

    /// Keys while the signature popup is open: Escape closes it; moving the caret does too.
    pub(super) fn lsp_signature_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape => {
                self.code.tools.lsp_x.signature = None;
                true
            }
            KeyInput::Text(_) | KeyInput::Backspace | KeyInput::Delete | KeyInput::Preedit(_) => {
                false
            }
            _ => {
                self.code.tools.lsp_x.signature = None;
                false
            }
        }
    }

    pub(crate) fn close_lsp_menu(&mut self) {
        self.code.tools.lsp_x.menu = None;
        self.code.tools.lsp_x.resolving = None;
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.cancel_kind(Kind::WorkspaceSymbol);
        }
    }

    fn lsp_menu_accept(&mut self) {
        let Some(menu) = self.code.tools.lsp_x.menu.as_ref() else {
            return;
        };
        let Some(item) = menu.selected_item().cloned() else {
            return;
        };
        match item.target {
            MenuTarget::Location {
                path,
                line,
                character,
            } => {
                self.close_lsp_menu();
                self.open_location(&path, line, character, None);
            }
            MenuTarget::Action(index) => self.lsp_run_action(index),
        }
    }

    /// The typed text of a workspace symbol search changed: ask the server again.
    fn lsp_menu_query_changed(&mut self) {
        let Some(menu) = self.code.tools.lsp_x.menu.as_ref() else {
            return;
        };
        if menu.kind != MenuKind::Symbols {
            return;
        }
        let query = menu.query.clone();
        self.lsp_request_workspace_symbols(&query);
    }
}
