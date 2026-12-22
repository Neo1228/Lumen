//! Pickers (models, modes, efforts, commands, quick open, jump): panel and dialog layout, header hint, row metrics.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{JumpFilter, PickerKind};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::pickers::rows::{jump_list_items, picker_items};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::RADIUS_PILL;
use crate::view::theme::{
    ALPHA_EDGE, ALPHA_FAINT, ALPHA_PRESSED, ALPHA_ROW_HOVER, ALPHA_TINT, RADIUS_CARD, RADIUS_XXS,
};
use crate::view::theme::{ALPHA_HOVER_STRONG, ICON_LG, ICON_MD, ICON_SM, RADIUS_SM};
use crate::view::theme::{
    COMPOSER_H, FS_3XS, FS_BODY, FS_LABEL, FS_TINY, PICKER_CHROME_H, PICKER_ROW_GAP, PICKER_ROW_H,
    RADIUS_LG, RADIUS_MD, SCRIM_ALPHA, dim, divider, edges, fg_text, muted, over, wash,
};
use crate::view::widgets::keys::{KeyStyle, key_cap};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, hairline, is_hovered, keycap, modal_overlay, scrim, spacer,
};
use lumen_framework::{AccessInfo, Live};
use lumen_provider::Effort;

mod composer_popover;
mod context;
pub(super) mod rows;

mod brand;
pub(super) use composer_popover::{composer_popover, is_anchored, provider_glyph};

/// lucide `list-filter`, the Filter pill's glyph.
const LIST_FILTER: &str = include_str!("../../../../../assets/icons/list-filter.svg");

pub(super) fn picker_rows_cols(state: &State, _chat_w: f32) -> (usize, usize) {
    match state.picker().kind {
        PickerKind::Models => (state.filtered_models().len().min(9), 1),
        PickerKind::Modes => (3, 1),
        PickerKind::Efforts => (
            state
                .selected_model()
                .map(|m| m.efforts.len())
                .unwrap_or(Effort::ALL.len())
                .max(1),
            1,
        ),
        PickerKind::Commands => (state.filtered_palette_commands().len().min(10), 1),
        PickerKind::Quick if state.quick_symbol_mode() => {
            (state.quick_symbol_results().len().min(9), 1)
        }
        PickerKind::Quick => (state.picker().quick_results.len().min(9), 1),
        PickerKind::Jump => (state.picker().jump_results.len().min(14), 1),
        PickerKind::Context => (state.context_panel_rows().len().min(12), 1),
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
    if state.picker().kind == PickerKind::Jump {
        return Some(jump_dialog_overlay(state, width, height));
    }
    let dialog_w = 660.0_f32.min((width * 0.9).floor());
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
    let left = ((width - dialog_w) / 2.0).round();
    let mut overlay = modal_overlay(width, height, scrim_el, panel.absolute(left, top - 6.0));
    // `shadow-[0_24px_72px_rgba(0,0,0,0.55)]` (light: `0_20px_60px_0.28`).
    let shadow = crate::view::widgets::drop_shadow(
        left,
        top - 6.0,
        dialog_w,
        total_h,
        10.0,
        20.0,
        60.0,
        (0.55, 0.28),
    );
    let at = overlay.children.len().saturating_sub(1);
    for (offset, layer) in shadow.into_iter().enumerate() {
        overlay.children.insert(at + offset, layer);
    }
    Some(overlay)
}

/// Height of the centered empty/loading state: `py-6 text-center text-sm`.
pub(super) const PICKER_EMPTY_H: f32 = 68.0;

pub(super) fn picker_empty(message: &str, width: f32) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(PICKER_EMPTY_H))
        .center()
        .padding(Edges::xy(16.0, 0.0))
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

/// Quick Open (`QuickOpen.tsx`): `CommandList p-2` rows of `py-1` text (28px) with no gap, under a
/// 44px input and above a 36px keycap footer.
const QUICK_ROW_H: f32 = 28.0;
const QUICK_HEADER_H: f32 = 45.0;
const QUICK_FOOTER_H: f32 = 42.0;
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
    if rows == 0 {
        chrome + PICKER_EMPTY_H
    } else {
        chrome + (row_h + gap) * rows as f32
    }
}

