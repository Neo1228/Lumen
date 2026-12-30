//! What assistive technology reads of the code view: the rows on screen as one
//! multiline text with their line boxes, the caret and the selection.

use crate::state::EditorMarks;
use lumen_framework::{AccessInfo, El, TextLine, TextLines};

/// One painted row: the columns of its line it shows, and where its bytes start.
struct Row {
    line: usize,
    columns: (usize, usize),
    start: usize,
    last: bool,
}

/// The editor rows on screen, collected while they are built.
#[derive(Default)]
pub(super) struct EditorText {
    value: String,
    rows: Vec<Row>,
    lines: Vec<TextLine>,
}

impl EditorText {
    /// Add the row keyed `key`: the characters `columns` of line `line`, whose
    /// text starts `x` px into the row. `last` marks the line's final row.
    pub(super) fn push(
        &mut self,
        key: &str,
        line: usize,
        columns: (usize, usize),
        text: &str,
        last: bool,
        x: f32,
    ) {
        let start = self.value.len();
        self.value.push_str(text);
        if last {
            self.value.push('\n');
        }
        self.rows.push(Row {
            line,
            columns,
            start,
            last,
        });
        self.lines.push(TextLine {
            range: start..self.value.len(),
            anchor: Some(key.to_owned()),
            x,
            y: 0.0,
            h: 0.0,
        });
    }

    /// Byte of the value at `(line, column)`. A position above or below the
    /// rows on screen lands at their start or end.
    fn offset(&self, (line, column): (usize, usize)) -> usize {
        let row = self.rows.iter().find(|row| {
            row.line == line
                && column >= row.columns.0
                && (column < row.columns.1 || (row.last && column <= row.columns.1))
        });
        let Some(row) = row else {
            let above = self.rows.first().is_none_or(|first| line <= first.line);
            return if above { 0 } else { self.value.len() };
        };
        let rest = &self.value[row.start..];
        row.start
            + rest
                .char_indices()
                .nth(column - row.columns.0)
                .map_or(rest.len(), |(at, _)| at)
    }

    /// Makes the column holding the rows readable as `path`: a text field when
    /// rows were added, else a pane that only scrolls.
    pub(super) fn field<'a>(
        self,
        path: &'a str,
        marks: Option<&EditorMarks>,
        face: TextLines,
    ) -> impl FnOnce(El) -> El + use<'a> {
        let (role, access) = match self.finish(marks, face) {
            Some(access) => ("textbox", access),
            None => ("group", AccessInfo::default().with_wheel_scroll()),
        };
        move |column| {
            column
                .key("viewer.code")
                .role(role)
                .label(path)
                .access(access)
        }
    }

    /// The text field these rows make, with the caret and selection of `marks`.
    fn finish(self, marks: Option<&EditorMarks>, mut face: TextLines) -> Option<AccessInfo> {
        if self.lines.is_empty() {
            return None;
        }
        let selection = marks.map(|marks| {
            let caret = marks.caret;
            let anchor = marks.selection.map_or(
                caret,
                |(start, end)| if caret == start { end } else { start },
            );
            (self.offset(anchor), self.offset(caret))
        });
        face.lines = self.lines;
        face.window = true;
        let mut access = AccessInfo::default()
            .with_wheel_scroll()
            .with_multiline(true)
            .with_text_lines(face)
            .with_value(self.value);
        if let Some((anchor, focus)) = selection {
            access = access.with_selection(anchor, focus);
        }
        Some(access)
    }
}
