//! The new-tab popover under the tab strip's plus button: a row of create icons, a filter field
//! and the agent launch rows with model submenus, matching the reference `TabBarNewTabMenu`.

use crate::icons::{self, AppIcon};
use crate::state::{NewTabAction, NewTabRow, NewTabRowKind};
use crate::view::field::{FieldLook, single_line_body_eased};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    FS_3XS, FS_BODY, FS_SMALL, FS_TINY, LINE_H_MICRO, LINE_H_SMALL, dim, edges, fg_text, muted,
    over,
};
use crate::view::widgets::{
    drop_shadow, fixed_label, fixed_label_medium, is_hovered, overlay_root, scrim, spacer,
};

const PANEL_W: f32 = 288.0;
const PANEL_PAD: f32 = 4.0;
const ICON_BTN_W: f32 = 36.0;
const ICON_BTN_H: f32 = 28.0;
const GEAR_W: f32 = 28.0;
const ROW_H: f32 = 36.0;
const ROW_GAP: f32 = 1.0;
const SEPARATOR_ABOVE: f32 = 6.0;
const INPUT_TOP_GAP: f32 = 8.0;
const INPUT_H: f32 = 36.0;
const INPUT_INSET_X: f32 = 16.0;
const SUB_W: f32 = 208.0;
const CORNER: f32 = 11.0;

/// Claude's starburst glyph (eight rays) drawn in the brand orange of the reference menu row.
const CLAUDE_GLYPH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 2v20"/><path d="M2 12h20"/><path d="m4.9 4.9 14.2 14.2"/><path d="m19.1 4.9-14.2 14.2"/><path d="m12 2 3 10-3 10-3-10z"/><path d="m2 12 10-3 10 3-10 3z"/></svg>"#;
const CLAUDE_ORANGE: (u8, u8, u8) = (217, 119, 87);

fn agent_glyph(id: &str, size: f32, color: Color) -> El {
    match id {
        "claude" => El::icon(
            CLAUDE_GLYPH,
            size,
            Color::rgb(CLAUDE_ORANGE.0, CLAUDE_ORANGE.1, CLAUDE_ORANGE.2),
        ),
        _ => El::icon(crate::view::shell::agent_glyphs::glyph_svg(id), size, color),
    }
}

fn input_fill() -> Color {
    if t().dark {
        over(Color::rgba(255, 255, 255, 10), t().popover)
    } else {
        t().popover
    }
}

fn input_border() -> Color {
    if t().dark {
        over(Color::rgba(255, 255, 255, 75), t().popover)
    } else {
        Color::rgb(189, 189, 189)
    }
}

fn panel_border() -> Color {
    if t().dark {
        Color::rgb(36, 36, 36)
    } else {
        Color::rgb(234, 234, 234)
    }
}

fn row_fill(hover_or_active: bool) -> Color {
    if hover_or_active {
        if t().dark {
            Color::rgba(255, 255, 255, 14)
        } else {
            Color::rgba(0, 0, 0, 14)
        }
    } else {
        Color::TRANSPARENT
    }
}

fn separator() -> El {
    let line = if t().dark {
        Color::rgba(255, 255, 255, 26)
    } else {
        Color::rgba(0, 0, 0, 18)
    };
    row().size(Size::Grow(1.0), Size::Fixed(1.0)).fill(line)
}

fn icon_row(state: &State) -> El {
    let buttons: [(NewTabAction, &'static str, &'static str, String); 4] = [
        (
            NewTabAction::NewTerminal,
            "newtab.create.terminal",
            nav_icons::TERMINAL_SQUARE,
            tr("shell.newtab.create_terminal"),
        ),
        (
            NewTabAction::Browser,
            "newtab.create.browser",
            nav_icons::GLOBE,
            tr("shell.newtab.create_browser"),
        ),
        (
            NewTabAction::NewFile,
            "newtab.create.file",
            icons::svg(AppIcon::FilePlus),
            tr("shell.newtab.create_file"),
        ),
        (
            NewTabAction::NewChat,
            "newtab.create.chat",
            icons::svg(AppIcon::MessageSquare),
            tr("shell.newtab.create_chat"),
        ),
    ];
    let mut strip = row()
        .size(Size::Grow(1.0), Size::Fixed(ICON_BTN_H))
        .gap(2.0)
        .align(Align::Center);
    for (action, key, svg, label) in buttons {
        let hovered = is_hovered(state, key);
        strip = strip.child(
            row()
                .key(key)
                .role("button")
                .label(label)
                .focusable(true)
                .size(Size::Fixed(ICON_BTN_W), Size::Fixed(ICON_BTN_H))
                .radius(7.0)
                .fill(row_fill(hovered))
                .center()
                .on_press(move |s: &mut State| s.new_tab_run(action.clone()))
                .child(El::icon(
                    svg,
                    16.0,
                    if hovered { fg_text() } else { muted() },
                )),
        );
    }
    strip = strip.child(spacer());
    let gear_hovered = is_hovered(state, "newtab.create.settings");
    strip.child(
        row()
            .key("newtab.create.settings")
            .role("button")
            .label(tr("shell.newtab.create_settings"))
            .focusable(true)
            .size(Size::Fixed(GEAR_W), Size::Fixed(ICON_BTN_H))
            .radius(7.0)
            .fill(row_fill(gear_hovered))
            .center()
            .on_press(|s: &mut State| s.new_tab_run(NewTabAction::Settings))
            .child(El::icon(
                icons::svg(AppIcon::Settings),
                14.0,
                if gear_hovered { fg_text() } else { muted() },
            )),
    )
}

