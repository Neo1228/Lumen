//! Pickers (models, modes, efforts, commands, quick open, jump): panel and dialog layout, header hint, row metrics.

use crate::icons::{self, AppIcon};
use crate::state::PickerKind;
use crate::state::i18n::Arg;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::pickers::rows::picker_items;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width};
use crate::view::theme::{
    COMPOSER_H, FS_LABEL, FS_TINY, PICKER_CHROME_H, PICKER_ROW_GAP, PICKER_ROW_H, SCRIM_ALPHA, dim,
    divider, edges, fg_text, muted, over,
};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, hairline, is_hovered, keycap, modal_overlay, scrim, spacer,
};
use lumen_framework::{AccessInfo, Live};
use lumen_provider::Effort;

mod context;
pub(super) mod rows;

pub(super) fn picker_rows_cols(state: &State, _chat_w: f32) -> (usize, usize) {
    match state.picker().kind {
        PickerKind::Models => (state.filtered_models().len().clamp(1, 9), 1),
        PickerKind::Modes => (3, 1),
        PickerKind::Efforts => (
            state
                .selected_model()
                .map(|m| m.efforts.len())
                .unwrap_or(Effort::ALL.len())
                .max(1),
            1,
        ),
        PickerKind::Commands => (state.filtered_palette_commands().len().clamp(1, 10), 1),
        PickerKind::Quick => (state.picker().quick_results.len().clamp(1, 9), 1),
        PickerKind::Jump => (state.picker().jump_results.len().clamp(1, 10), 1),
        PickerKind::Context => (state.context_panel_rows().len().clamp(1, 12), 1),
        PickerKind::None => (0, 1),
    }
}

/// Quick Open and Jump open a centred window overlay, not a menu anchored to the composer.
pub(super) fn picker_is_dialog(state: &State) -> bool {
    matches!(state.picker().kind, PickerKind::Quick | PickerKind::Jump)
}

/// `fixed top-[20%] left-[50%] w-[660px] max-w-[90vw] translate-x-[-50%] rounded-lg border
/// border-floating-border`; the Jump palette is `surface="palette"` (`rounded-xl`, border at 70%)
/// over the `bg-black/55` dialog scrim.
pub(super) fn picker_dialog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if !picker_is_dialog(state) {
        return None;
    }
    let dialog_w = 660.0_f32.min(width * 0.9);
    let top = (height * 0.2).round();
    let available = (height - top - 24.0).max(160.0);
    let (rows, _) = picker_rows_cols(state, dialog_w);
    let desired = 12.0 + picker_panel_height(state.picker().kind, rows);
    let total_h = desired.min(available);
    let panel = picker_row(state, dialog_w, dialog_w, total_h);
    let scrim_el = scrim(
        "picker.scrim",
        &tr("picker.close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.set_picker(PickerKind::None),
    );
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.absolute(((width - dialog_w) / 2.0).round(), top - 6.0),
    ))
}

pub(super) fn picker_empty(message: &str, width: f32) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(PICKER_ROW_H))
        .align(Align::Center)
        .padding(Edges::xy(10.0, 0.0))
        .child(
            El::text(
                fit_text(message, FS_LABEL, (width - 20.0).max(40.0), false),
                FS_LABEL,
                muted(),
            )
            .fit_content()
            .height(Size::Fixed(18.0)),
        )
}

/// Quick Open (`QuickOpen.tsx`): `CommandList p-2` rows of `py-1` text (28px) with no gap, under a
/// 44px input and above a 36px keycap footer.
const QUICK_ROW_H: f32 = 28.0;
const QUICK_HEADER_H: f32 = 44.0;
const QUICK_FOOTER_H: f32 = 36.0;
const QUICK_LIST_PAD: f32 = 8.0;
/// Header + rule + list padding + footer rule + footer.
const QUICK_CHROME_H: f32 = QUICK_HEADER_H + 1.0 + 2.0 * QUICK_LIST_PAD + 1.0 + QUICK_FOOTER_H;

/// Row height and inter-row gap of a picker kind.
pub(super) fn picker_row_metrics(kind: PickerKind) -> (f32, f32, f32) {
    if kind == PickerKind::Quick {
        (QUICK_ROW_H, 0.0, QUICK_CHROME_H)
    } else {
        (PICKER_ROW_H, PICKER_ROW_GAP, PICKER_CHROME_H)
    }
}

