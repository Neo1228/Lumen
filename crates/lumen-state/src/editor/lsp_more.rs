//! More of what a language server offers: find references, implementations and type
//! definitions, the document outline, workspace symbol search, the code action menu and
//! signature help. The answers open the menu of `lsp_menu.rs` or the signature popup.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_editor::lsp::actions::{CodeAction, parse_code_actions};
use lumen_editor::lsp::inlay::parse_inlay_hints;
use lumen_editor::lsp::results::{Target, parse_targets};
use lumen_editor::lsp::semantic::{SemanticClass as WireClass, parse_semantic_tokens};
use lumen_editor::lsp::signature::parse_signature_help;
use lumen_editor::lsp::symbols::{
    Symbol, parse_document_symbols, parse_workspace_symbols, symbol_kind_name,
};
use lumen_editor::lsp::{Kind, ServerCaps, position_to_offset};
use serde_json::{Value, json};

use super::intel::same_file;
use super::lsp_menu::{LspMenu, MenuItem, MenuKind, MenuTarget, SignaturePopup};
use crate::State;
use crate::status::StatusMessage;

/// References shown at most.
const MAX_REFERENCES: usize = 300;
/// Files read for the text of references.
const PREVIEW_FILES: usize = 40;
/// Largest file read for the text of references.
const PREVIEW_BYTES: u64 = 1024 * 1024;
/// Typing settles for this long before inlay hints and semantic tokens are asked for again.
const DECOR_DEBOUNCE: Duration = Duration::from_millis(120);
/// A server that answered "content modified" to decor is asked again after this.
const DECOR_RETRY: Duration = Duration::from_millis(800);
/// Empty decor answers (a server still indexing) are asked for again at most this many times.
const MAX_EMPTY_RETRIES: u8 = 12;

/// One inlay hint anchored after `col` characters of `line`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlayHintSpan {
    pub line: usize,
    pub col: usize,
    pub label: String,
    pub padding_left: bool,
    pub padding_right: bool,
}

/// Existing syntax-highlighter colour roles a semantic token maps to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SemanticClass {
    Keyword,
    String,
    Number,
    Comment,
    Function,
    Type,
    Operator,
    Variable,
}

impl From<WireClass> for SemanticClass {
    fn from(class: WireClass) -> Self {
        match class {
            WireClass::Keyword => Self::Keyword,
            WireClass::String => Self::String,
            WireClass::Number => Self::Number,
            WireClass::Comment => Self::Comment,
            WireClass::Function => Self::Function,
            WireClass::Type => Self::Type,
            WireClass::Operator => Self::Operator,
            WireClass::Variable => Self::Variable,
        }
    }
}

/// One semantic token on a line, in character columns (`to` exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticSpan {
    pub line: usize,
    pub from: usize,
    pub to: usize,
    pub class: SemanticClass,
}

/// Cached inlay hints, semantic tokens and the debounce timer of the open buffer.
#[derive(Default)]
pub(crate) struct DecorState {
    pub(crate) hints: Vec<InlayHintSpan>,
    pub(crate) semantic: Vec<SemanticSpan>,
    pub(crate) due: Option<Instant>,
    /// The file the cached decor belongs to.
    pub(crate) path: Option<PathBuf>,
    /// Empty-answer retries since the buffer last changed.
    pub(crate) retries: u8,
}