pub(super) fn picker_total_height(state: &State, chat_w: f32, height: f32) -> f32 {
    if state.picker().kind == PickerKind::None || is_anchored(state.picker().kind) {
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
fn picker_dock_row(panel: El, width: f32, height: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(0.0, 6.0, 0.0, 6.0))
        .align(Align::End)
        .child(spacer())
        .child(panel)
        .child(spacer())
}

/// Jump palette dialog (`worktree-jump-palette-surface.tsx`): a 900px surface with a bordered
/// 58px search field inset 12px that carries the Filter pill, uppercase section labels, 48px rows
/// (status dot, bold name, age and branch, project chip) and a keycap footer.
const JUMP_W: f32 = 900.0;
const JUMP_TOP_FRAC: f32 = 0.10;
const JUMP_TOP_MAX: f32 = 65.0;
/// `ml-3 mt-3` plus the 1px border folded into the inset.
const JUMP_INSET: f32 = 13.0;
const JUMP_FIELD_H: f32 = 58.0;
const JUMP_HEADER_H: f32 = JUMP_INSET + JUMP_FIELD_H;
const JUMP_FOOTER_H: f32 = 38.0;
const JUMP_CHIPS_H: f32 = 36.0;
const JUMP_LIST_PAD_BOTTOM: f32 = 10.0;
pub(super) const JUMP_ROW_H: f32 = 48.0;
pub(super) const JUMP_SECTION_H: f32 = 30.0;
const JUMP_MAX_ROWS: usize = 14;
/// Search field, list padding and keycap footer (the filter chips row adds its own height).
const JUMP_CHROME_H: f32 = JUMP_HEADER_H + JUMP_LIST_PAD_BOTTOM + JUMP_FOOTER_H;
/// Width of the Filter menu under the pill.
const JUMP_MENU_W: f32 = 184.0;

/// Localized label of a Jump kind filter (Bots reuses the Bots catalog label).
fn jump_filter_label(filter: JumpFilter) -> String {
    if filter == JumpFilter::Bots {
        tr("bots.bots")
    } else {
        tr(&format!("picker.filter.{}", filter.slug()))
    }
}

fn jump_chips_h(state: &State) -> f32 {
    if state.picker().jump_filter == JumpFilter::All {
        0.0
    } else {
        JUMP_CHIPS_H
    }
}

fn jump_max_rows(available: f32, chips_h: f32) -> usize {
    // Reserve room for both section headings so a browse list never clips its last row.
    let budget = (available - JUMP_CHROME_H - chips_h - 2.0 * JUMP_SECTION_H).max(JUMP_ROW_H);
    ((budget / JUMP_ROW_H).floor() as usize).clamp(1, JUMP_MAX_ROWS)
}

fn jump_dialog_overlay(state: &State, width: f32, height: f32) -> El {
    let dialog_w = JUMP_W.min((width * 0.96).floor());
    let left = ((width - dialog_w) / 2.0).round();
    let top = (height * JUMP_TOP_FRAC).min(JUMP_TOP_MAX).round();
    let available = (height - top - 16.0).max(160.0);
    let (panel, panel_h) = jump_open_row(state, dialog_w, available);
    let scrim_el = scrim(
        "picker.scrim",
        &tr("picker.close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.set_picker(PickerKind::None),
    );
    let mut overlay = modal_overlay(width, height, scrim_el, panel.absolute(left, top));
    // `shadow-lg` under the palette surface.
    let shadow = crate::view::widgets::drop_shadow(
        left,
        top,
        dialog_w,
        panel_h,
        14.0,
        24.0,
        72.0,
        (0.55, 0.32),
    );
    let at = overlay.children.len().saturating_sub(1);
    for (offset, layer) in shadow.into_iter().enumerate() {
        overlay.children.insert(at + offset, layer);
    }
    if state.picker().jump_filter_open {
        overlay = overlay.child(jump_filter_menu(
            state,
            left + dialog_w - JUMP_INSET - JUMP_MENU_W,
            top + JUMP_INSET + JUMP_FIELD_H - 6.0,
            width,
            height,
        ));
    }
    overlay
}

/// The Filter menu under the pill: one row per kind with a check on the active one. A transparent
/// layer behind it closes the menu on any outside press.
fn jump_filter_menu(state: &State, left: f32, top: f32, width: f32, height: f32) -> El {
    let active = state.picker().jump_filter;
    let mut menu = crate::view::widgets::popover_surface("jump.filter.menu")
        .role("menu")
        .label(tr("picker.key.filter"))
        .padding(Edges::xy(1.0, 7.0))
        .size(
            Size::Fixed(JUMP_MENU_W),
            Size::Fixed(2.0 * 7.0 + JumpFilter::ALL.len() as f32 * 26.0),
        );
    for filter in JumpFilter::ALL {
        let key = format!("jump.filter.{}", filter.slug());
        let hovered = is_hovered(state, &key);
        let selected = filter == active;
        let label = jump_filter_label(filter);
        menu = menu.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(26.0))
                .padding(Edges::xy(6.0, 0.0))
                .child(
                    crate::view::widgets::press::Pressable::new(key, label.clone())
                        .rest(if hovered {
                            fg_u8(ALPHA_PRESSED)
                        } else {
                            Color::TRANSPARENT
                        })
                        .build(
                            row()
                                .role("menuitemradio")
                                .checked(selected)
                                .size(Size::Grow(1.0), Size::Fixed(26.0))
                                .radius(RADIUS_MD)
                                .padding(Edges::xy(10.0, 0.0))
                                .gap(8.0)
                                .align(Align::Center)
                                .child(
                                    row()
                                        .size(Size::Fixed(14.0), Size::Fixed(14.0))
                                        .center()
                                        .then_if(selected, |el| {
                                            el.child(El::icon(
                                                icons::svg(AppIcon::Check),
                                                ICON_MD,
                                                fg_text(),
                                            ))
                                        }),
                                )
                                .child(fixed_label(&label, FS_BODY, fg_text(), 16.0)),
                            move |s: &mut State| s.set_jump_filter(filter),
                        ),
                ),
        );
    }
    let closer = row()
        .key("jump.filter.scrim")
        .role("button")
        .label(tr("picker.close"))
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.toggle_jump_filter_menu());
    let mut layer = row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .child(closer);
    for shadow in crate::view::widgets::drop_shadow(
        left,
        top,
        JUMP_MENU_W,
        2.0 * 7.0 + JumpFilter::ALL.len() as f32 * 26.0,
        12.0,
        12.0,
        32.0,
        (0.45, 0.10),
    ) {
        layer = layer.child(shadow);
    }
    layer.child(menu.absolute(left, top))
}

