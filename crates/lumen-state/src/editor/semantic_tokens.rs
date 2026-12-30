//! Semantic tokens of the open buffer, mapped to the syntax-highlighter colour roles. The
//! request timer is in `inlay_hints.rs`.

use std::path::Path;

use lumen_editor::lsp::semantic::{SemanticClass as WireClass, parse_semantic_tokens};
use serde_json::Value;

use crate::State;
use lumen_common::paths::same_file;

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

impl State {
    /// Cached semantic tokens of one line (sorted by start column).
    pub fn editor_semantic_tokens(&self, line: usize) -> &[SemanticSpan] {
        let spans = &self.code.tools.lsp_x.decor.semantic;
        let start = spans.partition_point(|s| s.line < line);
        let end = start + spans[start..].partition_point(|s| s.line == line);
        &spans[start..end]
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
}
