//! Diagnostics of the open file as the editor shows them: underlines, gutter dots, footer counts.

use std::ops::Range;

use lumen_editor::editor_tools::LspDiagnostic;
use lumen_editor::lsp::{LineSpan as TextSpan, PositionEncoding, line_spans};

use super::decor::{EditorDecor, Squiggle};
use crate::State;

impl State {
    /// Diagnostics that belong to the open file.
    pub(crate) fn editor_diagnostics(&self) -> impl Iterator<Item = &LspDiagnostic> {
        let path = self.code.editor.as_ref().map(|editor| editor.path.clone());
        self.code.lsp_diagnostics.iter().filter(move |diag| {
            path.as_deref()
                .is_some_and(|path| names_file(&diag.path, path))
        })
    }

    pub(super) fn editor_problem_counts(&self) -> (usize, usize) {
        let mut counts = (0, 0);
        for diag in self.editor_diagnostics() {
            match diag.severity {
                1 => counts.0 += 1,
                2 => counts.1 += 1,
                _ => {}
            }
        }
        counts
    }

    /// Name of the connected language server, if any.
    pub(super) fn lsp_server_name(&self) -> Option<String> {
        self.code.tools.lsp.as_ref().map(|_| {
            self.code
                .tools
                .lsp_command
                .clone()
                .unwrap_or_else(|| lumen_i18n::tr("korean.msg.language_server"))
        })
    }

    pub(super) fn decorate_diagnostics(&self, decor: &mut EditorDecor, lines: Range<usize>) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let mut found = self.editor_diagnostics().peekable();
        if found.peek().is_none() {
            return;
        }
        let spans = self
            .code
            .tools
            .metrics
            .borrow_mut()
            .line_spans(self.code.tools.text_rev, &editor.text);
        underline(
            decor,
            &editor.text,
            &spans,
            found,
            self.code.tools.lsp_encoding,
            &lines,
        );
    }

    /// Diagnostic underlines and gutter dots of the split pane's file, on its visible `lines`.
    pub fn split_editor_decor(&self, lines: Range<usize>) -> EditorDecor {
        let mut decor = EditorDecor::default();
        let Some(split) = self.split_editor_view() else {
            return decor;
        };
        let mut found = self
            .code
            .lsp_diagnostics
            .iter()
            .filter(|diag| names_file(&diag.path, split.path))
            .peekable();
        if found.peek().is_some() {
            let text = split.lines.join("\n");
            underline(
                &mut decor,
                &text,
                &line_spans(&text),
                found,
                self.code.tools.lsp_encoding,
                &lines,
            );
        }
        decor
    }
}

/// Whether a diagnostic's path (relative or absolute) names the buffer at `path`.
fn names_file(diagnostic: &str, path: &str) -> bool {
    diagnostic == path
        || diagnostic.ends_with(&format!("/{path}"))
        || path.ends_with(&format!("/{diagnostic}"))
}

/// Place each diagnostic on the editor rows of `text`: the server counts lines its own way.
fn underline<'a>(
    decor: &mut EditorDecor,
    text: &str,
    spans: &[TextSpan],
    diagnostics: impl Iterator<Item = &'a LspDiagnostic>,
    encoding: PositionEncoding,
    rows: &Range<usize>,
) {
    let mut worst: std::collections::BTreeMap<usize, u8> = std::collections::BTreeMap::new();
    for diag in diagnostics {
        let line = diag.line as usize;
        let Some(span) = spans.get(line).filter(|span| rows.contains(&span.row)) else {
            continue;
        };
        let line_text = &text[span.start..span.end];
        let from_byte = encoding.to_byte(line_text, diag.character);
        let to_byte = if diag.end_line as usize == line && diag.end_character > diag.character {
            encoding.to_byte(line_text, diag.end_character)
        } else if diag.end_line as usize > line {
            line_text.len()
        } else {
            // No range end: underline the word at the start (or one character).
            let rest = &line_text[from_byte..];
            let word: usize = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .map(char::len_utf8)
                .sum();
            from_byte
                + if word > 0 {
                    word
                } else {
                    rest.chars().next().map_or(0, char::len_utf8)
                }
        };
        let from = span.column + line_text[..from_byte].chars().count();
        let to = (span.column + line_text[..to_byte.max(from_byte)].chars().count()).max(from + 1);
        decor.squiggles.push(Squiggle {
            line: span.row,
            from,
            to,
            severity: diag.severity,
        });
        let entry = worst.entry(span.row).or_insert(diag.severity);
        *entry = (*entry).min(diag.severity);
    }
    decor.gutter = worst.into_iter().collect();
}
