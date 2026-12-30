//! The context-menu overlay. Rows, enabled state and the active (keyboard or hovered) row all
//! come from the state's shared menu model (`State::context_menu_entries`, `InputView::
//! context_menu_cursor`); this file only draws them and exposes the menu to assistive tech.
//!
//! Accessibility: the panel is `role=menu`, each row `role=menuitem`. Radix moves DOM focus to the
//! active item (`aria-activedescendant` for a screen reader); Lumen has no app-set focus, so the
//! roving focus is expressed the same way a roving tabindex is: while a row is active only that
//! row is focusable, so the accessibility signature changes with the active row.

use crate::theme_tokens::HAIRLINE;
use crate::view::theme::{Elevation, RADIUS_CARD};
use crate::view::theme::{ICON_MD, ICON_MD_PLUS};
use crate::view::widgets::menu::MenuItem;

use crate::state::{MenuAction, MenuCursor, MenuEntry, TabAction, TerminalAction};
use crate::theme_tokens::dense;
use crate::view::i18n::{lang, tr, tr_args};
use crate::view::menu_icons;
use crate::view::prelude::*;
use crate::view::text::text_width_px;
use crate::view::theme::{FS_SMALL, MENU_SCRIM_ALPHA};
use crate::view::widgets::{
    ScrollThumb, elevate, overlay_root, popover_surface, scrim, scroll_thumb, thumb_len,
};
use lumen_i18n::Arg;

