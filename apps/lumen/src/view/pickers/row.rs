//! Picker rows and their heights.

use super::*;
use crate::theme_tokens::{SPACE_SM, SPACE_XL};
use crate::view::theme::{
    COMPOSER_H, FS_BODY, PICKER_CHROME_H, PICKER_ROW_GAP, PICKER_ROW_H, divider, edges, muted,
};

/// Height of the centered empty/loading state: one 14px line with 24px above and below.
pub(in super::super) const PICKER_EMPTY_H: f32 = 68.0;

pub(in super::super) fn picker_empty(message: &str, width: f32) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(PICKER_EMPTY_H))
        .center()
        .padding(Edges::xy(SPACE_XL, 0.0))
        .child(
            El::text(
                fit_text(message, FS_BODY, (width - 32.0).max(40.0), false),
                FS_BODY,
                muted(),
            )
            .fit_content()
            .height(Size::Fixed(20.0)),
        )
}

/// Row height and inter-row gap of a picker kind.
pub(in super::super) fn picker_row_metrics(kind: PickerKind) -> (f32, f32, f32) {
    if kind == PickerKind::Quick {
        (QUICK_ROW_H, 0.0, QUICK_CHROME_H)
    } else {
        (PICKER_ROW_H, PICKER_ROW_GAP, PICKER_CHROME_H)
    }
}

pub(in super::super) fn picker_panel_height(kind: PickerKind, rows: usize) -> f32 {
    let (row_h, gap, chrome) = picker_row_metrics(kind);
    if rows == 0 {
        chrome + PICKER_EMPTY_H
    } else {
        chrome + (row_h + gap) * rows as f32
    }
}

pub(in super::super) fn picker_total_height(state: &State, height: f32) -> f32 {
    if state.picker().kind == PickerKind::None || is_anchored(state.picker().kind) {
        return 0.0;
    }
    let (rows, _) = picker_rows_cols(state);
    let desired = 12.0 + picker_panel_height(state.picker().kind, rows);
    let max_total = (height - COMPOSER_H - 160.0).max(160.0);
    desired.min(max_total)
}

pub(in super::super) fn picker_row(state: &State, chat_w: f32, pane_w: f32, height: f32) -> El {
    let kind = state.picker().kind;
    let title = picker_title(kind);
    let inner_w = (chat_w - 28.0).max(120.0);
    let query_filterable = matches!(
        kind,
        PickerKind::Quick | PickerKind::Jump | PickerKind::Models | PickerKind::Commands
    );
    let outer_h = (height - 12.0).max(120.0);
    let (row_h, row_gap, chrome_h) = picker_row_metrics(kind);
    let max_rows = (((outer_h - chrome_h) / (row_h + row_gap)).floor() as usize).max(1);
    if kind == PickerKind::Quick {
        let total_items = if state.quick_symbol_mode() {
            state.quick_symbol_results().len()
        } else {
            state.picker().quick_results.len()
        };
        let shown_rows = total_items.min(max_rows);
        let panel_h = picker_panel_height(kind, shown_rows).min(outer_h);
        return quick_open_row(state, chat_w, pane_w, height, panel_h, max_rows);
    }
    let (items, total_items) = picker_items(state, inner_w, max_rows);
    let shown_rows = total_items.min(max_rows);
    let panel_h = picker_panel_height(kind, shown_rows).min(outer_h);
    let header = picker_header_layout(
        state,
        &title,
        inner_w,
        total_items,
        max_rows,
        query_filterable,
    );
    let mut panel = picker_panel_shell(state, chat_w, panel_h)
        .child(picker_query_row(
            state,
            &title,
            inner_w,
            query_filterable,
            &header,
        ))
        .child(hairline(divider(), 1.0));
    panel = panel.child(picker_listbox(
        &title,
        total_items,
        items,
        if kind == PickerKind::Context {
            "list"
        } else {
            "listbox"
        },
    ));
    picker_dock_row(panel, chat_w.max(pane_w), height)
}

/// Bottom-aligned, horizontally centred host row for a picker panel.
pub(super) fn picker_dock_row(panel: El, width: f32, height: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(0.0, SPACE_SM, 0.0, SPACE_SM))
        .align(Align::End)
        .child(spacer())
        .child(panel)
        .child(spacer())
}
