//! The context-menu overlay. Rows, enabled state and the active (keyboard or hovered) row all
//! come from the state's shared menu model (`State::context_menu_entries`, `InputView::
//! context_menu_cursor`); this file only draws them and exposes the menu to assistive tech.
//!
//! Accessibility: the panel is `role=menu`, each row `role=menuitem`. Radix moves DOM focus to the
//! active item (`aria-activedescendant` for a screen reader); Lumen has no app-set focus, so the
//! roving focus is expressed the same way a roving tabindex is: while a row is active only that
//! row is focusable, so the accessibility signature changes with the active row.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{MenuAction, MenuCursor, MenuEntry, TabAction, TerminalAction};
use crate::theme_tokens::{dense, fg_u8};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_BODY, FS_CAPTION, MENU_SCRIM_ALPHA, RADIUS_MD, dim};
use crate::view::widgets::{overlay_root, popover_surface, scrim};
use lumen_framework::AccessInfo;

/// `menuSeparatorVariants` default density: `h-px` with `my-[6px]`.
fn separator_h() -> f32 {
    dense(16.0, 8.0)
}
/// `menu-surface.ts` `p-[6px]` plus the 1px border folded into the padding.
fn panel_pad() -> f32 {
    dense(8.0, 4.0)
}
fn row_h() -> f32 {
    dense(28.0, 24.0)
}
const MENU_MIN_W: f32 = 176.0;
const MENU_MAX_W: f32 = 360.0;
/// Radix `alignOffset = -5` levels the first submenu row with its trigger.
const SUB_ALIGN: f32 = -4.0;

pub(super) fn context_menu_overlay(state: &State) -> Option<El> {
    let menu = state.input().context_menu?;
    let width = state.panels().viewport.0.max(1.0);
    let height = state.panels().viewport.1.max(1.0);
    let rows = state.context_menu_entries(menu.key.as_deref().unwrap_or(""));
    let cursor = state.input().context_menu_cursor;
    let root_w = menu_width(state, &rows);
    let x = menu.x.clamp(6.0, (width - root_w - 6.0).max(6.0));
    let y = menu
        .y
        .clamp(6.0, (height - panel_height(&rows) - 6.0).max(6.0));
    let mut wrapper = overlay_root(width, height).child(scrim(
        "context.scrim",
        &tr("context_menu.dismiss"),
        width,
        height,
        MENU_SCRIM_ALPHA,
        |s: &mut State| s.close_context_menu(),
    ));
    // One panel per open level: the menu, then each submenu to the right of its trigger row.
    let mut menu_label = tr("context_menu.menu");
    let (mut level_rows, mut level_w, mut left, mut top) = (rows.as_slice(), root_w, x, y);
    let mut level = 0;
    loop {
        wrapper = wrapper.child(
            panel(state, level_rows, level, cursor, &menu_label, level_w).absolute(left, top),
        );
        menu_label = tr_args(
            "context_menu.submenu",
            &[(
                "title",
                Arg::Str(&parent_label(level_rows, cursor.active(level))),
            )],
        );
        let Some(active) = cursor.active(level) else {
            break;
        };
        let Some(parent) = level_rows.get(active).filter(|r| !r.submenu.is_empty()) else {
            break;
        };
        if level + 1 >= cursor.depth() {
            break;
        }
        top += row_top(level_rows, active) + SUB_ALIGN;
        let next_w = menu_width(state, &parent.submenu);
        left = (left + level_w - 2.0).min((width - next_w - 6.0).max(6.0));
        level_w = next_w;
        level_rows = &parent.submenu;
        level += 1;
    }
    Some(wrapper)
}

/// Label of the row that opens the next level (its submenu's accessible name).
fn parent_label(rows: &[MenuEntry], active: Option<usize>) -> String {
    active
        .and_then(|index| rows.get(index))
        .map(|row| row.label.clone())
        .unwrap_or_default()
}

fn panel_height(rows: &[MenuEntry]) -> f32 {
    let separators = rows.iter().filter(|row| row.separator_before).count() as f32;
    2.0 * panel_pad() + rows.len() as f32 * row_h() + separators * separator_h()
}