impl State {
    /// Send `kind` at the caret; the status line says what is being looked up.
    fn lsp_ask_at_caret(
        &mut self,
        kind: Kind,
        what: &str,
        supported: impl Fn(&ServerCaps) -> bool,
    ) {
        let Some(path) = self.lsp_require(what, supported) else {
            return;
        };
        let (offset, token) = (
            self.code.editor.as_ref().map_or(0, |e| e.cursor),
            self.rev_token(),
        );
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(kind, &path, offset, Value::Null, token);
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.looking_up_what",
            &[(
                "what",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&what)),
            )],
        ));
    }

    pub(crate) fn lsp_references(&mut self) {
        self.lsp_ask_at_caret(Kind::References, "references", |c| c.references);
    }

    pub(crate) fn lsp_implementation(&mut self) {
        self.lsp_ask_at_caret(Kind::Implementation, "implementations", |c| {
            c.implementation
        });
    }

    pub(crate) fn lsp_type_definition(&mut self) {
        self.lsp_ask_at_caret(Kind::TypeDefinition, "type definition", |c| {
            c.type_definition
        });
    }

    pub(crate) fn lsp_outline(&mut self) {
        let Some(path) = self.lsp_require("the outline", |c| c.document_symbols) else {
            return;
        };
        let token = self.rev_token();
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(Kind::DocumentSymbol, &path, 0, Value::Null, token);
        }
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.reading_the_outline"));
    }

    /// Open the workspace symbol search (with `query` typed already).
    pub(crate) fn lsp_workspace_symbols(&mut self, query: &str) {
        if self
            .lsp_require(&crate::i18n::tr("korean.msg.symbol_search"), |c| {
                c.workspace_symbols
            })
            .is_none()
        {
            return;
        }
        let caret = self.caret_line_col();
        let mut menu = LspMenu::new(
            MenuKind::Symbols,
            crate::i18n::tr("korean.msg.symbols_in_the_workspace"),
            Vec::new(),
            caret,
        );
        menu.query = query.to_owned();
        menu.note = Some(crate::i18n::tr("korean.msg.type_to_search"));
        self.lsp_open_menu(menu);
        if !query.is_empty() {
            self.lsp_request_workspace_symbols(query);
        }
    }

    pub(crate) fn lsp_request_workspace_symbols(&mut self, query: &str) {
        let Some(path) = self.editor_abs_path() else {
            return;
        };
        if query.trim().is_empty() {
            if let Some(menu) = self.code.tools.lsp_x.menu.as_mut() {
                menu.set_items(Vec::new());
                menu.note = Some(crate::i18n::tr("korean.msg.type_to_search"));
            }
            if let Some(session) = self.code.tools.lsp.as_mut() {
                session.cancel_kind(Kind::WorkspaceSymbol);
            }
            return;
        }
        let token = self.rev_token();
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(Kind::WorkspaceSymbol, &path, 0, json!(query), token);
        }
        if let Some(menu) = self.code.tools.lsp_x.menu.as_mut() {
            menu.note = Some("Searching…".into());
        }
    }

    // ---- code actions --------------------------------------------------------------------------

    pub(crate) fn lsp_code_actions(&mut self) {
        let Some(path) = self.lsp_require(&crate::i18n::tr("korean.msg.code_actions"), |c| {
            c.code_actions.is_some()
        }) else {
            return;
        };
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let (start, end) = match editor.anchor {
            Some(anchor) => (anchor.min(editor.cursor), anchor.max(editor.cursor)),
            None => (editor.cursor, editor.cursor),
        };
        let diagnostics = self.diagnostics_overlapping(start, end);
        let token = self.rev_token();
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(
                Kind::CodeAction,
                &path,
                start,
                json!({"end": end, "diagnostics": diagnostics}),
                token,
            );
        }
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.looking_for_code_actions"));
    }

    /// The open file's diagnostics that touch `start..end`, in the wire form a server expects.
    fn diagnostics_overlapping(&self, start: usize, end: usize) -> Vec<Value> {
        let Some(editor) = self.code.editor.as_ref() else {
            return Vec::new();
        };
        let encoding = self.code.tools.lsp_encoding;
        self.editor_diagnostics()
            .filter(|diag| {
                let from = position_to_offset(&editor.text, diag.line, diag.character, encoding);
                let to =
                    position_to_offset(&editor.text, diag.end_line, diag.end_character, encoding);
                from <= end && start <= to.max(from)
            })
            .map(|diag| {
                let mut wire = json!({
                    "range": {
                        "start": {"line": diag.line, "character": diag.character},
                        "end": {"line": diag.end_line, "character": diag.end_character}
                    },
                    "severity": diag.severity,
                    "message": diag.message,
                });
                if !diag.source.is_empty() {
                    wire["source"] = json!(diag.source);
                }
                if !diag.code.is_empty() {
                    wire["code"] = json!(diag.code);
                }
                wire
            })
            .collect()
    }

    fn show_code_actions(&mut self, actions: Vec<CodeAction>) {
        if actions.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.no_code_actions_here"));
            return;
        }
        let items = actions
            .iter()
            .enumerate()
            .map(|(index, action)| MenuItem {
                label: action.title.clone(),
                detail: action.disabled.clone().unwrap_or_default(),
                tag: action_tag(&action.kind),
                indent: 0,
                target: MenuTarget::Action(index),
            })
            .collect();
        let caret = self.caret_line_col();
        let mut menu = LspMenu::new(
            MenuKind::Actions,
            crate::i18n::tr("korean.msg.code_actions_2"),
            items,
            caret,
        );
        menu.actions = actions;
        self.lsp_open_menu(menu);
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.code_actions_enter_runs_esc_closes",
        ));
    }

    /// Run the code action behind row `index` of the open menu.
    pub(crate) fn lsp_run_action(&mut self, index: usize) {
        let Some(action) = self
            .code
            .tools
            .lsp_x
            .menu
            .as_ref()
            .and_then(|menu| menu.actions.get(index))
            .cloned()
        else {
            return;
        };
        if let Some(reason) = &action.disabled {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.arg0_is_not_available_reason",
                &[
                    (
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(action.title))),
                    ),
                    (
                        "reason",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&reason)),
                    ),
                ],
            ));
            return;
        }
        if action.needs_resolve()
            && self
                .lsp_caps()
                .is_some_and(|c| c.code_actions == Some(true))
        {
            let (Some(path), token) = (self.editor_abs_path(), self.rev_token()) else {
                return;
            };
            if let Some(session) = self.code.tools.lsp.as_mut() {
                session.request(Kind::CodeActionResolve, &path, 0, action.raw.clone(), token);
            }
            self.code.tools.lsp_x.resolving = Some(index);
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.arg0",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(action.title))),
                )],
            ));
            return;
        }
        self.close_lsp_menu();
        self.run_resolved_action(&action);
    }

    fn run_resolved_action(&mut self, action: &CodeAction) {
        match (&action.edit, &action.command) {
            (Some(edit), command) => {
                self.lsp_apply_edit(edit, &action.title, None, command.clone());
            }
            (None, Some(command)) => {
                self.lsp_execute_command(command);
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.arg0",
                    &[(
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(action.title))),
                    )],
                ));
            }
            (None, None) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.arg0_has_nothing_to_run",
                    &[(
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(action.title))),
                    )],
                ));
            }
        }
    }

    // ---- signature help ------------------------------------------------------------------------

    /// After typing `ch` (or a deletion): open, refresh or close the signature popup.
    pub(crate) fn lsp_signature_after_typing(&mut self, ch: Option<char>) {
        let Some(caps) = self.lsp_caps().and_then(|c| c.signature_help.clone()) else {
            return;
        };
        let open = self.code.tools.lsp_x.signature.is_some();
        let trigger = ch.filter(|c| caps.triggers.contains(c));
        let retrigger = open
            && (ch.is_none()
                || ch.is_some_and(|c| caps.retriggers.contains(&c) || caps.triggers.contains(&c)));
        if trigger.is_none() && !retrigger {
            return;
        }
        let Some(path) = self.editor_abs_path() else {
            return;
        };
        let (offset, token) = (
            self.code.editor.as_ref().map_or(0, |e| e.cursor),
            self.rev_token(),
        );
        let context = match trigger {
            Some(ch) => {
                json!({"triggerKind": 2, "triggerCharacter": ch.to_string(), "isRetrigger": open})
            }
            None => json!({"triggerKind": 3, "isRetrigger": open}),
        };
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(Kind::SignatureHelp, &path, offset, context, token);
        }
    }

    /// `/lsp signature`: ask for the signature at the caret now.
    pub(crate) fn lsp_signature_command(&mut self) {
        let Some(path) = self.lsp_require(&crate::i18n::tr("korean.msg.signature_help"), |c| {
            c.signature_help.is_some()
        }) else {
            return;
        };
        let (offset, token) = (
            self.code.editor.as_ref().map_or(0, |e| e.cursor),
            self.rev_token(),
        );
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(
                Kind::SignatureHelp,
                &path,
                offset,
                json!({"triggerKind": 1, "isRetrigger": false}),
                token,
            );
        }
    }

    // ---- answers -------------------------------------------------------------------------------

    /// Handle the answers of the kinds this file owns.
    pub(super) fn lsp_response_more(
        &mut self,
        kind: Kind,
        token: u64,
        result: Result<Value, String>,
    ) {
        let current = token == self.rev_token();
        match (kind, result) {
            (Kind::References, Ok(value)) if current => {
                let targets = parse_targets(&value);
                self.show_locations(MenuKind::References, "References", &targets);
            }
            (Kind::Implementation, Ok(value)) if current => {
                let targets = parse_targets(&value);
                self.jump_or_list(
                    MenuKind::Implementations,
                    "Implementations",
                    &targets,
                    "implementation",
                );
            }
            (Kind::TypeDefinition, Ok(value)) if current => {
                let targets = parse_targets(&value);
                self.jump_or_list(
                    MenuKind::TypeDefinitions,
                    &crate::i18n::tr("korean.msg.type_definitions"),
                    &targets,
                    &crate::i18n::tr("korean.msg.type_definition"),
                );
            }
            (Kind::References | Kind::Implementation | Kind::TypeDefinition, Ok(_)) => {
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.lookup_discarded_the_buffer_changed_meanwhile",
                ));
            }
            (Kind::DocumentSymbol, Ok(value)) if current => {
                self.show_outline(&parse_document_symbols(&value));
            }
            (Kind::WorkspaceSymbol, Ok(value)) => {
                self.show_symbol_matches(&parse_workspace_symbols(&value))
            }
            (Kind::CodeAction, Ok(value)) if current => {
                self.show_code_actions(parse_code_actions(&value));
            }
            (Kind::CodeActionResolve, Ok(value)) => {
                if self.code.tools.lsp_x.resolving.take().is_none() {
                    return;
                }
                let resolved = parse_code_actions(&json!([value]));
                let Some(action) = resolved.into_iter().next() else {
                    self.status = StatusMessage::error(crate::i18n::tr(
                        "state.msg.the_server_could_not_resolve_the_code_action",
                    ));
                    return;
                };
                if self.code.tools.lsp_x.menu.is_some() && current {
                    self.close_lsp_menu();
                    self.run_resolved_action(&action);
                } else {
                    self.status = StatusMessage::info(crate::i18n::tr(
                        "state.msg.code_action_discarded_the_buffer_changed_meanwhile",
                    ));
                }
            }
            (Kind::SignatureHelp, Ok(value)) if current => {
                let popup = parse_signature_help(&value)
                    .map(|help| SignaturePopup::from_help(&help, self.caret_line_col()));
                if popup.is_some() || self.code.tools.lsp_x.signature.is_some() {
                    self.code.tools.lsp_x.signature = popup;
                }
            }
            (Kind::ExecuteCommand, Ok(_)) => {
                self.status = StatusMessage::info(crate::i18n::tr("state.msg.command_done"));
            }
            (Kind::ExecuteCommand, Err(err)) if !lumen_editor::lsp::is_transient_error(&err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.the_command_failed_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
            // Dropped by the server (document moved on): a later keystroke asks again.
            (Kind::SignatureHelp | Kind::WorkspaceSymbol, Err(err))
                if lumen_editor::lsp::is_transient_error(&err) => {}
            (
                Kind::References
                | Kind::Implementation
                | Kind::TypeDefinition
                | Kind::DocumentSymbol
                | Kind::WorkspaceSymbol
                | Kind::CodeAction
                | Kind::CodeActionResolve
                | Kind::SignatureHelp
                | Kind::ExecuteCommand,
                Err(err),
            ) => {
                self.status = if lumen_editor::lsp::is_transient_error(&err) {
                    StatusMessage::info(crate::i18n::tr(
                        "state.msg.language_server_is_busy_try_again",
                    ))
                } else {
                    StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.language_server_error_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ))
                };
            }
            (Kind::DocumentSymbol | Kind::CodeAction | Kind::SignatureHelp, Ok(_)) => {}
            _ => {}
        }
    }

    fn show_outline(&mut self, symbols: &[Symbol]) {
        if symbols.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.no_symbols_in_this_file"));
            return;
        }
        let Some(path) = self.editor_abs_path() else {
            return;
        };
        let items = symbols
            .iter()
            .map(|symbol| MenuItem {
                label: symbol.name.clone(),
                detail: if symbol.detail.is_empty() {
                    format!("line {}", symbol.line + 1)
                } else {
                    format!("{} · line {}", symbol.detail, symbol.line + 1)
                },
                tag: symbol_kind_name(symbol.kind).to_owned(),
                indent: symbol.depth.min(6),
                target: MenuTarget::Location {
                    path: path.clone(),
                    line: symbol.line,
                    character: symbol.character,
                },
            })
            .collect();
        let caret = self.caret_line_col();
        let menu = LspMenu::new(
            MenuKind::Outline,
            format!("Outline · {}", symbols.len()),
            items,
            caret,
        );
        self.lsp_open_menu(menu);
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.outline_type_to_filter_enter_jumps",
        ));
    }

    fn show_symbol_matches(&mut self, symbols: &[Symbol]) {
        let items: Vec<MenuItem> = symbols
            .iter()
            .filter_map(|symbol| {
                let path = symbol.path.clone()?;
                let relative = self
                    .workspace_relative(&path)
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                Some(MenuItem {
                    label: symbol.name.clone(),
                    detail: if symbol.container.is_empty() {
                        format!("{relative}:{}", symbol.line + 1)
                    } else {
                        format!("{} · {relative}:{}", symbol.container, symbol.line + 1)
                    },
                    tag: symbol_kind_name(symbol.kind).to_owned(),
                    indent: 0,
                    target: MenuTarget::Location {
                        path,
                        line: symbol.line,
                        character: symbol.character,
                    },
                })
            })
            .collect();
        let Some(menu) = self
            .code
            .tools
            .lsp_x
            .menu
            .as_mut()
            .filter(|m| m.kind == MenuKind::Symbols)
        else {
            return;
        };
        menu.note = items
            .is_empty()
            .then(|| crate::i18n::tr("korean.msg.no_matching_symbols"));
        menu.set_items(items);
    }

    /// One place: go there. Several: list them.
    pub(crate) fn jump_or_list(
        &mut self,
        kind: MenuKind,
        title: &str,
        targets: &[Target],
        what: &str,
    ) {
        match targets {
            [] => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.no_what_found",
                    &[(
                        "what",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&what)),
                    )],
                ))
            }
            [only] => self.open_location(&only.path, only.line, only.character, Some(what)),
            _ => self.show_locations(kind, title, targets),
        }
    }

    /// Open the list of `targets`, each row with the text of its line.
    pub(crate) fn show_locations(&mut self, kind: MenuKind, title: &str, targets: &[Target]) {
        if targets.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.no_arg0_found",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(title.to_lowercase()))),
                )],
            ));
            return;
        }
        let here = self.editor_abs_path();
        let mut sorted: Vec<&Target> = targets.iter().take(MAX_REFERENCES).collect();
        sorted.sort_by_key(|t| {
            (
                here.as_ref().is_none_or(|h| !same_file(h, &t.path)),
                t.path.clone(),
                t.line,
                t.character,
            )
        });
        let mut files: HashMap<PathBuf, Option<Vec<String>>> = HashMap::new();
        let mut read = 0usize;
        let mut items = Vec::with_capacity(sorted.len());
        for target in sorted {
            let lines = files.entry(target.path.clone()).or_insert_with(|| {
                if here.as_ref().is_some_and(|h| same_file(h, &target.path)) {
                    return self
                        .code
                        .editor
                        .as_ref()
                        .map(|e| e.text.lines().map(str::to_owned).collect());
                }
                if read >= PREVIEW_FILES {
                    return None;
                }
                read += 1;
                read_lines(&target.path)
            });
            let preview = lines
                .as_ref()
                .and_then(|l| l.get(target.line as usize))
                .map(|l| l.trim().to_owned())
                .unwrap_or_default();
            let relative = self
                .workspace_relative(&target.path)
                .unwrap_or_else(|| target.path.to_string_lossy().into_owned());
            items.push(MenuItem {
                label: if preview.is_empty() {
                    relative.clone()
                } else {
                    preview
                },
                detail: format!("{relative}:{}", target.line + 1),
                tag: String::new(),
                indent: 0,
                target: MenuTarget::Location {
                    path: target.path.clone(),
                    line: target.line,
                    character: target.character,
                },
            });
        }
        let total = targets.len();
        let shown = items.len();
        let caret = self.caret_line_col();
        let heading = if shown < total {
            format!("{title} · {shown} of {total}")
        } else {
            format!("{title} · {total}")
        };
        self.lsp_open_menu(LspMenu::new(kind, heading, items, caret));
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.title_enter_opens_esc_closes",
            &[(
                "title",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&title)),
            )],
        ));
    }
}

