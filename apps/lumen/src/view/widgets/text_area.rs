//! The multi-line text field of the app's own editors.

use lumen_core::textfield::TextField;
use lumen_core::textfield::wrap::layout;

use crate::view::inspector::fit_path::text_width;
use crate::view::prelude::*;
use crate::view::theme::{FS_BODY, RADIUS_MD, SPACE_MD, canvas, fg_text, muted, over};
use crate::view::theme::{LINE_H_BODY};
use crate::view::theme::{SPACE_SM, HAIRLINE};

/// Height of one text line of a field.
const FIELD_LINE: f32 = LINE_H_BODY;
/// Vertical padding of a field.
const FIELD_PAD: f32 = SPACE_SM + HAIRLINE;

fn measure(text: &str) -> f32 {
    text_width(text, FS_BODY, false)
}

/// A multi-line field: wrapped text, selection, IME preedit and a blinking caret. It grows from
/// `rows.0` to `rows.1` lines. Returns the element and its height; the caller adds the press.
#[allow(
    clippy::too_many_arguments,
    reason = "one painter for every multi-line field"
)]
pub(in crate::view) fn text_area(
    field: &TextField,
    focused: bool,
    single: bool,
    width: f32,
    rows: (usize, usize),
    placeholder: &str,
    label: &str,
    key: String,
) -> (El, f32) {
    let display = crate::state::field_display(field, single);
    let text = display.text;
    let text_w = (width - 18.0).max(40.0);
    let laid = layout(&text, text_w, &measure);
    let shown = laid.lines.len().clamp(rows.0, rows.1);
    let height = shown as f32 * FIELD_LINE + FIELD_PAD * 2.0 + 2.0;
    let caret = display.caret.min(text.len());
    let caret_line = laid.line_of(caret);
    let first = if caret_line >= shown {
        caret_line + 1 - shown
    } else {
        0
    }
    .min(laid.lines.len().saturating_sub(shown));
    let mut body = row()
        .size(Size::Fixed(text_w), Size::Fixed(shown as f32 * FIELD_LINE))
        .clip();
    if text.is_empty() {
        body = body.child(
            El::text(placeholder, FS_BODY, muted())
                .size(Size::Fixed(text_w), Size::Fixed(FIELD_LINE))
                .absolute(0.0, 0.0),
        );
    }
    for (index, line) in laid.lines.iter().enumerate().skip(first).take(shown) {
        let y = (index - first) as f32 * FIELD_LINE;
        if let Some(sel) = display.selection.as_ref() {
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
                            Size::Fixed(FIELD_LINE),
                        )
                        .fill(crate::view::composer::selection_fill())
                        .absolute(left, y),
                );
            }
        }
        if let Some(pre) = display.preedit.as_ref() {
            let from = pre.start.max(line.start);
            let to = pre.end.min(line.end);
            if from < to {
                let left = measure(&text[line.start..from]);
                let right = measure(&text[line.start..to]);
                body = body.child(
                    row()
                        .size(Size::Fixed(right - left), Size::Fixed(1.0))
                        .fill(fg_text())
                        .absolute(left, y + FIELD_LINE - 2.0),
                );
            }
        }
        if line.end > line.start {
            let content_end = text[line.start..line.end].trim_end_matches('\n').len() + line.start;
            body = body.child(
                El::text(text[line.start..content_end].to_owned(), FS_BODY, fg_text())
                    .size(Size::Fixed(text_w + 24.0), Size::Fixed(FIELD_LINE))
                    .absolute(0.0, y),
            );
        }
    }
    if focused && caret_line >= first && caret_line < first + shown {
        let line = laid.lines[caret_line];
        let x = measure(&text[line.start..caret.clamp(line.start, line.end)]);
        body = body.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(FIELD_LINE - 4.0))
                .fill(fg_text())
                .absolute(x, (caret_line - first) as f32 * FIELD_LINE + 2.0)
                .blink(),
        );
    }
    let el = col()
        .key(key)
        .role("textbox")
        .label(label.to_owned())
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(over(t().wash, canvas()))
        .border(if focused { t().ring } else { t().border_strong }, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, FIELD_PAD))
        .child(body);
    (el, height)
}
