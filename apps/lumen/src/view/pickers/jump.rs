//! The jump dialog.

use super::*;

/// Jump palette dialog (`worktree-jump-palette-surface.tsx`): a 900px surface with a bordered
/// 58px search field inset 12px that carries the Filter pill, uppercase section labels, 48px rows
/// (status dot, bold name, age and branch, project chip) and a keycap footer.
pub(super) const JUMP_W: f32 = 900.0;

pub(super) const JUMP_TOP_FRAC: f32 = 0.10;

pub(super) const JUMP_TOP_MAX: f32 = 65.0;

/// `ml-3 mt-3` plus the 1px border folded into the inset.
pub(super) const JUMP_INSET: f32 = 13.0;

pub(super) const JUMP_FIELD_H: f32 = 58.0;

pub(super) const JUMP_HEADER_H: f32 = JUMP_INSET + JUMP_FIELD_H;

pub(super) const JUMP_FOOTER_H: f32 = 38.0;

pub(super) const JUMP_CHIPS_H: f32 = 36.0;

pub(super) const JUMP_LIST_PAD_BOTTOM: f32 = 10.0;

pub(in super::super) const JUMP_ROW_H: f32 = 48.0;

pub(in super::super) const JUMP_SECTION_H: f32 = 30.0;

pub(super) const JUMP_MAX_ROWS: usize = 14;

/// Search field, list padding and keycap footer (the filter chips row adds its own height).
pub(super) const JUMP_CHROME_H: f32 = JUMP_HEADER_H + JUMP_LIST_PAD_BOTTOM + JUMP_FOOTER_H;

/// Width of the Filter menu under the pill.
pub(super) const JUMP_MENU_W: f32 = 184.0;

/// Localized label of a Jump kind filter (Bots reuses the Bots catalog label).
pub(super) fn jump_filter_label(filter: JumpFilter) -> String {
    if filter == JumpFilter::Bots {
        tr("bots.bots")
    } else if filter == JumpFilter::Prompts {
        tr("chat_agents.ux.outline.filter")
    } else {
        tr(&format!("picker.filter.{}", filter.slug()))
    }
}

pub(super) fn jump_chips_h(state: &State) -> f32 {
    if state.picker().jump_filter == JumpFilter::All {
        0.0
    } else {
        JUMP_CHIPS_H
    }
}

pub(super) fn jump_max_rows(available: f32, chips_h: f32) -> usize {
    // Reserve room for both section headings so a browse list never clips its last row.
    let budget = (available - JUMP_CHROME_H - chips_h - 2.0 * JUMP_SECTION_H).max(JUMP_ROW_H);
    ((budget / JUMP_ROW_H).floor() as usize).clamp(1, JUMP_MAX_ROWS)
}

pub(super) fn jump_dialog_overlay(state: &State, width: f32, height: f32) -> El {
    let dialog_w = JUMP_W.min((width * 0.96).floor());
    let left = ((width - dialog_w) / 2.0).round();
    let top = (height * JUMP_TOP_FRAC).min(JUMP_TOP_MAX).round();
    let available = (height - top - 16.0).max(160.0);
    let (panel, _) = jump_open_row(state, dialog_w, available);
    let scrim_el = scrim(
        "picker.scrim",
        &tr("picker.close"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.set_picker(PickerKind::None),
    );
    let mut overlay = modal_overlay(width, height, scrim_el, panel.absolute(left, top));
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
pub(super) fn jump_filter_menu(state: &State, left: f32, top: f32, width: f32, height: f32) -> El {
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
pub(super) fn jump_open_row(state: &State, dialog_w: f32, outer_h: f32) -> (El, f32) {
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
pub(super) fn jump_search_field(state: &State, placeholder: &str, list_w: f32) -> El {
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

/// The active filter as a chip under the field (`PaletteFilterChips`, shown only while a filter
/// narrows the list); pressing it clears the filter.
pub(super) fn jump_filter_chips(state: &State) -> El {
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
pub(super) fn jump_footer() -> El {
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
