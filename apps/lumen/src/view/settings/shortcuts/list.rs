//! The shortcut rows and their headings.

use super::*;
use crate::theme_tokens::HAIRLINE;
use crate::view::theme::{SPACE_2XL, SPACE_SM, SPACE_XS};

/// Row geometry, measured on the reference's narrow row (title, chip line, chords).
pub(super) const ROW_PAD_TOP: f32 = 14.0;

pub(super) const ROW_PAD_BOTTOM: f32 = 17.0;

pub(super) const TITLE_CHIP_GAP: f32 = 5.0;

pub(super) const CHIP_KEYS_GAP: f32 = 8.0;

/// The sentence about customising, with the file actions beside it.
pub(super) fn heading_row(state: &State, outer_w: f32, kp: &str) -> El {
    let (trigger, trigger_w) = file_actions(state, kp);
    let text = fmt(
        "settings.shortcuts_customize_desc",
        &[("file", &state.shortcuts_file())],
    );
    let text_w = (outer_w - trigger_w - 16.0).max(160.0);
    let lines = wrap_to_width(&text, DESC_FS_PX, text_w, false);
    let text_h = lines.len() as f32 * DESC_LINE_H_PX;
    let mut block = col().size(Size::Fixed(text_w), Size::Fixed(text_h));
    for line in &lines {
        block = block.child(fixed_label(line, DESC_FS_PX, muted(), DESC_LINE_H_PX));
    }
    row()
        .key(format!("{kp}settings.shortcuts.heading"))
        .role("group")
        .label(tr("settings.keyboard_shortcuts"))
        .size(Size::Fixed(outer_w), Size::Fixed(text_h.max(BUTTON_H)))
        .align(Align::Center)
        .child(block)
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(trigger)
}

