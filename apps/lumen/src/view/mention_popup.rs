//! `@` file mention popover above the composer: workspace files ranked by the fuzzy scorer for the
//! token under the caret. Hidden unless the caret sits in an `@token`.

use crate::icons;
use crate::state::State;
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::ALPHA_FAINT;
use crate::view::theme::ALPHA_HOVER_STRONG;
use crate::view::theme::{FS_BODY, FS_SMALL, FS_CAPTION, RADIUS_MD, RADIUS_XS, dim, edges, fg_body, fg_text, muted, over};
use crate::view::theme::{ICON_LG, ICON_MD};
use crate::view::widgets::{
    ScrollThumb, is_hovered, loading_spinner, scroll_thumb, spacer, thumb_len,
};
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL};
use crate::view::theme::{CONTROL, CONTROL_INNER, CONTROL_LARGE};

/// One suggestion row height.
const ROW_H: f32 = CONTROL_LARGE;
/// Vertical gap between rows.
const ROW_GAP: f32 = SPACE_2XS;
/// Status line: 12px text with 6px above and below.
const STATUS_H: f32 = CONTROL;
/// Panel padding and border.
const PAD: f32 = SPACE_XS;
const BORDER: f32 = 1.0;
/// Row side padding, glyph size and the gaps between glyph, file name and folder.
const ROW_PX: f32 = 8.0;
const GLYPH: f32 = ICON_LG;
const GLYPH_GAP: f32 = SPACE_MD;
const DIR_GAP: f32 = SPACE_SM;
/// Narrowest a folder is still worth drawing.
const DIR_MIN_W: f32 = 32.0;
/// Tallest list in px, border and padding included.
const MAX_H: f32 = 288.0;
/// Gap between the popover and the composer card.
const GAP: f32 = SPACE_XS;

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
    if rows.is_empty() && !loading && !state.mention_popup_active() {
        return None;
    }
    let selected = state.mention_popup_selected();
    let query = state.mention_query();
    let count = rows.len().max(1);
    // Same width as the composer card, floating 5px above it; never taller than the cap nor
    // than the room above the composer.
    let width = chat_w.max(220.0).min(pane_w.max(120.0));
    let inner_w = (width - (PAD + BORDER) * 2.0).max(80.0);
    let room = (body_h - composer_h - approval_h - todo_h - GAP + 8.0).max(ROW_H);
    let inner_max = (MAX_H.min(room) - (PAD + BORDER) * 2.0).max(ROW_H);
    let max_rows = (((inner_max + ROW_GAP) / (ROW_H + ROW_GAP)).floor() as usize).max(1);
    let shown = if rows.is_empty() {
        1
    } else {
        count.min(max_rows)
    };
    let start = if selected >= shown {
        selected + 1 - shown
    } else {
        0
    };
    let row_block_h = |n: usize| -> f32 {
        if n == 0 {
            0.0
        } else {
            n as f32 * ROW_H + (n - 1) as f32 * ROW_GAP
        }
    };
    let panel_h = (PAD + BORDER) * 2.0
        + if rows.is_empty() {
            STATUS_H
        } else {
            row_block_h(shown)
        };
    let label = if rows.is_empty() {
        if loading {
            tr("chat.mention.loading")
        } else {
            tr("chat_agents.mention.no_files")
        }
    } else {
        tr_args(
            "a11y_i18n.plural.chat.mention.aria",
            &[("n", Arg::Usize(rows.len()))],
        )
    };
    let mut panel = col()
        .key("mention.popup")
        .enter(crate::view::widgets::enter::popover(
            "mention.popup",
            crate::view::widgets::enter::Side::Top,
        ))
        .role("listbox")
        .label(label.clone())
        .size(Size::Fixed(width), Size::Fixed(panel_h))
        .fill(t().surface_raised)
        .border(over(t().border, t().surface_raised), BORDER)
        .radius(RADIUS_MD)
        .padding(Edges::all(PAD))
        .gap(ROW_GAP);
    if rows.is_empty() {
        let icon_w = if loading { 14.0 + 8.0 } else { 0.0 };
        let text_w = (inner_w - ROW_PX * 2.0 - icon_w).max(40.0);
        let shown_text = fit_text(&label, FS_SMALL, text_w, false);
        let shown_w = text_width_px(&shown_text, FS_SMALL, false) + 1.0;
        let mut status = row()
            .size(Size::Fixed(inner_w), Size::Fixed(STATUS_H))
            .padding(edges(ROW_PX, 0.0, ROW_PX, 0.0))
            .gap(SPACE_MD)
            .align(Align::Center);
        if loading {
            status = status.child(loading_spinner(ICON_MD, muted()));
        }
        panel = panel.child(
            status.child(
                El::text(shown_text, FS_SMALL, muted())
                    .size(Size::Fixed(shown_w.min(text_w)), Size::Fixed(LINE_H_SMALL)),
            ),
        );
    }
    // Text left of the row's right padding once the glyph and its gap are taken off.
    let text_w = (inner_w - ROW_PX * 2.0 - GLYPH - GLYPH_GAP).max(40.0);
    for (index, item) in rows.iter().enumerate().skip(start).take(shown) {
        let is_selected = index == selected;
        let key = format!("mention.row.{index}");
        let hovered = !is_selected && is_hovered(state, &key);
        // The file name keeps its width first; the folder takes what is left, or goes.
        let name = fit_text(&item.name, FS_BODY, text_w, false);
        let name_w = name_runs_width(&name, &query);
        let dir_w = text_w - name_w - DIR_GAP;
        let dir = if item.dir.is_empty() || dir_w < DIR_MIN_W {
            String::new()
        } else {
            fit_text(&item.dir, FS_CAPTION, dir_w, false)
        };
        let mut line = row()
            .key(key)
            .role("option")
            .label(item.path.clone())
            .checked(is_selected)
            .size(Size::Fixed(inner_w), Size::Fixed(ROW_H))
            .gap(GLYPH_GAP)
            .padding(edges(ROW_PX, 0.0, ROW_PX, 0.0))
            .radius(RADIUS_XS)
            .align(Align::Center)
            .fill(if is_selected {
                fg_u8(ALPHA_HOVER_STRONG)
            } else if hovered {
                fg_u8(ALPHA_FAINT)
            } else {
                Color::TRANSPARENT
            })
            .child(El::icon(
                icons::svg(crate::view::inspector::files::file_icon(&item.name)),
                GLYPH,
                if is_selected { fg_text() } else { muted() },
            ))
            .child(name_runs(&name, &query));
        if !dir.is_empty() {
            let shown_w = text_width_px(&dir, FS_CAPTION, false) + 1.0;
            line = line
                .child(El::text(dir, FS_CAPTION, dim()).size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)));
        }
        panel = panel.child(line.on_press(move |s: &mut State| s.mention_popup_accept(index)));
    }
    if count > shown && !loading {
        let track_h = row_block_h(shown);
        let thumb_h = thumb_len(track_h, shown as f32, count as f32);
        let travel = (track_h - thumb_h).max(0.0);
        let at = start as f32 / (count - shown) as f32;
        panel = panel.child(scroll_thumb(
            ScrollThumb::Sleek,
            width - 12.0 - 1.0,
            PAD + BORDER,
            track_h,
            thumb_h,
            travel * at,
        ));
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

/// Runs of `name` with the fuzzy-matched characters flagged: a literal case-insensitive
/// occurrence wins; otherwise a greedy subsequence match highlights each matched character.
fn match_runs(name: &str, query: &str) -> Vec<(String, bool)> {
    if query.is_empty() {
        return vec![(name.to_owned(), false)];
    }
    let lower_name = name.to_lowercase();
    let needle = query.to_lowercase();
    if lower_name.len() == name.len()
        && let Some(at) = lower_name.find(&needle)
    {
        let end = at + needle.len();
        if name.is_char_boundary(at) && name.is_char_boundary(end) {
            let mut runs = Vec::new();
            if at > 0 {
                runs.push((name[..at].to_owned(), false));
            }
            runs.push((name[at..end].to_owned(), true));
            if end < name.len() {
                runs.push((name[end..].to_owned(), false));
            }
            return runs;
        }
    }
    let wanted: Vec<char> = needle.chars().collect();
    let mut next = 0usize;
    let mut runs: Vec<(String, bool)> = Vec::new();
    for ch in name.chars() {
        let matched = next < wanted.len() && ch.to_lowercase().eq(wanted[next].to_lowercase());
        if matched {
            next += 1;
        }
        match runs.last_mut() {
            Some((text, strong)) if *strong == matched => text.push(ch),
            _ => runs.push((ch.to_string(), matched)),
        }
    }
    if next == 0 {
        vec![(name.to_owned(), false)]
    } else {
        runs
    }
}

/// Width of the file name drawn by [`name_runs`].
fn name_runs_width(name: &str, query: &str) -> f32 {
    match_runs(name, query)
        .iter()
        .map(|(text, strong)| run_width(text, *strong))
        .sum()
}

/// One run's whole-pixel width, measured in the weight it is painted with.
fn run_width(text: &str, strong: bool) -> f32 {
    if text.is_empty() {
        0.0
    } else {
        text_width_px(text, FS_BODY, strong).ceil()
    }
}

/// The file name with the matched runs in the strong weight and foreground colour.
fn name_runs(name: &str, query: &str) -> El {
    let runs = match_runs(name, query);
    let mut line = row().gap(0.0).align(Align::Center);
    let mut total = 0.0;
    for (text, strong) in &runs {
        if text.is_empty() {
            continue;
        }
        let width = run_width(text, *strong);
        total += width;
        let mut label = El::text(
            text.clone(),
            FS_BODY,
            if *strong { fg_text() } else { fg_body() },
        )
        .size(Size::Fixed(width), Size::Fixed(LINE_H_BODY));
        if *strong {
            label = label.semibold();
        }
        line = line.child(label);
    }
    line.size(Size::Fixed(total), Size::Fixed(CONTROL_INNER))
}
