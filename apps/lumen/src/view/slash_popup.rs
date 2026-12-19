//! Slash suggestion popover above the composer: built-in commands, workspace custom commands,
//! enabled skills and MCP prompts filtered by the draft's `/` prefix. Hidden (zero height) unless
//! the draft starts with `/` and has matching rows.

use crate::state::SlashSuggestionKind;
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width};
use crate::view::theme::{FS_LABEL, FS_TINY, RADIUS_MD, dim, edges, fg_text, muted, over};
use crate::view::widgets::{ScrollThumb, is_hovered, scroll_thumb, spacer, thumb_len};

/// One suggestion row height.
const ROW_H: f32 = 28.0;
/// Most rows drawn at once; the window follows the selection.
const MAX_ROWS: usize = 6;
/// Panel padding (top/bottom and sides).
const PAD_Y: f32 = 6.0;
const PAD_X: f32 = 8.0;
/// Gap between the popover and the composer card.
const GAP: f32 = 6.0;

fn kind_label(kind: SlashSuggestionKind) -> &'static str {
    match kind {
        SlashSuggestionKind::Builtin => "command",
        SlashSuggestionKind::McpPrompt => "MCP prompt",
        SlashSuggestionKind::CustomCommand => "custom command",
        SlashSuggestionKind::Skill => "skill",
    }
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
    let shown = rows.len().min(MAX_ROWS);
    let start = if selected >= shown {
        selected + 1 - shown
    } else {
        0
    };
    let panel_h = PAD_Y * 2.0 + shown as f32 * ROW_H;
    let width = chat_w.max(220.0).min(pane_w.max(120.0));
    let inner_w = (width - PAD_X * 2.0).max(80.0);
    let label = format!(
        "Slash suggestions, {} matches. Use Up and Down to select, Tab or Enter to accept, Escape to dismiss.",
        rows.len()
    );
    let mut panel = col()
        .key("slash.popup")
        .role("listbox")
        .label(label)
        .size(Size::Fixed(width), Size::Fixed(panel_h))
        .fill(t().panel_surface)
        .border(over(t().panel_border, t().panel_surface), 1.0)
        .radius(RADIUS_MD)
        .padding(edges(PAD_X, PAD_Y, PAD_X, PAD_Y))
        .gap(0.0);
    for (offset, suggestion) in rows.iter().skip(start).take(shown).enumerate() {
        let index = start + offset;
        let is_selected = index == selected;
        let kind = kind_label(suggestion.kind);
        let detail_w = (inner_w * 0.42).max(60.0);
        let command_w = (inner_w - detail_w - 26.0).max(60.0);
        let command = fit_text(&suggestion.command, FS_LABEL, command_w, true);
        let detail = fit_text(suggestion.detail.trim(), FS_TINY, detail_w, false);
        let row_label = if suggestion.detail.trim().is_empty() {
            format!("{} ({kind})", suggestion.command)
        } else {
            format!(
                "{} ({kind}) — {}",
                suggestion.command,
                suggestion.detail.trim()
            )
        };
        let key = format!("slash.row.{index}");
        let hovered = !is_selected && is_hovered(state, &key);
        let command_color = if is_selected { fg_text() } else { muted() };
        let row_el = row()
            .key(key)
            .role("option")
            .label(row_label)
            .checked(is_selected)
            .size(Size::Fixed(inner_w), Size::Fixed(ROW_H))
            .gap(8.0)
            .padding(edges(6.0, 0.0, 6.0, 0.0))
            .radius(RADIUS_MD)
            .align(Align::Center)
            .fill(if is_selected {
                fg_u8(24)
            } else if hovered {
                fg_u8(12)
            } else {
                Color::TRANSPARENT
            })
            .child(El::mono(command.clone(), FS_LABEL, command_color).size(
                Size::Fixed(mono_width(&command, FS_LABEL) + 1.0),
                Size::Fixed(18.0),
            ))
            .child(spacer())
            .child(
                El::text(detail, FS_TINY, if is_selected { muted() } else { dim() })
                    .size(Size::Fixed(detail_w), Size::Fixed(16.0)),
            )
            .on_press(move |s: &mut State| s.slash_popup_accept(index));
        panel = panel.child(row_el);
    }
    if rows.len() > shown {
        // The window follows the selection: a thumb in the panel's right gutter shows where it is.
        let track_h = panel_h - PAD_Y * 2.0;
        let thumb_h = thumb_len(track_h, shown as f32, rows.len() as f32);
        let travel = (track_h - thumb_h).max(0.0);
        let at = start as f32 / (rows.len() - shown) as f32;
        panel = panel.child(scroll_thumb(
            ScrollThumb::Sleek,
            width - 12.0 - 1.0,
            PAD_Y,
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
