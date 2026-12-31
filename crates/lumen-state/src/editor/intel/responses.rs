//! Language-server answers: readiness tracking, hover/completion/rename results and probes.

use std::path::Path;

use serde_json::Value;

use super::super::lsp_menu::MenuKind;
use lumen_editor::lsp::Kind;
use lumen_editor::lsp::markdown;
use lumen_editor::lsp::position_to_offset;
use lumen_editor::lsp::results::{
    parse_completion, parse_completion_item, parse_hover, parse_targets,
};

use super::super::*;
use super::model::{INDEXING_GIVE_UP, PROBE_TOKEN, Readiness};
use crate::State;
use crate::status::StatusMessage;
use lumen_editor::intel::is_word_char;
use lumen_editor::intel::line_col_of;

impl State {
    // ---- responses -----------------------------------------------------------------------------

    fn show_hover(&mut self, value: &Value) {
        let (line, col) = self
            .code
            .editor
            .as_ref()
            .map_or((0, 0), |e| line_col_of(&e.text, e.cursor));
        match parse_hover(value) {
            Some(text) => {
                let blocks = value
                    .get("contents")
                    .map(markdown::blocks_from_contents)
                    .unwrap_or_default();
                self.code.tools.hover = Some(HoverPopup {
                    text,
                    blocks,
                    line,
                    col,
                });
                self.status = StatusMessage::info(lumen_i18n::tr("inspector.editor.hover"));
            }
            None => {
                self.code.tools.hover = None;
                self.status =
                    StatusMessage::info(lumen_i18n::tr("state.msg.no_hover_information_here"));
            }
        }
    }