/// The Jump palette body: search field with the Filter pill, optional filter chip, sectioned
/// result list, keycap footer. Returns the panel and its height.
fn jump_open_row(state: &State, dialog_w: f32, outer_h: f32) -> (El, f32) {
    let placeholder = tr("picker.placeholder.jump");
    let chips_h = jump_chips_h(state);
    let max_rows = jump_max_rows(outer_h, chips_h);
    let list_w = (dialog_w - 2.0 * JUMP_INSET).max(120.0);
    let (items, count, rows_h) = jump_list_items(state, list_w, max_rows);
    let rows_shown = count.min(max_rows);
    let list_h = if rows_shown == 0 {
        PICKER_EMPTY_H
    } else {
        rows_h
    };
    let panel_h = (JUMP_CHROME_H + chips_h + list_h).min(outer_h);
    let header = jump_search_field(state, &placeholder, list_w);
    let title = picker_title(PickerKind::Jump);
    let list = picker_listbox(&title, count, items, "listbox")
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .padding(edges(JUMP_INSET - 1.0, 0.0, JUMP_INSET - 1.0, 0.0))
        .gap(0.0);
    let mut panel = picker_panel_shell(state, dialog_w, panel_h)
        .modal()
        .padding(Edges::all(0.0))
        .gap(0.0)
        .child(header);
    if chips_h > 0.0 {
        panel = panel.child(jump_filter_chips(state));
    }
    let panel = panel
        .child(list)
        .child(hairline(t().border, 1.0))
        .child(jump_footer());
    (panel, panel_h)
}

