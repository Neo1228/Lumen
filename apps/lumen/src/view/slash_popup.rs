//! Slash suggestion popover above the composer: built-in commands, workspace custom commands,
//! enabled skills and MCP prompts filtered by the draft's `/` prefix. Hidden (zero height) unless
//! the draft starts with `/` and has matching rows.
//!
//! Row structure follows the reference picker: the command token (monospace, medium) with its
//! argument hint on the first line and the description on a second, muted line; skills carry a
//! leading package glyph. Every text box is sized from the measured width of the string it
//! paints and every string is fitted to the width that is actually left, so no run is wider than
//! its box or its row at any window width.

use crate::state::SlashSuggestionKind;
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width};
use crate::view::theme::{RADIUS_MD, dim, edges, fg_text, muted, over};
use crate::view::widgets::{ScrollThumb, is_hovered, scroll_thumb, spacer, thumb_len};
use unicode_segmentation::UnicodeSegmentation;

/// Row height: `py-1.5` around a 18 px token line, plus a 16 px description line when present.
const ROW_H_ONE: f32 = 30.0;
const ROW_H_TWO: f32 = 46.0;
/// Reference list cap (`max-h-72`) in px, border and padding included.
const MAX_H: f32 = 288.0;
/// Panel padding (`p-1`) and the 1 px border.
const PAD: f32 = 4.0;
const BORDER: f32 = 1.0;
/// Row side padding (`px-2`) and the gap between glyph and text.
const ROW_PX: f32 = 8.0;
const ROW_PY: f32 = 6.0;
const GLYPH: f32 = 14.0;
const GLYPH_GAP: f32 = 8.0;
/// Type sizes: token, hint and description.
const FS_TOKEN: f32 = 12.0;
const FS_HINT: f32 = 11.0;
const FS_DESC: f32 = 12.0;
/// Gap between the token and its hint.
const HINT_GAP: f32 = 6.0;
/// Gap between the popover and the composer card.
const GAP: f32 = 6.0;

const PACKAGE: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
    r#"<path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z"/>"#,
    r#"<path d="M12 22V12"/><path d="m3.29 7 8.71 5 8.71-5"/><path d="m7.5 4.27 9 5.15"/>"#,
    "</svg>"
);

/// Monospace text cut to at most `max` px with a trailing ellipsis; the width is measured on the
/// candidate itself, so wide glyphs (Korean falls back to another face) cannot overshoot.
fn fit_mono(text: &str, size: f32, max: f32) -> String {
    if max <= 1.0 {
        return String::new();
    }
    if mono_width(text, size) <= max {
        return text.to_owned();
    }
    let clusters: Vec<&str> = text.graphemes(true).collect();
    let (mut lo, mut hi) = (0_usize, clusters.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = clusters[..mid].concat();
        candidate.push('…');
        if mono_width(&candidate, size) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        return String::new();
    }
    let mut out: String = clusters[..lo].concat();
    out.push('…');
    out
}

/// A text box exactly as wide as the string it paints (whole pixel, plus one for rounding).
fn mono_box(text: String, size: f32, color: Color, h: f32) -> El {
    let width = (mono_width(&text, size) + 1.0).ceil();
    El::mono(text, size, color).size(Size::Fixed(width), Size::Fixed(h))
}

fn kind_label(kind: SlashSuggestionKind) -> &'static str {
    match kind {
        SlashSuggestionKind::Builtin => "command",
        SlashSuggestionKind::McpPrompt => "MCP prompt",
        SlashSuggestionKind::CustomCommand => "custom command",
        SlashSuggestionKind::Skill => "skill",
    }
}

/// Built-in rows carry only a usage string (an argument hint); every other kind carries a
/// description, which sits on its own line under the token.
fn split_detail(kind: SlashSuggestionKind, detail: &str) -> (String, String) {
    let detail = detail.trim();
    match kind {
        SlashSuggestionKind::Builtin => (detail.to_owned(), String::new()),
        _ => (String::new(), detail.to_owned()),
    }
}

fn row_height(description: bool) -> f32 {
    if description { ROW_H_TWO } else { ROW_H_ONE }
}

/// First row drawn so the selected row is inside the window, and how many rows follow it.
fn window(heights: &[f32], selected: usize, max_inner: f32) -> (usize, usize) {
    let selected = selected.min(heights.len().saturating_sub(1));
    let mut start = 0;
    let mut used: f32 = heights[start..=selected].iter().sum();
    while used > max_inner && start < selected {
        used -= heights[start];
        start += 1;
    }
    let mut end = start;
    let mut total = 0.0;
    while end < heights.len() && total + heights[end] <= max_inner {
        total += heights[end];
        end += 1;
    }
    (start, (end - start).max(1))
}

/// The row's content: optional glyph, then the token line and the description line.
fn row_content(
    suggestion: &crate::state::SlashSuggestion,
    text_w: f32,
    selected: bool,
) -> (El, bool) {
    let (hint, description) = split_detail(suggestion.kind, &suggestion.detail);
    let token_color = if selected { fg_text() } else { muted() };
    let token = fit_mono(&suggestion.command, FS_TOKEN, text_w);
    let token_w = mono_width(&token, FS_TOKEN).ceil() + 1.0;
    let mut first = row().gap(HINT_GAP).align(Align::Center);
    first = first.child(mono_box(token, FS_TOKEN, token_color, 18.0));
    let hint_room = text_w - token_w - HINT_GAP;
    if !hint.is_empty() && hint_room >= 24.0 {
        let hint = fit_mono(&hint, FS_HINT, hint_room);
        if !hint.is_empty() {
            first = first.child(mono_box(
                hint,
                FS_HINT,
                if selected { muted() } else { dim() },
                16.0,
            ));
        }
    }
    let first = first.size(Size::Fixed(text_w), Size::Fixed(18.0));
    let has_description = !description.is_empty();
    let mut lines = col().gap(0.0).size(
        Size::Fixed(text_w),
        Size::Fixed(if has_description { 34.0 } else { 18.0 }),
    );
    lines = lines.child(first);
    if has_description {
        let shown = fit_text(&description, FS_DESC, text_w, false);
        let width = crate::view::text::text_width_px(&shown, FS_DESC, false) + 1.0;
        lines = lines.child(
            El::text(shown, FS_DESC, if selected { muted() } else { dim() })
                .size(Size::Fixed(width.min(text_w)), Size::Fixed(16.0)),
        );
    }
    (lines, has_description)
}