    /// The server resolved row `token` of the completion list: documentation, detail and the
    /// auto-import edits that usually arrive only now. The edits count while they lie before the
    /// word being completed (typing more cannot move them); positions are read against the text
    /// the server has now.
    fn finish_completion_resolve(&mut self, token: u64, value: &Value) {
        let Some(resolved) = parse_completion_item(value) else {
            return;
        };
        let enc = self.code.tools.lsp_encoding;
        let (Some(state), Some(editor)) = (
            self.code.tools.completion.as_mut(),
            self.code.editor.as_ref(),
        ) else {
            return;
        };
        let word_start = state.word_start;
        let Some(item) = usize::try_from(token)
            .ok()
            .and_then(|index| state.items.get_mut(index))
            .filter(|item| item.label == resolved.label)
        else {
            return;
        };
        item.resolved = true;
        if resolved.documentation.is_some() {
            item.documentation = resolved.documentation;
        }
        if item.detail.is_empty() {
            item.detail = resolved.detail;
        }
        if item.extra.is_empty() {
            item.extra = resolved
                .extra_edits
                .iter()
                .map(|e| {
                    (
                        position_to_offset(&editor.text, e.start.0, e.start.1, enc)
                            ..position_to_offset(&editor.text, e.end.0, e.end.1, enc),
                        e.new_text.clone(),
                    )
                })
                .filter(|(range, _)| range.end <= word_start)
                .collect();
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one match over LSP response kinds sharing readiness bookkeeping"
    )]
    pub(crate) fn lsp_response(
        &mut self,
        kind: Kind,
        token: u64,
        path: &Path,
        _version: i32,
        result: Result<Value, String>,
    ) {
        let probe = token == PROBE_TOKEN;
        let decor = matches!(kind, Kind::InlayHint | Kind::SemanticTokens);
        let readiness = if decor {
            Readiness::Unknown
        } else {
            self.readiness_of(kind, &result, probe)
        };
        self.note_readiness(readiness);
        if probe {
            return;
        }
        if matches!(kind, Kind::InlayHint | Kind::SemanticTokens) {
            if token == self.rev_token() {
                match &result {
                    Ok(value) => {
                        let nonempty = match kind {
                            Kind::InlayHint => self.finish_inlay_hints(path, value),
                            Kind::SemanticTokens => self.finish_semantic_tokens(path, value),
                            _ => true,
                        };
                        if !nonempty {
                            self.retry_decor_after_empty();
                        }
                    }
                    Err(err) if lumen_editor::lsp::is_transient_error(err) => {
                        self.retry_decor_after_transient();
                    }
                    _ => {}
                }
            } else if let Err(err) = &result
                && lumen_editor::lsp::is_transient_error(err)
            {
                self.retry_decor_after_transient();
            }
            return;
        }
        // A server that is still loading answers `null` or "content modified": say so instead of
        // "No hover information here". Format keeps its own fallback below.
        if readiness == Readiness::Loading && kind != Kind::Format {
            if matches!(
                kind,
                Kind::Hover
                    | Kind::Definition
                    | Kind::Rename
                    | Kind::PrepareRename
                    | Kind::References
                    | Kind::Implementation
                    | Kind::TypeDefinition
            ) {
                self.status =
                    StatusMessage::info(lumen_i18n::tr("state.msg.language_server_indexing"));
            }
            return;
        }
        let current = token == self.rev_token();
        if matches!(
            kind,
            Kind::References
                | Kind::Implementation
                | Kind::TypeDefinition
                | Kind::DocumentSymbol
                | Kind::WorkspaceSymbol
                | Kind::CodeAction
                | Kind::CodeActionResolve
                | Kind::SignatureHelp
                | Kind::ExecuteCommand
        ) {
            self.lsp_response_more(kind, token, result);
            return;
        }
        match (kind, result) {
            (Kind::PrepareRename, result) => self.finish_prepare_rename(current, result),
            (Kind::Hover, Ok(value)) if current => self.show_hover(&value),
            (Kind::Definition, Ok(value)) if current => {
                let targets = parse_targets(&value);
                self.jump_or_list(MenuKind::Definitions, "Definitions", &targets, "definition");
            }
            (Kind::Completion, Ok(value)) if current => {
                let (items, _) = parse_completion(&value);
                if items.is_empty() {
                    self.code.tools.completion = None;
                } else {
                    self.show_completion(items);
                }
            }
            (Kind::CompletionResolve, Ok(value)) => self.finish_completion_resolve(token, &value),
            (Kind::Rename, Ok(value)) => {
                if value.is_null() {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("state.msg.nothing_to_rename_here"));
                } else if current {
                    self.lsp_apply_edit(&value, "Rename", None, None);
                } else {
                    self.status = StatusMessage::info(lumen_i18n::tr(
                        "state.msg.rename_discarded_the_buffer_changed_meanwhile",
                    ));
                }
            }
            (Kind::Format, Ok(value)) => self.finish_lsp_format(token, &value),
            (Kind::Format, Err(err)) => {
                let wait = self.code.tools.lsp_format_wait.take();
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.lsp_format_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
                if let Some(wait) = wait {
                    // The fallback's progress line replaces the status; the card stays.
                    let failed = self.status.to_string();
                    self.push_toast(
                        crate::notify::ToastKind::Error,
                        &failed,
                        &wait.target.display().to_string(),
                        "",
                        None,
                    );
                    self.format_externally_after(&wait.target, wait.save_after);
                }
            }
            // The server dropped the request (document moved on, workspace still loading): not an
            // error. Hover and completion simply ask again on the next move.
            (Kind::Hover | Kind::Completion | Kind::CompletionResolve, Err(err))
                if lumen_editor::lsp::is_transient_error(&err) => {}
            (_, Err(err)) if lumen_editor::lsp::is_transient_error(&err) => {
                self.status = StatusMessage::info(lumen_i18n::tr(
                    "state.msg.language_server_is_busy_try_again",
                ));
            }
            (_, Err(err)) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.language_server_error_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
            }
            _ => {}
        }
    }

    /// Whether the language server is still loading its workspace, as far as its answers tell
    /// (the editor footer shows it).
    pub fn lsp_indexing(&self) -> bool {
        self.code.tools.lsp_load.indexing_since.is_some()
    }

    fn readiness_of(&self, kind: Kind, result: &Result<Value, String>, probe: bool) -> Readiness {
        let value = match result {
            Err(err) if lumen_editor::lsp::is_transient_error(err) => return Readiness::Loading,
            Err(_) => return Readiness::Unknown,
            Ok(value) => value,
        };
        let real = match kind {
            Kind::Definition | Kind::References | Kind::Implementation | Kind::TypeDefinition => {
                !parse_targets(value).is_empty()
            }
            Kind::Completion => !parse_completion(value).0.is_empty(),
            Kind::Hover => parse_hover(value).is_some(),
            _ => !value.is_null(),
        };
        if real {
            return Readiness::Answered;
        }
        let positional = matches!(
            kind,
            Kind::Hover
                | Kind::Definition
                | Kind::Completion
                | Kind::PrepareRename
                | Kind::Rename
                | Kind::References
                | Kind::Implementation
                | Kind::TypeDefinition
        );
        if positional && !self.code.tools.lsp_load.answered && (probe || self.caret_on_word()) {
            Readiness::Loading
        } else {
            Readiness::Unknown
        }
    }

    fn note_readiness(&mut self, readiness: Readiness) {
        let now = self.store.clock.now();
        let load = &mut self.code.tools.lsp_load;
        match readiness {
            Readiness::Answered => {
                load.answered = true;
                if load.indexing_since.take().is_some() {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("state.msg.language_server_ready"));
                }
            }
            Readiness::Loading => {
                load.indexing_since.get_or_insert(now);
            }
            Readiness::Unknown => {}
        }
    }

    /// The caret is on or right after an identifier character.
    fn caret_on_word(&self) -> bool {
        let Some(editor) = self.code.editor.as_ref() else {
            return false;
        };
        let caret = editor.cursor.min(editor.text.len());
        editor.text[caret..]
            .chars()
            .next()
            .is_some_and(is_word_char)
            || editor.text[..caret]
                .chars()
                .next_back()
                .is_some_and(is_word_char)
    }

    /// An offset on an identifier near the caret (else the first one in the buffer): where a
    /// hover can tell whether the server answers.
    fn probe_offset(&self) -> Option<usize> {
        let editor = self.code.editor.as_ref()?;
        let text = &editor.text;
        let caret = editor.cursor.min(text.len());
        let line_start = text[..caret].rfind('\n').map_or(0, |at| at + 1);
        let line_end = text[caret..].find('\n').map_or(text.len(), |at| caret + at);
        let word = |(_, ch): &(usize, char)| is_word_char(*ch);
        text[caret..line_end]
            .char_indices()
            .find(word)
            .map(|(at, _)| caret + at)
            .or_else(|| {
                text[line_start..caret]
                    .char_indices()
                    .rev()
                    .find(word)
                    .map(|(at, _)| line_start + at)
            })
            .or_else(|| text.char_indices().find(word).map(|(at, _)| at))
    }

    /// While the server looks like it is loading, ask it again now and then so the indicator
    /// clears the moment it answers (and is dropped when it never does). Returns whether
    /// something visible changed.
    pub(crate) fn lsp_probe_loading(&mut self) -> bool {
        let Some(since) = self.code.tools.lsp_load.indexing_since else {
            return false;
        };
        let now = self.store.clock.now();
        if now.saturating_duration_since(since) >= INDEXING_GIVE_UP {
            self.code.tools.lsp_load.indexing_since = None;
            return true;
        }
        let load = &self.code.tools.lsp_load;
        if load
            .probed
            .is_some_and(|at| now.saturating_duration_since(at) < load.probe_every)
        {
            return false;
        }
        if self.lsp_caps().is_none_or(|caps| !caps.hover) {
            return false;
        }
        let (Some(path), Some(offset)) = (self.editor_abs_path(), self.probe_offset()) else {
            return false;
        };
        let Some(session) = self
            .code
            .tools
            .lsp
            .as_mut()
            .filter(|s| s.pending_count() == 0)
        else {
            return false;
        };
        session.request(Kind::Hover, &path, offset, Value::Null, PROBE_TOKEN);
        self.code.tools.lsp_load.probed = Some(now);
        false
    }
}