impl State {
    /// Cached inlay hints of one line (sorted by column).
    /// The IME composition to draw at the caret: its line, column (in characters) and text.
    /// `None` outside edit mode or when nothing is being composed.
    #[must_use]
    pub fn editor_preedit(&self) -> Option<(usize, usize, &str)> {
        if !self.code.edit_mode || self.code.tools.preedit.is_empty() {
            return None;
        }
        let (line, col) = self.caret_line_col();
        Some((line, col, self.code.tools.preedit.as_str()))
    }

    pub fn editor_inlay_hints(&self, line: usize) -> &[InlayHintSpan] {
        let hints = &self.code.tools.lsp_x.decor.hints;
        let start = hints.partition_point(|h| h.line < line);
        let end = start + hints[start..].partition_point(|h| h.line == line);
        &hints[start..end]
    }

    /// Cached semantic tokens of one line (sorted by start column).
    pub fn editor_semantic_tokens(&self, line: usize) -> &[SemanticSpan] {
        let spans = &self.code.tools.lsp_x.decor.semantic;
        let start = spans.partition_point(|s| s.line < line);
        let end = start + spans[start..].partition_point(|s| s.line == line);
        &spans[start..end]
    }

    /// Drop cached decor (file closed, server stopped or restarted).
    pub(crate) fn lsp_clear_decor(&mut self) {
        let decor = &mut self.code.tools.lsp_x.decor;
        decor.hints.clear();
        decor.semantic.clear();
        decor.due = None;
        decor.path = None;
        decor.retries = 0;
    }

