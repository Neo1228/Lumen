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
use crate::view::i18n::{lang, tr, tr_args};
use crate::view::menu_icons;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_SMALL, MENU_SCRIM_ALPHA, RADIUS_MD};
use crate::view::widgets::{drop_shadow, overlay_root, popover_surface, scrim};
use lumen_framework::AccessInfo;

/// `menuSeparatorVariants`: `h-px` with `my-[6px]` (`my-[5px]` compact).
fn separator_h() -> f32 {
    dense(13.0, 11.0)
}
/// `menu-surface.ts` `p-[6px]` plus the 1px border folded into the padding.
const PANEL_PAD: f32 = 7.0;
/// Row inset from the panel edge: the 6px of `p-[6px]` and the 1px border, widened to the 8px step.
const SIDE_PAD: f32 = 8.0;
fn panel_pad() -> f32 {
    PANEL_PAD
}
/// `menu-item.ts` `ROW_DENSITY`: `py-[5px]` around a 16px line (compact `py-1`: 24px).
fn row_h() -> f32 {
    dense(24.0, 22.0)
}
/// `min-w-52` of the context menu root, `min-w-[11rem]` of a submenu.
const MENU_MIN_W: f32 = 208.0;
const SUB_MIN_W: f32 = 176.0;

/// `ROW_ICON` `size-[15px]`, `gap-2` to the label, `px-2.5` row padding.
const ICON_PX: f32 = 15.0;
const ROW_GAP: f32 = 8.0;
const ROW_PAD_X: f32 = 10.0;
/// `MENU_SHORTCUT_CLASS` `pl-4`.
const SHORTCUT_GAP: f32 = 16.0;
/// `MENU_SUB_TRIGGER_CHEVRON_CLASS` `size-3.5`.
const CHEVRON_PX: f32 = 14.0;
/// Radix `alignOffset = -5` levels the first submenu row with its trigger.
const SUB_ALIGN: f32 = -5.0;

pub(super) fn context_menu_overlay(state: &State) -> Option<El> {
    let menu = state.input().context_menu?;
    let width = state.panels().viewport.0.max(1.0);
    let max_w = (width - 16.0).max(MENU_MIN_W);
    let height = state.panels().viewport.1.max(1.0);
    let rows = state.context_menu_entries(menu.key.as_deref().unwrap_or(""));
    let cursor = state.input().context_menu_cursor;
    let root_w = menu_width(state, &rows, MENU_MIN_W, max_w);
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
    let shadowed = |wrapper: El, left: f32, top: f32, w: f32, rows: &[MenuEntry]| {
        // `shadow-[0_12px_32px_rgba(0,0,0,0.45)]` behind the 12px-radius surface.
        drop_shadow(
            left,
            top,
            w,
            panel_height(rows),
            12.0,
            12.0,
            32.0,
            (0.45, 0.10),
        )
        .into_iter()
        .fold(wrapper, El::child)
    };
    // One panel per open level: the menu, then each submenu to the right of its trigger row.
    let mut menu_label = tr("context_menu.menu");
    let (mut level_rows, mut level_w, mut left, mut top) = (rows.as_slice(), root_w, x, y);
    let mut level = 0;
    loop {
        wrapper = shadowed(wrapper, left, top, level_w, level_rows);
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
        let next_w = menu_width(state, &parent.submenu, SUB_MIN_W, max_w);
        left = (left + level_w - 7.0).min((width - next_w - 6.0).max(6.0));
        level_w = next_w;
        level_rows = &parent.submenu;
        level += 1;
    }
    Some(wrapper)
}

/// The row label in the frame's language: menu rows carry stable English text, and the catalog
/// owns the translations keyed by that text. Text without a catalog entry (app names, paths)
/// stays as it is.
fn row_label(label: &str) -> String {
    crate::state::i18n::id_for_source(label).map_or_else(
        || label.to_owned(),
        |id| crate::state::i18n::text(lang(), id),
    )
}

/// Label of the row that opens the next level (its submenu's accessible name).
fn parent_label(rows: &[MenuEntry], active: Option<usize>) -> String {
    active
        .and_then(|index| rows.get(index))
        .map(|row| row_label(&row.label))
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

/// Content-sized menu width: widest row (icon + label + shortcut + chevron) plus paddings,
/// never below the menu's `min-w`.
fn menu_width(state: &State, rows: &[MenuEntry], min_w: f32, max_w: f32) -> f32 {
    let mut widest = 0.0_f32;
    for row in rows {
        let label_w = text_width_px(&row_label(&row.label), FS_SMALL, false);
        let shortcut_w = {
            let shortcut = shortcut_hint(state, &row.action);
            if shortcut.is_empty() {
                0.0
            } else {
                text_width_px(&shortcut, FS_SMALL, false) + SHORTCUT_GAP
            }
        };
        let chevron_w = if row.submenu.is_empty() {
            0.0
        } else {
            CHEVRON_PX + ROW_GAP
        };
        widest = widest.max(
            label_w + shortcut_w + chevron_w + ICON_PX + ROW_GAP + 2.0 * ROW_PAD_X + 2.0 * SIDE_PAD,
        );
    }
    widest.ceil().clamp(min_w, max_w.max(min_w))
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
    let key = format!("context.menu.{level}");
    let mut list = popover_surface(key.clone())
        // A submenu opens to the right of its trigger row and slides in from there.
        .enter(crate::view::widgets::enter::context_menu(
            &key,
            if level == 0 {
                crate::view::widgets::enter::Side::Bottom
            } else {
                crate::view::widgets::enter::Side::Right
            },
        ))
        .role("menu")
        .label(label.to_owned())
        .padding(Edges::xy(1.0, panel_pad()))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_height(rows)));
    let active = cursor.active(level);
    for (index, entry) in rows.iter().enumerate() {
        if entry.separator_before {
            list = list.child(menu_separator());
        }
        // The side padding sits on a wrapper so separators can run to the border (`-mx-[6px]`).
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(row_h()))
                .padding(Edges::xy(SIDE_PAD - 1.0, 0.0))
                .child(menu_row(
                    state, entry, level, index, active, has_next, panel_w,
                )),
        );
    }
    list
}

