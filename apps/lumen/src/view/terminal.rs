//! The terminal pane: toolbar, scrolled cell grid (coloured runs per row), cursor, search bar and hints.

use lumen_state::{GridRect, RenameView, SearchBarView, TerminalGrid, TerminalView};

use crate::icons::{self, AppIcon};
use crate::state::CenterTab;
use crate::state::i18n::Arg;
use crate::terminal::{CursorShape, Highlight, TerminalCell, Underline};
use crate::view::chat::select::selection_fill;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, mod_key, mono_width_family, shorten, text_width_px};
use crate::view::theme::{
    ALPHA_ROW_HOVER, ALPHA_SOFT, FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, dim,
    divider, edges, muted, over, red, yellow,
};
use crate::view::widgets::{
    ScrollThumb, fixed_label, fixed_label_medium, icon_button, is_hovered, pane_focus_rim,
    scroll_thumb, small_button, spacer, thumb_len,
};

/// Terminal grid text size and row height from the preference (default 12.5px / 19px).
fn terminal_font(state: &State) -> f32 {
    state.settings_ui().prefs().terminal_font_size()
}

/// Named monospace family chosen in Settings (`None`: built-in mono face).
fn terminal_family(state: &State) -> Option<&'static str> {
    state.settings_ui().prefs().terminal_font_family()
}

fn terminal_row_h(state: &State) -> f32 {
    state.settings_ui().prefs().terminal_row_height()
}

/// A monospace label in the terminal's chosen family.
fn mono_el(text: impl Into<String>, size: f32, color: Color, family: Option<&str>) -> El {
    let el = El::mono(text, size, color);
    match family {
        Some(family) => el.font_family(family),
        None => el,
    }
}
use crate::view::terminal_chips::{chips_row_h, terminal_chip_row};
use crate::view::terminal_images::inline_image_el;

const TERMINAL_TOOLBAR_H: f32 = 24.0;
const TERMINAL_HINT_H: f32 = 24.0;
/// Space left of the grid inside the card, and above/below it.
const GRID_PAD_X: f32 = 12.0;
const GRID_PAD_Y: f32 = 4.0;
/// Scrollbar lane at the right edge of the card (`ScrollThumb::Sleek` is 12px).
const LANE_W: f32 = 12.0;
/// The card's own border. It is painted over the box edge and takes no layout space (the
/// geometry test pins this), so it narrows what is usable but does not move children.
const CARD_BORDER: f32 = 1.0;
const SEARCH_W: f32 = 344.0;
/// Lucide `case-sensitive` and `regex`, the find bar's option toggles.
const CASE_SENSITIVE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m3 15 4-8 4 8"/><path d="M4 13h6"/><circle cx="18" cy="12" r="3"/><path d="M21 9v6"/></svg>"#;
const REGEX_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3v10"/><path d="m12.67 5.5 8.66 5"/><path d="m12.67 10.5 8.66-5"/><path d="M9 17a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v2a2 2 0 0 0 2 2h2a2 2 0 0 0 2-2v-2z"/></svg>"#;
const SEARCH_H: f32 = 32.0;

/// Width of one terminal cell: the monospace advance of the grid font in its family.
pub(super) fn cell_width(font_size: f32, family: Option<&str>) -> f32 {
    mono_width_family("M", font_size, family)
}

pub(super) fn terminal_cell_color(rgb: (u8, u8, u8)) -> Color {
    Color::rgb(rgb.0, rgb.1, rgb.2)
}

/// Resolved colours of a cell: reverse video swapped in, dimming, selection, search hits and
/// hidden text applied. `bg` is `None` where the card's own background shows.
pub(super) fn terminal_cell_colors(
    cell: &TerminalCell,
    default_fg: Color,
) -> (Color, Option<Color>) {
    let page = crate::theme_tokens::terminal_bg();
    let mut fg = cell.fg.map_or(default_fg, terminal_cell_color);
    let mut bg = cell.bg.map(terminal_cell_color);
    if cell.inverse {
        let inv_fg = bg.unwrap_or(page);
        bg = Some(cell.fg.map_or(default_fg, terminal_cell_color));
        fg = inv_fg;
    }
    if cell.dim {
        fg = over(Color::rgba(fg.r, fg.g, fg.b, 153), bg.unwrap_or(page));
    }
    if cell.selected {
        bg = Some(over(selection_fill(), bg.unwrap_or(page)));
    }
    match cell.highlight {
        Highlight::None => {}
        Highlight::Found => {
            bg = Some(over(Color::rgba(0xe7, 0xc5, 0x47, 90), bg.unwrap_or(page)));
        }
        Highlight::Current => {
            bg = Some(over(Color::rgba(0xf0, 0x8a, 0x24, 200), bg.unwrap_or(page)));
            fg = Color::rgb(0x10, 0x10, 0x10);
        }
    }
    if cell.hidden {
        fg = bg.unwrap_or(page);
    }
    (fg, bg)
}

/// Where and how the cursor is drawn on a row.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct CursorDraw {
    pub(in crate::view) col: u16,
    pub(in crate::view) shape: CursorShape,
    /// The terminal has the keyboard; otherwise the cursor is an outline.
    pub(in crate::view) focused: bool,
}

/// Cells that may share one text label and background rectangle.
fn same_run(a: &TerminalCell, b: &TerminalCell, default_fg: Color) -> bool {
    a.bold == b.bold
        && a.italic == b.italic
        && a.strike == b.strike
        && a.underline == b.underline
        && a.underline_color == b.underline_color
        && a.link_hover == b.link_hover
        && terminal_cell_colors(a, default_fg) == terminal_cell_colors(b, default_fg)
}

/// A horizontal line decoration `w` wide at `y`, as one rectangle.
fn rule(x: f32, y: f32, w: f32, h: f32, color: Color) -> El {
    row()
        .size(Size::Fixed(w), Size::Fixed(h))
        .fill(color)
        .absolute(x, y)
}

/// Underline of the given style under a run `w` wide starting at `x`.
fn underline_el(style: Underline, x: f32, w: f32, row_h: f32, color: Color) -> Vec<El> {
    let base = row_h - 2.5;
    match style {
        Underline::None => Vec::new(),
        Underline::Single => vec![rule(x, base, w, 1.2, color)],
        Underline::Double => vec![
            rule(x, base, w, 1.0, color),
            rule(x, base - 3.0, w, 1.0, color),
        ],
        // Pixel waves: 3px steps alternating one pixel up and down.
        Underline::Curly => (0..(w / 3.0).ceil() as usize)
            .map(|step| {
                let up = step % 2 == 0;
                rule(
                    x + step as f32 * 3.0,
                    base - if up { 1.5 } else { 0.0 },
                    3.0,
                    1.0,
                    color,
                )
            })
            .collect(),
        Underline::Dotted => (0..(w / 2.0).ceil() as usize)
            .map(|step| rule(x + step as f32 * 2.0, base, 1.0, 1.0, color))
            .collect(),
        Underline::Dashed => (0..(w / 6.0).ceil() as usize)
            .map(|step| {
                rule(
                    x + step as f32 * 6.0,
                    base,
                    (w - step as f32 * 6.0).min(4.0),
                    1.0,
                    color,
                )
            })
            .collect(),
    }
}

/// One screen row. Runs of equal style are single labels placed by column, so drift does not
/// accumulate and a wide glyph (CJK, emoji) keeps the columns after it aligned.
pub(super) fn terminal_row_el(
    cells: &[TerminalCell],
    cursor: Option<CursorDraw>,
    font_size: f32,
    row_h: f32,
    max_cols: usize,
    default_fg: Color,
    family: Option<&str>,
) -> El {
    let mut out = row()
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .align(Align::Start)
        .gap(0.0);
    let adv = cell_width(font_size, family);
    let visible = cells.len().min(max_cols);
    let mut col = 0usize;
    // One buffer for every run: a blank run (most of a row) leaves it for the next, a drawn
    // run hands it to its label.
    let mut text = String::new();
    while col < visible {
        let first = &cells[col];
        let (fg, bg) = terminal_cell_colors(first, default_fg);
        let start = col;
        text.clear();
        let mut blank = true;
        while col < visible && (col == start || same_run(first, &cells[col], default_fg)) {
            let cell = &cells[col];
            if cell.width > 0 {
                cell.push_to(&mut text);
                blank &= cell.ch == ' ' && cell.marks.is_none();
            }
            col += 1;
        }
        let width = (col - start) as f32 * adv;
        let x = start as f32 * adv;
        let style = if first.link_hover && first.underline == Underline::None {
            Underline::Single
        } else {
            first.underline
        };
        let decorated = style != Underline::None || first.strike;
        if bg.is_none() && blank && !decorated {
            continue;
        }
        let mut segment = row()
            .size(Size::Fixed(width + 0.6), Size::Fixed(row_h))
            .align(Align::Center)
            .absolute(x, 0.0);
        if let Some(bg) = bg {
            segment = segment.fill(bg);
        }
        if !blank {
            let mut label = mono_el(std::mem::take(&mut text), font_size, fg, family)
                .size(Size::Fixed(width + 0.6), Size::Fixed(row_h));
            if first.bold {
                label = label.bold();
            }
            if first.italic {
                label = label.italic();
            }
            segment = segment.child(label);
        }
        let line_color = first.underline_color.map_or(fg, terminal_cell_color);
        for line in underline_el(style, 0.0, width, row_h, line_color) {
            segment = segment.child(line);
        }
        if first.strike {
            segment = segment.child(rule(0.0, row_h * 0.5, width, 1.0, fg));
        }
        out = out.child(segment);
    }
    if let Some(cursor) = cursor
        && usize::from(cursor.col) < max_cols
    {
        out = out.child(cursor_el(
            cells, cursor, font_size, row_h, default_fg, family,
        ));
    }
    out
}

