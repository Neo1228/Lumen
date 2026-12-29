//! Diagnostics of the open file as the editor shows them: underlines, gutter dots, footer counts.

use std::ops::Range;

use lumen_editor::editor_tools::LspDiagnostic;

use super::decor::{EditorDecor, Squiggle};
use super::*;
use crate::State;

impl State {
    /// Diagnostics that belong to the open file.
    pub(crate) fn editor_diagnostics(&self) -> impl Iterator<Item = &LspDiagnostic> {
        let path = self.code.editor.as_ref().map(|editor| editor.path.clone());
        self.code.lsp_diagnostics.iter().filter(move |diag| {
            path.as_deref().is_some_and(|path| {
                diag.path == path
                    || diag.path.ends_with(&format!("/{path}"))
                    || path.ends_with(&format!("/{}", diag.path))
            })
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
                .unwrap_or_else(|| crate::i18n::tr("korean.msg.language_server"))
        })
    }

    pub(super) fn decorate_diagnostics(&self, decor: &mut EditorDecor, lines: Range<usize>) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let text = &editor.text;
        let encoding = self.code.tools.lsp_encoding;
        let mut worst: std::collections::BTreeMap<usize, u8> = std::collections::BTreeMap::new();
        for diag in self.editor_diagnostics() {
            let line = diag.line as usize;
            if !lines.contains(&line) {
                continue;
            }
            let start = text_line_start(text, line);
            let line_end = boundary::line_end(text, start);
            let line_text = &text[start..line_end];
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
            let from = line_text[..from_byte].chars().count();
            let to = line_text[..to_byte.max(from_byte)]
                .chars()
                .count()
                .max(from + 1);
            decor.squiggles.push(Squiggle {
                line,
                from,
                to,
                severity: diag.severity,
            });
            let entry = worst.entry(line).or_insert(diag.severity);
            *entry = (*entry).min(diag.severity);
        }
        decor.gutter = worst.into_iter().collect();
    }
}

fn text_line_start(text: &str, line: usize) -> usize {
    let mut at = 0;
    for _ in 0..line {
        match text[at..].find('\n') {
            Some(i) => at += i + 1,
            None => return text.len(),
        }
    }
    at
}
