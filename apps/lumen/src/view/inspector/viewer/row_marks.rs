//! Selection highlight and caret of the editor on one wrapped row.

use super::*;
use crate::view::theme::{
    ALPHA_SECONDARY, CONTROL_INNER, FS_BODY, LINE_H_SMALL, RADIUS_XS, SPACE_2XS, fg_text,
};

/// Where one wrapped row sits inside its line.
#[derive(Clone, Copy)]
pub(super) struct RowGeom<'a> {
    pub(super) chunk: &'a str,
    pub(super) chunk_range: (usize, usize),
    pub(super) last_chunk: bool,
    pub(super) line_index: usize,
    pub(super) line_chars: usize,
    pub(super) font_size: f32,
}

/// Selection highlight and caret of the editor on one wrapped row. `chunk_range` is the row's
/// character range inside its line; positions use the same mono measure the click mapping does.
pub(super) fn editor_row_marks(
    mut line_row: El,
    geom: RowGeom<'_>,
    marks: &crate::state::EditorMarks,
    decor: &crate::state::EditorDecor,
) -> El {
    let RowGeom {
        chunk,
        chunk_range,
        last_chunk,
        line_index,
        line_chars,
        font_size,
    } = geom;
    let x_at = |col: usize| -> f32 {
        let upto: String = chunk
            .chars()
            .take(col.saturating_sub(chunk_range.0))
            .collect();
        40.0 + mono_width(&upto, font_size)
    };
    // Search matches, then the bracket pair, behind the selection and the text.
    for span in decor.matches.iter().filter(|m| m.line == line_index) {
        let (a, b) = (span.from.max(chunk_range.0), span.to.min(chunk_range.1));
        if a < b {
            let (left, right) = (x_at(a), x_at(b));
            let mut mark = row()
                .size(
                    Size::Fixed((right - left).max(2.0)),
                    Size::Fixed(LINE_H_SMALL),
                )
                .radius(RADIUS_XS)
                .fill(if span.current {
                    t().warning.alpha(110)
                } else {
                    t().warning.alpha(60)
                })
                .absolute(left, 1.0);
            if span.current {
                mark = mark.border(t().warning, 1.0);
            }
            line_row = line_row.child(mark);
        }
    }
    if let Some((open, close)) = marks.brackets {
        for (line, col) in [open, close] {
            if line == line_index && col >= chunk_range.0 && col < chunk_range.1 {
                line_row = line_row.child(
                    row()
                        .size(
                            Size::Fixed(mono_width("m", font_size).max(7.0)),
                            Size::Fixed(LINE_H_SMALL),
                        )
                        .radius(RADIUS_XS)
                        .border(fg_u8(ALPHA_SECONDARY), 1.0)
                        .absolute(x_at(col), SPACE_2XS),
                );
            }
        }
    }
    for span in decor.block_rows.iter().filter(|m| m.line == line_index) {
        let (a, b) = (span.from.max(chunk_range.0), span.to.min(chunk_range.1));
        let (left, right) = (x_at(a.min(chunk_range.1)), x_at(b.max(a)));
        line_row = line_row.child(
            row()
                .size(
                    Size::Fixed((right - left).max(mono_width("m", font_size) * 0.6)),
                    Size::Fixed(20.0),
                )
                .fill(selection_fill())
                .absolute(left, 0.0),
        );
    }
    if let Some(((l1, c1), (l2, c2))) = marks.selection
        && (l1..=l2).contains(&line_index)
    {
        let from = if line_index == l1 { c1 } else { 0 };
        let to = if line_index == l2 { c2 } else { line_chars };
        let a = from.max(chunk_range.0);
        let b = to.min(chunk_range.1);
        let continues = line_index < l2 && last_chunk;
        if a < b || (continues && from <= chunk_range.1) {
            let left = x_at(a.min(chunk_range.1));
            let right = x_at(b.max(a)) + if continues { 6.0 } else { 0.0 };
            line_row = line_row.child(
                row()
                    .size(
                        Size::Fixed((right - left).max(2.0)),
                        Size::Fixed(CONTROL_INNER),
                    )
                    .fill(selection_fill())
                    .absolute(left, 0.0),
            );
        }
    }
    for (_, selection) in &marks.extra {
        if let Some(((l1, c1), (l2, c2))) = *selection
            && (l1..=l2).contains(&line_index)
        {
            let from = if line_index == l1 { c1 } else { 0 };
            let to = if line_index == l2 { c2 } else { line_chars };
            let a = from.max(chunk_range.0);
            let b = to.min(chunk_range.1);
            let continues = line_index < l2 && last_chunk;
            if a < b || (continues && from <= chunk_range.1) {
                let left = x_at(a.min(chunk_range.1));
                let right = x_at(b.max(a)) + if continues { 6.0 } else { 0.0 };
                line_row = line_row.child(
                    row()
                        .size(
                            Size::Fixed((right - left).max(2.0)),
                            Size::Fixed(CONTROL_INNER),
                        )
                        .fill(selection_fill())
                        .absolute(left, 0.0),
                );
            }
        }
    }
    for (extra_caret, _) in &marks.extra {
        let (caret_line, caret_col) = *extra_caret;
        if caret_line == line_index
            && caret_col >= chunk_range.0
            && (caret_col < chunk_range.1 || (last_chunk && caret_col <= chunk_range.1))
        {
            line_row = line_row.child(
                row()
                    .size(Size::Fixed(1.5), Size::Fixed(LINE_H_SMALL))
                    .fill(fg_text())
                    .absolute(x_at(caret_col), 2.0)
                    .blink(),
            );
        }
    }
    for span in decor.squiggles.iter().filter(|m| m.line == line_index) {
        let (a, b) = (span.from.max(chunk_range.0), span.to.min(chunk_range.1));
        if a < b {
            for bar in squiggle(x_at(a), x_at(b), severity_color(span.severity)) {
                line_row = line_row.child(bar);
            }
        }
    }
    let (caret_line, caret_col) = marks.caret;
    if marks.block_caret
        && caret_line == line_index
        && caret_col >= chunk_range.0
        && caret_col < chunk_range.1
    {
        // Vim's Normal and Visual modes: a block over the character.
        let width = mono_width(
            &chunk
                .chars()
                .nth(caret_col - chunk_range.0)
                .map_or_else(|| "m".to_owned(), |c| c.to_string()),
            FS_BODY,
        )
        .max(7.0);
        return line_row.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(LINE_H_SMALL))
                .fill(fg_text().alpha(150))
                .absolute(x_at(caret_col), 1.0)
                .blink(),
        );
    }
    if caret_line == line_index
        && caret_col >= chunk_range.0
        && (caret_col < chunk_range.1 || (last_chunk && caret_col <= chunk_range.1))
    {
        line_row = line_row.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(LINE_H_SMALL))
                .fill(fg_text())
                .absolute(x_at(caret_col), 2.0)
                .blink(),
        );
    }
    line_row
}
