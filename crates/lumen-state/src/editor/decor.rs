//! What the editor view paints besides text, caret and selection: search matches, the bracket
//! pair, diagnostic squiggles and gutter dots, a Vim block selection, and the footer line.

use std::ops::Range;

use lumen_editor::brackets;
use lumen_editor::editor::Eol;
use lumen_editor::vim::{Mode, VisualKind};

use super::find::BarKind;
use super::*;
use crate::State;

/// Height of the footer under the editor text.
pub const EDITOR_FOOTER_H: f32 = 22.0;
/// Height of the find / go-to-line / rename bar; the replace bar has two rows.
pub const EDITOR_BAR_H: f32 = 30.0;
/// Rows of the problems panel and the height of one.
pub const PROBLEM_ROWS: usize = 6;
pub const PROBLEM_ROW_H: f32 = 22.0;

/// Two (line, column) positions: a bracket pair or the ends of a selection.
pub(crate) type BracketPair = ((usize, usize), (usize, usize));

/// A run of characters on one line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSpan {
    pub line: usize,
    /// Character columns, `to` exclusive.
    pub from: usize,
    pub to: usize,
    /// The match the caret is on.
    pub current: bool,
}

/// A diagnostic underline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Squiggle {
    pub line: usize,
    pub from: usize,
    pub to: usize,
    /// LSP severity: 1 error, 2 warning, 3 information, 4 hint.
    pub severity: u8,
}

/// Decorations for the visible lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditorDecor {
    pub matches: Vec<LineSpan>,
    pub squiggles: Vec<Squiggle>,
    /// One dot per line with a diagnostic: the worst severity on it.
    pub gutter: Vec<(usize, u8)>,
    /// Rows of a Vim block selection.
    pub block_rows: Vec<LineSpan>,
}

/// The line under the editor: mode, pending command or command line, position, format, problems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorFooter {
    /// `NORMAL`, `INSERT`, ... in vim mode.
    pub mode: Option<&'static str>,
    /// The command line being typed (`:%s/a/b`), pending keys, or the last message.
    pub command: String,
    pub line: usize,
    pub column: usize,
    pub lines: usize,
    pub eol: &'static str,
    pub encoding: &'static str,
    pub indent: String,
    pub errors: usize,
    pub warnings: usize,
    pub language: &'static str,
    /// An open language server, by command name.
    pub server: Option<String>,
    /// The server answers `null` or "content modified": it is still loading its workspace.
    pub indexing: bool,
}

fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let offset = boundary::floor(text, offset);
    let start = boundary::line_start(text, offset);
    (
        boundary::line_of(text, offset),
        text[start..offset].chars().count(),
    )
}

impl State {
    /// Spans to paint on `lines` (a visible window), clipped to it.
    pub fn editor_decor(&self, lines: Range<usize>) -> EditorDecor {
        let Some(editor) = self.editor.as_ref().filter(|_| self.edit_mode) else {
            return EditorDecor::default();
        };
        let text = &editor.text;
        let mut decor = EditorDecor::default();
        let cursor_span = editor.anchor.map_or(editor.cursor..editor.cursor, |a| {
            a.min(editor.cursor)..a.max(editor.cursor)
        });
        {
            let cache = self.matches();
            // Offset where the window starts; line numbers are counted forward from there.
            let mut first_offset = 0usize;
            for _ in 0..lines.start {
                first_offset = text[first_offset..]
                    .find('\n')
                    .map_or(text.len(), |i| first_offset + i + 1);
            }
            let first = cache.ranges.partition_point(|r| r.end < first_offset);
            let (mut line, mut line_at) = (lines.start, first_offset);
            for range in &cache.ranges[first..] {
                line += text[line_at..range.start.max(line_at)]
                    .matches('\n')
                    .count();
                line_at = range.start.max(line_at);
                if line >= lines.end {
                    break;
                }
                let start = boundary::line_start(text, range.start);
                let from = text[start..range.start].chars().count();
                let line_end = boundary::line_end(text, range.start);
                let to = if range.end <= line_end {
                    from + text[range.start..range.end].chars().count()
                } else {
                    text[start..line_end].chars().count()
                };
                decor.matches.push(LineSpan {
                    line,
                    from,
                    to,
                    current: *range == cursor_span,
                });
            }
        }
        self.decorate_block(&mut decor, lines.clone());
        self.decorate_diagnostics(&mut decor, lines);
        decor
    }

