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
use crate::state::{MenuCursor, MenuEntry};
use crate::theme_tokens::{dense, fg_u8};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::text_width;
use crate::view::theme::{FS_BODY, MENU_SCRIM_ALPHA, RADIUS_MD};
use crate::view::widgets::{overlay_root, popover_surface, scrim};
use lumen_framework::AccessInfo;

/// `menuSeparatorVariants` default density: `h-px` with `my-[6px]`.
fn separator_h() -> f32 {
    dense(13.0, 9.0)
}
/// `menu-surface.ts` `p-[6px]` plus the 1px border folded into the padding.
fn panel_pad() -> f32 {
    dense(7.0, 5.0)
}
fn row_h() -> f32 {
    dense(26.0, 22.0)
}
const MENU_W: f32 = 208.0;
/// Radix `alignOffset = -5` levels the first submenu row with its trigger.
const SUB_ALIGN: f32 = -5.0;

pub(super) fn context_menu_overlay(state: &State) -> Option<El> {
    let menu = state.input().context_menu?;
    let width = state.panels().viewport.0.max(1.0);
    let height = state.panels().viewport.1.max(1.0);
    let rows = state.context_menu_entries(menu.key.as_deref().unwrap_or(""));
    let cursor = state.input().context_menu_cursor;
    let x = menu.x.clamp(6.0, (width - MENU_W - 6.0).max(6.0));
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
    let (mut level_rows, mut left, mut top) = (rows.as_slice(), x, y);
    let mut level = 0;
    loop {
        wrapper = wrapper.child(panel(level_rows, level, cursor, &menu_label).absolute(left, top));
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
        left = (left + MENU_W - 2.0).min((width - MENU_W - 6.0).max(6.0));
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

fn panel(rows: &[MenuEntry], level: usize, cursor: MenuCursor<'_>, label: &str) -> El {
    let has_next = level + 1 < cursor.depth();
    // menu-surface.ts `rounded-[12px] border p-[6px]` around 26px rows (menu-item.ts:21): the
    // 1px border adds 2px; Lumen borders paint only, so it is folded into the padding.
    let mut list = popover_surface(format!("context.menu.{level}"))
        .role("menu")
        .label(label.to_owned())
        .size(Size::Fixed(MENU_W), Size::Fixed(panel_height(rows)));
    let active = cursor.active(level);
    for (index, entry) in rows.iter().enumerate() {
        if entry.separator_before {
            list = list.child(menu_separator());
        }
        list = list.child(menu_row(entry, level, index, active, has_next));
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
        .padding(Edges::xy(0.0, 6.0))
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)).fill(line))
}

/// One 26px menu row. Pressing an enabled row runs its action (which closes the menu).
fn menu_row(
    entry: &MenuEntry,
    level: usize,
    index: usize,
    active: Option<usize>,
    has_next: bool,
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
    let label_w = text_width(&entry.label, FS_BODY, false) + 1.0;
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
            El::text(entry.label.clone(), FS_BODY, text_color)
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
        );
    if entry.enabled {
        let action = entry.action.clone();
        item = item.on_press(move |s: &mut State| s.run_menu_action(action.clone()));
    }
    if !entry.submenu.is_empty() {
        item = item
            .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
            .child(El::icon(
                icons::svg(AppIcon::ChevronRight),
                14.0,
                text_color,
            ));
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