pub(super) fn picker_panel_height(kind: PickerKind, rows: usize) -> f32 {
    let (row_h, gap, chrome) = picker_row_metrics(kind);
    chrome + (row_h + gap) * rows as f32
}

pub(super) fn picker_total_height(state: &State, chat_w: f32, height: f32) -> f32 {
    if state.picker().kind == PickerKind::None {
        return 0.0;
    }
    let (rows, _) = picker_rows_cols(state, chat_w);
    let desired = 12.0 + picker_panel_height(state.picker().kind, rows);
    let max_total = (height - COMPOSER_H - 160.0).max(160.0);
    desired.min(max_total)
}

fn picker_title(kind: PickerKind) -> String {
    match kind {
        PickerKind::Models => tr("picker.title.models"),
        PickerKind::Modes => tr("picker.title.modes"),
        PickerKind::Efforts => tr("picker.title.efforts"),
        PickerKind::Commands => tr("picker.title.commands"),
        PickerKind::Context => tr("picker.title.context"),
        PickerKind::Quick => tr("picker.title.quick"),
        PickerKind::Jump => tr("picker.title.jump"),
        PickerKind::None => String::new(),
    }
}

/// Header measurements shared by the query row and its hint.
struct PickerHeader {
    show_title: bool,
    title_w: f32,
    title_space: f32,
    gaps: f32,
    hint: String,
    hint_w: f32,
}

pub(super) fn picker_row(state: &State, chat_w: f32, pane_w: f32, height: f32) -> El {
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
        let total_items = state.picker().quick_results.len();
        let shown_rows = total_items.clamp(1, max_rows);
        let panel_h = picker_panel_height(kind, shown_rows).min(outer_h);
        return quick_open_row(state, chat_w, pane_w, height, panel_h, max_rows);
    }
    let (items, total_items) = picker_items(state, inner_w, max_rows);
    let shown_rows = total_items.clamp(1, max_rows);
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
    panel = panel.child(picker_listbox(&title, total_items, items));
    picker_dock_row(panel, chat_w.max(pane_w), height)
}

/// Bottom-aligned, horizontally centred host row for a picker panel.
fn picker_dock_row(panel: El, width: f32, height: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(0.0, 6.0, 0.0, 6.0))
        .align(Align::End)
        .child(spacer())
        .child(panel)
        .child(spacer())
}

/// The Quick Open dialog body: input row, result list, keycap footer.
fn quick_open_row(
    state: &State,
    chat_w: f32,
    pane_w: f32,
    height: f32,
    panel_h: f32,
    max_rows: usize,
) -> El {
    let placeholder = tr("picker.placeholder.quick");
    let empty = state.picker().query.is_empty();
    let query_text = if empty {
        placeholder.to_owned()
    } else {
        state.picker().query.to_owned()
    };
    let query = fit_text(
        &query_text,
        FS_LABEL,
        (chat_w - 24.0 - 13.0 - 16.0).max(40.0),
        false,
    );
    let header = row()
        .key("picker.query")
        .role("text")
        .label(placeholder.clone())
        .access(query_access(state))
        .size(Size::Grow(1.0), Size::Fixed(QUICK_HEADER_H))
        .padding(Edges::xy(12.0, 4.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::Search), 13.0, muted()))
        .child(fixed_label(
            &query,
            FS_LABEL,
            if empty { dim() } else { fg_text() },
            17.0,
        ))
        .child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(if empty { dim() } else { fg_text() })
                .radius(0.75),
        );
    let (items, count) = picker_items(state, chat_w - 2.0 * QUICK_LIST_PAD - 2.0, max_rows);
    let quick_title = picker_title(PickerKind::Quick);
    let list = picker_listbox(&quick_title, count, items)
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .padding(Edges::all(QUICK_LIST_PAD))
        .gap(0.0);
    let panel = picker_panel_shell(state, chat_w, panel_h)
        .padding(Edges::all(0.0))
        .gap(0.0)
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(list)
        .child(hairline(divider(), 1.0))
        .child(quick_footer());
    picker_dock_row(panel, chat_w.max(pane_w), height)
}