/// Distance from the panel top to the top of row `index`.
fn row_top(rows: &[MenuEntry], index: usize) -> f32 {
    rows.iter().take(index + 1).fold(panel_pad(), |top, row| {
        top + if row.separator_before {
            separator_h()
        } else {
            0.0
        }
    }) + index as f32 * row_h()
}

/// Content-sized menu width: widest row (label + shortcut + chevron) plus paddings, clamped.
fn menu_width(state: &State, rows: &[MenuEntry]) -> f32 {
    let mut widest = 0.0_f32;
    for row in rows {
        let label_w = text_width_px(&row.label, FS_BODY, false);
        let shortcut_w = {
            let shortcut = shortcut_hint(state, &row.action);
            if shortcut.is_empty() {
                0.0
            } else {
                text_width_px(&shortcut, FS_CAPTION, false) + 8.0
            }
        };
        let chevron_w = if row.submenu.is_empty() { 0.0 } else { 22.0 };
        widest = widest.max(label_w + shortcut_w + chevron_w + 48.0);
    }
    ((widest / 8.0).ceil() * 8.0).clamp(MENU_MIN_W, MENU_MAX_W)
}

fn panel(
    state: &State,
    rows: &[MenuEntry],
    level: usize,
    cursor: MenuCursor<'_>,
    label: &str,
    panel_w: f32,
) -> El {
    let has_next = level + 1 < cursor.depth();
    // menu-surface.ts `rounded-[12px] border p-[6px]` around 26px rows (menu-item.ts:21): the
    // 1px border adds 2px; Lumen borders paint only, so it is folded into the padding.
    let mut list = popover_surface(format!("context.menu.{level}"))
        .role("menu")
        .label(label.to_owned())
        .padding(Edges::all(panel_pad()))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_height(rows)));
    let active = cursor.active(level);
    for (index, entry) in rows.iter().enumerate() {
        if entry.separator_before {
            list = list.child(menu_separator());
        }
        list = list.child(menu_row(
            state, entry, level, index, active, has_next, panel_w,
        ));
    }
    list
}

/// `bg-menu-separator h-px -mx-[6px] my-[6px]`: full-width line between menu groups.
fn menu_separator() -> El {
    let line = if t().dark {
        Color::rgba(255, 255, 255, 25)
    } else {
        Color::rgba(0, 0, 0, 18)
    };
    col()
        .size(Size::Grow(1.0), Size::Fixed(separator_h()))
        .justify(Justify::Center)
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)).fill(line))
}

/// Shortcut label for a menu action that has a keymap chord. Empty when the action has none.
fn shortcut_hint(state: &State, action: &MenuAction) -> String {
    let id = match action {
        MenuAction::CloseTab(_) => "tab.close",
        MenuAction::SplitTab { axis, .. } => match axis {
            lumen_core::dock::SplitAxis::Horizontal => "terminal.splitRight", // i18n-ignore
            lumen_core::dock::SplitAxis::Vertical => "terminal.splitDown",    // i18n-ignore
        },
        MenuAction::Tab(TabAction::Rename { .. }) => "tab.rename",
        MenuAction::Tab(TabAction::Move { delta, .. }) => {
            if *delta < 0 {
                "tab.moveLeft" // i18n-ignore
            } else {
                "tab.moveRight" // i18n-ignore
            }
        }
        MenuAction::Tab(TabAction::Reopen) => "tab.reopenClosed", // i18n-ignore
        MenuAction::ToggleSidebar => "sidebar.toggle",
        MenuAction::ToggleInspector => "inspector.toggle",
        MenuAction::NewSession => "session.new",
        MenuAction::OpenSettings => "app.settings",
        MenuAction::Terminal(TerminalAction::Copy) => "edit.copy",
        MenuAction::Terminal(TerminalAction::Paste) => "edit.paste",
        MenuAction::Terminal(TerminalAction::SelectAll) => "edit.selectAll", // i18n-ignore
        _ => return String::new(),
    };
    state.shortcut_label(id)
}