pub(super) fn problem_row(problem: &str, outer_w: f32) -> El {
    let lines = wrap_to_width(problem, FS_SMALL, (outer_w - 8.0).max(120.0), false);
    let height = lines.len() as f32 * 16.0 + 16.0;
    let mut out = col()
        .size(Size::Fixed(outer_w), Size::Fixed(height))
        .justify(Justify::Center);
    for line in lines {
        out = out.child(El::text(line, FS_SMALL, red()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }
    out
}

/// Confirmation under the heading before every shortcut returns to its default.
pub(super) fn reset_bar(state: &State, outer_w: f32, kp: &str) -> El {
    let changed = state
        .shortcut_groups()
        .iter()
        .flat_map(|group| group.rows.iter())
        .filter(|row| row.modified)
        .count();
    let text = fmt(
        "a11y_i18n.plural.settings.shortcuts_reset_all_confirm",
        &[("n", &changed.to_string())],
    );
    let cancel = tr("common.cancel");
    let confirm = tr("settings.reset_all");
    let (cancel_w, confirm_w) = (button_w(&cancel), button_w(&confirm));
    let buttons_w = cancel_w + confirm_w + CONTROL_GAP;
    let text_w = (outer_w - buttons_w - 16.0 - 24.0).max(120.0);
    let lines = wrap_to_width(&text, 14.0, text_w, false);
    let h = (lines.len() as f32 * 20.0).max(BUTTON_H) + 24.0;
    let mut label = col()
        .size(Size::Fixed(text_w), Size::Fixed(lines.len() as f32 * 20.0))
        .justify(Justify::Center);
    for line in &lines {
        label = label.child(fixed_label(line, 14.0, fg_text(), 20.0));
    }
    let buttons = row()
        .size(Size::Fixed(buttons_w), Size::Fixed(BUTTON_H))
        .gap(CONTROL_GAP)
        .child(
            outline_button(
                state,
                &cancel,
                &format!("{kp}settings.shortcuts.reset_cancel"),
                cancel_w,
            )
            .on_press(|s: &mut State| s.cancel_reset_all_shortcuts()),
        )
        .child(
            outline_button(
                state,
                &confirm,
                &format!("{kp}settings.shortcuts.reset_confirm"),
                confirm_w,
            )
            .on_press(|s: &mut State| s.reset_all_shortcuts()),
        );
    col()
        .size(Size::Fixed(outer_w), Size::Fixed(h + 12.0))
        .child(blank(12.0))
        .child(
            row()
                .key(format!("{kp}settings.shortcuts.reset_bar"))
                .role("group")
                .label(tr("settings.shortcuts_reset_shortcuts"))
                .size(Size::Fixed(outer_w), Size::Fixed(h))
                .padding(edges4(12.0, 12.0, 12.0, 12.0))
                .gap(SPACE_2XL)
                .align(Align::Center)
                .fill(t().card)
                .border(red(), 1.0)
                .radius(RADIUS_MD)
                .child(label)
                .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
                .child(buttons),
        )
}

// ---- list --------------------------------------------------------------------------------

/// The category cards after filtering, and their total height.
pub(super) fn list_column(
    state: &State,
    kp: &str,
    groups: &[&ShortcutGroup],
    filters: Filters<'_>,
    width: f32,
) -> (El, f32) {
    let inner_w = width - 2.0 * CARD_PAD_X_PX;
    let mut column = col().size(Size::Fixed(width), Size::Fixed(0.0));
    let mut height = 0.0_f32;
    let mut any = false;
    for group in groups {
        let rows: Vec<&ShortcutRow> = group
            .rows
            .iter()
            .filter(|row| passes(row, filters, Facet::None))
            .collect();
        if rows.is_empty() {
            continue;
        }
        any = true;
        let title = tr(group.title);
        let slug = crate::view::text::slug(group.title);
        let mut card = crate::view::widgets::group_card(
            format!("{kp}settings.shortcuts.card.{slug}"),
            &title,
            width,
            0.0,
        )
        .padding(Edges::xy(CARD_PAD_X_PX, HAIRLINE));
        let mut card_h = 2.0;
        for (index, shortcut) in rows.iter().enumerate() {
            // Ruled like the rows of every other settings card: a tall row otherwise floats.
            if index > 0 {
                card = card.child(crate::view::widgets::hairline(
                    crate::view::theme::divider(),
                    1.0,
                ));
                card_h += 1.0;
            }
            let el = shortcut_row(state, shortcut, inner_w, kp);
            card_h += fixed_h(&el);
            card = card.child(el);
        }
        card = card.size(Size::Fixed(width), Size::Fixed(card_h));
        column = column
            .child(
                row()
                    .heading(2)
                    .label(title.clone())
                    .size(Size::Grow(1.0), Size::Fixed(GROUP_HEADING_H_PX))
                    .align(Align::Center)
                    .child(fixed_label_semibold(
                        &title,
                        GROUP_HEADING_FS_PX,
                        fg_text(),
                        GROUP_HEADING_H_PX,
                    )),
            )
            .child(blank(GROUP_GAP_PX))
            .child(card)
            .child(blank(GROUP_SPACING_PX));
        height += GROUP_HEADING_H_PX + GROUP_GAP_PX + card_h + GROUP_SPACING_PX;
    }
    if !any {
        let text = tr("settings.shortcuts_no_match");
        let border = control_border();
        let dashed = wash(border, (f32::from(border.a) * 0.7).round() as u8);
        let box_el = col()
            .size(Size::Fixed(width), Size::Fixed(40.0))
            .center()
            .radius(RADIUS_SM)
            .padding(edges4(8.0, 8.0, 8.0, 8.0))
            .child(fixed_label(&text, FS_SMALL, muted(), 16.0))
            .child(crate::view::widgets::dashed_outline(
                width, 40.0, 6.0, 1.0, dashed,
            ));
        column = column.child(box_el);
        height = 40.0;
    }
    (column.size(Size::Fixed(width), Size::Fixed(height)), height)
}

pub(super) const TITLE_KEYS_GAP: f32 = 12.0;

/// The narrowest a title may get before the chords move under it.
pub(super) const MIN_INLINE_TITLE_W: f32 = 180.0;

/// The action's title, wrapped at `width`, and the height it takes.
pub(super) fn title_block(text: &str, width: f32, disabled: bool) -> (El, f32) {
    let lines = wrap_to_width(text, TITLE_FS_PX, width, false);
    let height = lines.len() as f32 * TITLE_LINE_H_PX;
    let mut title = col().size(Size::Fixed(width), Size::Fixed(height));
    for line in lines {
        // The box is the line's own width: a title that ends in an ellipsis is not a cut one.
        let line_w = (text_width_px(&line, TITLE_FS_PX, false) + 1.0).min(width);
        title = title.child(
            El::text(
                line,
                TITLE_FS_PX,
                if disabled { muted() } else { fg_body() },
            )
            .size(Size::Fixed(line_w), Size::Fixed(TITLE_LINE_H_PX)),
        );
    }
    (title, height)
}

/// One action row, `inner_w` wide (inside its card): title, chip line, chords.
pub(in crate::view) fn shortcut_row(
    state: &State,
    shortcut: &ShortcutRow,
    inner_w: f32,
    kp: &str,
) -> El {
    let id = shortcut.id;
    let slug = |part: &str| format!("{kp}settings.shortcut.{id}.{part}");
    let editing = shortcut.recording;
    let count = shortcut.chords.len();
    let disabled = shortcut.modified && count == 0;
    let title_text = tr(shortcut.title);

    // Chip line: scope chip, state chips, then the description.
    let mut chips = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CHIP_H))
        .gap(SPACE_SM)
        .align(Align::Center);
    let mut used = 0.0_f32;
    let push_chip = |chips: El, used: &mut f32, el: El| -> El {
        *used += fixed_w(&el) + 6.0;
        chips.child(el)
    };
    let terminal_icon = crate::icons::svg(crate::icons::AppIcon::Terminal);
    let scope_icon = (shortcut.category == ShortcutCategory::Terminal).then_some(terminal_icon);
    chips = push_chip(
        chips,
        &mut used,
        shortcut_pill(&tr(shortcut.scope.title()), scope_icon, muted()),
    );
    if shortcut.fixed {
        chips = push_chip(
            chips,
            &mut used,
            shortcut_pill(&tr("settings.shortcuts_built_in"), None, muted()),
        );
    }
    if disabled {
        chips = push_chip(
            chips,
            &mut used,
            shortcut_pill(&tr("settings.disabled_2"), None, muted()),
        );
    } else if shortcut.modified {
        chips = push_chip(
            chips,
            &mut used,
            shortcut_pill(&tr("settings.shortcuts_filter_modified"), None, fg_text()),
        );
    }
    let desc = fit_text(
        &description(shortcut),
        11.0,
        (inner_w - used).max(0.0),
        false,
    );
    // The "Anywhere" chip already says what "Global shortcut" would.
    let repeats_scope =
        shortcut.scope == ShortcutScope::Global && shortcut.category == ShortcutCategory::Global;
    if inner_w - used > 48.0 && !repeats_scope {
        chips =
            chips.child(El::text(desc, FS_TINY, dim()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }

    // Chord controls.
    let mut controls: Vec<El> = Vec::new();
    if shortcut.fixed {
        for parts in &shortcut.parts {
            controls.push(
                row()
                    .size(Size::Fixed(caps_width(parts)), Size::Fixed(CAP_H))
                    .gap(SPACE_XS)
                    .align(Align::Center)
                    .children(caps(parts)),
            );
        }
    } else {
        controls.push(menu_button(state, kp, shortcut));
        for slot in 0..count {
            controls.push(recorder(
                state,
                shortcut,
                slot,
                &slug(&slot.to_string()),
                editing == Some(slot),
            ));
        }
        match editing {
            Some(slot) if slot >= count => {
                controls.push(recorder(state, shortcut, slot, &slug("new"), true));
            }
            None if count == 0 => {
                let label = tr(if shortcut.modified {
                    "settings.disabled_2"
                } else {
                    "settings.unassigned"
                });
                let width = text_width_px(&label, FS_SMALL, false) + 1.0;
                controls.push(
                    El::text(label, FS_SMALL, dim()).size(Size::Fixed(width), Size::Fixed(16.0)),
                );
            }
            _ => {}
        }
        if editing.is_none() && count == 0 && shortcut.restorable {
            let label = tr("settings.shortcuts_enable_shortcut");
            let width = (text_width_px(&label, FS_SMALL, false).ceil() + 24.0).max(46.0);
            controls.push(
                small_button(state, &label, &slug("enable"), width)
                    .label(format!("{label} {title_text}"))
                    .on_press(move |s: &mut State| s.enable_shortcut(id)),
            );
        }
        if editing.is_none() {
            if count == 0 {
                let icon = crate::icons::svg(crate::icons::AppIcon::Plus);
                controls.push(crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        &slug("add"),
                        &fmt("settings.add_shortcut_for_name", &[("name", &title_text)]),
                        icon,
                    )
                    .icon_size(ICON_SM)
                    .ink(muted())
                    .fill(if is_hovered(state, &slug("add")) {
                        t().accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(RADIUS_MD),
                    move |s: &mut State| s.start_shortcut_recording(id, count),
                ));
            }
        } else if shortcut.pending.is_none() {
            // A pending conflict brings its own Cancel beside Swap and Reassign.
            let label = tr("common.cancel");
            let width = (text_width_px(&label, FS_SMALL, false).ceil() + 24.0).max(46.0);
            controls.push(
                small_button(state, &label, &slug("cancel"), width)
                    .label(fmt(
                        "settings.cancel_recording_for_name",
                        &[("name", &title_text)],
                    ))
                    .on_press(|s: &mut State| s.cancel_shortcut_recording()),
            );
        }
    }
    // The chords sit on the title line while the title keeps room beside them; a long chord
    // list, a recorder or a narrow pane puts them on their own line.
    let controls_w = controls.iter().map(fixed_w).sum::<f32>()
        + CONTROL_GAP * controls.len().saturating_sub(1) as f32;
    let title_w = inner_w - controls_w - TITLE_KEYS_GAP;
    let inline = editing.is_none() && title_w >= MIN_INLINE_TITLE_W;
    let (block, block_h) = controls_block(controls, if inline { controls_w } else { inner_w });
    let (title, title_h) = if inline {
        title_block(&title_text, title_w, disabled)
    } else {
        title_block(&title_text, inner_w, disabled)
    };
    let head_h = if inline {
        title_h.max(block_h)
    } else {
        title_h
    };

    // Hint under the chords: conflict prompt, refusal, recorder hint, clash note.
    let hint = hint_text(shortcut);
    let hint_lines: Vec<String> = hint
        .as_ref()
        .map(|(text, _)| wrap_to_width(text, FS_SMALL, inner_w, false))
        .unwrap_or_default();
    let hint_h = if hint.is_some() {
        6.0 + hint_lines.len() as f32 * HINT_LINE_H
            + if shortcut.pending.is_some() {
                6.0 + 24.0
            } else {
                0.0
            }
    } else {
        0.0
    };
    let height = ROW_PAD_TOP
        + head_h
        + TITLE_CHIP_GAP
        + CHIP_H
        + if inline { 0.0 } else { CHIP_KEYS_GAP + block_h }
        + hint_h
        + ROW_PAD_BOTTOM;
    let row_key = slug("row");
    let row_hovered = is_hovered(state, &row_key);
    let row_prefix = format!("{kp}settings.shortcut.{id}.");
    let row_focus = state
        .keyboard_focused_key()
        .is_some_and(|focused| focused.starts_with(&row_prefix));
    let mut out = col()
        .key(row_key)
        .size(Size::Fixed(inner_w), Size::Fixed(height))
        .radius(RADIUS_MD)
        .fill(if row_hovered || row_focus {
            let m = t().muted_foreground;
            wash(m, 22)
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
        .padding(edges4(0.0, ROW_PAD_TOP, 0.0, ROW_PAD_BOTTOM));
    out = if inline {
        out.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(head_h))
                .gap(TITLE_KEYS_GAP)
                .align(Align::Center)
                .child(title)
                .child(block),
        )
        .child(blank(TITLE_CHIP_GAP))
        .child(chips)
    } else {
        out.child(title)
            .child(blank(TITLE_CHIP_GAP))
            .child(chips)
            .child(blank(CHIP_KEYS_GAP))
            .child(block)
    };
    if let Some((_, color)) = hint {
        let mut text_block = col().size(
            Size::Fixed(inner_w),
            Size::Fixed(hint_lines.len() as f32 * HINT_LINE_H),
        );
        for line in hint_lines {
            text_block = text_block.child(
                El::text(line, FS_SMALL, color).size(Size::Grow(1.0), Size::Fixed(HINT_LINE_H)),
            );
        }
        out = out.child(blank(6.0)).child(text_block);
        if let Some(pending) = &shortcut.pending {
            out = out
                .child(blank(6.0))
                .child(conflict_buttons(state, kp, id, pending));
        }
    }
    out
}
