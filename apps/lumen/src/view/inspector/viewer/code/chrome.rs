//! What surrounds the source rows: sticky symbol, footer, marks and popups.

use super::*;
use crate::view::theme::{
    CONTROL, FS_CAPTION, FS_SMALL, LINE_H_SMALL, RADIUS_XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS,
    accent, fg_text, muted, red, sidebar_surface, yellow,
};

/// Characters that fit on one wrapped row.
pub(super) fn wrap_chars(width: f32, font_size: f32) -> usize {
    let measured = (((width - 24.0 - 40.0) / (font_size * 0.605)).max(16.0)) as usize;
    // Keep the default 13px width on the shared helper's exact integer boundary.
    if (font_size - 13.0).abs() < 0.01 {
        max_chars_for(width)
    } else {
        measured
    }
}

/// The symbol the first visible line belongs to, pinned above the rows.
pub(super) fn sticky_row(
    (kind, glyph): (&str, &str),
    (name, line): (&str, usize),
    row_h: f32,
) -> El {
    row()
        .key("viewer.sticky")
        .role("status")
        .label(tr_args(
            "inspector.viewer.enclosing",
            &[("kind", Arg::Str(kind)), ("name", Arg::Str(name))],
        ))
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .fill(sidebar_surface())
        .border(divider(), 1.0)
        .radius(RADIUS_XS)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(
            El::mono(glyph, FS_SMALL, accent()).size(Size::Fixed(16.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            El::mono(shorten(name, 36), FS_SMALL, fg_text())
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            El::mono(
                tr_args("inspector.viewer.line_n", &[("n", Arg::Usize(line + 1))]),
                FS_CAPTION,
                muted(),
            )
            .size(Size::Fixed(52.0), Size::Fixed(LINE_H_SMALL)),
        )
}

/// The lines on screen as (line, wrapped rows, first row), found from the row index.
pub(super) fn visible_lines(
    state: &State,
    lines: &lumen_core::textlines::TextLines,
    (wrap, max_chars, extra_row): (bool, usize, bool),
    (folds, first_visible, last_visible): (&std::collections::HashMap<usize, usize>, usize, usize),
) -> Vec<(usize, usize, usize)> {
    let line_at = |index: usize| lines.get(index).unwrap_or("");
    let line_total = lines.len() + usize::from(extra_row);
    let fold_end = |line: usize| folds.get(&line).copied();
    // The lines on screen as (line, wrapped rows, first row), found from the row index.
    let mut visible: Vec<(usize, usize, usize)> = Vec::new();
    let (mut line_index, mut row_index) = state.viewer_line_at_row(first_visible);
    let mut scratch = Vec::new();
    while line_index < line_total && row_index <= last_visible {
        if let Some(last) = fold_end(line_index) {
            visible.push((line_index, 1, row_index));
            row_index += 1;
            line_index = last + 1;
            continue;
        }
        let count = if wrap {
            wrap_code_line_count_with(line_at(line_index), max_chars, &mut scratch).max(1)
        } else {
            1
        };
        visible.push((line_index, count, row_index));
        row_index += count;
        line_index += 1;
    }
    visible
}

pub(super) fn truncated_note(is_binary: bool, line_count: usize, size: u64, width: f32) -> El {
    let message = if is_binary {
        tr_args(
            "inspector.viewer.preview_truncated_hex",
            &[("size", Arg::Str(&format_bytes(size)))],
        )
    } else {
        tr_args(
            "a11y_i18n.plural.inspector.viewer.preview_truncated_lines",
            &[
                ("lines", Arg::Str(&line_count.to_string())),
                ("size", Arg::Str(&format_bytes(size))),
            ],
        )
    };

    El::text(
        fit_text(&message, FS_SMALL, (width - 28.0).max(80.0), false),
        FS_SMALL,
        muted(),
    )
    .size(Size::Grow(1.0), Size::Fixed(CONTROL))
    .padding(Edges::xy(SPACE_LG, 0.0))
}

/// Search hits and diagnostics as dots in the scrollbar lane.
pub(super) fn scroll_marks(
    state: &State,
    path: &str,
    (matches, search_index): (&[usize], usize),
    total_rows: usize,
    (view_h, x): (f32, f32),
) -> Vec<El> {
    let mut overlays: Vec<El> = Vec::new();
    let mark_y = |line: usize| -> f32 {
        if total_rows == 0 {
            return 8.0;
        }
        let row = state
            .viewer_row_for_line(line)
            .min(total_rows.saturating_sub(1));
        8.0 + (view_h - 4.0) * (row as f32 / total_rows as f32)
    };
    let mut marks: Vec<(f32, Color, String)> = Vec::new();
    let current_match = matches.get(search_index).copied();
    if !matches.is_empty() {
        let stride = (matches.len() / MAX_SCROLL_MARKS).max(1);
        // Every `stride`th hit and the current one; the rest are never visited.
        let extra = (search_index % stride != 0).then_some(search_index);
        for (index, line) in (0..matches.len())
            .step_by(stride)
            .chain(extra)
            .filter_map(|index| matches.get(index).map(|line| (index, line)))
        {
            let color = if current_match == Some(*line) {
                t().warning
            } else {
                yellow()
            };
            marks.push((mark_y(*line), color, format!("viewer.mark.search.{index}")));
        }
    }
    for diag in state.diagnostics_for(path) {
        let line = (diag.line as usize).saturating_sub(1);
        let color = match diag.severity.as_str() {
            "error" => red(),
            "warning" => t().warning,
            _ => accent(),
        };
        marks.push((
            mark_y(line),
            color,
            format!("viewer.mark.diag.{}", diag.line),
        ));
        if marks.len() >= MAX_SCROLL_MARKS * 2 {
            break;
        }
    }
    for (y, color, key) in marks {
        overlays.push(
            row()
                .key(key)
                .size(Size::Fixed(SPACE_XS), Size::Fixed(SPACE_XS))
                .radius(RADIUS_XS)
                .fill(color)
                .absolute(x, y),
        );
    }
    overlays
}

/// The one popup the caret shows: menu, completion, signature or hover.
pub(super) fn caret_popup(state: &State, width: f32, (x, y): (f32, f32)) -> Option<El> {
    if let Some(view) = state.editor_lsp_menu() {
        Some(lsp_menu_popup(&view, width, x, y))
    } else if let Some(view) = state.editor_completion() {
        Some(completion_popup(&view, width, x, y))
    } else if let Some(signature) = state.editor_signature() {
        Some(signature_popup(signature, width, x, y))
    } else {
        state
            .editor_hover()
            .map(|hover| hover_popup(hover, width, x, y))
    }
}
