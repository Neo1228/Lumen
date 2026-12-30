//! Inline decoration of the open buffer: inlay hints, and the debounced request timer they
//! share with semantic tokens (`semantic_tokens.rs`). The IME composition drawn at the caret is
//! read here too.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_editor::lsp::Kind;
use lumen_editor::lsp::inlay::parse_inlay_hints;
use serde_json::Value;

use super::semantic_tokens::SemanticSpan;
use crate::State;
use lumen_common::paths::same_file;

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

    /// Cached inlay hints of one line (sorted by column).
    pub fn editor_inlay_hints(&self, line: usize) -> &[InlayHintSpan] {
        let hints = &self.code.tools.lsp_x.decor.hints;
        let start = hints.partition_point(|h| h.line < line);
        let end = start + hints[start..].partition_point(|h| h.line == line);
        &hints[start..end]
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