    /// Rows of a Vim block selection or a plain editor column selection.
    fn decorate_block(&self, decor: &mut EditorDecor, lines: Range<usize>) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        if let Some(((first, left), (last, right))) = self.editor_block_selection() {
            let mut start = 0usize;
            for _ in 0..first {
                start = editor.text[start..]
                    .find('\n')
                    .map_or(editor.text.len(), |at| start + at + 1);
            }
            for line in first..=last.min(editor.text.lines().count().saturating_sub(1)) {
                let end = boundary::line_end(&editor.text, start);
                if lines.contains(&line) {
                    let len = editor.text[start..end].chars().count();
                    let from = left.min(len);
                    let to = right.min(len).max(from);
                    decor.block_rows.push(LineSpan {
                        line,
                        from,
                        to,
                        current: false,
                    });
                }
                if line < last {
                    start = editor.text[end..]
                        .find('\n')
                        .map_or(editor.text.len(), |at| end + at + 1);
                }
            }
            return;
        }
        if !self.vim_mode || !matches!(self.tools.vim.mode(), Mode::Visual(VisualKind::Block)) {
            return;
        }
        let Some(selection) = self.vim_selection() else {
            return;
        };
        for span in selection {
            let (line, from) = line_col(&editor.text, span.start);
            if !lines.contains(&line) {
                continue;
            }
            let to = from + editor.text[span.clone()].chars().count();
            decor.block_rows.push(LineSpan {
                line,
                from,
                to,
                current: false,
            });
        }
    }

    /// The engine's selection spans for the current text (the engine needs a buffer to measure).
    pub(super) fn vim_selection(&self) -> Option<Vec<Range<usize>>> {
        let editor = self.editor.as_ref()?;
        let buf = lumen_editor::vim::Buffer::from_parts(
            editor.text.clone(),
            editor.cursor,
            Default::default(),
        );
        self.tools.vim.selection(&buf).map(|s| s.spans)
    }

    /// Height of everything the editor shows besides its text: bar, problems panel, footer.
    pub fn editor_chrome_height(&self) -> f32 {
        if !self.edit_mode || self.editor.is_none() {
            return 0.0;
        }
        let bar = match self.tools.bar.as_ref().map(|b| b.kind) {
            Some(BarKind::Replace) => EDITOR_BAR_H * 2.0 - 4.0,
            Some(_) => EDITOR_BAR_H,
            None => 0.0,
        };
        let problems = if self.tools.problems_open {
            24.0 + self.editor_problems().len().clamp(1, PROBLEM_ROWS) as f32 * PROBLEM_ROW_H
        } else {
            0.0
        };
        let picker = if self.tools.status_picker.is_some() {
            30.0
        } else {
            0.0
        };
        bar + problems + picker + EDITOR_FOOTER_H
    }

    /// Line numbers in the gutter: (absolute numbers shown, relative to the caret line).
    pub fn editor_number_mode(&self) -> (bool, bool) {
        if self.vim_mode {
            let o = self.tools.vim.options();
            (o.number || o.relative_number, o.relative_number)
        } else {
            (true, false)
        }
    }

    /// Footer data for the open editor.
    pub fn editor_footer(&self) -> Option<EditorFooter> {
        let editor = self.editor.as_ref().filter(|_| self.edit_mode)?;
        let (line, column) = line_col(&editor.text, editor.cursor);
        let (errors, warnings) = self.editor_problem_counts();
        let command = if self.vim_mode {
            match self.tools.vim.command_line() {
                Some((prompt, text)) => format!("{prompt}{text}"),
                None => {
                    let pending = self.tools.vim.pending_keys();
                    if pending.is_empty() {
                        self.tools.vim_message.clone().unwrap_or_default()
                    } else {
                        pending
                    }
                }
            }
        } else {
            String::new()
        };
        Some(EditorFooter {
            mode: self.vim_mode.then(|| self.tools.vim.mode_label()),
            command,
            line: line + 1,
            column: column + 1,
            lines: editor.text.matches('\n').count() + usize::from(!editor.text.ends_with('\n')),
            eol: editor.eol.label(),
            encoding: editor.encoding.label(),
            indent: match &self.tools.indent {
                lumen_editor::indent::IndentStyle::Tabs => "Tabs".into(),
                lumen_editor::indent::IndentStyle::Spaces(n) => format!("Spaces: {n}"),
            },
            errors,
            warnings,
            language: self.editor_language(),
            server: self.lsp_server_name(),
            indexing: self.lsp_indexing(),
        })
    }

    /// Bracket pair next to the caret as (line, column) pairs, cached per caret and text revision.
    pub(super) fn bracket_marks(&self) -> Option<BracketPair> {
        let editor = self.editor.as_ref()?;
        let key = (editor.cursor, self.tools.text_rev);
        if let Some((cached, found)) = self.tools.bracket_cache.get()
            && cached == key
        {
            return found;
        }
        let found = brackets::matching_pair(&editor.text, editor.cursor)
            .map(|(a, b)| (line_col(&editor.text, a), line_col(&editor.text, b)));
        self.tools.bracket_cache.set(Some((key, found)));
        found
    }

    /// Caret, selection and bracket pair as (line, column) pairs; the block caret for Vim's Normal
    /// and Visual modes.
    pub(super) fn vim_marks_for_view(&self) -> (Option<BracketPair>, bool) {
        let Some(editor) = self.editor.as_ref() else {
            return (None, false);
        };
        let mode = self.tools.vim.mode();
        let block_caret = matches!(mode, Mode::Normal | Mode::Visual(_));
        let selection = match mode {
            Mode::Visual(VisualKind::Char | VisualKind::Line) => {
                self.vim_selection().and_then(|spans| {
                    let first = spans.first()?;
                    let last = spans.last()?;
                    let a = line_col(&editor.text, first.start);
                    let mut b = line_col(&editor.text, last.end);
                    if last.end > first.start
                        && editor.text.as_bytes().get(last.end - 1) == Some(&b'\n')
                    {
                        // A span that ends with its line break ends at the end of that line.
                        let line = b.0 - 1;
                        let start = (0..line).fold(0, |at, _| {
                            editor.text[at..].find('\n').map_or(at, |i| at + i + 1)
                        });
                        b = (
                            line,
                            editor.text[start..boundary::line_end(&editor.text, start)]
                                .chars()
                                .count(),
                        );
                        if matches!(mode, Mode::Visual(VisualKind::Line)) && first.start == last.end
                        {
                            return None;
                        }
                    }
                    Some((a, b))
                })
            }
            _ => None,
        };
        (selection, block_caret)
    }

    pub fn eol_label(&self) -> Option<&'static str> {
        self.editor.as_ref().map(|editor| match editor.eol {
            Eol::Lf => "LF",
            Eol::Crlf => "CRLF",
            Eol::Cr => "CR",
        })
    }
}
