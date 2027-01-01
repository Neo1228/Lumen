//! The compact Settings select: a one-line trigger in the row and a floating list under it.
//!
//! The row builder calls [`trigger`] and, while the select is open, [`open_panel`]. The list is
//! not part of the page flow: it is parked here until the page knows where the trigger landed
//! ([`place`]) and the window root draws it above everything ([`settings_select_overlay`]).

use crate::view::theme::ICON_MD;
use std::cell::RefCell;

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::settings::fields::control_fill;
use crate::view::settings::i18n::tr;
use crate::view::text::fit_text_weight;
use crate::view::theme::{ALPHA_HOVER, ALPHA_SOFT, FS_SMALL, MENU_SCRIM_ALPHA, RADIUS_MD, RADIUS_SM, SPACE_MD, SPACE_LG, control_border, fg_text, green, muted};
use crate::view::widgets::{is_hovered, overlay_root, popover_surface, scrim};
use crate::view::theme::{FS_EMPHASIS, SPACE_XS};
use crate::view::theme::{CONTROL, CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE};
use crate::view::theme::{HAIRLINE};
use crate::view::theme::LINE_H_BODY;

/// Height of the trigger (`min-height: 28px` in the settings shell).
pub(in crate::view) const TRIGGER_H: f32 = CONTROL;
/// Width the trigger spends besides the label: 12px on both sides, the chevron and its gap. The
/// chevron is painted 14px wide; the two spare pixels match the 1px border on each side.
pub(in crate::view) const TRIGGER_CHROME_W: f32 = 12.0 + 12.0 + 16.0 + 8.0;
/// Inner chrome around the label: 12px sides, the 14px chevron and the 8px gap.
const TRIGGER_TEXT_CHROME_W: f32 = 12.0 + 12.0 + 14.0 + 8.0;
/// Chrome around an option label: 8px sides, the 8px gap and the 14px check slot.
const OPTION_TEXT_CHROME_W: f32 = 8.0 + 8.0 + 8.0 + 14.0;
/// Font of the trigger and its choices.
pub(in crate::view) const FS_TITLE: f32 = FS_EMPHASIS;
/// Height of a select that filters a page: the height of the toolbar pills beside it.
pub(in crate::view) const FILTER_TRIGGER_H: f32 = CONTROL_COMPACT;
/// Height of one choice.
const ITEM_H: f32 = CONTROL_LARGE;
/// Panel padding: 4px plus the 1px border.
const PANEL_PAD: f32 = SPACE_XS + HAIRLINE;
/// Gap between trigger and list.
const OFFSET: f32 = 4.0;
/// Narrowest choice panel.
const MIN_PANEL_W: f32 = 288.0;
/// Narrowest row action menu.
const MENU_MIN_PANEL_W: f32 = 176.0;

/// What choosing an entry does.
pub(in crate::view) type ChoiceAction = std::sync::Arc<dyn Fn(&mut State) + Send + Sync>;

/// One choice of an open select.
pub(in crate::view) struct Entry {
    pub(in crate::view) label: String,
    pub(in crate::view) key: String,
    pub(in crate::view) selected: bool,
    pub(in crate::view) action: ChoiceAction,
}

struct Pending {
    trigger_key: String,
    title: String,
    trigger_w: f32,
    entries: Vec<Entry>,
    cursor: Option<usize>,
    hovered: Option<usize>,
}

thread_local! {
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    static READY: RefCell<Option<El>> = const { RefCell::new(None) };
}

/// Forget what an earlier frame parked (the page calls this before it builds its rows).
pub(in crate::view) fn reset() {
    PENDING.with(|cell| cell.borrow_mut().take());
    READY.with(|cell| cell.borrow_mut().take());
}

/// The trigger button of the select `id`.
pub(in crate::view) fn trigger(
    state: &State,
    key_prefix: &str,
    id: &'static str,
    title: &str,
    selected_label: &str,
    width: f32,
    open: bool,
) -> El {
    button(
        state,
        &trigger_key(key_prefix, id),
        title,
        selected_label,
        width,
        open,
    )
    .on_press(move |s: &mut State| s.settings_toggle_select(id))
}

/// A select-shaped button that does something else than open a list here (the model row opens
/// the model picker dialog).
const SHIELD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/></svg>"#;

