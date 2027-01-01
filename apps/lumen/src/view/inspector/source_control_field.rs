//! The panel's text fields (12px text, 8px by 6px padding, a rounded input border and a faint fill
//! in dark themes): wrapped lines, selection, IME preedit and a blinking caret. Keys come from
//! `State::scm_key`; a press focuses the field.

use super::fit_path::text_width;
use crate::state::ScmField;
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::{FS_SMALL, RADIUS_MD, SPACE_MD, SPACE_SM, dim, edges, fg_text, inspector_surface, muted, over};
use lumen_core::textfield::wrap::layout;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL};

/// Line height of the 12px field text.
pub(super) const FIELD_LINE_H: f32 = LINE_H_SMALL;
/// Padding above and below the text, without the 1px border on each side.
const FIELD_PAD_Y: f32 = SPACE_SM;

/// Fill of a text field: the input colour at 30% over the panel, the plain background in the light
/// theme.
pub(super) fn field_fill() -> Color {
    if t().dark {
        over(mix_alpha(t().wash, 30.0, t().wash.a), inspector_surface())
    } else {
        t().surface
    }
}

/// Height a field of `rows` visible lines takes (border included).
pub(super) fn field_height(rows: usize, min_h: f32) -> f32 {
    (rows as f32 * FIELD_LINE_H + FIELD_PAD_Y * 2.0 + 2.0).max(min_h)
}

fn measure(text: &str) -> f32 {
    text_width(text, FS_SMALL, false)
}

/// Lines a field's text wraps to at `width` (what decides its height).
pub(super) fn field_rows(state: &State, field: ScmField, width: f32, max_rows: usize) -> usize {
    let text_w = (width - 18.0).max(40.0);
    let text = display_text(state, field);
    layout(&text, text_w, &measure)
        .lines
        .len()
        .clamp(1, max_rows)
}

/// The field's text with the IME preedit spliced in at the caret while the field has focus.
fn display_text(state: &State, field: ScmField) -> String {
    let inner = state.scm_field(field);
    crate::state::field_display(inner, false).text
}

/// A multi-line field `width` wide showing at most `max_rows` lines and at least `min_h` tall.
pub(super) fn scm_text_field(
    state: &State,
    field: ScmField,
    width: f32,
    min_h: f32,
    max_rows: usize,
    placeholder: &str,
    label: &str,
) -> El {
    scm_text_field_rows(state, field, width, min_h, max_rows, placeholder, label).0
}

