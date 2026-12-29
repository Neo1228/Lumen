//! The command history picker.

use super::*;
use crate::view::theme::{SPACE_MD, SPACE_SM, SPACE_XS};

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
            .size(Size::Fixed(field_w - 12.0), Size::Fixed(16.0))
    } else {
        El::text(query_shown.clone(), FS_SMALL, t().foreground)
            .size(Size::Fixed(field_w - 12.0), Size::Fixed(16.0))
    };
    let mut field = row()
        .key(format!("{key_prefix}terminal.history.field"))
        .role("searchbox")
        .label(tr("terminal.history.filter_aria"))
        .size(Size::Fixed(field_w), Size::Fixed(26.0))
        .padding(Edges::xy(SPACE_SM, 0.0))
        .border(t().primary, 1.0)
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
        field = field.child(rule(6.0 + half_px(caret_x), 5.0, 1.0, 16.0, t().foreground));
    }
    let mut panel = col()
        .key(format!("{key_prefix}terminal.history"))
        .role("dialog")
        .label(tr("terminal.history.title"))
        .size(Size::Fixed(width), Size::Grow(1.0))
        .absolute(GRID_PAD_X, 4.0)
        .layer(4)
        .fill(over(t().card, page))
        .border(over(t().border, page), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_SM, SPACE_MD, SPACE_SM))
        .gap(SPACE_XS)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(26.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(field)
                .child(El::text(
                    tr_args(
                        "terminal.history.found",
                        &[("n", Arg::Str(&picker.total.to_string()))],
                    ),
                    FS_TINY,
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
                .size(Size::Grow(1.0), Size::Fixed(24.0))
                .padding(Edges::xy(SPACE_SM, 0.0))
                .radius(RADIUS_XS)
                .align(Align::Center)
                .fill(if selected {
                    over(t().accent, over(t().card, page))
                } else {
                    Color::TRANSPARENT
                })
                .child(mono_el(
                    shown,
                    FS_SMALL,
                    if selected {
                        t().accent_foreground
                    } else {
                        t().foreground
                    },
                    family,
                )),
        );
    }
    panel
}
