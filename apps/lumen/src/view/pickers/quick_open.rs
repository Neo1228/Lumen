//! Quick open rows and footer.

use super::*;
use crate::theme_tokens::{SPACE_2XL, SPACE_MD, SPACE_XL, SPACE_XS};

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
    let empty = raw_query.is_empty() && preedit.is_empty();
    let budget = (chat_w - 24.0 - 13.0 - 16.0).max(40.0);
    let (query, query_color, preedit_shown) = if preedit.is_empty() {
        let query_text = if raw_query.is_empty() {
            placeholder.as_str()
        } else {
            raw_query
        };
        (
            fit_text(query_text, FS_LABEL, budget, false),
            if raw_query.is_empty() {
                dim()
            } else {
                fg_text()
            },
            String::new(),
        )
    } else {
        let pre = fit_text(preedit, FS_LABEL, (budget - 2.0).max(1.0), false);
        let pre_w = text_width_px(&pre, FS_LABEL, false) + 1.0;
        let room = (budget - pre_w - 1.0).max(0.0);
        let q = if room > 4.0 && !raw_query.is_empty() {
            fit_text(raw_query, FS_LABEL, room - 1.0, false)
        } else {
            String::new()
        };
        (q, fg_text(), pre)
    };
    let mut header = row()
        .key("picker.query")
        .role("text")
        .focusable(true)
        .label(placeholder)
        .access(query_access(state))
        .size(Size::Grow(1.0), Size::Fixed(QUICK_HEADER_H))
        // `commandInputVariants`: `bg-muted/30`.
        .fill(wash(t().secondary, 77))
        .radius_top(9.0)
        .padding(Edges::xy(SPACE_XL, SPACE_XS))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()));
    if !query.is_empty() {
        header = header.child(fixed_label(&query, FS_LABEL, query_color, 17.0));
    }
    if !preedit_shown.is_empty() {
        let pre_w = (text_width_px(&preedit_shown, FS_LABEL, false) + 1.0).ceil();
        header = header.child(
            El::text(preedit_shown, FS_LABEL, t().primary)
                .size(Size::Fixed(pre_w), Size::Fixed(17.0)),
        );
    }
    let header = header.child(
        row()
            .size(Size::Fixed(1.5), Size::Fixed(14.0))
            .fill(if empty { dim() } else { fg_text() })
            .radius(RADIUS_XXS),
    );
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

/// `FooterKey`: `rounded-full border border-border/60 bg-muted/35 px-2 py-0.5 text-[10px]
/// font-medium text-foreground/85`, 21px tall.
pub(super) fn quick_keycap(key: &str) -> El {
    let border = t().border;
    let surface = t().dialog_surface;
    key_cap(
        key,
        KeyStyle {
            height: 21.0,
            font: FS_3XS,
            radius: RADIUS_PILL,
            pad_x: 8.5,
            min_width: 0.0,
            fill: wash(t().secondary, 89),
            border: over(wash(border, (f32::from(border.a) * 0.6) as u8), surface),
            ink: wash(fg_text(), 217),
        },
    )
}

/// `Enter Open  Esc Close  ↑↓ Move` (`QuickOpen.tsx:358-372`): 10px pill keycaps, 11px captions.
pub(super) fn quick_footer(show_filter: bool, truncated: bool) -> El {
    let mut footer = row()
        .size(Size::Grow(1.0), Size::Fixed(QUICK_FOOTER_H))
        .padding(Edges::xy(SPACE_2XL, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .justify(Justify::End);
    if truncated {
        footer = footer
            .child(fixed_label(
                &tr("inspector.table.truncated"),
                FS_TINY,
                muted(),
                15.0,
            ))
            .child(spacer());
    }
    let captions = [
        ("Enter", tr("picker.key.open")),
        ("Esc", tr("picker.key.close")),
        ("↑↓", tr("picker.key.move")),
    ];
    for (key, caption) in captions {
        footer =
            footer
                .child(quick_keycap(key))
                .child(fixed_label(&caption, FS_TINY, muted(), 15.0));
    }
    if show_filter {
        footer = footer.child(quick_keycap("Tab")).child(fixed_label(
            &tr("picker.key.filter"),
            FS_TINY,
            muted(),
            15.0,
        ));
    }
    footer
}