    /// The buffer or file changed: ask for decor once typing settles (or now).
    pub(crate) fn lsp_schedule_decor(&mut self, immediate: bool) {
        if self.code.tools.lsp.is_none() {
            return;
        }
        let now = self.store.clock.now();
        let due = if immediate { now } else { now + DECOR_DEBOUNCE };
        let decor = &mut self.code.tools.lsp_x.decor;
        decor.retries = 0;
        decor.due = Some(if immediate {
            match decor.due {
                Some(old) if old <= due => old,
                _ => due,
            }
        } else {
            due
        });
    }

    fn lsp_retry_decor(&mut self) {
        let due = self.store.clock.now() + DECOR_RETRY;
        let decor = &mut self.code.tools.lsp_x.decor;
        decor.due = Some(match decor.due {
            Some(old) if old <= due => old,
            _ => due,
        });
    }

    /// Whether a decor request is scheduled and still waiting for its debounce.
    pub(crate) fn lsp_decor_pending(&self) -> bool {
        self.code.tools.lsp_x.decor.due.is_some()
    }

    /// Send the inlay-hint and semantic-token requests once their timer is due. Returns whether
    /// anything visible changed.
    pub(crate) fn poll_lsp_decor(&mut self) -> bool {
        let Some(due) = self.code.tools.lsp_x.decor.due else {
            return false;
        };
        if self.store.clock.now() < due {
            return false;
        }
        let Some((want_hints, want_semantic)) = self
            .lsp_caps()
            .map(|caps| (caps.inlay_hints, caps.semantic_tokens))
        else {
            return false;
        };
        self.code.tools.lsp_x.decor.due = None;
        if !want_hints && !want_semantic {
            let decor = &mut self.code.tools.lsp_x.decor;
            if !decor.hints.is_empty() || !decor.semantic.is_empty() {
                decor.hints.clear();
                decor.semantic.clear();
                return true;
            }
            return false;
        }
        let Some(path) = self.editor_abs_path() else {
            return false;
        };
        let token = self.rev_token();
        let changed_path = self
            .code
            .tools
            .lsp_x
            .decor
            .path
            .as_ref()
            .is_some_and(|cached| cached != &path);
        if changed_path {
            self.code.tools.lsp_x.decor.hints.clear();
            self.code.tools.lsp_x.decor.semantic.clear();
        }
        self.code.tools.lsp_x.decor.path = Some(path.clone());
        if let Some(session) = self.code.tools.lsp.as_mut() {
            if want_hints {
                session.request(Kind::InlayHint, &path, 0, Value::Null, token);
            }
            if want_semantic {
                session.request(Kind::SemanticTokens, &path, 0, Value::Null, token);
            }
        }
        false
    }