/// `menuSeparatorVariants`: `h-px` with `my-[6px]` (`my-[5px]` compact).
fn group_gap() -> f32 {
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
const ICON_PX: f32 = ICON_MD_PLUS;
const ROW_GAP: f32 = 8.0;
const ROW_PAD_X: f32 = 10.0;
/// `MENU_SHORTCUT_CLASS` `pl-4`.
const SHORTCUT_GAP: f32 = 16.0;
/// `MENU_SUB_TRIGGER_CHEVRON_CLASS` `size-3.5`.
const CHEVRON_PX: f32 = ICON_MD;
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
    // The inspector's overflow menu carries its button's right edge in `x`.
    let right_aligned = menu
        .key
        .as_deref()
        .is_some_and(|key| key.starts_with("inspector.tabs.more:"));
    let left = if right_aligned {
        menu.x - root_w
    } else {
        menu.x
    };
    let x = left.clamp(6.0, (width - root_w - 6.0).max(6.0));
    // A menu taller than the window keeps a 6px margin and scrolls.
    let root_h = panel_height(&rows).min((height - 12.0).max(row_h() + 2.0 * panel_pad()));
    let y = menu.y.clamp(6.0, (height - root_h - 6.0).max(6.0));
    let scrolled = if root_h < panel_height(&rows) {
        let active = cursor.active(0).map(|index| {
            let top = row_top(&rows, index) - panel_pad();
            (top, top + row_h())
        });
        state.report_menu_extent(
            panel_height(&rows) - 2.0 * panel_pad(),
            root_h - 2.0 * panel_pad(),
            active,
        )
    } else {
        0.0
    };
    let mut wrapper = overlay_root(width, height).child(scrim(
        "context.scrim",
        &tr("context_menu.dismiss"),
        width,
        height,
        MENU_SCRIM_ALPHA,
        |s: &mut State| s.close_context_menu(),
    ));
    let shadowed = |wrapper: El, left: f32, top: f32, w: f32, panel_h: f32| {
        // `shadow-[0_12px_32px_rgba(0,0,0,0.45)]` behind the 12px-radius surface.
        elevate(Elevation::Popover, left, top, w, panel_h, RADIUS_CARD)
            .into_iter()
            .fold(wrapper, El::child)
    };
    // One panel per open level: the menu, then each submenu to the right of its trigger row.
    let mut menu_label = tr("context_menu.menu");
    let (mut level_rows, mut level_w, mut left, mut top) = (rows.as_slice(), root_w, x, y);
    let mut level = 0;
    loop {
        let full_h = panel_height(level_rows);
        let (panel_h, offset) = if level == 0 {
            (root_h, scrolled)
        } else {
            (full_h, 0.0)
        };
        wrapper = shadowed(wrapper, left, top, level_w, panel_h);
        let mut shown = panel(state, level_rows, level, cursor, &menu_label, level_w);
        if panel_h < full_h {
            shown = scrolling(shown, level_w, panel_h, full_h, offset);
        }
        wrapper = wrapper.child(shown.absolute(left, top));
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
        top += row_top(level_rows, active) - offset + SUB_ALIGN;
        top = top.clamp(6.0, (height - panel_height(&parent.submenu) - 6.0).max(6.0));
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
    lumen_i18n::id_for_source(label)
        .map_or_else(|| label.to_owned(), |id| lumen_i18n::text(lang(), id))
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
    2.0 * panel_pad() + rows.len() as f32 * row_h() + separators * group_gap()
}

/// The panel `list` of `full_h` cut to `view_h`: its rows move by `offset` under the border.
fn scrolling(mut list: El, width: f32, view_h: f32, full_h: f32, offset: f32) -> El {
    let rows_h = full_h - 2.0 * panel_pad();
    let rows_view = view_h - 2.0 * panel_pad();
    let inner = width - 2.0;
    let rows = col()
        .size(Size::Fixed(inner), Size::Fixed(rows_h))
        .children(std::mem::take(&mut list.children));
    let thumb_h = thumb_len(rows_view, rows_view, rows_h);
    let thumb_y = (rows_view - thumb_h) * (offset / (rows_h - rows_view));
    list.size(Size::Fixed(width), Size::Fixed(view_h)).child(
        col()
            .size(Size::Fixed(inner), Size::Fixed(rows_view))
            .clip()
            .child(rows.absolute(0.0, -offset))
            .child(scroll_thumb(
                ScrollThumb::Sleek,
                inner - 6.0,
                0.0,
                rows_view,
                thumb_h,
                thumb_y,
            )),
    )
}

/// Distance from the panel top to the top of row `index`.
fn row_top(rows: &[MenuEntry], index: usize) -> f32 {
    rows.iter().take(index + 1).fold(panel_pad(), |top, row| {
        top + if row.separator_before {
            group_gap()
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
        let chevron_w = if row.submenu.is_empty() && !row.checked {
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
        .padding(Edges::xy(HAIRLINE, panel_pad()))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_height(rows)));
    let active = cursor.active(level);
    for (index, entry) in rows.iter().enumerate() {
        if entry.separator_before {
            list = list.child(crate::view::widgets::menu::menu_separator(group_gap()));
        }
        // The side padding sits on a wrapper so separators can run to the border (`-mx-[6px]`).
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(row_h()))
                .padding(Edges::xy(SIDE_PAD - 1.0, 0.0))
                .child(entry_row(
                    state, entry, level, index, active, has_next, panel_w,
                )),
        );
    }
    list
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
fn entry_row(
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
    let full_label = row_label(&entry.label);
    let shortcut = shortcut_hint(state, &entry.action);
    let mut item = MenuItem::new(
        item_key,
        &full_label,
        panel_w - 2.0 * SIDE_PAD,
        row_h(),
        FS_SMALL,
    )
    .icon(menu_icons::action_icon(state, &entry.action), ICON_PX)
    .shortcut(&shortcut)
    .destructive(entry.destructive)
    .enabled(entry.enabled)
    .checked(entry.checked);
    // The pointer moves the active row (state), so one fill serves hover and keyboard. Before
    // the first key all rows are focusable.
    if let Some(current) = active {
        item = item.cursor(current == index);
    }
    if !entry.submenu.is_empty() {
        item = item.submenu(active == Some(index) && has_next);
    }
    let action = entry.action.clone();
    item.build(state, move |s: &mut State| {
        s.run_menu_action(action.clone())
    })
}
