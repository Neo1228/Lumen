//! Quick open rows and footer.

use super::*;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XL, SPACE_XS};
use crate::view::field::{FieldLook, query_line};
use crate::view::theme::{
    FS_CAPTION, FS_SMALL, ICON_MD, LINE_H_SMALL, RADIUS_MD, RADIUS_PILL, divider, fg_text, muted,
    over, wash,
};

/// The Quick Open dialog body: input row, result list, keycap footer.
pub(super) fn quick_open_row(
    state: &State,
    chat_w: f32,
    pane_w: f32,
    height: f32,
    panel_h: f32,
    max_rows: usize,
) -> El {
    let placeholder = tr("picker.placeholder.quick");
    let raw_query = state.picker().query;
    let preedit = state.picker().preedit;
    let budget = (chat_w - 24.0 - 13.0 - 16.0).max(40.0);
    let header = row()
        .key("picker.query")
        .role("text")
        .focusable(true)
        .label(placeholder.clone())
        .access(query_access(state))
        .size(Size::Grow(1.0), Size::Fixed(QUICK_HEADER_H))
        .fill(wash(t().fill, 77))
        .radius_top(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, SPACE_XS))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()));
    let look = FieldLook::sized(FS_SMALL, fg_text());
    let header = header.child(query_line(
        state,
        raw_query,
        preedit,
        &placeholder,
        budget,
        look,
    ));
    let (items, count) = picker_items(state, chat_w - 2.0 * QUICK_LIST_PAD - 2.0, max_rows);
    let quick_title = picker_title(PickerKind::Quick);
    let list = picker_listbox(&quick_title, count, items, "listbox")
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .padding(Edges::all(QUICK_LIST_PAD))
        .gap(0.0);
    let panel = picker_panel_shell(state, chat_w, panel_h)
        .modal()
        .padding(Edges::all(0.0))
        .gap(0.0)
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(list)
        .child(hairline(divider(), 1.0))
        .child(quick_footer(false, state.quick_index_truncated()));
    picker_dock_row(panel, chat_w.max(pane_w), height)
}

/// A 21px pill keycap: 10px medium text at 85% on a faint muted fill with a hairline border.
pub(super) fn quick_keycap(key: &str) -> El {
    let border = t().border;
    let surface = t().surface_raised;
    key_cap(
        key,
        KeyStyle {
            height: 21.0,
            font: FS_CAPTION,
            radius: RADIUS_PILL,
            pad_x: 8.5,
            min_width: 0.0,
            fill: wash(t().fill, 89),
            border: over(wash(border, (f32::from(border.a) * 0.6) as u8), surface),
            ink: wash(fg_text(), 217),
        },
    )
}

/// `Enter Open  Esc Close  ↑↓ Move`: 10px pill keycaps, 11px captions.
pub(super) fn quick_footer(show_filter: bool, truncated: bool) -> El {
    let mut footer = row()
        .size(Size::Grow(1.0), Size::Fixed(QUICK_FOOTER_H))
        .padding(Edges::xy(SPACE_XL, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .justify(Justify::End);
    if truncated {
        footer = footer
            .child(fixed_label(
                &tr("inspector.table.truncated"),
                FS_CAPTION,
                muted(),
                LINE_H_SMALL,
            ))
            .child(spacer());
    }
    let captions = [
        ("Enter", tr("picker.key.open")),
        ("Esc", tr("picker.key.close")),
        ("↑↓", tr("picker.key.move")),
    ];
    for (key, caption) in captions {
        footer = footer.child(quick_keycap(key)).child(fixed_label(
            &caption,
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ));
    }
    if show_filter {
        footer = footer.child(quick_keycap("Tab")).child(fixed_label(
            &tr("picker.key.filter"),
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ));
    }
    footer
}