    /// Store an inlay-hint answer when it still describes the open buffer. Returns whether it
    /// had any hints.
    pub(super) fn finish_inlay_hints(&mut self, path: &Path, result: &Value) -> bool {
        let Some(abs) = self.editor_abs_path() else {
            return false;
        };
        if !(abs == path || same_file(&abs, path)) {
            return false;
        }
        let Some(editor) = self.code.editor.as_ref() else {
            return false;
        };
        let hints = parse_inlay_hints(result, &editor.text, self.code.tools.lsp_encoding);
        let nonempty = !hints.is_empty();
        self.code.tools.lsp_x.decor.hints = hints
            .into_iter()
            .map(|hint| InlayHintSpan {
                line: hint.line,
                col: hint.col,
                label: hint.label,
                padding_left: hint.padding_left,
                padding_right: hint.padding_right,
            })
            .collect();
        self.code.tools.lsp_x.decor.path = Some(path.to_path_buf());
        nonempty
    }

    /// Store a semantic-token answer when it still describes the open buffer. Returns whether
    /// it had any tokens.
    pub(super) fn finish_semantic_tokens(&mut self, path: &Path, result: &Value) -> bool {
        let Some(abs) = self.editor_abs_path() else {
            return false;
        };
        if !(abs == path || same_file(&abs, path)) {
            return false;
        }
        let types = self
            .code
            .tools
            .lsp_caps
            .as_ref()
            .map(|caps| caps.semantic_token_types.clone())
            .unwrap_or_default();
        let Some(editor) = self.code.editor.as_ref() else {
            return false;
        };
        let spans =
            parse_semantic_tokens(result, &editor.text, self.code.tools.lsp_encoding, &types);
        let nonempty = !spans.is_empty();
        self.code.tools.lsp_x.decor.semantic = spans
            .into_iter()
            .map(|span| SemanticSpan {
                line: span.line,
                from: span.from,
                to: span.to,
                class: span.class.into(),
            })
            .collect();
        self.code.tools.lsp_x.decor.path = Some(path.to_path_buf());
        nonempty
    }

    /// Retry decor shortly after a transient "the server is loading" answer.
    pub(super) fn retry_decor_after_transient(&mut self) {
        self.lsp_retry_decor();
    }

    /// A server that is still indexing often answers with an empty list first: ask again a few
    /// times until it has hints/tokens (bounded so a file without any does not poll forever).
    pub(super) fn retry_decor_after_empty(&mut self) {
        if self.code.tools.lsp_x.decor.retries >= MAX_EMPTY_RETRIES {
            return;
        }
        self.code.tools.lsp_x.decor.retries += 1;
        self.lsp_retry_decor();
    }
}

fn read_lines(path: &Path) -> Option<Vec<String>> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > PREVIEW_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let decoded = lumen_editor::editor::decode(&bytes).ok()?;
    Some(decoded.text.lines().map(str::to_owned).collect())
}

/// The short tag of a code action kind in the menu.
fn action_tag(kind: &str) -> String {
    match kind.split('.').next().unwrap_or_default() {
        "quickfix" => "fix",
        "refactor" => "refactor",
        "source" => "source",
        _ => "",
    }
    .to_owned()
}