/// `scm_text_field`, also returning the number of visible lines it laid out.
pub(super) fn scm_text_field_rows(
    state: &State,
    field: ScmField,
    width: f32,
    min_h: f32,
    max_rows: usize,
    placeholder: &str,
    label: &str,
) -> (El, usize) {
    let focused = state.scm_focused_field() == Some(field);
    let inner = state.scm_field(field);
    let display = crate::state::field_display(inner, false);
    let preedit = display.preedit;
    let text = display.text;
    let text_w = (width - 18.0).max(40.0);
    let laid = layout(&text, text_w, &measure);
    let rows = laid.lines.len().clamp(1, max_rows);
    let height = field_height(rows, min_h);
    let caret = inner.caret().min(text.len());
    let caret_line = laid.line_of(caret);
    // Keep the caret line on screen when the text is taller than the field.
    let first = if caret_line >= rows {
        caret_line + 1 - rows
    } else {
        0
    }
    .min(laid.lines.len().saturating_sub(rows));
    let border = if focused {
        t().ring
    } else {
        over(t().border_strong, field_fill())
    };
    let preedit_range = if focused {
        preedit.filter(|pre| pre.start < pre.end)
    } else {
        None
    };
    let mut body = row()
        .size(
            Size::Fixed(width - 18.0),
            Size::Fixed(rows as f32 * FIELD_LINE_H),
        )
        .clip();
    if text.is_empty() {
        body = body.child(
            El::text(placeholder, FS_SMALL, dim())
                .size(Size::Fixed(text_w), Size::Fixed(FIELD_LINE_H))
                .absolute(0.0, 0.0),
        );
    }
    for (index, line) in laid.lines.iter().enumerate().skip(first).take(rows) {
        let y = (index - first) as f32 * FIELD_LINE_H;
        if let Some(sel) = inner.selection().filter(|_| preedit_range.is_none()) {
            let from = sel.start.max(line.start);
            let to = sel.end.min(line.end);
            let spans_break = sel.end > line.end && line.hard;
            if from < to || (spans_break && sel.start <= line.end) {
                let left = measure(&text[line.start..from.max(line.start)]);
                let right =
                    measure(&text[line.start..to.max(from)]) + if spans_break { 5.0 } else { 0.0 };
                body = body.child(
                    row()
                        .size(
                            Size::Fixed((right - left).max(2.0)),
                            Size::Fixed(FIELD_LINE_H),
                        )
                        .fill(crate::view::composer::selection_fill())
                        .absolute(left, y),
                );
            }
        }
        if let Some(pre) = &preedit_range {
            let from = pre.start.max(line.start);
            let to = pre.end.min(line.end);
            if from < to {
                let left = measure(&text[line.start..from]);
                let right = measure(&text[line.start..to]);
                body = body.child(
                    row()
                        .size(Size::Fixed(right - left), Size::Fixed(1.0))
                        .fill(fg_text())
                        .absolute(left, y + FIELD_LINE_H - 2.0),
                );
            }
        }
        if line.end > line.start {
            let content_end = text[line.start..line.end].trim_end_matches('\n').len() + line.start;
            if let Some(sel) = inner.selection().filter(|_| preedit_range.is_none())
                && sel.start < content_end
                && sel.end > line.start
            {
                let from = sel.start.clamp(line.start, content_end);
                let to = sel.end.clamp(line.start, content_end);
                let mut parts: Vec<(usize, usize, Color)> = Vec::new();
                if from > line.start {
                    parts.push((line.start, from, fg_text()));
                }
                if to > from {
                    parts.push((from, to, crate::view::composer::selection_ink()));
                }
                if content_end > to {
                    parts.push((to, content_end, fg_text()));
                }
                for (start, end, color) in parts {
                    let left = measure(&text[line.start..start]);
                    let width = measure(&text[line.start..end]) - left;
                    body = body.child(
                        El::text(text[start..end].to_owned(), FS_SMALL, color)
                            .size(
                                Size::Fixed((width + 2.0).max(2.0)),
                                Size::Fixed(FIELD_LINE_H),
                            )
                            .absolute(left, y),
                    );
                }
            } else {
                let content = text[line.start..content_end].to_owned();
                body = body.child(
                    El::text(content, FS_SMALL, fg_text())
                        .size(Size::Fixed(text_w + 24.0), Size::Fixed(FIELD_LINE_H))
                        .absolute(0.0, y),
                );
            }
        }
    }
    if focused && caret_line >= first && caret_line < first + rows {
        let line = laid.lines[caret_line];
        let x = measure(&text[line.start..caret.clamp(line.start, line.end)]);
        body = body.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(fg_text())
                .absolute(x, (caret_line - first) as f32 * FIELD_LINE_H + 1.0)
                .blink(),
        );
    }
    let el = col()
        .key(field.key())
        .role("multiline")
        .label(label.to_owned())
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(field_fill())
        .border(border, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, FIELD_PAD_Y, SPACE_MD, FIELD_PAD_Y))
        .on_press(move |s: &mut State| s.scm_focus_field(field))
        .child(body);
    (el, rows)
}

/// A one-line filter field with a leading `placeholder`, `height` tall.
pub(super) fn scm_filter_field(state: &State, width: f32, placeholder: &str) -> El {
    scm_filter_field_labeled(state, width, placeholder, &tr("scm.filter_branches"))
}

/// [`scm_filter_field`] with its own accessible label.
pub(super) fn scm_filter_field_labeled(
    state: &State,
    width: f32,
    placeholder: &str,
    label: &str,
) -> El {
    let focused = state.scm_focused_field() == Some(ScmField::Filter);
    let inner = state.scm_field(ScmField::Filter);
    let text = display_text(state, ScmField::Filter);
    let text_w = (width - 18.0).max(40.0);
    let caret = inner.caret().min(text.len());
    let shown = crate::view::text::fit_text(&text, FS_SMALL, text_w, false);
    let caret_x = measure(&text[..caret.min(shown.len().min(text.len()))]).min(text_w);
    let mut body = row()
        .size(Size::Fixed(text_w), Size::Fixed(FIELD_LINE_H))
        .clip();
    if text.is_empty() {
        body = body.child(
            El::text(placeholder, FS_SMALL, muted())
                .size(Size::Fixed(text_w), Size::Fixed(FIELD_LINE_H))
                .absolute(0.0, 0.0),
        );
    } else {
        body = body.child(
            El::text(shown, FS_SMALL, fg_text())
                .size(Size::Fixed(text_w + 24.0), Size::Fixed(FIELD_LINE_H))
                .absolute(0.0, 0.0),
        );
    }
    if focused {
        body = body.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(fg_text())
                .absolute((caret_x * 2.0).round() / 2.0, 1.0)
                .blink(),
        );
    }
    row()
        .key(ScmField::Filter.key())
        .role("textbox")
        .label(label.to_owned())
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(CONTROL))
        .fill(field_fill())
        .border(
            if focused {
                t().ring
            } else {
                over(t().border_strong, field_fill())
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_SM, SPACE_MD, SPACE_SM))
        .on_press(|s: &mut State| s.scm_focus_field(ScmField::Filter))
        .child(body)
}