fn cursor_el(
    cells: &[TerminalCell],
    cursor: CursorDraw,
    font_size: f32,
    row_h: f32,
    default_fg: Color,
    family: Option<&str>,
) -> El {
    let adv = cell_width(font_size, family);
    let cell = cells.get(usize::from(cursor.col));
    let cells_wide = f32::from(cell.map_or(1, |cell| cell.width.max(1)));
    let w = adv * cells_wide;
    let x = f32::from(cursor.col) * adv;
    let color = cell.map_or(default_fg, |cell| terminal_cell_colors(cell, default_fg).0);
    let color = if color == crate::theme_tokens::terminal_bg() {
        default_fg
    } else {
        color
    };
    let at = |el: El| el.absolute(x, 1.0);
    match (cursor.shape, cursor.focused) {
        (CursorShape::Block, true) => {
            let mut text = String::new();
            if let Some(cell) = cell {
                cell.push_to(&mut text);
            }
            let mut block = row()
                .size(Size::Fixed(w), Size::Fixed(row_h - 2.0))
                .fill(color)
                .center();
            if !text.trim().is_empty() {
                block = block.child(
                    mono_el(text, font_size, crate::theme_tokens::terminal_bg(), family)
                        .bold()
                        .size(Size::Fixed(w), Size::Fixed(row_h - 2.0)),
                );
            }
            at(block)
        }
        (CursorShape::Underline, true) => rule(x, row_h - 3.0, w, 2.0, color),
        (CursorShape::Beam, true) => rule(x, 1.0, 2.0, row_h - 2.0, color),
        // Unfocused (or HollowBlock): an outline that leaves the glyph readable.
        _ => at(row()
            .size(Size::Fixed(w), Size::Fixed(row_h - 2.0))
            .border(color, 1.0)),
    }
}

pub(super) fn terminal_body(state: &State, pane_w: f32, height: f32, origin: (f32, f32)) -> El {
    let inner_w = (pane_w - 16.0).max(160.0);
    let inner_h = (height - 16.0).max(100.0);
    row()
        .size(Size::Fixed(pane_w), Size::Fixed(height))
        .padding(Edges::xy(8.0, 8.0))
        .align(Align::Start)
        .child(terminal_body_with(
            state,
            inner_w,
            inner_h,
            false,
            "",
            (origin.0 + 8.0, origin.1 + 8.0),
        ))
}

/// The terminal card. `origin` is the card's top-left in window coordinates (the grid reports
/// pointer geometry from it).
pub(super) fn terminal_body_with(
    state: &State,
    chat_w: f32,
    height: f32,
    embedded: bool,
    key_prefix: &str,
    origin: (f32, f32),
) -> El {
    let split_mode =
        embedded || (state.panels().split_terminal && state.panels().center_tab == CenterTab::Chat);
    let card_h = height.max(100.0);
    let live = state.terminal_view();
    let flash = live.as_ref().is_some_and(|view| view.bell_flash);
    let mut card = col()
        .button(format!("{key_prefix}terminal.body"), tr("terminal.focus"))
        .size(Size::Fixed(chat_w), Size::Fixed(card_h))
        .fill(crate::theme_tokens::terminal_bg())
        .border(
            if flash {
                yellow()
            } else {
                over(t().border, crate::theme_tokens::terminal_bg())
            },
            if flash { 2.0 } else { 1.0 },
        )
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .gap(0.0)
        .clip()
        .on_press(|s: &mut State| s.focus_terminal());
    let exited = live.as_ref().is_some_and(|view| view.exit.is_some())
        || (live.is_none() && state.terminal_screen().is_some_and(|screen| screen.3));
    let title = live.as_ref().and_then(|view| view.title.clone());
    let rename = live.as_ref().and_then(|view| view.rename.clone());
    card = card.child(terminal_toolbar(
        state,
        embedded,
        split_mode,
        key_prefix,
        title.as_deref(),
        rename.as_ref(),
        chat_w,
    ));
    if chips_row_h(state) > 0.0 {
        card = card.child(terminal_chip_row(state, chat_w, key_prefix));
    }
    card = card.child(terminal_content(
        state,
        live.as_ref(),
        chat_w,
        card_h,
        key_prefix,
        origin,
    ));
    card = card.child(terminal_hint_row(
        state,
        live.as_ref(),
        chat_w,
        exited,
        key_prefix,
    ));
    let focus_serial = state.terminal_focus_serial();
    if focus_serial > 0 && !state.panels().split_terminal {
        card = card.child(pane_focus_rim(
            format!("{key_prefix}terminal.rim.{focus_serial}"),
            chat_w,
            card_h,
            crate::theme_tokens::SHELL_CARD_RADIUS,
            lumen_framework::Flash::pane_focus_rim(),
        ));
    }
    if flash {
        card = card.child(
            row()
                .key(format!("{key_prefix}terminal.bell"))
                .role("status")
                .label(tr("terminal.bell_aria"))
                .size(Size::Fixed(chat_w), Size::Fixed(card_h))
                .absolute(0.0, 0.0)
                .layer(3)
                .fill(Color::rgba(0xf0, 0xc8, 0x40, 36)),
        );
    }
    row()
        .size(Size::Fixed(chat_w), Size::Fixed(height))
        .align(Align::Start)
        .child(spacer())
        .child(card)
        .child(spacer())
}

