//! `@` file mention popover above the composer: workspace files ranked by the fuzzy scorer for the
//! token under the caret. Hidden unless the caret sits in an `@token`.

use crate::icons::{self, AppIcon};
use crate::state::State;
use crate::state::i18n::Arg;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{FS_BODY, FS_TINY, RADIUS_MD, dim, edges, fg_body, fg_text, muted, over};
use crate::view::widgets::{is_hovered, spacer};

/// One suggestion row height.
const ROW_H: f32 = 34.0;
/// Panel padding.
const PAD_Y: f32 = 5.0;
const PAD_X: f32 = 5.0;
/// Gap between the popover and the composer card.
const GAP: f32 = 5.0;

/// The popover element positioned above the composer, or `None` when there is nothing to show.
pub(in crate::view) fn mention_popup(
    state: &State,
    chat_w: f32,
    pane_w: f32,
    body_h: f32,
    composer_h: f32,
    todo_h: f32,
    approval_h: f32,
) -> Option<El> {
    let rows = state.mention_popup_rows();
    let loading = rows.is_empty() && state.mention_popup_loading();
    if rows.is_empty() && !loading {
        return None;
    }
    let selected = state.mention_popup_selected();
    let query = state.mention_query();
    let count = rows.len().max(1);
    let panel_h = PAD_Y * 2.0 + count as f32 * ROW_H;
    // Same width as the composer card, floating 5px above it.
    let width = chat_w.max(220.0).min(pane_w.max(120.0));
    let inner_w = (width - PAD_X * 2.0).max(80.0);
    let label = if loading {
        tr("chat.mention.loading")
    } else {
        tr_args("chat.mention.aria", &[("n", Arg::Usize(rows.len()))])
    };
    let mut panel = col()
        .key("mention.popup")
        .role("listbox")
        .label(label.clone())
        .size(Size::Fixed(width), Size::Fixed(panel_h))
        .fill(t().panel_surface)
        .border(over(t().panel_border, t().panel_surface), 1.0)
        .radius(14.0)
        .padding(edges(PAD_X, PAD_Y, PAD_X, PAD_Y))
        .gap(0.0);
    if loading {
        panel = panel.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(ROW_H))
                .padding(edges(6.0, 0.0, 6.0, 0.0))
                .align(Align::Center)
                .child(
                    El::text(
                        fit_text(&label, FS_TINY, inner_w - 12.0, false),
                        FS_TINY,
                        dim(),
                    )
                    .size(Size::Fixed(inner_w - 12.0), Size::Fixed(16.0)),
                ),
        );
    }
    for (index, item) in rows.iter().enumerate() {
        let is_selected = index == selected;
        let key = format!("mention.row.{index}");
        let hovered = !is_selected && is_hovered(state, &key);
        let name = fit_text(&item.name, FS_BODY, (inner_w * 0.6).max(60.0), false);
        let name_w = text_width_px(&name, FS_BODY, false).ceil() + 1.0;
        let (pre, hit, post) = split_match(&name, &query);
        let dir_w = (inner_w - 12.0 - 16.0 - 16.0 - name_w).max(0.0);
        let dir = if item.dir.is_empty() || dir_w < 24.0 {
            String::new()
        } else {
            fit_text(&item.dir, FS_TINY, dir_w, false)
        };
        let mut line = row()
            .key(key)
            .role("option")
            .label(item.path.clone())
            .checked(is_selected)
            .size(Size::Fixed(inner_w), Size::Fixed(ROW_H))
            .gap(10.0)
            .padding(edges(8.0, 0.0, 8.0, 0.0))
            .radius(RADIUS_MD)
            .align(Align::Center)
            .fill(if is_selected {
                fg_u8(20)
            } else if hovered {
                fg_u8(10)
            } else {
                Color::TRANSPARENT
            })
            .child(El::icon(
                icons::svg(AppIcon::FileText),
                16.0,
                if is_selected { fg_text() } else { muted() },
            ))
            .child(name_runs(&pre, &hit, &post));
        if !dir.is_empty() {
            let shown_w = text_width_px(&dir, FS_TINY, false).ceil() + 1.0;
            line = line
                .child(spacer())
                .child(El::text(dir, FS_TINY, dim()).size(Size::Fixed(shown_w), Size::Fixed(16.0)));
        }
        panel = panel.child(line.on_press(move |s: &mut State| s.mention_popup_accept(index)));
    }
    // The card starts 8px below the composer row top: float 5px above it.
    let y = (body_h - composer_h - approval_h - todo_h - panel_h + 8.0 - GAP).max(0.0);
    let outer = row()
        .size(Size::Fixed(pane_w), Size::Fixed(panel_h))
        .align(Align::Center)
        .child(spacer())
        .child(panel)
        .child(spacer());
    Some(outer.absolute(0.0, y).layer(1))
}

/// Split `name` around the first case-insensitive occurrence of `query` (empty parts when none).
fn split_match(name: &str, query: &str) -> (String, String, String) {
    if query.is_empty() {
        return (name.to_owned(), String::new(), String::new());
    }
    let lower = name.to_lowercase();
    let needle = query.to_lowercase();
    // Byte offsets of the lowercase copy only line up for ASCII names; others stay unbolded.
    match lower.find(&needle) {
        Some(at) if lower.len() == name.len() && name.is_char_boundary(at) => {
            let end = at + needle.len();
            if name.is_char_boundary(end) {
                return (
                    name[..at].to_owned(),
                    name[at..end].to_owned(),
                    name[end..].to_owned(),
                );
            }
            (name.to_owned(), String::new(), String::new())
        }
        _ => (name.to_owned(), String::new(), String::new()),
    }
}

/// The file name with the matched part in the strong weight and foreground colour.
fn name_runs(pre: &str, hit: &str, post: &str) -> El {
    let mut line = row().gap(0.0).align(Align::Center);
    for (text, strong) in [(pre, false), (hit, true), (post, false)] {
        if text.is_empty() {
            continue;
        }
        let width = text_width_px(text, FS_BODY, strong).ceil() + 1.0;
        let mut label = El::text(
            text.to_owned(),
            FS_BODY,
            if strong { fg_text() } else { fg_body() },
        )
        .size(Size::Fixed(width), Size::Fixed(20.0));
        if strong {
            label = label.semibold();
        }
        line = line.child(label);
    }
    let total = text_width_px(pre, FS_BODY, false)
        + text_width_px(hit, FS_BODY, true)
        + text_width_px(post, FS_BODY, false);
    line.size(Size::Fixed(total.ceil() + 4.0), Size::Fixed(20.0))
}
