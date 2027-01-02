//! Editor tab strip, breadcrumb trail, split pane shell and Go to Symbol overlay.

use crate::icons::{self, AppIcon};
use crate::state::SymbolRow;
use crate::theme_tokens::SPACE_XS;
use crate::theme_tokens::fg_u8;
use crate::view::field::{FieldLook, query_line};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::viewer::split_code_body;
use crate::view::pickers::{PICKER_EMPTY_H, picker_empty};
use crate::view::prelude::*;
use crate::view::text::{shorten, text_width_px};
use crate::view::theme::{
    ALPHA_FADED, ALPHA_HOVER, ALPHA_PRESSED, ALPHA_SUBDUED, ALPHA_TINT, ALPHA_TRACK,
    CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_MD, LINE_H_BODY,
    LINE_H_SMALL, RADIUS_MD, RADIUS_XS, SPACE_LG, SPACE_MD, SPACE_SM, TARGET_MIN, accent, divider,
    edges, fg_text, muted, sidebar_surface,
};
use crate::view::widgets::is_hovered;
use lumen_i18n::Arg;

/// Height of the tab strip row.
pub(super) const TAB_STRIP_H: f32 = CONTROL_LARGE;
/// Pill height of one tab.
const TAB_PILL_H: f32 = CONTROL_COMPACT;
/// Height of the breadcrumb row.
pub(super) const BREADCRUMB_H: f32 = CONTROL_INNER;
/// Height of one pane's title row while split.
const PANE_HEAD_H: f32 = CONTROL_COMPACT;
/// Rows the Go to Symbol overlay shows at once.
const PICKER_ROWS: usize = 8;
/// Width of one picker row.
const PICKER_ROW_H: f32 = CONTROL_COMPACT;

/// The strip of open buffers: title, dirty dot, close button; click switches, drag reorders.
pub(in crate::view) fn viewer_tab_strip(state: &State, width: f32) -> Option<El> {
    let tabs = state.editor_tabs();
    if tabs.len() < 2 {
        return None;
    }
    let active = tabs.iter().find(|tab| tab.active).map(|tab| tab.index);
    let mut strip = row()
        .key("editor.tabs")
        .role("tablist")
        .label(tr("inspector.tabs.open_buffers"))
        .size(Size::Grow(1.0), Size::Fixed(TAB_STRIP_H))
        .fill(sidebar_surface())
        .padding(Edges::xy(SPACE_SM, SPACE_XS))
        .gap(SPACE_SM)
        .align(Align::Center);
    let budget = (width - 12.0).max(80.0);
    let mut used = 0.0_f32;
    for tab in &tabs {
        let label = shorten(&tab.title, 18);
        // Pinned tabs stay compact; preview tabs keep the full title width.
        let want = if tab.pinned {
            (text_width_px(&label, FS_SMALL, false) + 42.0).clamp(48.0, 96.0)
        } else {
            (text_width_px(&label, FS_SMALL, false) + 50.0).clamp(58.0, 150.0)
        };
        if used + want > budget && !tab.active && used > 60.0 {
            continue;
        }
        used += want;
        let index = tab.index;
        let is_active = active == Some(index);
        let key = format!("editor.tab.{index}");
        let close_key = format!("editor.tab.{index}.close");
        let hovered = is_hovered(state, &key) || is_hovered(state, &close_key);
        let mut cell = crate::view::widgets::press::Pressable::new(
            format!("editor.tab.{index}"),
            tr_args(
                "inspector.tabs.show_tab",
                &[("title", Arg::Str(&tab.title))],
            ),
        )
        .frame(
            row()
                .key(key)
                .role("tab")
                .control()
                .label({
                    let mut text = tab.title.clone();
                    if tab.dirty {
                        text.push_str(&tr("inspector.tabs.unsaved"));
                    }
                    if tab.pinned {
                        text.push_str(" · ");
                        text.push_str(&tr("inspector.tabs.pinned"));
                    }
                    text
                })
                .size(Size::Fixed(want), Size::Fixed(TAB_PILL_H))
                .padding(edges(SPACE_MD, 0.0, SPACE_XS, 0.0))
                .gap(SPACE_XS)
                .radius(RADIUS_MD)
                .align(Align::Center),
        )
        .on_press(move |s: &mut State| s.switch_editor_tab(index));
        if is_active {
            cell = cell
                .fill(fg_u8(ALPHA_PRESSED))
                .border(fg_u8(ALPHA_FADED), 1.0);
        } else if hovered {
            cell = cell.fill(fg_u8(ALPHA_HOVER));
        }
        let title_el = El::text(label, FS_SMALL, if is_active { fg_text() } else { muted() })
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL));
        // A preview tab shows its title in italic until edited, pinned or moved.
        let title_el = if tab.preview {
            title_el.italic()
        } else {
            title_el
        };
        cell = cell.child(title_el);
        // One slot for the unsaved dot and the close button: the dot gives way on hover.
        if tab.dirty && !hovered {
            cell = cell.child(
                row()
                    .key(format!("editor.tab.{index}.dirty"))
                    .size(Size::Fixed(TARGET_MIN), Size::Fixed(TARGET_MIN))
                    .center()
                    .child(
                        row()
                            .size(Size::Fixed(6.0), Size::Fixed(6.0))
                            .radius(RADIUS_XS)
                            .fill(accent()),
                    ),
            );
        } else if is_active || hovered || !tab.dirty {
            let close_hovered = is_hovered(state, &close_key);
            let close_index = index;
            cell = cell.child(
                crate::view::widgets::press::Pressable::new(
                    close_key.clone(),
                    tr_args(
                        "inspector.tabs.close_tab",
                        &[("title", Arg::Str(&tab.title))],
                    ),
                )
                .frame(row().key(close_key).role("button").control().label(tr_args(
                    "inspector.tabs.close_tab",
                    &[("title", Arg::Str(&tab.title))],
                )))
                .size(Size::Fixed(TARGET_MIN), Size::Fixed(TARGET_MIN))
                .center()
                .radius(RADIUS_XS)
                .fill(if close_hovered {
                    fg_u8(ALPHA_TRACK)
                } else {
                    Color::TRANSPARENT
                })
                .child(El::icon(
                    icons::svg(AppIcon::Close),
                    crate::view::theme::ICON_SM,
                    if close_hovered { fg_text() } else { muted() },
                ))
                .on_press(move |s: &mut State| s.close_editor_tab(close_index)),
            );
        } else {
            cell = cell.child(row().size(Size::Fixed(TARGET_MIN), Size::Fixed(TARGET_MIN)));
        }
        strip = strip.child(cell);
    }
    Some(strip)
}