/// `bg-menu-separator h-px -mx-[6px] my-[6px]`: full-width line between menu groups.
fn menu_separator() -> El {
    let line = if t().dark {
        Color::rgba(255, 255, 255, 26)
    } else {
        Color::rgba(0, 0, 0, 18)
    };
    // `-mx-[6px]`: the line runs to the inner edge of the border.
    col()
        .size(Size::Grow(1.0), Size::Fixed(separator_h()))
        .justify(Justify::Center)
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)).fill(line))
}

/// Shortcut label for a menu action that has a keymap chord. Empty when the action has none.
fn shortcut_hint(state: &State, action: &MenuAction) -> String {
    let id = match action {
        MenuAction::CloseTab(_) | MenuAction::CloseEditorTab(_) => "tab.close",
        MenuAction::TogglePinEditorTab(_) | MenuAction::Tab(TabAction::Pin { .. }) => {
            "tab.togglePin" // i18n-ignore
        }
        MenuAction::ReopenClosedEditorTab => "tab.reopenClosed", // i18n-ignore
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
        MenuAction::RemoveWorkspace(_) => "workspace.delete",
        MenuAction::ToggleSidebar => "sidebar.toggle",
        MenuAction::ToggleInspector => "inspector.toggle",
        MenuAction::NewSession => "session.new",
        MenuAction::OpenTerminalTab => "tab.newTerminal", // i18n-ignore
        MenuAction::OpenSettings => "app.settings",
        MenuAction::Terminal(TerminalAction::Copy) => "edit.copy",
        MenuAction::Terminal(TerminalAction::Paste) => "edit.paste",
        MenuAction::Terminal(TerminalAction::SelectAll) => "edit.selectAll", // i18n-ignore
        MenuAction::CopyPath(_) => "fileExplorer.copyPath",                  // i18n-ignore
        MenuAction::CopyRelativePath(_) => "fileExplorer.copyRelativePath",  // i18n-ignore
        MenuAction::DeleteTargets { .. } => "fileExplorer.delete",           // i18n-ignore
        MenuAction::RenamePath(_) => {
            return if cfg!(target_os = "macos") {
                "\u{21a9}".to_owned()
            } else {
                "Enter".to_owned()
            };
        }
        MenuAction::FindInFolder(_) => "editor.findInFiles", // i18n-ignore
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
        text_width_px(&shortcut, FS_SMALL, false) + 1.0
    };
    let chevron_w = if entry.submenu.is_empty() {
        0.0
    } else {
        CHEVRON_PX + ROW_GAP
    };
    let label_budget = (panel_w
        - 2.0 * SIDE_PAD
        - 2.0 * ROW_PAD_X
        - ICON_PX
        - ROW_GAP
        - shortcut_w
        - if shortcut.is_empty() {
            0.0
        } else {
            SHORTCUT_GAP
        }
        - chevron_w)
        .max(40.0);
    let full_label = row_label(&entry.label);
    let shown_label = fit_text(&full_label, FS_SMALL, label_budget, false);
    let label_w = text_width_px(&shown_label, FS_SMALL, false) + 1.0;
    // `[&_svg:not([class*='text-'])]:text-muted-foreground`; destructive rows draw it in the
    // row colour (`*:[svg]:text-current!`).
    let icon_color = if entry.destructive {
        text_color
    } else if entry.enabled {
        t().muted_foreground
    } else {
        Color::rgba(
            t().muted_foreground.r,
            t().muted_foreground.g,
            t().muted_foreground.b,
            (f32::from(t().muted_foreground.a) * 0.4).round() as u8,
        )
    };
    let mut item = row()
        .key(item_key)
        .role("menuitem")
        .label(full_label.clone())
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
        .padding(Edges::xy(ROW_PAD_X, 0.0))
        .gap(ROW_GAP)
        .align(Align::Center)
        .child(El::icon(
            menu_icons::action_icon(state, &entry.action),
            ICON_PX,
            icon_color,
        ))
        .child(
            El::text(shown_label, FS_SMALL, text_color)
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
        );
    if entry.enabled {
        let action = entry.action.clone();
        item = item.on_press(move |s: &mut State| s.run_menu_action(action.clone()));
    }
    if !shortcut.is_empty() || !entry.submenu.is_empty() {
        item = item.child(row().size(Size::Grow(1.0), Size::Fixed(1.0)));
    }
    if !shortcut.is_empty() {
        // `MENU_SHORTCUT_CLASS`: muted foreground at the label's size, `pl-4` from the label.
        let shortcut_color = if entry.enabled {
            t().muted_foreground
        } else {
            Color::rgba(
                t().muted_foreground.r,
                t().muted_foreground.g,
                t().muted_foreground.b,
                (f32::from(t().muted_foreground.a) * 0.4).round() as u8,
            )
        };
        item = item.child(
            El::text(shortcut, FS_SMALL, shortcut_color)
                .size(Size::Fixed(shortcut_w), Size::Fixed(16.0)),
        );
    }
    if !entry.submenu.is_empty() {
        let chevron = Color::rgba(
            text_color.r,
            text_color.g,
            text_color.b,
            (f32::from(text_color.a) * 0.7).round() as u8,
        );
        item = item.child(El::icon(
            icons::svg(AppIcon::ChevronRight),
            CHEVRON_PX,
            chevron,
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