pub(in crate::view) fn button(
    state: &State,
    key: &str,
    title: &str,
    selected_label: &str,
    width: f32,
    open: bool,
) -> El {
    sized_button(
        state,
        key,
        title,
        selected_label,
        width,
        open,
        (FS_TITLE, TRIGGER_H),
    )
}

/// The trigger of a page filter: the type size and height of the toolbar pills in the same
/// filter rows, so one page shows one size for all of its filters.
pub(in crate::view) fn filter_button(state: &State, key: &str, label: &str, width: f32) -> El {
    sized_button(
        state,
        key,
        label,
        label,
        width,
        false,
        (FS_SMALL, FILTER_TRIGGER_H),
    )
}

fn sized_button(
    state: &State,
    key: &str,
    title: &str,
    selected_label: &str,
    width: f32,
    open: bool,
    (font, height): (f32, f32),
) -> El {
    let full_access = key.ends_with("settings.select.agent_permission")
        && selected_label == tr("permission.value.full");
    let key = key.to_owned();
    let hovered = is_hovered(state, &key);
    // A trigger too narrow for a readable run shows only its chevron; the label names it.
    let text_budget = width - TRIGGER_TEXT_CHROME_W;
    let shown = if text_budget < 28.0 {
        String::new()
    } else {
        fit_text_weight(
            selected_label,
            font,
            text_budget,
            lumen_framework::FontWeight::Medium,
        )
    };
    let mut trigger = row()
        .key(key)
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            control_fill()
        })
        .border(
            if open || hovered {
                t().ring
            } else {
                control_border()
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center);
    if full_access {
        trigger = trigger.child(El::icon(SHIELD, ICON_MD, green()));
    }
    trigger
        .child(
            El::text(shown, font, if full_access { green() } else { fg_text() })
                .medium()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER)),
        )
        .child(El::icon(
            icons::svg(AppIcon::ChevronsUpDown),
            ICON_MD,
            muted(),
        ))
}

/// A select whose choices are the menu of its own key (`State::context_menu_entries`): arrows,
/// Enter and Escape work, and the current choice carries the check mark. For pickers outside the
/// settings pages, where no page places an open list.
pub(in crate::view) fn menu_button(
    state: &State,
    key: &str,
    title: &str,
    shown: &str,
    width: f32,
) -> El {
    let menu_key = key.to_owned();
    button(state, key, title, shown, width, false)
        .access(lumen_framework::AccessInfo::default().with_menu_popup())
        .on_press(move |s: &mut State| s.open_row_menu(&menu_key))
}

/// Key of the trigger of the select `id`.
pub(in crate::view) fn trigger_key(key_prefix: &str, id: &str) -> String {
    format!("{key_prefix}settings.select.{id}")
}

/// Park the open list of select `id`; the page places it once the trigger's position is known.
pub(in crate::view) fn open_panel(
    state: &State,
    key_prefix: &str,
    id: &str,
    title: &str,
    trigger_w: f32,
    entries: Vec<Entry>,
) {
    let ui = state.settings_ui();
    ui.register_select_choices(
        entries
            .iter()
            .map(|entry| {
                (
                    entry.label.clone(),
                    entry.selected,
                    std::sync::Arc::clone(&entry.action),
                )
            })
            .collect(),
    );
    let cursor = ui.select_cursor();
    let hovered = entries
        .iter()
        .position(|entry| is_hovered(state, &entry.key));
    PENDING.with(|cell| {
        *cell.borrow_mut() = Some(Pending {
            trigger_key: trigger_key(key_prefix, id),
            title: title.to_owned(),
            trigger_w,
            entries,
            cursor,
            hovered,
        });
    });
}

/// Key of the pending list's trigger, if a select is open on this page.
pub(in crate::view) fn pending_trigger_key() -> Option<String> {
    PENDING.with(|cell| cell.borrow().as_ref().map(|p| p.trigger_key.clone()))
}