/// One 26px menu row. Pressing an enabled row runs its action (which closes the menu).
#[allow(
    clippy::too_many_arguments,
    reason = "menu row carries its level, index and state"
)]
fn menu_row(
    state: &State,
    entry: &MenuEntry,
    level: usize,
    index: usize,
    active: Option<usize>,
    has_next: bool,
    panel_w: f32,
) -> El {
    let item_key = if level == 0 {
        format!("context.item.{index}")
    } else {
        format!("context.sub.{level}.item.{index}")
    };
    // The pointer moves the active row (state), so one fill serves hover and keyboard.
    let highlighted = entry.enabled && active == Some(index);
    // `data-[variant=destructive]`: destructive text, `focus:bg-destructive/10` (20 in dark);
    // `data-[disabled]:opacity-40`.
    let base = if entry.destructive {
        t().destructive
    } else {
        t().popover_foreground
    };
    let text_color = if entry.enabled {
        base
    } else {
        Color::rgba(
            base.r,
            base.g,
            base.b,
            (f32::from(base.a) * 0.4).round() as u8,
        )
    };
    let shortcut = shortcut_hint(state, &entry.action);
    let shortcut_w = if shortcut.is_empty() {
        0.0
    } else {
        text_width_px(&shortcut, FS_CAPTION, false) + 1.0
    };
    let chevron_w = if entry.submenu.is_empty() { 0.0 } else { 22.0 };
    let label_budget =
        (panel_w - 2.0 * panel_pad() - 20.0 - shortcut_w - chevron_w - 8.0).max(40.0);
    let shown_label = fit_text(&entry.label, FS_BODY, label_budget, false);
    let label_w = text_width_px(&shown_label, FS_BODY, false) + 1.0;
    let mut item = row()
        .key(item_key)
        .role("menuitem")
        .label(entry.label.as_str())
        .access({
            let info = AccessInfo::default().with_disabled(!entry.enabled);
            if entry.submenu.is_empty() {
                info
            } else {
                // A submenu trigger reports whether its submenu is open (it is when the next level
                // is open, i.e. this row is the active one with a level after it).
                info.with_expanded(active == Some(index) && has_next)
            }
        })
        // Roving focus: with an active row only it is focusable; before the first key all are.
        .focusable(entry.enabled && active.is_none_or(|current| current == index))
        .size(Size::Grow(1.0), Size::Fixed(row_h()))
        .radius(RADIUS_MD)
        .padding(Edges::xy(10.0, 0.0))
        .align(Align::Center)
        .child(
            El::text(shown_label, FS_BODY, text_color)
                .size(Size::Fixed(label_w), Size::Fixed(18.0)),
        );
    if entry.enabled {
        let action = entry.action.clone();
        item = item.on_press(move |s: &mut State| s.run_menu_action(action.clone()));
    }
    if !shortcut.is_empty() || !entry.submenu.is_empty() {
        item = item.child(row().size(Size::Grow(1.0), Size::Fixed(1.0)));
    }
    if !shortcut.is_empty() {
        let shortcut_base = dim();
        let shortcut_color = if entry.enabled {
            shortcut_base
        } else {
            Color::rgba(
                shortcut_base.r,
                shortcut_base.g,
                shortcut_base.b,
                (f32::from(shortcut_base.a) * 0.4).round() as u8,
            )
        };
        item = item.child(
            El::text(shortcut, FS_CAPTION, shortcut_color)
                .fit_content()
                .height(Size::Fixed(18.0)),
        );
    }
    if !entry.submenu.is_empty() {
        let chevron = Color::rgba(
            text_color.r,
            text_color.g,
            text_color.b,
            (f32::from(text_color.a) * 0.7).round() as u8,
        );
        item = item.child(El::icon(icons::svg(AppIcon::ChevronRight), 14.0, chevron));
    }
    if highlighted {
        item = item.fill(if entry.destructive {
            let d = t().destructive;
            Color::rgba(d.r, d.g, d.b, if t().dark { 51 } else { 26 })
        } else if t().dark {
            fg_u8(36)
        } else {
            Color::rgba(0, 0, 0, 20)
        });
    }
    item
}