/// Row leading glyph: the agent brand glyph, an action icon or a workspace/session icon.
fn row_glyph(row: &NewTabRow) -> El {
    let color = muted();
    match (&row.kind, &row.action) {
        (NewTabRowKind::Agent, Some(NewTabAction::LaunchAgent(id, _))) => {
            agent_glyph(id, 14.0, color)
        }
        (NewTabRowKind::Workspace, _) => El::icon(icons::svg(AppIcon::FolderGit), 14.0, color),
        (NewTabRowKind::Session, _) => El::icon(icons::svg(AppIcon::MessageSquare), 14.0, color),
        (NewTabRowKind::File, _) => El::icon(icons::svg(AppIcon::File), 14.0, color),
        (NewTabRowKind::Url, _) => El::icon(icons::svg(AppIcon::Globe), 14.0, color),
        (_, Some(NewTabAction::AgentSettings)) => {
            El::icon(icons::svg(AppIcon::Settings), 14.0, color)
        }
        (_, Some(NewTabAction::NewChat)) => {
            El::icon(icons::svg(AppIcon::MessageSquare), 14.0, color)
        }
        (_, Some(NewTabAction::NewTerminal)) => {
            El::icon(icons::svg(AppIcon::SquareTerminal), 14.0, color)
        }
        (_, Some(NewTabAction::Browser)) => El::icon(icons::svg(AppIcon::Globe), 14.0, color),
        (_, Some(NewTabAction::NewFile)) => El::icon(icons::svg(AppIcon::FilePlus), 14.0, color),
        (_, Some(NewTabAction::NewWorkspace)) => El::icon(icons::svg(AppIcon::Folder), 14.0, color),
        (_, Some(NewTabAction::Tasks)) => El::icon(icons::svg(AppIcon::ListChecks), 14.0, color),
        _ => El::icon(icons::svg(AppIcon::Settings), 14.0, muted()),
    }
}

/// Shortcut text of an agent row: the first installed agent mirrors the reference's
/// `⌘⌥T` shortcut hint on the first launch row.
fn agent_shortcut(state: &State, row: &NewTabRow) -> String {
    if row.kind != NewTabRowKind::Agent {
        return String::new();
    }
    let first = state
        .agent_clis()
        .iter()
        .find(|cli| cli.status.installed())
        .map(|cli| cli.id);
    let Some(NewTabAction::LaunchAgent(id, _)) = &row.action else {
        return String::new();
    };
    if first == Some(id.as_str()) {
        if cfg!(target_os = "macos") {
            "⌘⌥T".to_owned()
        } else {
            "Ctrl+Alt+T".to_owned()
        }
    } else {
        String::new()
    }
}