/// The bordered search field (`rounded-lg border bg-muted/28`, 58px) with its Filter pill.
fn jump_search_field(state: &State, placeholder: &str, list_w: f32) -> El {
    let query_value = state.picker().query;
    let preedit = state.picker().preedit;
    let filter_label = tr("picker.key.filter");
    let active = state.picker().jump_filter != JumpFilter::All;
    let pill_w = (text_width_px(&filter_label, FS_TINY + 1.0, false) + 12.0 + 6.0 + 20.0).ceil();
    let hovered = is_hovered(state, "jump.filter.pill");
    let pill =
        crate::view::widgets::press::Pressable::new("jump.filter.pill", filter_label.clone())
            .rest(if state.picker().jump_filter_open || hovered {
                fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .access(AccessInfo::default().with_expanded(state.picker().jump_filter_open))
            .build(
                row()
                    .role("button")
                    .size(Size::Fixed(pill_w), Size::Fixed(26.0))
                    .radius(RADIUS_MD)
                    .border(over(t().border, t().dialog_surface), 1.0)
                    .padding(Edges::xy(10.0, 0.0))
                    .gap(6.0)
                    .align(Align::Center)
                    .child(El::icon(
                        LIST_FILTER,
                        ICON_SM,
                        if active { fg_text() } else { muted() },
                    ))
                    .child(fixed_label_medium(
                        &filter_label,
                        FS_TINY + 1.0,
                        if active { fg_text() } else { muted() },
                        16.0,
                    )),
                |s: &mut State| s.toggle_jump_filter_menu(),
            );
    let text_budget = (list_w - 2.0 - 24.0 - 14.0 - 12.0 - pill_w - 24.0).max(40.0);
    let font = FS_BODY + 1.0;
    let (query, query_color, preedit_shown) = if preedit.is_empty() {
        let query_text = if query_value.is_empty() {
            placeholder.to_owned()
        } else {
            query_value.to_owned()
        };
        (
            fit_text(&query_text, font, text_budget, false),
            if query_value.is_empty() {
                dim()
            } else {
                fg_text()
            },
            String::new(),
        )
    } else {
        let pre = fit_text(preedit, font, (text_budget - 2.0).max(1.0), false);
        let pre_w = text_width_px(&pre, font, false) + 1.0;
        let room = (text_budget - pre_w - 1.0).max(0.0);
        let q = if room > 4.0 && !query_value.is_empty() {
            fit_text(query_value, font, room - 1.0, false)
        } else {
            String::new()
        };
        (q, fg_text(), pre)
    };
    let mut field = row()
        .key("picker.query")
        .role("text")
        .focusable(true)
        .label(placeholder.to_owned())
        .access(query_access(state))
        .size(Size::Grow(1.0), Size::Fixed(JUMP_FIELD_H))
        .radius(RADIUS_LG)
        // `bg-muted/28 border-border/55`.
        .fill(fg_u8(ALPHA_ROW_HOVER))
        .border(over(fg_u8(ALPHA_FAINT), t().dialog_surface), 1.0)
        .padding(Edges::xy(14.0, 0.0))
        .gap(10.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::Search), ICON_LG, muted()));
    if !query.is_empty() {
        field = field.child(fixed_label(&query, font, query_color, 20.0));
    }
    if !preedit_shown.is_empty() {
        let pre_w = (text_width_px(&preedit_shown, font, false) + 1.0).ceil();
        field = field.child(
            El::text(preedit_shown, font, t().primary).size(Size::Fixed(pre_w), Size::Fixed(20.0)),
        );
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(JUMP_HEADER_H))
        .padding(edges(JUMP_INSET, JUMP_INSET, JUMP_INSET, 0.0))
        .child(
            field
                .child(spacer())
                .then_if(state.picker().jump_filter != JumpFilter::All, |el| {
                    el.child(pill)
                }),
        )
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
    let raw_query = state.picker().query;
    let preedit = state.picker().preedit;
    let empty = raw_query.is_empty() && preedit.is_empty();
    let budget = (chat_w - 24.0 - 13.0 - 16.0).max(40.0);
    let (query, query_color, preedit_shown) = if preedit.is_empty() {
        let query_text = if raw_query.is_empty() {
            placeholder.to_owned()
        } else {
            raw_query.to_owned()
        };
        (
            fit_text(&query_text, FS_LABEL, budget, false),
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
        .label(placeholder.clone())
        .access(query_access(state))
        .size(Size::Grow(1.0), Size::Fixed(QUICK_HEADER_H))
        // `commandInputVariants`: `bg-muted/30`.
        .fill(wash(t().secondary, 77))
        .radius_top(9.0)
        .padding(Edges::xy(12.0, 4.0))
        .gap(8.0)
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

/// The active filter as a chip under the field (`PaletteFilterChips`, shown only while a filter
/// narrows the list); pressing it clears the filter.
fn jump_filter_chips(state: &State) -> El {
    let filter = state.picker().jump_filter;
    let label = jump_filter_label(filter);
    let text_w = text_width_px(&label, FS_TINY + 1.0, false) + 1.0;
    let chip_w = (text_w + 16.0 + 6.0 + 12.0).ceil();
    let hovered = is_hovered(state, "jump.filter.clear");
    row()
        .size(Size::Grow(1.0), Size::Fixed(JUMP_CHIPS_H))
        .padding(Edges::xy(JUMP_INSET, 0.0))
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new("jump.filter.clear", label.clone())
                .rest(if hovered {
                    fg_u8(ALPHA_EDGE)
                } else {
                    fg_u8(ALPHA_HOVER_STRONG)
                })
                .build(
                    row()
                        .size(Size::Fixed(chip_w), Size::Fixed(24.0))
                        .radius(RADIUS_CARD)
                        .padding(Edges::xy(10.0, 0.0))
                        .gap(6.0)
                        .align(Align::Center)
                        .child(fixed_label_medium(&label, FS_TINY + 1.0, fg_text(), 16.0))
                        .child(El::icon(icons::svg(AppIcon::Close), ICON_SM, muted())),
                    |s: &mut State| s.set_jump_filter(JumpFilter::All),
                ),
        )
}

/// `Enter Open  Esc Close  ↑↓ Move  Tab Filter` (`text-[10px]`, `px-[25px]`).
fn jump_footer() -> El {
    let mut footer = row()
        .size(Size::Grow(1.0), Size::Fixed(JUMP_FOOTER_H - 1.0))
        .padding(Edges::xy(25.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .justify(Justify::End);
    let captions = [
        ("Enter", tr("picker.key.open")),
        ("Esc", tr("picker.key.close")),
        ("↑↓", tr("picker.key.move")),
        ("Tab", tr("picker.key.filter")),
        ("@", tr("picker.key.bots")),
    ];
    for (key, caption) in captions {
        footer = footer
            .child(keycap(key))
            .child(fixed_label(&caption, FS_3XS, muted(), 14.0));
    }
    footer
}

/// `FooterKey`: `rounded-full border border-border/60 bg-muted/35 px-2 py-0.5 text-[10px]
/// font-medium text-foreground/85`, 21px tall.
fn quick_keycap(key: &str) -> El {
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
fn quick_footer(show_filter: bool, truncated: bool) -> El {
    let mut footer = row()
        .size(Size::Grow(1.0), Size::Fixed(QUICK_FOOTER_H))
        .padding(Edges::xy(16.0, 0.0))
        .gap(8.0)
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
    let title_w = text_width_px(title, FS_TINY, true) + 1.0;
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
        .find(|candidate| text_width_px(candidate, FS_TINY, false) <= hint_avail)
        .cloned()
        .unwrap_or_else(|| fit_text(&candidates[0], FS_TINY, hint_avail, false));
    let hint_w = text_width_px(&hint, FS_TINY, false) + 1.0;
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
fn picker_listbox(title: &str, count: usize, items: Vec<El>, role: &str) -> El {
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
        .role(role)
        .label(label)
        .access(AccessInfo::default().with_live(Live::Polite))
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .gap(2.0)
        .children(items)
}

/// The bordered panel card (rows are added by the caller).
fn picker_panel_shell(state: &State, chat_w: f32, panel_h: f32) -> El {
    let enter = if picker_is_dialog(state) {
        crate::view::widgets::enter::dialog("picker.panel")
    } else {
        crate::view::widgets::enter::popover("picker.panel", crate::view::widgets::enter::Side::Top)
    };
    col()
        .key("picker.panel")
        .enter(enter)
        .role("dialog")
        .label(picker_title(state.picker().kind))
        .size(Size::Fixed(chat_w), Size::Fixed(panel_h))
        .fill(if picker_is_dialog(state) {
            // `bg-dialog-surface` of the palette `CommandDialog`.
            t().dialog_surface
        } else {
            t().panel_surface
        })
        .border(
            if picker_is_dialog(state) {
                // `border-floating-border` (`/70` on the palette surface).
                let floating = crate::view::theme::floating_border();
                let keep = if state.picker().kind == PickerKind::Jump {
                    0.7
                } else {
                    1.0
                };
                over(
                    wash(floating, (f32::from(floating.a) * keep) as u8),
                    t().dialog_surface,
                )
            } else {
                over(t().panel_border, t().panel_surface)
            },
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
    let picker = state.picker();
    if picker.preedit.is_empty() {
        AccessInfo::default()
            .with_value(picker.query)
            .with_selection(picker.query.len(), picker.query.len())
    } else {
        let mut value = String::with_capacity(picker.query.len() + picker.preedit.len());
        value.push_str(picker.query);
        value.push_str(picker.preedit);
        AccessInfo::default()
            .with_value(value.clone())
            .with_selection(value.len(), value.len())
    }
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
        let raw_query = state.picker().query;
        let preedit = state.picker().preedit;
        let fixed = layout.title_space + 13.0 + 1.5 + layout.gaps + layout.hint_w + 2.0;
        let query_budget = (inner_w - fixed).max(40.0);
        let (query, query_color, preedit_shown) = if preedit.is_empty() {
            let query_text = if raw_query.is_empty() {
                placeholder.to_owned()
            } else {
                raw_query.to_owned()
            };
            let query_color = if raw_query.is_empty() {
                dim()
            } else {
                fg_text()
            };
            (
                fit_text(&query_text, FS_LABEL, query_budget, false),
                query_color,
                String::new(),
            )
        } else {
            // Keep the composition visible: reserve its width first and ellipsise the
            // committed query in the remainder.
            let pre = fit_text(preedit, FS_LABEL, (query_budget - 2.0).max(1.0), false);
            let pre_w = text_width_px(&pre, FS_LABEL, false) + 1.0;
            let room = (query_budget - pre_w - 1.0).max(0.0);
            let q = if room > 4.0 && !raw_query.is_empty() {
                fit_text(raw_query, FS_LABEL, room - 1.0, false)
            } else {
                String::new()
            };
            (q, fg_text(), pre)
        };
        let caret_color = if raw_query.is_empty() && preedit.is_empty() {
            dim()
        } else {
            fg_text()
        };
        header = header
            .role("text")
            .focusable(true)
            .label(placeholder.clone())
            .access(query_access(state))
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
        header = header.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(caret_color)
                .radius(RADIUS_XXS),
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
            crate::view::widgets::press::Pressable::new(
                key,
                tr_args("picker.account.switch_aria", &[("name", Arg::Str(&name))]),
            )
            .rest(if hovered {
                fg_u8(ALPHA_TINT)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(150.0), Size::Fixed(20.0))
                    .radius(RADIUS_SM)
                    .padding(Edges::xy(6.0, 0.0))
                    .align(Align::Center)
                    .child(fixed_label_medium(
                        &label,
                        FS_TINY,
                        if hovered { fg_text() } else { muted() },
                        15.0,
                    )),
                |s: &mut State| s.accounts_cycle_profile(),
            ),
        );
    }
    header.child(
        El::text(layout.hint.clone(), FS_TINY, muted())
            .size(Size::Fixed(layout.hint_w), Size::Fixed(15.0)),
    )
}