/// Title (standalone terminal only), tabs, split controls, floating toggle, quick commands,
/// history, broadcast, find, copy, restart, close/back and the overflow menu.
fn terminal_toolbar(
    state: &State,
    embedded: bool,
    split_mode: bool,
    key_prefix: &str,
    title: Option<&str>,
    rename: Option<&RenameView>,
    card_w: f32,
) -> El {
    // The program's own title (`OSC 2`: the shell's cwd, vim's file) beats the generic name;
    // a split pane without a custom title names its workspace folder like the reference header.
    let fallback = if embedded {
        state
            .cwd()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| tr("terminal.title"))
    } else {
        tr("terminal.title")
    };
    let label = title.map_or_else(|| fallback, |title| fit_text(title, FS_TINY, 360.0, false));
    let tabs = state.terminal_tab_info();
    let compact = card_w < 520.0;
    // A pane this narrow cannot hold every icon: the floating toggle and split-right drop out
    // (both stay in the more menu) so the remaining targets keep their full 24px.
    let tight = card_w < 216.0;
    let broadcast_available = !compact && state.terminal_broadcast_available();
    // Reserve the right-hand controls first so the title and tabs only take what is left.
    let mut right_w = 0.0;
    let mut right_n = 0.0;
    let mut add_button = |w: f32| {
        right_w += w;
        right_n += 1.0;
    };
    add_button(24.0); // more
    add_button(24.0); // find
    if !tight {
        add_button(24.0); // floating toggle
        add_button(24.0); // split right
    }
    add_button(24.0); // split down
    add_button(24.0); // new tab
    if tabs.len() > 1 {
        add_button(24.0); // close tab
    }
    if !compact {
        add_button(142.0); // quick commands run + menu
        add_button(24.0); // history
        add_button(24.0); // copy
        add_button(24.0); // restart
    }
    if broadcast_available {
        add_button(76.0);
    }
    if !embedded {
        add_button(24.0);
    }
    let left_budget = (card_w - 18.0 - right_w - 6.0 * (right_n + 2.0)).max(0.0);
    let mut toolbar = row()
        .size(Size::Grow(1.0), Size::Fixed(TERMINAL_TOOLBAR_H))
        .padding(edges(4.0, 0.0, 6.0, 0.0))
        .gap(6.0)
        .align(Align::Center);
    let icon_w = 14.0;
    let title_budget =
        (left_budget - icon_w - 6.0 - if tabs.len() > 1 { 6.0 } else { 0.0 }).max(0.0);
    if rename.is_some() {
        toolbar = toolbar.child(El::icon(icons::svg(AppIcon::Terminal), 14.0, muted()));
        let field_w = (left_budget - icon_w - 6.0).clamp(80.0, 260.0);
        let rename = rename.filter(|_| field_w >= 80.0);
        if let Some(rename) = rename {
            let shown = fit_text(&rename.text, FS_SMALL, (field_w - 14.0).max(24.0), false);
            let caret_x = if shown.chars().count() < rename.text.chars().count() {
                None
            } else {
                let before: String = rename.text.chars().take(rename.caret).collect();
                Some(text_width_px(&before, FS_SMALL, false))
            };
            let mut field = row()
                .key(format!("{key_prefix}terminal.rename.field"))
                .role("textbox")
                .label(tr("terminal.rename_placeholder"))
                .size(Size::Fixed(field_w), Size::Fixed(24.0))
                .padding(Edges::xy(6.0, 0.0))
                .border(t().primary, 1.0)
                .radius(RADIUS_SM)
                .align(Align::Center);
            if rename.text.is_empty() {
                field = field.child(
                    El::text(tr("terminal.rename_placeholder"), FS_SMALL, muted())
                        .size(Size::Fixed((field_w - 12.0).max(20.0)), Size::Fixed(16.0)),
                );
            } else {
                field = field.child(
                    El::text(shown, FS_SMALL, t().foreground)
                        .size(Size::Fixed((field_w - 12.0).max(20.0)), Size::Fixed(16.0)),
                );
            }
            if let Some(caret_x) = caret_x {
                field = field.child(rule(6.0 + caret_x, 4.0, 1.0, 16.0, t().foreground));
            }
            toolbar = toolbar.child(field);
        }
    } else if tabs.len() <= 1 {
        toolbar = toolbar.child(El::icon(icons::svg(AppIcon::Terminal), 14.0, muted()));
        if title_budget >= 36.0 {
            let title_key = format!("{key_prefix}terminal.title");
            let hovered = is_hovered(state, &title_key);
            let shown = fit_text(&label, FS_TINY, title_budget - 20.0, false);
            let title_row = row()
                .button(title_key, tr("terminal.rename_title_aria"))
                .size(Size::Fixed(title_budget), Size::Fixed(24.0))
                .radius(RADIUS_SM)
                .fill(if hovered {
                    crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .padding(Edges::xy(4.0, 0.0))
                .gap(4.0)
                .align(Align::Center)
                .on_press(|s: &mut State| {
                    s.focus_terminal();
                    s.terminal_rename_open();
                })
                .child(fixed_label_medium(
                    &shown,
                    FS_TINY,
                    if hovered { t().foreground } else { muted() },
                    16.0,
                ))
                .child(El::icon(
                    icons::svg(AppIcon::Pencil),
                    10.0,
                    if hovered { t().foreground } else { dim() },
                ));
            toolbar = toolbar.child(title_row);
        }
    } else {
        toolbar = toolbar.child(El::icon(icons::svg(AppIcon::Terminal), 14.0, muted()));
    }
    let tab_budget = title_budget;
    if rename.is_none() && tabs.len() > 1 {
        let gap = 6.0;
        let natural: Vec<f32> = tabs
            .iter()
            .map(|tab| {
                (text_width_px(&tab.title, FS_SMALL, false)
                    + 26.0
                    + if tab.exited { 8.0 } else { 0.0 })
                .clamp(44.0, 140.0)
            })
            .collect();
        let total_natural: f32 =
            natural.iter().sum::<f32>() + gap * tabs.len().saturating_sub(1) as f32;
        let mut widths = natural.clone();
        let mut shown = vec![true; tabs.len()];
        if total_natural > tab_budget {
            let per = ((tab_budget - gap * tabs.len().saturating_sub(1) as f32)
                / tabs.len() as f32)
                .floor();
            if per >= 44.0 {
                widths = natural.iter().map(|w| w.min(per).max(44.0)).collect();
            } else {
                let active = tabs.iter().position(|tab| tab.active).unwrap_or(0);
                shown = vec![false; tabs.len()];
                if tab_budget >= 44.0 {
                    shown[active] = true;
                    widths[active] = tab_budget.min(140.0);
                }
            }
        }
        for (index, tab) in tabs.iter().enumerate() {
            if !shown[index] {
                continue;
            }
            let w = widths[index];
            let label_budget = (w - 16.0 - if tab.exited { 9.0 } else { 0.0 }).max(12.0);
            let label = fit_text(&tab.title, FS_SMALL, label_budget, false);
            let key = format!("{key_prefix}terminal.tab.{index}");
            let hovered = is_hovered(state, &key);
            let mut cell = row()
                .button(
                    key,
                    tr_args("terminal.tab_aria", &[("title", Arg::Str(&tab.title))]),
                )
                .size(Size::Fixed(w), Size::Fixed(24.0))
                .padding(Edges::xy(8.0, 0.0))
                .gap(5.0)
                .radius(RADIUS_SM)
                .align(Align::Center)
                .fill(if tab.active {
                    crate::theme_tokens::fg_u8(ALPHA_SOFT)
                } else if hovered {
                    crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| {
                    s.focus_terminal();
                    s.terminal_select_tab(index);
                });
            if tab.active {
                cell = cell.border(crate::theme_tokens::fg_u8(80), 1.0);
            }
            if tab.exited {
                cell = cell.child(
                    row()
                        .size(Size::Fixed(6.0), Size::Fixed(6.0))
                        .radius(3.0)
                        .fill(red()),
                );
            }
            cell = cell.child(El::text(
                label,
                FS_SMALL,
                if tab.active { t().foreground } else { muted() },
            ));
            toolbar = toolbar.child(cell);
        }
    }
    toolbar = toolbar
        .child(
            icon_button(
                state,
                AppIcon::Plus,
                &format!("{key_prefix}terminal.new_tab"),
                &tr("terminal.new_tab"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| {
                s.focus_terminal();
                s.terminal_new_tab();
            }),
        )
        .then_if(tabs.len() > 1, |row_el| {
            row_el.child(
                icon_button(
                    state,
                    AppIcon::Close,
                    &format!("{key_prefix}terminal.close_tab"),
                    &tr("terminal.close_tab"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.terminal_close_active_tab()),
            )
        })
        .child(spacer());
    toolbar = toolbar
        .then_if(!compact, |row_el| {
            row_el
                .child(crate::view::shell::popovers::quick_commands_button(
                    state, key_prefix,
                ))
                .child(
                    icon_button(
                        state,
                        AppIcon::History,
                        &format!("{key_prefix}terminal.history"),
                        &tr("terminal.history.title"),
                        13.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| {
                        s.focus_terminal();
                        s.terminal_history_open();
                    }),
                )
        })
        .then_if(broadcast_available, |row_el| {
            row_el.child(broadcast_button(state, key_prefix))
        })
        .child(
            icon_button(
                state,
                AppIcon::Search,
                &format!("{key_prefix}terminal.find"),
                &tr("terminal.find_in_terminal"),
                13.0,
                muted(),
            )
            .on_press(|s: &mut State| {
                s.focus_terminal();
                s.terminal_search_open();
            }),
        )
        .then_if(!compact, |row_el| {
            row_el
                .child(
                    icon_button(
                        state,
                        AppIcon::Copy,
                        &format!("{key_prefix}terminal.copy"),
                        &tr("terminal.copy_output"),
                        13.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.terminal_copy()),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::Refresh,
                        &format!("{key_prefix}terminal.restart"),
                        &tr("terminal.restart_aria"),
                        13.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.terminal_restart()),
                )
        })
        .then_if(!tight, |row_el| {
            row_el
                .child(
                    floating_toggle_button(state, key_prefix)
                        .on_press(|s: &mut State| s.toggle_floating_terminal()),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::SplitRight,
                        &format!("{key_prefix}terminal.split_right"),
                        &tr("terminal.split_right"),
                        13.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.split_terminal_right()),
                )
        })
        .child(
            icon_button(
                state,
                AppIcon::SplitDown,
                &format!("{key_prefix}terminal.split_down"),
                &tr("terminal.split_down"),
                13.0,
                muted(),
            )
            .on_press(|s: &mut State| s.split_terminal_down()),
        )
        .child(
            icon_button(
                state,
                AppIcon::More,
                &format!("{key_prefix}terminal.more"),
                &tr("terminal.more"),
                13.0,
                muted(),
            )
            .on_press(|s: &mut State| s.open_terminal_more_menu()),
        )
        .then_if(!embedded, |row_el| {
            let chat_label = if split_mode {
                tr("terminal.close_split")
            } else {
                tr("terminal.back_to_chat")
            };
            row_el.child(
                icon_button(
                    state,
                    AppIcon::Close,
                    &format!("{key_prefix}terminal.chat"),
                    &chat_label,
                    13.0,
                    muted(),
                )
                .on_press(move |s: &mut State| {
                    if split_mode {
                        s.toggle_split_terminal();
                    } else {
                        s.select_center_chat();
                    }
                }),
            )
        });
    toolbar
}

/// Toolbar toggle for the floating terminal panel; filled while the panel is open.
fn floating_toggle_button(state: &State, key_prefix: &str) -> El {
    let key = format!("{key_prefix}terminal.floating");
    let on = state.floating_terminal_open();
    let hovered = is_hovered(state, &key);
    row()
        .button(key, tr("terminal.floating_toggle_aria"))
        .checked(on)
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .radius(RADIUS_MD)
        .fill(if on {
            crate::theme_tokens::fg_u8(ALPHA_SOFT)
        } else if hovered {
            crate::view::widgets::ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .center()
        .child(El::icon(
            icons::svg(AppIcon::PanelTopLeft),
            13.0,
            if hovered || on {
                t().foreground
            } else {
                muted()
            },
        ))
}

/// Toolbar toggle that selects this terminal pane for broadcast input.
fn broadcast_button(state: &State, key_prefix: &str) -> El {
    let key = format!("{key_prefix}terminal.broadcast");
    let on = state.terminal_broadcast();
    let hovered = is_hovered(state, &key);
    let label = tr("terminal.broadcast");
    row()
        .button(key, tr("terminal.broadcast_aria"))
        .checked(on)
        .size(Size::Fixed(76.0), Size::Fixed(24.0))
        .fill(if on {
            t().accent
        } else if hovered {
            crate::theme_tokens::fg_u8(ALPHA_SOFT)
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::theme_tokens::RADIUS_SM)
        .center()
        .child(El::text(
            label,
            FS_SMALL,
            if on { t().accent_foreground } else { muted() },
        ))
        .on_press(|s: &mut State| s.terminal_toggle_broadcast())
}

/// Rows the card shows between the toolbar and the hint row.
fn grid_rows(state: &State, card_h: f32, row_h: f32) -> u16 {
    let top = TERMINAL_TOOLBAR_H + chips_row_h(state);
    let free = card_h - 2.0 * CARD_BORDER - top - TERMINAL_HINT_H - 2.0 * GRID_PAD_Y;
    (free / row_h).floor().max(4.0) as u16
}

/// Columns that fit between the left padding and the scrollbar lane.
fn grid_cols(card_w: f32, font_size: f32, family: Option<&str>) -> u16 {
    let free = card_w - 2.0 * CARD_BORDER - GRID_PAD_X - LANE_W;
    (free / cell_width(font_size, family)).floor().max(8.0) as u16
}

/// What fills the card under the toolbar: the error, the live grid, the restored screen or the
/// not-started hint.
fn terminal_content(
    state: &State,
    live: Option<&TerminalView>,
    card_w: f32,
    card_h: f32,
    key_prefix: &str,
    origin: (f32, f32),
) -> El {
    let font_size = terminal_font(state);
    let family = terminal_family(state);
    let row_h = terminal_row_h(state);
    let region_h =
        card_h - 2.0 * CARD_BORDER - TERMINAL_TOOLBAR_H - chips_row_h(state) - TERMINAL_HINT_H;
    let region = col()
        .size(Size::Grow(1.0), Size::Fixed(region_h.max(0.0)))
        .padding(edges(GRID_PAD_X, GRID_PAD_Y, 0.0, GRID_PAD_Y));
    if let Some(error) = &state.inspector().terminal_error {
        state.report_terminal_grid(None);
        return region.child(
            El::text(
                fit_text(
                    &tr_args("terminal.unavailable", &[("error", Arg::Str(error))]),
                    FS_BODY,
                    (card_w - 28.0).max(80.0),
                    false,
                ),
                FS_BODY,
                red(),
            )
            .size(Size::Grow(1.0), Size::Fixed(32.0)),
        );
    }
    let fg = crate::theme_tokens::terminal_fg();
    let Some(live) = live else {
        state.report_terminal_grid(None);
        return match state.terminal_screen() {
            Some((lines, ..)) => {
                let rows = usize::from(grid_rows(state, card_h, row_h));
                let skip = lines.len().saturating_sub(rows);
                let max_cols = usize::from(grid_cols(card_w, font_size, family));
                let mut region = region;
                for line in lines.iter().skip(skip) {
                    let text: String = line.chars().take(max_cols).collect();
                    region = region.child(
                        row().size(Size::Grow(1.0), Size::Fixed(row_h)).child(
                            mono_el(text, font_size, fg, family)
                                .size(Size::Grow(1.0), Size::Fixed(row_h)),
                        ),
                    );
                }
                region
            }
            None => {
                let text = fit_text(
                    &tr("terminal.not_started"),
                    FS_SMALL,
                    (card_w - 52.0).max(80.0),
                    false,
                );
                let text_w = text_width_px(&text, FS_SMALL, false) + 1.0;
                region.child(
                    col()
                        .key(format!("{key_prefix}terminal.empty"))
                        .size(Size::Grow(1.0), Size::Grow(1.0))
                        .align(Align::Center)
                        .justify(Justify::Center)
                        .gap(8.0)
                        .padding(Edges::xy(16.0, 0.0))
                        .child(
                            row()
                                .size(Size::Fixed(36.0), Size::Fixed(36.0))
                                .fill(over(divider(), crate::theme_tokens::terminal_bg()))
                                .border(divider(), 1.0)
                                .radius(8.0)
                                .center()
                                .child(El::icon(icons::svg(AppIcon::Terminal), 18.0, muted())),
                        )
                        .child(
                            El::text(text, FS_SMALL, muted())
                                .key(format!("{key_prefix}terminal.empty.text"))
                                .size(Size::Fixed(text_w), Size::Fixed(16.0)),
                        )
                        .child(
                            small_button(
                                state,
                                &tr("terminal.restart"),
                                &format!("{key_prefix}terminal.start"),
                                84.0,
                            )
                            .label(tr("terminal.restart_aria"))
                            .border(over(divider(), crate::theme_tokens::terminal_bg()), 1.0)
                            .fill(crate::theme_tokens::fg_u8(ALPHA_SOFT))
                            .on_press(|s: &mut State| s.terminal_restart()),
                        ),
                )
            }
        };
    };
    let rows = grid_rows(state, card_h, row_h);
    let cols = grid_cols(card_w, font_size, family);
    let adv = cell_width(font_size, family);
    let grid_w = f32::from(cols) * adv;
    let grid_h = f32::from(rows) * row_h;
    // Window position of cell (0, 0): card + title toolbar + padding.
    let grid_x = origin.0 + GRID_PAD_X;
    let grid_y = origin.1 + TERMINAL_TOOLBAR_H + chips_row_h(state) + GRID_PAD_Y;
    let lane_x = origin.0 + card_w - CARD_BORDER - LANE_W;
    let track = (live.snapshot.history > 0).then_some(GridRect {
        x: lane_x,
        y: grid_y,
        w: LANE_W,
        h: grid_h,
    });
    state.report_terminal_grid(Some(TerminalGrid {
        x: grid_x,
        y: grid_y,
        cell_w: adv,
        row_h,
        rows,
        cols,
        track,
    }));
    let focused = state.terminal_has_focus();
    let cursor_row = live.snapshot.cursor.map(|cursor| (cursor.row, cursor));
    let mut grid = col()
        .key(format!("{key_prefix}terminal.grid"))
        .role("group")
        .label(tr("terminal.output_aria"))
        .size(Size::Fixed(grid_w), Size::Fixed(grid_h))
        .gap(0.0);
    for (index, cells) in live
        .snapshot
        .cells
        .iter()
        .take(usize::from(rows))
        .enumerate()
    {
        let cursor = cursor_row
            .filter(|(row_index, _)| usize::from(*row_index) == index)
            .map(|(_, cursor)| CursorDraw {
                col: cursor.col,
                shape: cursor.shape,
                focused,
            });
        grid = grid.child(terminal_row_el(
            cells,
            cursor,
            font_size,
            row_h,
            usize::from(cols),
            fg,
            family,
        ));
    }
    if !live.preedit.is_empty()
        && let Some(cursor) = live.snapshot.cursor
    {
        // The IME composition sits on the cursor, underlined, until it commits.
        let cells = crate::terminal::text_cells(&live.preedit).max(1);
        let width = cells as f32 * adv;
        grid = grid.child(
            row()
                .size(Size::Fixed(width + 0.6), Size::Fixed(row_h))
                .absolute(f32::from(cursor.col) * adv, f32::from(cursor.row) * row_h)
                .fill(crate::theme_tokens::terminal_bg())
                .child(
                    mono_el(live.preedit.clone(), font_size, fg, family)
                        .size(Size::Fixed(width + 0.6), Size::Fixed(row_h)),
                )
                .child(rule(0.0, row_h - 3.0, width, 1.2, fg)),
        );
    }
    if state.pane_prefs().terminal_inline_images {
        for (index, placed) in live.snapshot.inline_images.iter().enumerate() {
            if let Some(image) =
                inline_image_el(placed, index, adv, row_h, grid_w, grid_h, key_prefix)
            {
                grid = grid.child(image);
            }
        }
    }
    // Overlays are children of the region (not the grid) so they do not shift any row.
    let mut region = region.child(grid);
    for (index, badge) in live.snapshot.exit_badges.iter().enumerate() {
        region = region.child(exit_badge_el(badge, index, grid_w, row_h, key_prefix));
    }
    if let Some((top, height)) = live.thumb {
        let thumb_h = height * grid_h;
        let thumb_h = thumb_h.max(thumb_len(grid_h, 1.0, 1.0).min(28.0));
        region = region.child(
            scroll_thumb(
                ScrollThumb::Sleek,
                card_w - CARD_BORDER - LANE_W - GRID_PAD_X,
                0.0,
                grid_h,
                thumb_h,
                top * grid_h,
            )
            .key(format!("{key_prefix}terminal.thumb"))
            .role("scrollbar")
            .label(tr("terminal.scrollback_aria")),
        );
    }
    if live.scrolled_back() {
        region = region.child(jump_to_bottom(state, live, card_w, grid_h, key_prefix));
    }
    if let Some(bar) = &live.search {
        region = region.child(search_bar(state, bar, card_w, key_prefix));
    }
    if let Some(history) = &live.history {
        region = region.child(history_picker_el(history, card_w, key_prefix, family));
    }
    if let Some(paste) = &live.paste {
        region = region.child(paste_prompt_el(state, paste, card_w, key_prefix));
    }
    region
}

/// Command history palette floating at the top left of the grid.
fn history_picker_el(
    picker: &lumen_state::HistoryPickerView,
    card_w: f32,
    key_prefix: &str,
    family: Option<&str>,
) -> El {
    let width = (card_w - GRID_PAD_X - LANE_W - 16.0).clamp(240.0, 560.0);
    let page = crate::theme_tokens::terminal_bg();
    let field_w = (width - 20.0).max(80.0);
    let query_shown = fit_text(&picker.query, FS_SMALL, field_w - 12.0, false);
    let query = if picker.query.is_empty() {
        El::text(tr("terminal.history.filter_placeholder"), FS_SMALL, muted())
            .size(Size::Fixed(field_w - 12.0), Size::Fixed(16.0))
    } else {
        El::text(query_shown.clone(), FS_SMALL, t().foreground)
            .size(Size::Fixed(field_w - 12.0), Size::Fixed(16.0))
    };
    let mut field = row()
        .key(format!("{key_prefix}terminal.history.field"))
        .role("searchbox")
        .label(tr("terminal.history.filter_aria"))
        .size(Size::Fixed(field_w), Size::Fixed(26.0))
        .padding(Edges::xy(6.0, 0.0))
        .border(t().primary, 1.0)
        .radius(6.0)
        .align(Align::Center)
        .child(query);
    let caret_x = if query_shown.chars().count() < picker.query.chars().count() {
        None
    } else {
        let before: String = picker.query.chars().take(picker.caret).collect();
        Some(text_width_px(&before, FS_SMALL, false))
    };
    if let Some(caret_x) = caret_x {
        field = field.child(rule(6.0 + caret_x, 5.0, 1.0, 16.0, t().foreground));
    }
    let mut panel = col()
        .key(format!("{key_prefix}terminal.history"))
        .role("dialog")
        .label(tr("terminal.history.title"))
        .size(Size::Fixed(width), Size::Grow(1.0))
        .absolute(GRID_PAD_X, 4.0)
        .layer(4)
        .fill(over(t().card, page))
        .border(over(t().border, page), 1.0)
        .radius(8.0)
        .padding(edges(8.0, 6.0, 8.0, 6.0))
        .gap(4.0)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(26.0))
                .gap(6.0)
                .align(Align::Center)
                .child(field)
                .child(El::text(
                    tr_args(
                        "terminal.history.found",
                        &[("n", Arg::Str(&picker.total.to_string()))],
                    ),
                    FS_TINY,
                    muted(),
                )),
        );
    if picker.rows.is_empty() {
        panel = panel.child(El::text(tr("terminal.history.empty"), FS_SMALL, muted()));
        return panel;
    }
    for (index, command) in picker.rows.iter().enumerate() {
        let selected = index == picker.selected;
        let shown = shorten(&command.replace('\n', " ⏎ "), 90);
        panel = panel.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(24.0))
                .padding(Edges::xy(6.0, 0.0))
                .radius(4.0)
                .align(Align::Center)
                .fill(if selected {
                    over(t().accent, over(t().card, page))
                } else {
                    Color::TRANSPARENT
                })
                .child(mono_el(
                    shown,
                    FS_SMALL,
                    if selected {
                        t().accent_foreground
                    } else {
                        t().foreground
                    },
                    family,
                )),
        );
    }
    panel
}

/// Confirmation card for a multi-line paste: line count, preview and Cancel / Paste.
fn paste_prompt_el(
    state: &State,
    paste: &lumen_state::PastePromptView,
    card_w: f32,
    key_prefix: &str,
) -> El {
    let width = (card_w - 2.0 * GRID_PAD_X - 24.0).clamp(240.0, 420.0);
    let page = crate::theme_tokens::terminal_bg();
    let preview_lines: Vec<String> = paste
        .preview
        .lines()
        .take(3)
        .map(|line| fit_text(line, FS_SMALL, width - 32.0, false))
        .collect();
    let title = tr_args(
        "terminal.paste.title",
        &[("n", Arg::Str(&paste.lines.to_string()))],
    );
    let body = if preview_lines.is_empty() {
        tr("terminal.paste.only_breaks")
    } else {
        preview_lines.join("\n")
    };
    let x = ((card_w - width) / 2.0).max(8.0);
    let mut panel = col()
        .key(format!("{key_prefix}terminal.paste"))
        .role("dialog")
        .label(tr("terminal.paste.aria"))
        .size(Size::Fixed(width), Size::Grow(1.0))
        .absolute(x, 8.0)
        .layer(5)
        .fill(over(t().card, page))
        .border(yellow(), 1.0)
        .radius(8.0)
        .padding(edges(12.0, 10.0, 12.0, 10.0))
        .gap(8.0)
        .child(El::text(title, FS_BODY, t().foreground))
        .child(
            mono_el(body, FS_TINY, muted(), terminal_family(state))
                .wrap()
                .size(Size::Grow(1.0), Size::Fixed(54.0)),
        );
    if paste.truncated {
        panel = panel.child(El::text(tr("terminal.paste.truncated"), FS_TINY, muted()));
    }
    panel = panel.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(28.0))
            .gap(8.0)
            .align(Align::Center)
            .child(spacer())
            .child(
                small_button(
                    state,
                    &tr("common.cancel"),
                    &format!("{key_prefix}terminal.paste.cancel"),
                    68.0,
                )
                .on_press(|s: &mut State| s.terminal_cancel_paste()),
            )
            .child(
                small_button(
                    state,
                    &tr("terminal.paste.confirm"),
                    &format!("{key_prefix}terminal.paste.confirm"),
                    68.0,
                )
                .on_press(|s: &mut State| s.terminal_confirm_paste()),
            ),
    );
    panel
}

