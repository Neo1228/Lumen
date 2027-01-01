//! Rows of the Context panel: tokens used against the model window, the input budget and output
//! reserve, transcript tool calls, session usage and the bounded project memory files.

use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{FS_BODY, FS_CAPTION, PICKER_ROW_H, fg_text, muted, yellow};
use crate::view::widgets::fixed_label;
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL};

pub(super) fn context_rows(state: &State, inner_w: f32, max_rows: usize) -> (Vec<El>, usize) {
    let rows = state.context_panel_rows();
    let count = rows.len();
    let max_rows = max_rows.max(1);
    let show = if count > max_rows {
        max_rows.saturating_sub(1).max(1)
    } else {
        count
    };
    let label_budget = (inner_w * 0.30).clamp(84.0, 150.0);
    let value_budget = (inner_w - label_budget - 16.0).max(40.0);
    let mut items: Vec<El> = rows
        .iter()
        .take(show)
        .map(|item| {
            let label = fit_text(&item.label, FS_CAPTION, label_budget, false);
            let value = fit_text(&item.value, FS_BODY, value_budget, false);
            row()
                .key(item.key.clone())
                .role("listitem")
                .label(tr_args(
                    "picker.context.row_aria",
                    &[
                        ("label", Arg::Str(&item.label)),
                        ("value", Arg::Str(&item.value)),
                    ],
                ))
                .size(Size::Grow(1.0), Size::Fixed(PICKER_ROW_H))
                .padding(Edges::xy(SPACE_MD, SPACE_XS))
                .gap(SPACE_MD)
                .align(Align::Center)
                // Two columns: values start on one edge beside their labels.
                .child(
                    row()
                        .size(Size::Fixed(label_budget), Size::Fixed(LINE_H_SMALL))
                        .child(fixed_label(&label, FS_CAPTION, muted(), LINE_H_SMALL)),
                )
                .child(fixed_label(
                    &value,
                    FS_BODY,
                    if item.emphasis { yellow() } else { fg_text() },
                    LINE_H_BODY,
                ))
        })
        .collect();
    if count > max_rows && !rows.is_empty() {
        let more = tr_args(
            "a11y_i18n.plural.picker.context.more",
            &[("n", Arg::Usize(count.saturating_sub(show)))],
        );
        let shown = fit_text(&more, FS_CAPTION, inner_w - 20.0, false);
        items.push(
            row()
                .key("context.more")
                .role("text")
                .size(Size::Grow(1.0), Size::Fixed(PICKER_ROW_H))
                .padding(Edges::xy(SPACE_MD, SPACE_XS))
                .align(Align::Center)
                .child(fixed_label(&shown, FS_CAPTION, muted(), LINE_H_SMALL)),
        );
    }
    (items, count)
}