/// Middle-ellipsis a path segment so its first and last characters stay visible.
fn fit_middle(text: &str, size: f32, max_w: f32) -> String {
    if text_width_px(text, size, false) <= max_w {
        return text.to_owned();
    }
    let ell_w = text_width_px("…", size, false);
    if max_w <= ell_w * 2.0 {
        return "…".to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut left = 0usize;
    let mut left_w = 0.0_f32;
    while left < chars.len() {
        let w = text_width_px(&chars[left].to_string(), size, false);
        if left_w + w > (max_w - ell_w) * 0.5 {
            break;
        }
        left_w += w;
        left += 1;
    }
    let mut right = chars.len();
    let mut right_w = 0.0_f32;
    while right > left {
        let w = text_width_px(&chars[right - 1].to_string(), size, false);
        if left_w + right_w + w + ell_w > max_w {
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

/// Path segments and the enclosing symbol trail of the caret or viewed line.
pub(in crate::view) fn viewer_breadcrumb_row(state: &State, width: f32) -> Option<El> {
    let segments = state.inspector().viewer.map(|viewer| {
        viewer
            .path
            .split('/')
            .filter(|part| !part.is_empty())
            .count()
    })?;
    let crumbs = state.breadcrumbs();
    // The header already shows the path: the row earns its height only with a symbol trail.
    if crumbs.len() <= segments {
        return None;
    }
    let mut bar = row()
        .key("viewer.breadcrumbs")
        .role("navigation")
        .label(tr("inspector.tabs.breadcrumbs"))
        .size(Size::Grow(1.0), Size::Fixed(BREADCRUMB_H))
        .padding(Edges::xy(SPACE_LG, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .clip();
    let mut remaining = (width - 24.0).max(40.0);
    let last_index = crumbs.len().saturating_sub(1);
    for (index, segment) in crumbs.iter().enumerate() {
        let is_last = index == last_index;
        let sep_w = if index == 0 { 0.0 } else { 9.0 };
        if remaining < 24.0 {
            break;
        }
        let budget = (remaining - sep_w - 5.0).max(8.0);
        let text = fit_middle(segment, FS_SMALL, budget);
        let text_w = (text_width_px(&text, FS_SMALL, false) + 1.0).min(budget);
        if index > 0 {
            bar = bar.child(
                El::text("›", FS_SMALL, muted()).size(Size::Fixed(9.0), Size::Fixed(LINE_H_SMALL)),
            );
        }
        bar = bar.child(
            El::text(text, FS_SMALL, if is_last { fg_text() } else { muted() })
                .key(format!("viewer.breadcrumb.{index}"))
                .size(Size::Fixed(text_w.max(8.0)), Size::Fixed(LINE_H_SMALL)),
        );
        remaining -= text_w + sep_w + 5.0;
    }
    Some(bar)
}

/// Two panes side by side: the primary editor/viewer on the left, the split pane on the right.
/// Each pane has a small title row that takes keyboard scrolling for that pane.
pub(in crate::view) fn viewer_split_body(state: &State, width: f32, body_h: f32) -> El {
    let divider_w = 1.0;
    let (left_w, right_w) = state.split_pane_widths(width);
    let editor_right = state.split_editor_on_right();
    let (primary_w, pane_w) = if editor_right {
        (right_w, left_w)
    } else {
        (left_w, right_w)
    };
    let inner_h = (body_h - PANE_HEAD_H).max(40.0);
    let primary_path = state
        .inspector()
        .viewer
        .map(|viewer| viewer.path.clone())
        .unwrap_or_default();
    let split_focused = state.split_editor_view().is_some_and(|split| split.focused);
    let primary_head = pane_head(
        &primary_path,
        !split_focused,
        "split.head.primary",
        |s| s.focus_primary_pane(),
        None,
    );
    let split_head = pane_head(
        state
            .split_editor_view()
            .map(|split| split.path)
            .unwrap_or(""),
        split_focused,
        "split.head.split",
        |s| s.activate_split_pane(),
        Some(state.split_scroll_sync()),
    );
    let primary = col()
        .key("split.pane.primary")
        .size(Size::Fixed(primary_w), Size::Fixed(body_h))
        .clip()
        .child(primary_head)
        .child(super::viewer::viewer_prompt_and_body(
            state, primary_w, inner_h,
        ));
    let split = col()
        .key("split.pane.secondary")
        .size(Size::Fixed(pane_w), Size::Fixed(body_h))
        .clip()
        .child(split_head)
        .child(match state.split_editor_view() {
            Some(view) => split_code_body(state, &view, pane_w, inner_h),
            None => col().size(Size::Fixed(pane_w), Size::Fixed(inner_h)),
        });
    let (first, second) = if editor_right {
        (split, primary)
    } else {
        (primary, split)
    };
    row()
        .key("split.body")
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(0.0)
        .child(first)
        .child(
            col()
                .key("split.divider")
                .size(Size::Fixed(divider_w), Size::Fixed(body_h))
                .fill(divider()),
        )
        .child(second)
}

fn pane_head(
    path: &str,
    focused: bool,
    key: &str,
    focus: fn(&mut State),
    sync: Option<bool>,
) -> El {
    let title = path.rsplit('/').next().unwrap_or(path);
    let mut head = crate::view::widgets::press::Pressable::new(
        key.to_owned(),
        tr_args("inspector.tabs.focus_pane", &[("title", Arg::Str(title))]),
    )
    .frame(
        row()
            .key(key.to_owned())
            .role("button")
            .control()
            .label(tr_args(
                "inspector.tabs.focus_pane",
                &[("title", Arg::Str(title))],
            )),
    )
    .size(Size::Grow(1.0), Size::Fixed(PANE_HEAD_H))
    .padding(Edges::xy(SPACE_MD, 0.0))
    .gap(SPACE_XS)
    .align(Align::Center)
    .fill(if focused {
        fg_u8(ALPHA_TINT)
    } else {
        sidebar_surface()
    })
    .child(
        row()
            .size(Size::Fixed(SPACE_SM), Size::Fixed(SPACE_SM))
            .radius(RADIUS_XS)
            .fill(if focused { accent() } else { divider() }),
    )
    .child(
        El::mono(
            shorten(title, 24),
            FS_SMALL,
            if focused { fg_text() } else { muted() },
        )
        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
    );
    if let Some(sync_on) = sync {
        head = head.child(
            crate::view::widgets::press::Pressable::new(
                "split.sync",
                if sync_on {
                    tr("inspector.tabs.turn_scroll_sync_off")
                } else {
                    tr("inspector.tabs.turn_scroll_sync_on")
                },
            )
            .frame(
                row()
                    .key("split.sync")
                    .role("button")
                    .control()
                    .label(if sync_on {
                        tr("inspector.tabs.scroll_sync_on")
                    } else {
                        tr("inspector.tabs.scroll_sync_off")
                    }),
            )
            .size(Size::Fixed(34.0), Size::Fixed(TARGET_MIN))
            .center()
            .child(
                row()
                    .size(Size::Fixed(34.0), Size::Fixed(LINE_H_SMALL))
                    .center()
                    .radius(RADIUS_XS)
                    .fill(if sync_on {
                        fg_u8(ALPHA_TRACK)
                    } else {
                        Color::TRANSPARENT
                    })
                    .border(
                        if sync_on {
                            fg_u8(ALPHA_SUBDUED)
                        } else {
                            fg_u8(ALPHA_TRACK)
                        },
                        1.0,
                    )
                    .child(El::text(
                        tr("inspector.tabs.sync"),
                        FS_CAPTION,
                        if sync_on { accent() } else { muted() },
                    )),
            )
            .on_press(|s: &mut State| s.toggle_split_scroll_sync()),
        );
    }
    head.on_press(move |s: &mut State| focus(s))
}

/// The Go to Symbol overlay: query, count and at most eight matching rows.
pub(in crate::view) fn viewer_symbol_picker(state: &State, width: f32, body_h: f32) -> Option<El> {
    let picker = state.symbol_picker()?;
    let panel_w = (width - 24.0).clamp(140.0, 400.0);
    let visible = picker.rows.len().clamp(1, PICKER_ROWS);
    let rows_h = if picker.rows.is_empty() {
        PICKER_EMPTY_H
    } else {
        visible as f32 * PICKER_ROW_H
    };
    let panel_h = 32.0 + rows_h + 8.0;
    let count = if picker.rows.len() == picker.all.len() {
        String::new()
    } else {
        picker.rows.len().to_string()
    };
    let title = tr("inspector.tabs.go_to_symbol");
    let mut panel = col()
        .key("symbol.picker")
        .role("dialog")
        .label(tr("inspector.tabs.go_to_symbol"))
        .size(
            Size::Fixed(panel_w),
            Size::Fixed(panel_h.min(body_h.max(40.0))),
        )
        .absolute(((width - panel_w) / 2.0).max(4.0), 10.0)
        .layer(2)
        .fill(t().surface_raised)
        .border(fg_u8(ALPHA_SUBDUED), 1.0)
        .radius(RADIUS_XS)
        .padding(Edges::xy(SPACE_MD, SPACE_XS))
        .gap(0.0);
    let count_w = if count.is_empty() {
        0.0
    } else {
        text_width_px(&count, FS_SMALL, false).ceil() + 1.0
    };
    let field_w = (panel_w - 16.0 - ICON_MD - 2.0 * SPACE_MD - count_w).max(40.0);
    let look = FieldLook::sized(FS_SMALL, fg_text());
    panel = panel.child(
        row()
            .key("symbol.query")
            .role("text")
            .label(title.clone())
            .size(Size::Grow(1.0), Size::Fixed(PICKER_ROW_H))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
            .child(query_line(state, &picker.query, "", &title, field_w, look))
            .then_if(!count.is_empty(), |row_el| {
                row_el.child(
                    El::text(count, FS_SMALL, muted())
                        .size(Size::Fixed(count_w), Size::Fixed(LINE_H_BODY)),
                )
            }),
    );
    if picker.rows.is_empty() {
        let message = tr("fixup.picker.empty.symbols");
        panel = panel.child(picker_empty(&message, panel_w - 16.0));
    }
    let start = if picker.index >= visible {
        picker.index + 1 - visible
    } else {
        0
    };
    for (offset, entry) in picker.rows.iter().skip(start).take(visible).enumerate() {
        let index = start + offset;
        let selected = index == picker.index;
        let mut item = crate::view::widgets::press::Pressable::new(
            format!("symbol.row.{index}"),
            tr_args(
                "inspector.tabs.to_symbol",
                &[("label", Arg::Str(&entry.label))],
            ),
        )
        .frame(
            row()
                .key(format!("symbol.row.{index}"))
                .role("option")
                .control()
                .label(tr_args(
                    "inspector.tabs.symbol_row_aria",
                    &[
                        ("label", Arg::Str(&entry.label)),
                        ("detail", Arg::Str(&entry.detail)),
                    ],
                )),
        )
        .size(Size::Fixed(panel_w - 16.0), Size::Fixed(PICKER_ROW_H))
        .padding(Edges::xy(SPACE_SM, 0.0))
        .gap(SPACE_SM)
        .radius(RADIUS_XS)
        .align(Align::Center);
        let row_key = format!("symbol.row.{index}");
        let hovered = is_hovered(state, &row_key);
        if selected {
            item = item
                .fill(fg_u8(ALPHA_TRACK))
                .border(fg_u8(ALPHA_SUBDUED), 1.0);
        } else if hovered {
            item = item.fill(fg_u8(ALPHA_TINT));
        }
        item = item
            .child(
                El::mono(entry.glyph.clone(), FS_SMALL, accent())
                    .size(Size::Fixed(14.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(
                El::text(
                    shorten(&entry.label, 28),
                    FS_SMALL,
                    if selected { fg_text() } else { muted() },
                )
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(
                El::mono(shorten(&entry.detail, 18), FS_CAPTION, muted())
                    .size(Size::Fixed(120.0), Size::Fixed(LINE_H_SMALL)),
            );
        let chosen: SymbolRow = entry.clone();
        item = item.on_press(move |s: &mut State| s.jump_to_symbol(&chosen));
        panel = panel.child(item);
    }
    Some(panel)
}