/// Per-command exit status badge at the right edge of the row where the command finished.
fn exit_badge_el(
    badge: &crate::terminal::ExitBadge,
    index: usize,
    grid_w: f32,
    row_h: f32,
    key_prefix: &str,
) -> El {
    let label = tr_args(
        "terminal.exit_badge",
        &[("n", Arg::Usize(badge.exit as usize))],
    );
    let width = 48.0;
    let x = (grid_w - width - 2.0).max(0.0);
    let y = f32::from(badge.row) * row_h + 2.0;
    let (tone, icon) = if badge.failed {
        (red(), AppIcon::Close)
    } else {
        (t().success, AppIcon::Check)
    };
    row()
        .key(format!("{key_prefix}terminal.badge.{index}"))
        .role("status")
        .label(tr_args(
            "terminal.command_aria",
            &[("label", Arg::Str(&label))],
        ))
        .size(Size::Fixed(width), Size::Fixed((row_h - 4.0).max(12.0)))
        .absolute(x, y)
        .layer(2)
        .fill(over(tone, crate::theme_tokens::terminal_bg()))
        .radius(4.0)
        .gap(4.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(icon), 8.0, t().accent_foreground))
        .child(El::text(
            badge.exit.to_string(),
            FS_TINY,
            t().accent_foreground,
        ))
}

