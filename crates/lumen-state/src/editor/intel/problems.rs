//! Problems list of the editor: diagnostics of the open file and of other files.

use std::path::{Path, PathBuf};

use lumen_core::textfield::boundary;
use lumen_editor::lsp::position_to_offset;

use super::helpers::line_col_of;
use super::model::ProblemRow;
use crate::State;
use crate::status::StatusMessage;

impl State {
    // ---- problems ------------------------------------------------------------------------------

    /// The problems of the open file first, then those the server found in other files.
    pub fn editor_problems(&self) -> Vec<ProblemRow> {
        let enc = self.code.tools.lsp_encoding;
        let mut rows: Vec<ProblemRow> = Vec::new();
        if let Some(editor) = self.code.editor.as_ref() {
            rows.extend(self.editor_diagnostics().map(|diag| {
                let at = position_to_offset(&editor.text, diag.line, diag.character, enc);
                let (line, column) = line_col_of(&editor.text, at);
                problem_row(String::new(), line, column, diag)
            }));
        }
        rows.sort_by_key(|row| (row.severity, row.line, row.column));
        let mut others: Vec<ProblemRow> = self
            .code
            .lsp_diagnostics
            .iter()
            .filter(|diag| !self.is_open_file_path(&diag.path))
            .map(|diag| {
                problem_row(
                    diag.path.clone(),
                    diag.line as usize,
                    diag.character as usize,
                    diag,
                )
            })
            .collect();
        others.sort_by(|a, b| {
            (a.severity, &a.file, a.line, a.column).cmp(&(b.severity, &b.file, b.line, b.column))
        });
        rows.extend(others);
        rows
    }

    /// Whether a diagnostic path (relative or absolute) names the file in the editor.
    fn is_open_file_path(&self, path: &str) -> bool {
        self.code.editor.as_ref().is_some_and(|editor| {
            path == editor.path
                || path.ends_with(&format!("/{}", editor.path))
                || editor.path.ends_with(&format!("/{path}"))
        })
    }

    pub fn problems_open(&self) -> bool {
        self.code.tools.problems_open
    }

    pub fn toggle_problems(&mut self) {
        self.code.tools.problems_open = !self.code.tools.problems_open;
    }

    /// Put the caret on problem `index` of [`Self::editor_problems`], opening its file first when
    /// it is another one.
    pub fn jump_to_problem(&mut self, index: usize) {
        let rows = self.editor_problems();
        let Some(row) = rows.get(index) else {
            return;
        };
        if !row.file.is_empty() {
            let path = if Path::new(&row.file).is_absolute() {
                PathBuf::from(&row.file)
            } else {
                self.ws.cwd.join(&row.file)
            };
            let (line, column) = (row.line, row.column);
            self.open_location(
                &path,
                u32::try_from(line).unwrap_or(u32::MAX),
                u32::try_from(column).unwrap_or(0),
                None,
            );
            return;
        }
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let mut start = 0;
        for _ in 0..row.line {
            start = editor.text[start..]
                .find('\n')
                .map_or(start, |i| start + i + 1);
        }
        let at = boundary::at_column(&editor.text, start, row.column);
        self.set_caret(at);
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.arg0_arg1_arg2_2",
            &[
                (
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(row.line + 1))),
                ),
                (
                    "arg1",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(row.column + 1))),
                ),
                (
                    "arg2",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(row.message))),
                ),
            ],
        ));
    }
}

fn problem_row(
    file: String,
    line: usize,
    column: usize,
    diag: &lumen_editor::editor_tools::LspDiagnostic,
) -> ProblemRow {
    ProblemRow {
        file,
        line,
        column,
        severity: diag.severity,
        message: diag.message.lines().next().unwrap_or_default().to_owned(),
        source: diag.source.clone(),
    }
}