/// Place the pending list under (or, near the window bottom, over) the trigger at the window
/// rectangle `trigger` and queue it for the window overlay.
pub(in crate::view) fn place(trigger: (f32, f32, f32, f32), window: (f32, f32)) {
    let Some(pending) = PENDING.with(|cell| cell.borrow_mut().take()) else {
        return;
    };
    let (x, y, w, h) = (
        trigger.0.round(),
        trigger.1.round(),
        trigger.2.round(),
        trigger.3.round(),
    );
    // Every entry can become the selected one (medium weight), so measure the list at medium.
    let widest = pending
        .entries
        .iter()
        .map(|entry| {
            lumen_framework::render::measure_text_weight(
                &entry.label,
                FS_TITLE,
                false,
                lumen_framework::FontWeight::Medium,
            )
            .ceil()
        })
        .fold(0.0_f32, f32::max);
    let floor_w = if pending.trigger_w <= 40.0 {
        MENU_MIN_PANEL_W
    } else {
        MIN_PANEL_W
    };
    let panel_w = (widest + 2.0 * PANEL_PAD + OPTION_TEXT_CHROME_W + 1.0)
        .max(pending.trigger_w.max(floor_w))
        .min((window.0 - 16.0).max(80.0));
    // Show as many entries as fit in the window (all twelve languages on a normal window);
    // when the list is taller than the window, the visible slice follows the cursor.
    let capacity = (((window.1 - 16.0 - 2.0 * PANEL_PAD) / ITEM_H)
        .floor()
        .max(1.0)) as usize;
    let shown = pending.entries.len().min(capacity);
    let offset = pending
        .cursor
        .or(pending.hovered)
        .map_or(0, |index| (index + 1).saturating_sub(shown))
        .min(pending.entries.len().saturating_sub(shown));
    let panel_h = shown as f32 * ITEM_H + 2.0 * PANEL_PAD;
    let mut left = x + w - panel_w;
    left = left.clamp(8.0, (window.0 - panel_w - 8.0).max(8.0));
    let below = y + h + OFFSET;
    let top = if below + panel_h <= window.1 - 8.0 {
        below
    } else {
        (y - OFFSET - panel_h).max(8.0)
    };
    // A trigger scrolled out of the window still gets a list that stays on screen.
    let top = top.min((window.1 - 8.0 - panel_h).max(8.0));
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let mut panel = popover_surface(format!("{}.group", pending.trigger_key))
        .role("listbox")
        .label(pending.title.clone())
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .padding(Edges::all(PANEL_PAD))
        .absolute(left.round(), top.round());
    for (index, entry) in pending.entries.iter().enumerate().skip(offset).take(shown) {
        let highlighted = pending.cursor == Some(index) || pending.hovered == Some(index);
        let action = std::sync::Arc::clone(&entry.action);
        let weight = if entry.selected {
            lumen_framework::FontWeight::Medium
        } else {
            lumen_framework::FontWeight::Regular
        };
        let label = fit_text_weight(
            &entry.label,
            FS_TITLE,
            (inner_w - OPTION_TEXT_CHROME_W).max(24.0),
            weight,
        );
        panel = panel.child(
            row()
                .key(entry.key.clone())
                .role("option")
                .label(entry.label.clone())
                .selected(entry.selected)
                .focusable(true)
                .size(Size::Fixed(inner_w), Size::Fixed(ITEM_H))
                .radius(RADIUS_SM)
                .fill(if highlighted {
                    fg_u8(ALPHA_HOVER)
                } else if entry.selected {
                    fg_u8(ALPHA_SOFT)
                } else {
                    Color::TRANSPARENT
                })
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .on_press(move |s: &mut State| {
                    s.settings_close_select();
                    action(s);
                })
                .child(
                    El::text(label, FS_TITLE, fg_text())
                        .weight(if entry.selected {
                            lumen_framework::FontWeight::Medium
                        } else {
                            lumen_framework::FontWeight::Regular
                        })
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY)),
                )
                .child(if entry.selected {
                    El::icon(icons::svg(AppIcon::Check), ICON_MD, fg_text())
                } else {
                    row().size(Size::Fixed(14.0), Size::Fixed(14.0))
                }),
        );
    }
    let overlay = overlay_root(window.0, window.1)
        .child(scrim(
            "settings.select.scrim",
            &tr("Close menu"),
            window.0,
            window.1,
            MENU_SCRIM_ALPHA,
            |s: &mut State| s.settings_close_select(),
        ))
        .child(panel);
    READY.with(|cell| *cell.borrow_mut() = Some(overlay));
}

/// The window-level overlay of the open select, if the page placed one this frame.
pub(in crate::view) fn settings_select_overlay(state: &State) -> Option<El> {
    let overlay = READY.with(|cell| cell.borrow_mut().take());
    state.settings_ui().open_select()?;
    overlay
}
