//! The command history picker.

use super::*;
use crate::view::theme::{
    CONTROL_COMPACT, FS_CAPTION, FS_SMALL, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, RADIUS_XS, SPACE_MD,
    SPACE_SM, SPACE_XS, edges, muted, over,
};

/// Command history palette floating at the top left of the grid.
pub(super) fn history_picker_el(
    picker: &lumen_state::HistoryPickerView,
    card_w: f32,
    key_prefix: &str,
    family: Option<&str>,
) -> El {
    let width = (card_w - GRID_PAD_X - LANE_W - 16.0).clamp(240.0, 560.0);
    let page = crate::theme_tokens::terminal_bg();
    let field_w = (width - 20.0).max(80.0);
    let query_shown = fit_text(&picker.query, FS_SMALL, field_w - 12.0, false);
    let query = if picker.query.is_empty() {
        El::text(tr("terminal.history.filter_placeholder"), FS_SMALL, muted())
            .size(Size::Fixed(field_w - 12.0), Size::Fixed(LINE_H_SMALL))
    } else {
        El::text(query_shown.clone(), FS_SMALL, t().text)
            .size(Size::Fixed(field_w - 12.0), Size::Fixed(LINE_H_SMALL))
    };
    let mut field = row()
        .key(format!("{key_prefix}terminal.history.field"))
        .role("searchbox")
        .label(tr("terminal.history.filter_aria"))
        .size(Size::Fixed(field_w), Size::Fixed(CONTROL_COMPACT))
        .padding(Edges::xy(SPACE_SM, 0.0))
        .border(t().accent, 1.0)
        .radius(RADIUS_SM)
        .align(Align::Center)
        .child(query);
    let caret_x = if query_shown.chars().count() < picker.query.chars().count() {
        None
    } else {
        let before: String = picker.query.chars().take(picker.caret).collect();
        Some(text_width_px(&before, FS_SMALL, false))
    };
    if let Some(caret_x) = caret_x {
        field = field.child(rule(6.0 + half_px(caret_x), 5.0, 1.0, 16.0, t().text));
    }
    let mut panel = col()
        .key(format!("{key_prefix}terminal.history"))
        .role("dialog")
        .label(tr("terminal.history.title"))
        .size(Size::Fixed(width), Size::Grow(1.0))
        .absolute(GRID_PAD_X, 4.0)
        .layer(4)
        .fill(over(t().surface_raised, page))
        .border(over(t().border, page), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_SM, SPACE_MD, SPACE_SM))
        .gap(SPACE_XS)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(field)
                .child(El::text(
                    tr_args(
                        "terminal.history.found",
                        &[("n", Arg::Str(&picker.total.to_string()))],
                    ),
                    FS_CAPTION,
                    muted(),
                )),
        );
    if picker.rows.is_empty() {
        panel = panel.child(El::text(tr("terminal.history.empty"), FS_SMALL, muted()));
        return panel;
    }
    for (index, command) in picker.rows.iter().enumerate() {
        let selected = index == picker.selected;
        let shown = shorten(&command.replace('\n', " ⏎ "), 90);
        panel = panel.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                .padding(Edges::xy(SPACE_SM, 0.0))
                .radius(RADIUS_XS)
                .align(Align::Center)
                .fill(if selected {
                    over(t().selected, over(t().surface_raised, page))
                } else {
                    Color::TRANSPARENT
                })
                .child(mono_el(shown, FS_SMALL, t().text, family)),
        );
    }
    panel
}