/// "Jump to bottom" chip at the lower right of the grid while the view is in the history.
/// Overlay coordinates are relative to the region's content box (inside its padding).
fn jump_to_bottom(
    state: &State,
    live: &TerminalView,
    card_w: f32,
    grid_h: f32,
    key_prefix: &str,
) -> El {
    let key = format!("{key_prefix}terminal.jump");
    let label = tr_args(
        "terminal.rows_below",
        &[("n", Arg::Usize(live.snapshot.offset))],
    );
    let width = text_width_px(&label, FS_SMALL, false) + 56.0;
    let x = (card_w - GRID_PAD_X - LANE_W - width - 8.0).max(8.0);
    let y = (grid_h - 32.0).max(0.0);
    let hovered = is_hovered(state, &key);
    row()
        .button(key, tr("terminal.jump_bottom"))
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .absolute(x, y)
        .layer(2)
        .fill(if hovered {
            over(t().accent, crate::theme_tokens::terminal_bg())
        } else {
            over(t().card, crate::theme_tokens::terminal_bg())
        })
        .border(over(t().border, crate::theme_tokens::terminal_bg()), 1.0)
        .radius(12.0)
        .padding(Edges::xy(8.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(El::icon(
            icons::svg(AppIcon::ArrowDown),
            12.0,
            t().foreground,
        ))
        .child(El::text(label, FS_SMALL, t().foreground).size(
            Size::Fixed(
                text_width_px(
                    &tr_args(
                        "terminal.rows_below",
                        &[("n", Arg::Usize(live.snapshot.offset))],
                    ),
                    FS_SMALL,
                    false,
                ) + 2.0,
            ),
            Size::Fixed(16.0),
        ))
        .on_press(|s: &mut State| s.terminal_jump_to_bottom())
}

/// The find bar, floating at the top right of the grid (it never resizes the PTY).
fn search_bar(state: &State, bar: &SearchBarView, card_w: f32, key_prefix: &str) -> El {
    let max_w = (card_w - GRID_PAD_X - LANE_W - 16.0).max(140.0);
    let width = SEARCH_W.min(max_w);
    let x = (card_w - GRID_PAD_X - LANE_W - width - 8.0).max(8.0);
    let page = crate::theme_tokens::terminal_bg();
    let show_all = width >= 400.0;
    let show_summary = width >= 320.0;
    let mut controls_w = 24.0 * 5.0 + 2.0;
    let mut controls_n = 7.0;
    if show_all {
        controls_w += 40.0;
        controls_n += 1.0;
    }
    if show_summary {
        controls_w += 56.0;
        controls_n += 1.0;
    }
    let field_w = (width - 12.0 - controls_w - 4.0 * controls_n).max(64.0);
    let query_shown = fit_text(&bar.query, FS_SMALL, field_w - 12.0, false);
    let caret_x = if query_shown.chars().count() < bar.query.chars().count() {
        None
    } else {
        let before: String = bar.query.chars().take(bar.caret).collect();
        Some(text_width_px(&before, FS_SMALL, false))
    };
    let mut field = row()
        .key(format!("{key_prefix}terminal.search.field"))
        .role("searchbox")
        .label(tr("terminal.find_in_terminal"))
        .size(Size::Fixed(field_w), Size::Fixed(24.0))
        .padding(Edges::xy(6.0, 0.0))
        .border(
            if bar.focused {
                t().primary
            } else {
                over(t().border, page)
            },
            1.0,
        )
        .radius(6.0)
        .align(Align::Center);
    field = if bar.query.is_empty() {
        field.child(
            El::text(tr("terminal.find"), FS_SMALL, muted())
                .size(Size::Fixed(40.0), Size::Fixed(16.0)),
        )
    } else {
        field.child(
            El::text(query_shown, FS_SMALL, t().foreground)
                .size(Size::Fixed(field_w - 12.0), Size::Fixed(16.0)),
        )
    };
    if bar.focused
        && let Some(caret_x) = caret_x
    {
        field = field.child(rule(6.0 + caret_x, 4.0, 1.0, 16.0, t().foreground));
    }
    let summary = fit_text(&bar.summary, FS_TINY, 56.0, false);
    row()
        .key(format!("{key_prefix}terminal.search"))
        .role("search")
        .label(tr("terminal.search_aria"))
        .size(Size::Fixed(width), Size::Fixed(SEARCH_H))
        .absolute(x, 8.0)
        .layer(2)
        .fill(over(t().card, page))
        .border(over(t().border, page), 1.0)
        .radius(8.0)
        .padding(Edges::xy(6.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .child(field)
        .child(
            search_toggle(
                state,
                CASE_SENSITIVE_SVG,
                &format!("{key_prefix}terminal.search.case"),
                &tr("terminal.match_case"),
                bar.case_sensitive,
            )
            .on_press(|s: &mut State| s.terminal_search_toggle_case()),
        )
        .child(
            search_toggle(
                state,
                REGEX_SVG,
                &format!("{key_prefix}terminal.search.regex"),
                &tr("terminal.use_regex"),
                bar.regex,
            )
            .on_press(|s: &mut State| s.terminal_search_toggle_regex()),
        )
        .then_if(show_all, |row_el| {
            row_el.child(search_text_toggle(
                state,
                &format!("{key_prefix}terminal.search.all_tabs"),
                &tr("terminal.search.all_tabs"),
                &tr("terminal.search.all_tabs_aria"),
                bar.all_tabs,
            ))
        })
        .then_if(show_summary, |row_el| {
            row_el.child(
                El::text(summary, FS_TINY, muted())
                    .key(format!("{key_prefix}terminal.search.summary"))
                    .size(Size::Fixed(56.0), Size::Fixed(14.0)),
            )
        })
        .child(search_divider(page))
        .child(
            icon_button(
                state,
                AppIcon::ArrowUp,
                &format!("{key_prefix}terminal.search.prev"),
                &tr("terminal.prev_match"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| s.terminal_search_step(false)),
        )
        .child(
            icon_button(
                state,
                AppIcon::ArrowDown,
                &format!("{key_prefix}terminal.search.next"),
                &tr("terminal.next_match"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| s.terminal_search_step(true)),
        )
        .child(search_divider(page))
        .child(
            icon_button(
                state,
                AppIcon::Close,
                &format!("{key_prefix}terminal.search.close"),
                &tr("terminal.close_find"),
                12.0,
                muted(),
            )
            .on_press(|s: &mut State| s.terminal_search_close()),
        )
}

/// A 1px vertical rule separating control groups in the find bar.
fn search_divider(base: Color) -> El {
    row()
        .size(Size::Fixed(1.0), Size::Fixed(16.0))
        .fill(over(t().border, base))
}

/// A labelled toggle of the find bar that keeps the accent fill while on.
fn search_text_toggle(state: &State, key: &str, text: &str, label: &str, on: bool) -> El {
    let hovered = is_hovered(state, key);
    let filled = on || hovered;
    row()
        .button(key, label)
        .checked(on)
        .size(Size::Fixed(40.0), Size::Fixed(24.0))
        .fill(if filled {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .child(El::text(
            text,
            FS_TINY,
            if filled {
                t().accent_foreground
            } else {
                muted()
            },
        ))
        .on_press(|s: &mut State| s.terminal_search_toggle_all_tabs())
}

/// An option toggle of the find bar: a 24px icon button that keeps the accent fill while on.
fn search_toggle(state: &State, svg: &'static str, key: &str, label: &str, on: bool) -> El {
    let hovered = is_hovered(state, key);
    let filled = on || hovered;
    row()
        .button(key, label)
        .checked(on)
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .fill(if filled {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .child(El::icon(
            svg,
            14.0,
            if filled {
                t().accent_foreground
            } else {
                muted()
            },
        ))
}

/// `text` shortened in the middle so both the start and the last folders stay visible.
fn fit_path_tail(text: &str, size: f32, max_width: f32) -> String {
    if text_width_px(text, size, false) <= max_width {
        return text.to_owned();
    }
    let ell_w = text_width_px("…", size, false);
    if max_width <= ell_w * 2.0 {
        return "…".to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut left = 0usize;
    let mut left_w = 0.0_f32;
    while left < chars.len() {
        let w = text_width_px(&chars[left].to_string(), size, false);
        if left_w + w > (max_width - ell_w) * 0.4 {
            break;
        }
        left_w += w;
        left += 1;
    }
    let mut right = chars.len();
    let mut right_w = 0.0_f32;
    while right > left {
        let w = text_width_px(&chars[right - 1].to_string(), size, false);
        if left_w + right_w + w + ell_w > max_width {
            break;
        }
        right_w += w;
        right -= 1;
    }
    let mut out: String = chars[..left].iter().collect();
    out.push('…');
    out.extend(chars[right..].iter());
    out
}

/// Bottom row: key hints, or while the shell is gone how it ended with a Restart button.
fn terminal_hint_row(
    state: &State,
    live: Option<&TerminalView>,
    card_w: f32,
    exited: bool,
    key_prefix: &str,
) -> El {
    let hint_budget = (card_w - 28.0).max(80.0);
    let key = mod_key();
    if exited {
        let how = live
            .and_then(|view| view.exit.clone())
            .unwrap_or_else(|| tr("terminal.exited"));
        let button_w = 72.0;
        let text = fit_text(
            &tr_args("terminal.process_exited", &[("how", Arg::Str(&how))]),
            FS_CAPTION,
            (hint_budget - button_w - 8.0).max(60.0),
            false,
        );
        return row()
            .size(Size::Grow(1.0), Size::Fixed(TERMINAL_HINT_H))
            .align(Align::Center)
            .padding(Edges::xy(14.0, 0.0))
            .gap(8.0)
            .child(
                fixed_label(&text, FS_CAPTION, red(), 16.0)
                    .key(format!("{key_prefix}terminal.hint")),
            )
            .child(spacer())
            .child(
                small_button(
                    state,
                    &tr("terminal.restart"),
                    &format!("{key_prefix}terminal.restart.exit"),
                    button_w,
                )
                .on_press(|s: &mut State| s.terminal_restart()),
            );
    }
    let split = state.panels().center_tab == CenterTab::Chat;
    // A live shell owns Esc (vim, less, fzf); only an exited one leaves to chat.
    let (hint_full, hint_short) = if split {
        (
            tr_args("terminal.hint.split_full", &[("key", Arg::Str(key))]),
            tr_args("terminal.hint.split_short", &[("key", Arg::Str(key))]),
        )
    } else {
        (
            tr_args("terminal.hint.terminal_full", &[("key", Arg::Str(key))]),
            tr_args("terminal.hint.terminal_short", &[("key", Arg::Str(key))]),
        )
    };
    let integration = live.map(|view| view.shell_integration);
    let show_integration = card_w >= 420.0 && integration.is_some();
    let integration_label = match integration {
        Some(true) => tr("terminal.shell_integration"),
        Some(false) => tr("terminal.no_integration"),
        None => String::new(),
    };
    let integration_w = if show_integration {
        text_width_px(&integration_label, FS_TINY, false) + 16.0
    } else {
        0.0
    };
    let hint_budget =
        (hint_budget - integration_w - if show_integration { 12.0 } else { 0.0 }).max(80.0);
    // The shell's directory takes the left of the row (up to 45%), the hint the rest.
    let cwd = live
        .and_then(|view| view.cwd.as_deref())
        .map(|cwd| fit_path_tail(cwd, FS_TINY, hint_budget * 0.45));
    let hint_budget = cwd.as_ref().map_or(hint_budget, |cwd| {
        (hint_budget - text_width_px(cwd, FS_TINY, false) - 16.0).max(0.0)
    });
    let hint_text = if text_width_px(&hint_full, FS_TINY, false) <= hint_budget {
        hint_full
    } else {
        hint_short
    };
    let hint = fit_text(&hint_text, FS_TINY, hint_budget, false);
    let mut hint_row = row()
        .size(Size::Grow(1.0), Size::Fixed(TERMINAL_HINT_H))
        .align(Align::Center)
        .padding(Edges::xy(14.0, 0.0));
    if let Some(cwd) = cwd {
        hint_row = hint_row
            .child(
                fixed_label(&cwd, FS_TINY, t().foreground, 16.0)
                    .key(format!("{key_prefix}terminal.cwd")),
            )
            .child(spacer());
    }
    if hint_budget >= 40.0 {
        hint_row = hint_row.child(
            fixed_label(&hint, FS_TINY, muted(), 16.0).key(format!("{key_prefix}terminal.hint")),
        );
    }
    if show_integration {
        let active = integration == Some(true);
        hint_row = hint_row.child(
            row()
                .key(format!("{key_prefix}terminal.integration"))
                .role("status")
                .label(integration_label.clone())
                .size(Size::Fixed(integration_w), Size::Fixed(16.0))
                .gap(5.0)
                .align(Align::Center)
                .child(
                    row()
                        .size(Size::Fixed(6.0), Size::Fixed(6.0))
                        .radius(3.0)
                        .fill(if active {
                            crate::view::theme::green()
                        } else {
                            muted()
                        }),
                )
                .child(El::text(integration_label, FS_TINY, muted())),
        );
    }
    hint_row
}

/// Full toolbar title for the hover tooltip of a truncated title.
pub(in crate::view) fn terminal_title_tooltip(state: &State) -> String {
    state
        .terminal_view()
        .and_then(|view| view.title.clone())
        .unwrap_or_else(|| tr("terminal.title"))
}

/// Full bottom-row hint for the hover tooltip of a truncated hint.
pub(in crate::view) fn terminal_hint_tooltip(state: &State) -> String {
    let key = mod_key();
    if let Some(exit) = state.terminal_view().and_then(|view| view.exit.clone()) {
        return tr_args("terminal.process_exited", &[("how", Arg::Str(&exit))]);
    }
    if state.panels().center_tab == CenterTab::Chat {
        tr_args("terminal.hint.split_full", &[("key", Arg::Str(key))])
    } else {
        tr_args("terminal.hint.terminal_full", &[("key", Arg::Str(key))])
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use lumen_core::dock::SplitAxis;
    #[cfg(unix)]
    use lumen_core::tabs::TabKind;
    #[cfg(unix)]
    use lumen_framework::{Env, Runtime};

    use super::*;
    #[cfg(unix)]
    use crate::view::view;

    #[cfg(unix)]
    fn laid_out(state: State, size: (f32, f32)) -> Runtime<State> {
        let mut runtime = Runtime::new(state, view, size, Env::default());
        runtime.frame(0.0);
        runtime
    }

    #[cfg(unix)]
    fn assert_grid_matches(runtime: &Runtime<State>, key: &str) {
        let grid = runtime
            .state()
            .reported_terminal_grid()
            .expect("the terminal reported its grid");
        let painted = runtime.presented(key).expect("grid element laid out");
        assert!(
            (painted.x - grid.x).abs() < 0.6 && (painted.y - grid.y).abs() < 0.6,
            "{key}: painted at ({}, {}), reported ({}, {})",
            painted.x,
            painted.y,
            grid.x,
            grid.y
        );
        assert!((painted.w - f32::from(grid.cols) * grid.cell_w).abs() < 0.6);
        assert!((painted.h - f32::from(grid.rows) * grid.row_h).abs() < 0.6);
    }

    #[test]
    #[cfg(unix)]
    fn the_reported_grid_is_where_the_primary_terminal_is_painted() {
        for size in [(1568.0, 1005.0), (1200.0, 800.0), (1000.0, 700.0)] {
            let dir = std::env::temp_dir().join(format!("lumen-term-view-{}", std::process::id()));
            let mut state = State::new_with_data_dir(dir.clone());
            state.handle_resize(size.0, size.1);
            assert!(state.seed_live_terminal(), "a PTY is available");
            let runtime = laid_out(state, size);
            assert_grid_matches(&runtime, "terminal.grid");
            let grid = runtime.state().reported_terminal_grid().expect("grid");
            assert!(grid.rows >= 4 && grid.cols >= 30, "{grid:?}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    #[cfg(unix)]
    fn the_reported_grid_is_where_a_split_pane_terminal_is_painted() {
        let dir =
            std::env::temp_dir().join(format!("lumen-term-view-split-{}", std::process::id()));
        let mut state = State::new_with_data_dir(dir.clone());
        state.handle_resize(1400.0, 900.0);
        state.split_tab(TabKind::Terminal, SplitAxis::Horizontal);
        let runtime = laid_out(state, (1400.0, 900.0));
        let grid_key = (1..8u32)
            .map(|group| format!("dock.{group}.terminal.grid"))
            .find(|key| runtime.presented(key).is_some())
            .expect("a dock terminal grid is laid out");
        assert_grid_matches(&runtime, &grid_key);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real shell with 300 lines of history, laid out once.
    #[cfg(unix)]
    fn runtime_with_history(name: &str) -> (Runtime<State>, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("lumen-term-view-{name}-{}", std::process::id()));
        let mut state = State::new_with_data_dir(dir.clone());
        state.handle_resize(1400.0, 900.0);
        state.open_terminal();
        let mut runtime = Runtime::new(state, view, (1400.0, 900.0), Env::default());
        runtime.frame(0.0);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut last_sent: Option<std::time::Instant> = None;
        while std::time::Instant::now() < end {
            runtime.state_mut().tick();
            // Type once the shell has drawn its prompt, again if a slow profile ate the line.
            let prompt_up = runtime
                .state()
                .terminal_screen()
                .is_some_and(|(lines, ..)| lines.iter().any(|line| !line.trim().is_empty()));
            if prompt_up
                && last_sent.is_none_or(|at| at.elapsed() > std::time::Duration::from_secs(8))
            {
                // Typed, not pasted: a pasted newline would stay in a bracketed-paste prompt.
                runtime
                    .state_mut()
                    .handle_key(lumen_framework::KeyInput::Text(
                        "seq 1 300; echo DONE300".into(),
                    ));
                runtime
                    .state_mut()
                    .handle_key(lumen_framework::KeyInput::Enter);
                last_sent = Some(std::time::Instant::now());
            }
            if runtime
                .state()
                .terminal_view()
                .is_some_and(|view| view.snapshot.history > 100)
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        eprintln!(
            "SCREEN: {:?} sent={last_sent:?} {:?}",
            runtime.state().terminal_screen().map(|s| s.0),
            runtime.state().terminal_view().map(|v| v.snapshot.history)
        );
        (runtime, dir)
    }

    #[test]
    #[cfg(unix)]
    fn scrollbar_thumb_jump_chip_and_search_bar_sit_inside_the_card() {
        let (mut runtime, dir) = runtime_with_history("overlays");
        runtime.mark_dirty();
        runtime.frame(0.0);
        let grid = runtime.state().reported_terminal_grid().expect("grid");
        let track = grid.track.expect("history gives a scrollbar track");
        let state = runtime.state_mut();
        state.handle_scroll_at(grid.x + 20.0, grid.y + 20.0, 19.0 * 5.0);
        state.terminal_search_open();
        // Query the typed command line, which is already in the history once the shell has
        // emitted >100 rows. A query that also matches the live screen would reveal a match
        // there and scroll back to the bottom, hiding the jump chip.
        state.handle_key(lumen_framework::KeyInput::Text("seq 1 300".into()));
        runtime.mark_dirty();
        assert!(
            runtime
                .state()
                .terminal_view()
                .is_some_and(|view| view.scrolled_back()),
            "searching a history-only match keeps the view scrolled back"
        );
        runtime.frame(0.0);
        let card = runtime.presented("terminal.body").expect("card");
        let inside = |key: &str| {
            let rect = runtime
                .presented(key)
                .unwrap_or_else(|| panic!("{key} is laid out"));
            assert!(
                rect.x >= card.x - 0.5
                    && rect.y >= card.y - 0.5
                    && rect.x + rect.w <= card.x + card.w + 0.5
                    && rect.y + rect.h <= card.y + card.h + 0.5,
                "{key} {rect:?} escapes the card {card:?}"
            );
            rect
        };
        let thumb = inside("terminal.thumb");
        assert!(
            thumb.x >= track.x - 0.5 && thumb.x + thumb.w <= track.x + track.w + 0.5,
            "thumb {thumb:?} sits in the reported track {track:?}"
        );
        assert!(thumb.y >= track.y - 0.5 && thumb.y + thumb.h <= track.y + track.h + 0.5);
        let jump = inside("terminal.jump");
        let grid_area = runtime.presented("terminal.grid").expect("grid");
        assert!(
            jump.y + jump.h <= grid_area.y + grid_area.h + 0.5,
            "the chip floats over the grid"
        );
        let search = inside("terminal.search");
        assert!(
            search.x + search.w <= track.x + 0.5,
            "the find bar stays left of the scrollbar"
        );
        assert!(search.y >= grid_area.y - 0.5);
        // The option toggles sit inside the bar, between the field and the hit count.
        let field = inside("terminal.search.field");
        for key in ["terminal.search.case", "terminal.search.regex"] {
            let toggle = inside(key);
            assert!(
                toggle.x >= field.x + field.w - 0.5
                    && toggle.x + toggle.w <= search.x + search.w + 0.5
                    && toggle.y >= search.y - 0.5
                    && toggle.y + toggle.h <= search.y + search.h + 0.5,
                "{key} {toggle:?} sits in the bar {search:?}"
            );
        }
        assert!(field.w >= 120.0, "the query field keeps room: {field:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exit_badges_show_the_status_code_and_failure_state() {
        let failed = crate::terminal::ExitBadge {
            row: 2,
            exit: 2,
            failed: true,
        };
        let ok = crate::terminal::ExitBadge {
            row: 0,
            exit: 0,
            failed: false,
        };
        let (texts, _) = describe(&exit_badge_el(&failed, 1, 300.0, 19.0, ""));
        assert_eq!(texts, ["2"], "the badge shows the exit code");
        let (texts, _) = describe(&exit_badge_el(&ok, 0, 300.0, 19.0, ""));
        assert_eq!(texts, ["0"]);
        let el = exit_badge_el(&failed, 1, 300.0, 19.0, "");
        assert_eq!(el.key.as_deref(), Some("terminal.badge.1"));
    }

    #[test]
    fn named_palette_colors_drive_the_terminal_surface() {
        let palette = lumen_terminal::terminal::TerminalPalette::Ember;
        crate::theme_tokens::set_terminal_colors(palette.colors());
        let (r, g, b) = palette.colors().background;
        assert_eq!(crate::theme_tokens::terminal_bg(), Color::rgb(r, g, b));
        let (r, g, b) = palette.colors().foreground;
        assert_eq!(crate::theme_tokens::terminal_fg(), Color::rgb(r, g, b));
        crate::theme_tokens::set_terminal_colors(
            lumen_terminal::terminal::TerminalPalette::Midnight.colors(),
        );
    }

    #[test]
    fn a_long_directory_keeps_its_last_folders() {
        let path = "~/Documents/lumen/crates/lumen-state/src/terminal";
        assert_eq!(fit_path_tail(path, FS_TINY, 10_000.0), path);
        let cut = fit_path_tail(path, FS_TINY, 120.0);
        assert!(cut.starts_with("~/") && cut.ends_with("terminal"), "{cut}");
        assert!(text_width_px(&cut, FS_TINY, false) <= 120.0);
        assert_eq!(fit_path_tail(path, FS_TINY, 1.0), "…");
    }

    #[test]
    fn dim_inverse_selection_and_search_colours_compose() {
        let default_fg = Color::rgb(200, 200, 200);
        let plain = TerminalCell::default();
        assert_eq!(terminal_cell_colors(&plain, default_fg), (default_fg, None));
        let inverse = TerminalCell {
            fg: Some((10, 20, 30)),
            bg: Some((40, 50, 60)),
            inverse: true,
            ..TerminalCell::default()
        };
        assert_eq!(
            terminal_cell_colors(&inverse, default_fg),
            (Color::rgb(40, 50, 60), Some(Color::rgb(10, 20, 30)))
        );
        let hidden = TerminalCell {
            bg: Some((1, 2, 3)),
            hidden: true,
            ..TerminalCell::default()
        };
        assert_eq!(
            terminal_cell_colors(&hidden, default_fg).0,
            Color::rgb(1, 2, 3)
        );
        let dim = TerminalCell {
            dim: true,
            ..TerminalCell::default()
        };
        assert_ne!(terminal_cell_colors(&dim, default_fg).0, default_fg);
        let current = TerminalCell {
            highlight: Highlight::Current,
            ..TerminalCell::default()
        };
        let found = TerminalCell {
            highlight: Highlight::Found,
            ..TerminalCell::default()
        };
        assert_ne!(
            terminal_cell_colors(&current, default_fg).1,
            terminal_cell_colors(&found, default_fg).1
        );
    }

    fn walk(el: &El, texts: &mut Vec<String>, nodes: &mut usize) {
        *nodes += 1;
        if let lumen_framework::NodeKind::Text(spec) = &el.kind {
            texts.push(spec.content.clone());
        }
        for child in &el.children {
            walk(child, texts, nodes);
        }
    }

    fn describe(el: &El) -> (Vec<String>, usize) {
        let (mut texts, mut nodes) = (Vec::new(), 0);
        walk(el, &mut texts, &mut nodes);
        (texts, nodes)
    }

    #[test]
    fn rows_group_cells_into_runs_and_decorate_them() {
        let default_fg = Color::rgb(200, 200, 200);
        let cell = |ch: char| TerminalCell {
            ch,
            ..TerminalCell::default()
        };
        let mut cells: Vec<TerminalCell> = "abcdef".chars().map(cell).collect();
        // Same style everywhere: one label, one node besides the row.
        let (texts, nodes) = describe(&terminal_row_el(
            &cells, None, 12.5, 19.0, 6, default_fg, None,
        ));
        assert_eq!(texts, ["abcdef"]);
        let plain_nodes = nodes;
        cells[2].underline = Underline::Curly;
        cells[3].underline = Underline::Curly;
        cells[4].strike = true;
        let (texts, nodes) = describe(&terminal_row_el(
            &cells, None, 12.5, 19.0, 6, default_fg, None,
        ));
        assert_eq!(
            texts,
            ["ab", "cd", "e", "f"],
            "runs split where the decoration changes"
        );
        assert!(
            nodes > plain_nodes + 4,
            "curly underline and strike add rectangles ({nodes})"
        );
        let wide = TerminalCell {
            ch: '한',
            width: 2,
            ..TerminalCell::default()
        };
        let spacer = TerminalCell {
            width: 0,
            ..TerminalCell::default()
        };
        let row_with_wide = [cell('a'), wide, spacer, cell('b')];
        let (texts, _) = describe(&terminal_row_el(
            &row_with_wide,
            None,
            12.5,
            19.0,
            4,
            default_fg,
            None,
        ));
        assert_eq!(texts, ["a한b"], "the spacer cell adds no text");
        // Blank default cells draw nothing at all.
        let blank = vec![TerminalCell::default(); 10];
        let (texts, nodes) = describe(&terminal_row_el(
            &blank, None, 12.5, 19.0, 10, default_fg, None,
        ));
        assert!(texts.is_empty());
        assert_eq!(nodes, 1, "only the row itself");
        // A cursor adds exactly one node.
        let cursor = CursorDraw {
            col: 2,
            shape: CursorShape::Beam,
            focused: true,
        };
        let (_, nodes) = describe(&terminal_row_el(
            &blank,
            Some(cursor),
            12.5,
            19.0,
            10,
            default_fg,
            None,
        ));
        assert_eq!(nodes, 2);
    }

    #[test]
    fn named_terminal_family_reaches_every_text_run_and_the_history_overlay_paints() {
        let default_fg = Color::rgb(200, 200, 200);
        let cells: Vec<TerminalCell> = "abc"
            .chars()
            .map(|ch| TerminalCell {
                ch,
                ..TerminalCell::default()
            })
            .collect();
        let el = terminal_row_el(&cells, None, 12.5, 19.0, 3, default_fg, Some("Menlo"));
        fn families(el: &El, out: &mut Vec<Option<String>>) {
            if let lumen_framework::NodeKind::Text(spec) = &el.kind {
                out.push(spec.family.as_deref().map(str::to_owned));
            }
            for child in &el.children {
                families(child, out);
            }
        }
        let mut found = Vec::new();
        families(&el, &mut found);
        assert!(
            !found.is_empty()
                && found
                    .iter()
                    .all(|family| family.as_deref() == Some("Menlo")),
            "{found:?}"
        );
        // The history palette uses the chosen family for command rows too.
        let picker = lumen_state::HistoryPickerView {
            query: "ec".into(),
            caret: 2,
            selected: 0,
            rows: vec!["echo one".into(), "echo two".into()],
            total: 2,
        };
        let panel = history_picker_el(&picker, 620.0, "", Some("Menlo"));
        let (texts, _) = describe(&panel);
        assert!(texts.iter().any(|text| text == "echo one"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "echo two"), "{texts:?}");
        assert!(panel.key.as_deref() == Some("terminal.history"));
        // The paste prompt shows the line count, preview and both actions.
        let dir = std::env::temp_dir().join(format!("lumen-paste-view-{}", std::process::id()));
        let state = State::new_with_data_dir(dir.clone());
        let prompt = lumen_state::PastePromptView {
            lines: 3,
            preview: "one\ntwo\nthree".into(),
            truncated: false,
        };
        let panel = paste_prompt_el(&state, &prompt, 620.0, "");
        let (texts, _) = describe(&panel);
        assert!(
            texts.iter().any(|text| text.contains("Paste 3 lines")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|text| text.contains("one\ntwo\nthree")));
        assert!(texts.iter().any(|text| text == "Cancel"));
        assert!(texts.iter().any(|text| text == "Paste"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    #[cfg(unix)]
    fn not_started_terminal_shows_centered_empty_state_with_restart() {
        let dir = std::env::temp_dir().join(format!("lumen-term-empty-{}", std::process::id()));
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.handle_resize(1400.0, 900.0);
        state.show_center(CenterTab::Terminal);
        let runtime = laid_out(state, (1400.0, 900.0));
        let text = runtime.tree_text();
        for key in ["key=terminal.empty", "key=terminal.start"] {
            assert!(text.contains(key), "missing {key} in {text}");
        }
        assert!(text.contains("Terminal not started"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