/// The popover element positioned above the composer, or `None` when there is nothing to show.
pub(in crate::view) fn slash_popup(
    state: &State,
    chat_w: f32,
    pane_w: f32,
    body_h: f32,
    composer_h: f32,
    todo_h: f32,
    approval_h: f32,
) -> Option<El> {
    let rows = state.slash_popup_rows();
    if rows.is_empty() {
        return None;
    }
    let selected = state.slash_popup_selected();
    let width = chat_w.max(220.0).min(pane_w.max(120.0));
    let inner_w = (width - (PAD + BORDER) * 2.0).max(80.0);
    let heights: Vec<f32> = rows
        .iter()
        .map(|suggestion| {
            row_height(
                !split_detail(suggestion.kind, &suggestion.detail)
                    .1
                    .is_empty(),
            )
        })
        .collect();
    // Never taller than the reference cap nor than the room above the composer.
    let room = (body_h - composer_h - approval_h - todo_h - GAP).max(ROW_H_ONE);
    let max_inner = (MAX_H.min(room) - (PAD + BORDER) * 2.0).max(ROW_H_ONE);
    let (start, shown) = window(&heights, selected, max_inner);
    let content_h: f32 = heights[start..start + shown].iter().sum();
    let panel_h = content_h + (PAD + BORDER) * 2.0;
    let label = format!(
        "Slash suggestions, {} matches. Use Up and Down to select, Tab or Enter to accept, Escape to dismiss.",
        rows.len()
    );
    let mut panel = col()
        .key("slash.popup")
        .enter(crate::view::widgets::enter::popover(
            "slash.popup",
            crate::view::widgets::enter::Side::Top,
        ))
        .role("listbox")
        .label(label)
        .size(Size::Fixed(width), Size::Fixed(panel_h))
        .fill(t().panel_surface)
        .border(over(t().panel_border, t().panel_surface), BORDER)
        .radius(RADIUS_MD)
        .padding(Edges::all(PAD))
        .gap(0.0);
    for (offset, suggestion) in rows.iter().skip(start).take(shown).enumerate() {
        let index = start + offset;
        let is_selected = index == selected;
        let kind = kind_label(suggestion.kind);
        let skill = suggestion.kind == SlashSuggestionKind::Skill;
        let glyph_w = if skill { GLYPH + GLYPH_GAP } else { 0.0 };
        // Right padding is the same as the left; the thumb gutter lives inside that padding.
        let text_w = (inner_w - ROW_PX * 2.0 - glyph_w).max(40.0);
        let (content, has_description) = row_content(suggestion, text_w, is_selected);
        let detail = suggestion.detail.trim();
        let row_label = if detail.is_empty() {
            format!("{} ({kind})", suggestion.command)
        } else {
            format!("{} ({kind}) — {detail}", suggestion.command)
        };
        let key = format!("slash.row.{index}");
        let hovered = !is_selected && is_hovered(state, &key);
        let mut line = row()
            .key(key)
            .role("option")
            .label(row_label)
            .checked(is_selected)
            .size(
                Size::Fixed(inner_w),
                Size::Fixed(row_height(has_description)),
            )
            .gap(GLYPH_GAP)
            .padding(edges(ROW_PX, ROW_PY, ROW_PX, ROW_PY))
            .radius(RADIUS_MD)
            .align(Align::Start)
            .fill(if is_selected {
                fg_u8(24)
            } else if hovered {
                fg_u8(12)
            } else {
                Color::TRANSPARENT
            });
        if skill {
            line = line.child(
                row()
                    .size(Size::Fixed(GLYPH), Size::Fixed(18.0))
                    .align(Align::Center)
                    .child(El::icon(PACKAGE, GLYPH, muted())),
            );
        }
        line = line.child(content);
        panel = panel.child(line.on_press(move |s: &mut State| s.slash_popup_accept(index)));
    }
    if rows.len() > shown {
        // The window follows the selection: a thumb in the panel's right gutter shows where it is.
        let track_h = content_h;
        let thumb_h = thumb_len(track_h, shown as f32, rows.len() as f32);
        let travel = (track_h - thumb_h).max(0.0);
        let at = start as f32 / (rows.len() - shown) as f32;
        panel = panel.child(scroll_thumb(
            ScrollThumb::Sleek,
            width - 12.0 - 1.0,
            PAD + BORDER,
            track_h,
            thumb_h,
            travel * at,
        ));
    }
    let y = (body_h - composer_h - approval_h - todo_h - panel_h - GAP).max(0.0);
    let outer = row()
        .size(Size::Fixed(pane_w), Size::Fixed(panel_h))
        .align(Align::Center)
        .child(spacer())
        .child(panel)
        .child(spacer());
    Some(outer.absolute(0.0, y).layer(1))
}