/// `Enter Open  Esc Close  ↑↓ Move` (`QuickOpen.tsx:358-372`): 10px pill keycaps, 11px captions.
fn quick_footer() -> El {
    let mut footer = row()
        .size(Size::Grow(1.0), Size::Fixed(QUICK_FOOTER_H))
        .padding(Edges::xy(14.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .justify(Justify::End);
    let captions = [
        ("Enter", tr("picker.key.open")),
        ("Esc", tr("picker.key.close")),
        ("↑↓", tr("picker.key.move")),
    ];
    for (key, caption) in captions {
        footer = footer
            .child(keycap(key))
            .child(fixed_label(&caption, FS_TINY, muted(), 15.0));
    }
    footer
}

fn picker_header_layout(
    state: &State,
    title: &str,
    inner_w: f32,
    total_items: usize,
    max_rows: usize,
    query_filterable: bool,
) -> PickerHeader {
    let compact = inner_w < 360.0;
    let show_title = !(compact && query_filterable);
    // command-list-variants.ts:11 menu group heading: `text-2xs font-semibold`, sentence case.
    let title_w = text_width(title, FS_TINY, true) + 1.0;
    let position = state.picker().index + 1;
    let position = position.min(total_items.max(1));
    let show_position = total_items > 0 && (query_filterable || total_items > max_rows);
    // Header gaps: 8px between every child in the picker query row.
    let gaps = if query_filterable {
        if show_title { 40.0 } else { 32.0 }
    } else if show_title {
        16.0
    } else {
        8.0
    };
    let title_space = if show_title { title_w } else { 0.0 };
    // Keep room for the query/placeholder before spending width on the keyboard hint.
    let reserve_query = if query_filterable {
        (inner_w * 0.46).clamp(58.0, 220.0)
    } else {
        0.0
    };
    let hint_avail = (inner_w
        - title_space
        - if query_filterable {
            13.0 + 1.5 + reserve_query
        } else {
            0.0
        }
        - gaps
        - 2.0)
        .max(40.0);
    // Selection pickers (model, effort, harness) choose a value; file pickers open one.
    let verb = match state.picker().kind {
        PickerKind::Models | PickerKind::Efforts | PickerKind::Modes => tr("picker.verb.choose"),
        PickerKind::Commands => tr("picker.verb.run"),
        _ => tr("picker.verb.open"),
    };
    let pos = Arg::Usize(position);
    let total = Arg::Usize(total_items);
    let verb_arg = Arg::Str(verb.as_str());
    let mut candidates: Vec<String> = Vec::new();
    if total_items == 0 {
        candidates.push(tr("picker.hint.no_matches_close"));
        candidates.push(tr("picker.hint.no_matches"));
    } else if show_position {
        candidates.push(tr_args(
            "picker.hint.position_full",
            &[("position", pos), ("total", total), ("verb", verb_arg)],
        ));
        candidates.push(tr_args(
            "picker.hint.position_mid",
            &[("position", pos), ("total", total), ("verb", verb_arg)],
        ));
        candidates.push(tr_args(
            "picker.hint.position_min",
            &[("position", pos), ("total", total), ("verb", verb_arg)],
        ));
    } else {
        candidates.push(tr_args("picker.hint.full", &[("verb", verb_arg)]));
        candidates.push(tr_args("picker.hint.mid", &[("verb", verb_arg)]));
        candidates.push(tr_args("picker.hint.min", &[("verb", verb_arg)]));
    }
    let hint = candidates
        .iter()
        .find(|candidate| text_width(candidate, FS_TINY, false) <= hint_avail)
        .cloned()
        .unwrap_or_else(|| fit_text(&candidates[0], FS_TINY, hint_avail, false));
    let hint_w = text_width(&hint, FS_TINY, false) + 1.0;
    PickerHeader {
        show_title,
        title_w,
        title_space,
        gaps,
        hint,
        hint_w,
    }
}

/// The `listbox` that parents a picker's `option` rows. Its label carries the result count and is
/// a polite live region, so a screen reader hears "Go to file, 4 results" as the query narrows.
fn picker_listbox(title: &str, count: usize, items: Vec<El>) -> El {
    let label = if count == 0 {
        tr_args("picker.listbox.no_results", &[("title", Arg::Str(title))])
    } else {
        tr_args(
            "picker.listbox.results",
            &[("title", Arg::Str(title)), ("n", Arg::Usize(count))],
        )
    };
    col()
        .key("picker.list")
        .role("listbox")
        .label(label)
        .access(AccessInfo::default().with_live(Live::Polite))
        .size(Size::Grow(1.0), Size::Auto)
        .gap(2.0)
        .children(items)
}

/// The bordered panel card (rows are added by the caller).
fn picker_panel_shell(state: &State, chat_w: f32, panel_h: f32) -> El {
    col()
        .key("picker.panel")
        .size(Size::Fixed(chat_w), Size::Fixed(panel_h))
        .fill(t().panel_surface)
        .border(
            over(
                if state.picker().kind == PickerKind::Jump {
                    // `border-floating-border/70` on the palette surface.
                    Color::rgba(
                        t().panel_border.r,
                        t().panel_border.g,
                        t().panel_border.b,
                        (f32::from(t().panel_border.a) * 0.7) as u8,
                    )
                } else {
                    t().panel_border
                },
                t().panel_surface,
            ),
            1.0,
        )
        .radius(if state.picker().kind == PickerKind::Jump {
            14.0
        } else {
            10.0
        })
        .padding(Edges::xy(14.0, 12.0))
        .gap(2.0)
}

/// Value and caret of the picker query, which the app paints itself.
fn query_access(state: &State) -> AccessInfo {
    let query = state.picker().query;
    AccessInfo::default()
        .with_value(query)
        .with_selection(query.len(), query.len())
}

/// Title, query field (filterable pickers) and the keyboard hint.
fn picker_query_row(
    state: &State,
    title: &str,
    inner_w: f32,
    query_filterable: bool,
    layout: &PickerHeader,
) -> El {
    let mut header = row()
        .key("picker.query")
        .size(Size::Grow(1.0), Size::Fixed(22.0))
        .align(Align::Center)
        .gap(8.0);
    if layout.show_title {
        header = header.child(
            El::text(title, FS_TINY, muted())
                .semibold()
                .size(Size::Fixed(layout.title_w), Size::Fixed(16.0)),
        );
    }
    if query_filterable {
        let placeholder = match state.picker().kind {
            PickerKind::Quick => tr("picker.placeholder.quick"),
            PickerKind::Jump => tr("picker.placeholder.jump"),
            PickerKind::Models => tr("picker.placeholder.models"),
            _ => tr("picker.placeholder.commands"),
        };
        let query_text = if state.picker().query.is_empty() {
            placeholder.to_owned()
        } else {
            state.picker().query.to_owned()
        };
        let query_color = if state.picker().query.is_empty() {
            dim()
        } else {
            fg_text()
        };
        let fixed = layout.title_space + 13.0 + 1.5 + layout.gaps + layout.hint_w + 2.0;
        let query_budget = (inner_w - fixed).max(40.0);
        let query = fit_text(&query_text, FS_LABEL, query_budget, false);
        header = header
            .role("text")
            .label(placeholder.clone())
            .access(query_access(state))
            .child(El::icon(icons::svg(AppIcon::Search), 13.0, muted()))
            .child(fixed_label(&query, FS_LABEL, query_color, 17.0))
            .child(
                row()
                    .size(Size::Fixed(1.5), Size::Fixed(14.0))
                    .fill(if state.picker().query.is_empty() {
                        dim()
                    } else {
                        fg_text()
                    })
                    .radius(0.75),
            );
    }
    header = header.child(spacer());
    if state.picker().kind == PickerKind::Models {
        let name = state.account_active_name();
        let count = state.accounts_profile_count();
        let label = if count > 1 {
            let shown = fit_text(&name, FS_TINY, 90.0, false);
            tr_args(
                "picker.account.label_count",
                &[("name", Arg::Str(&shown)), ("count", Arg::Usize(count))],
            )
        } else {
            let shown = fit_text(&name, FS_TINY, 100.0, false);
            tr_args("picker.account.label", &[("name", Arg::Str(&shown))])
        };
        let key = "picker.account";
        let hovered = is_hovered(state, key);
        header = header.child(
            row()
                .button(
                    key,
                    tr_args("picker.account.switch_aria", &[("name", Arg::Str(&name))]),
                )
                .size(Size::Fixed(150.0), Size::Fixed(20.0))
                .fill(if hovered {
                    fg_u8(24)
                } else {
                    Color::TRANSPARENT
                })
                .radius(6.0)
                .padding(Edges::xy(6.0, 0.0))
                .align(Align::Center)
                .on_press(|s: &mut State| s.accounts_cycle_profile())
                .child(fixed_label_medium(
                    &label,
                    FS_TINY,
                    if hovered { fg_text() } else { muted() },
                    15.0,
                )),
        );
    }
    header.child(
        El::text(layout.hint.clone(), FS_TINY, muted())
            .size(Size::Fixed(layout.hint_w), Size::Fixed(15.0)),
    )
}