fn menu_row(state: &State, item: &NewTabRow, selected: bool, width: f32) -> El {
    let hovered = is_hovered(state, &item.key);
    let row_key = item.key.clone();
    let label = if item.kind == NewTabRowKind::Header {
        item.label.clone()
    } else {
        fit_text(&item.label, FS_BODY, width - 16.0 - 14.0 - 8.0 - 14.0, true)
    };
    if item.kind == NewTabRowKind::Header {
        return row()
            .key(item.key.clone())
            .size(Size::Fixed(width), Size::Fixed(26.0))
            .padding(Edges::xy(8.0, 0.0))
            .align(Align::Center)
            .child(fixed_label_medium(&label, FS_3XS, dim(), LINE_H_MICRO));
    }
    let shortcut = agent_shortcut(state, item);
    let shortcut_w = if shortcut.is_empty() {
        0.0
    } else {
        text_width_px(&shortcut, FS_SMALL, false) + 1.0
    };
    let mut el = row()
        .key(item.key.clone())
        .role("menuitem")
        .label(if item.detail.is_empty() {
            item.label.clone()
        } else {
            format!("{} · {}", item.label, item.detail)
        })
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .radius(7.0)
        .padding(Edges::xy(8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .fill(row_fill(selected || hovered))
        .on_press(move |s: &mut State| s.new_tab_click_row(&row_key))
        .child(row_glyph(item))
        .child(fixed_label_medium(
            &label,
            FS_BODY,
            fg_text(),
            LINE_H_BODY_CONST,
        ));
    if !item.detail.is_empty() {
        let detail = fit_text(
            &item.detail,
            FS_TINY,
            (width - 16.0 - 14.0 - 8.0 - 14.0 - 8.0 - shortcut_w).max(24.0),
            false,
        );
        el = el.child(fixed_label(&detail, FS_TINY, dim(), LINE_H_SMALL));
    }
    el = el.child(spacer());
    if !shortcut.is_empty() {
        el = el.child(
            El::text(shortcut, FS_SMALL, muted())
                .size(Size::Fixed(shortcut_w), Size::Fixed(LINE_H_SMALL)),
        );
    }
    if item.submenu {
        el = el.child(El::icon(icons::svg(AppIcon::ChevronRight), 14.0, fg_text()));
    }
    el
}

const LINE_H_BODY_CONST: f32 = 18.0;

fn submenu_panel(state: &State, agent_id: &str, left: f32, top: f32, bottom_limit: f32) -> El {
    let rows = state.new_tab_submenu_rows(agent_id);
    let cursor = state.new_tab_submenu_cursor();
    let pad = 4.0;
    let inner_w = SUB_W - 2.0 * pad - 2.0;
    let h = 2.0 + 2.0 * pad + rows.len() as f32 * 36.0;
    let y = top.min((bottom_limit - h).max(6.0));
    let mut panel = col()
        .key("newtab.submenu")
        .role("menu")
        .label(tr("shell.newtab.launch_agent_menu"))
        .fill(t().popover)
        .border(panel_border(), 1.0)
        .radius(11.0)
        .padding(Edges::all(pad))
        .size(Size::Fixed(SUB_W), Size::Fixed(h))
        .absolute(left, y);
    for (index, sub_row) in rows.iter().enumerate() {
        let key = sub_row.key.clone();
        let hovered = is_hovered(state, &key);
        let active = index == cursor;
        let label_budget =
            inner_w - 16.0 - 8.0 - if sub_row.detail.is_empty() { 0.0 } else { 60.0 };
        let label = fit_text(&sub_row.label, FS_BODY, label_budget, true);
        let mut el = row()
            .key(key.clone())
            .role("menuitemradio")
            .label(sub_row.label.clone())
            .checked(active && rows.len() > 1 && sub_row.detail.is_empty())
            .focusable(true)
            .size(Size::Fixed(inner_w), Size::Fixed(36.0))
            .radius(7.0)
            .padding(Edges::xy(8.0, 0.0))
            .gap(8.0)
            .align(Align::Center)
            .fill(row_fill(active || hovered))
            .on_press(move |s: &mut State| s.new_tab_click_sub(&key))
            .child(fixed_label_medium(
                &label,
                FS_BODY,
                fg_text(),
                LINE_H_BODY_CONST,
            ));
        if !sub_row.detail.is_empty() {
            el = el.child(spacer()).child(fixed_label(
                &sub_row.detail,
                FS_TINY,
                dim(),
                LINE_H_SMALL,
            ));
        }
        panel = panel.child(el);
    }
    let overlay_left = left;
    let _ = overlay_left;
    panel
}

pub(in crate::view) fn new_tab_popover(state: &State, width: f32, height: f32) -> El {
    let rows = state.new_tab_rows();
    let cursor = state.new_tab_cursor();
    let submenu_agent = state.new_tab_submenu().map(str::to_owned);
    let mut panel_h = 1.0 + 1.0;
    panel_h += PANEL_PAD + ICON_BTN_H + SEPARATOR_ABOVE + 1.0 + INPUT_TOP_GAP + INPUT_H + 8.0;
    let row_total: f32 = rows
        .iter()
        .map(|row| {
            if row.kind == NewTabRowKind::Header {
                26.0
            } else {
                ROW_H + ROW_GAP
            }
        })
        .sum();
    panel_h += row_total + PANEL_PAD + 2.0;
    let (anchor_x, anchor_y) = state.new_tab_anchor();
    let left = anchor_x
        .clamp(6.0, (width - PANEL_W - 6.0).max(6.0))
        .round();
    let top = anchor_y
        .clamp(6.0, (height - panel_h - 6.0).max(6.0))
        .round();
    let mut root = overlay_root(width, height);
    root = root.child(scrim(
        "newtab.scrim",
        &tr("shell.popovers.close_menu"),
        width,
        height,
        0,
        |s: &mut State| s.close_new_tab_menu(),
    ));
    for layer in drop_shadow(
        left,
        top,
        PANEL_W,
        panel_h,
        CORNER,
        16.0,
        36.0,
        (0.24, 0.10),
    ) {
        root = root.child(layer);
    }
    let mut panel = col()
        .key("newtab.menu")
        .role("menu")
        .label(tr("shell.tabs.new_tab"))
        .fill(t().popover)
        .border(panel_border(), 1.0)
        .radius(CORNER)
        .size(Size::Fixed(PANEL_W), Size::Fixed(panel_h))
        .absolute(left, top);
    // Icon row: p-1 top/side, 28px icons, then 6px before the separator.
    let icon_top = top + 1.0 + PANEL_PAD;
    panel = panel.child(
        row()
            .size(
                Size::Grow(1.0),
                Size::Fixed(PANEL_PAD + ICON_BTN_H + SEPARATOR_ABOVE),
            )
            .padding(edges(PANEL_PAD + 1.0, PANEL_PAD, PANEL_PAD + 1.0, 0.0))
            .align(Align::Start)
            .child(icon_row(state)),
    );
    panel = panel.child(separator());
    panel = panel.child(row().size(Size::Grow(1.0), Size::Fixed(INPUT_TOP_GAP)));
    // Filter field: 16px inset each side, 36px high, rounded 6, border and input wash.
    let input_w = PANEL_W - 2.0 * INPUT_INSET_X;
    let input_outer_top =
        top + 1.0 + PANEL_PAD + ICON_BTN_H + SEPARATOR_ABOVE + 1.0 + INPUT_TOP_GAP;
    let input_x = left + INPUT_INSET_X;
    let query = state.new_tab_query();
    let placeholder = tr("shell.newtab.search_placeholder");
    let field_body = single_line_body_eased(
        state,
        "newtab.query",
        query,
        true,
        &placeholder,
        input_w - 24.0,
        FieldLook {
            font: FS_SMALL,
            color: fg_text(),
            placeholder_color: muted(),
            height: 16.0,
        },
        Some((input_x + 13.0, input_outer_top + 10.0)),
        Some(crate::view::widgets::enter::tab_entry_caret()),
    );
    let input_el = row()
        .key("newtab.query")
        .role("textbox")
        .label(placeholder.clone())
        .focusable(true)
        .size(Size::Fixed(input_w), Size::Fixed(INPUT_H))
        .radius(6.0)
        .fill(input_fill())
        .border(input_border(), 1.0)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .child(field_body);
    panel = panel.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(INPUT_H))
            .padding(edges(INPUT_INSET_X, 0.0, INPUT_INSET_X, 0.0))
            .child(input_el),
    );
    panel = panel.child(row().size(Size::Grow(1.0), Size::Fixed(8.0)));
    // Rows: 4px side padding, 36px rows (26px muted header), 1px gap.
    let mut list = col()
        .size(Size::Grow(1.0), Size::Fixed(row_total))
        .padding(edges(PANEL_PAD + 1.0, 0.0, PANEL_PAD + 1.0, 0.0))
        .gap(ROW_GAP);
    let composite = (left, top);
    let _ = composite;
    let row_w = PANEL_W - 2.0 * (PANEL_PAD + 1.0);
    let mut selected_row_top =
        top + 1.0 + PANEL_PAD + ICON_BTN_H + SEPARATOR_ABOVE + 1.0 + INPUT_TOP_GAP + INPUT_H + 8.0;
    let mut current_top = selected_row_top;
    for (index, row) in rows.iter().enumerate() {
        let is_header = row.kind == NewTabRowKind::Header;
        let selected = index == cursor && state.new_tab_keyboard();
        let submenu_here = submenu_agent.as_deref()
            == match &row.action {
                Some(NewTabAction::LaunchAgent(id, _)) => Some(id.as_str()),
                _ => None,
            };
        if !is_header && (selected || submenu_here) {
            selected_row_top = current_top;
        }
        list = list.child(menu_row(state, row, selected, row_w));
        current_top += if is_header { 26.0 } else { ROW_H + ROW_GAP };
    }
    panel = panel.child(list);
    // The field body's clickable key must not duplicate the outer query key; outer carries the
    // textbox role and pointer targeting.
    let _ = &mut root;
    root = root.child(panel);
    if let Some(agent_id) = submenu_agent {
        let sub_left = (left + PANEL_W - 2.0).min((width - SUB_W - 6.0).max(6.0));
        let sub_top = selected_row_top - 1.0;
        root = root.child(submenu_panel(
            state,
            &agent_id,
            sub_left.round(),
            sub_top.round(),
            height - 6.0,
        ));
    }
    let _ = icon_top;
    root
}
