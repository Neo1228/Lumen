//! The inspector's sessions tab: this workspace's past agent CLI sessions, ready to resume.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::state::{AGENT_SESSION_PAD_Y as PAD_Y, AGENT_SESSION_ROW_H as ROW_H};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::terminal_browser_parts::dialog_kit::FIELD_BLOCK_H;
use crate::view::text::{fit_text, short_time_ago};
use crate::view::theme::{
    ALPHA_ROW_HOVER, FS_SMALL, FS_TINY, RADIUS_MD, edges, fg_text, muted, wash,
};
use crate::view::widgets::{ScrollThumb, fixed_label, is_hovered, scroll_thumb, thumb_len};

const PAD_X: f32 = 10.0;

pub(super) fn inspector_sessions_body(state: &State, width: f32, height: f32) -> El {
    let inner_w = (width - PAD_X * 2.0).max(80.0);
    let mut body = col()
        .key("inspector.sessions")
        .role("list")
        .label(tr("agents.continue_session"))
        .size(Size::Fixed(width), Size::Fixed(height))
        .clip();
    if state.agent_sessions_loading() {
        return body.child(note(&tr("agents.loading_sessions"), inner_w));
    }
    if state.agent_sessions().is_empty() {
        return body.child(note(&tr("agents.no_sessions"), inner_w));
    }
    let search = crate::view::terminal_browser_parts::dialog_kit::field(
        state,
        "inspector.sessions.search",
        &tr("agents.search_sessions"),
        state.agent_session_query(),
        "",
        inner_w,
        |s, text| s.set_agent_session_query(text),
        |_| {},
    );
    body = body.child(
        row()
            .size(Size::Fixed(width), Size::Fixed(FIELD_BLOCK_H + PAD_Y))
            .padding(edges(PAD_X, PAD_Y, PAD_X, 0.0))
            .child(search),
    );
    let height = (height - FIELD_BLOCK_H - PAD_Y).max(ROW_H);
    let shown = state.agent_sessions_shown();
    let count = shown.len();
    if count == 0 {
        return body.child(note(&tr("agents.no_matching_sessions"), inner_w));
    }
    let mut list = col().size(Size::Fixed(width), Size::Fixed(height)).clip();
    let total = count as f32 * ROW_H + PAD_Y * 2.0;
    state.report_agent_session_extent(total, height);
    let scroll = state.agent_session_scroll();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let text_w = (inner_w - 16.0).max(60.0);
    let untitled = tr("agents.untitled");
    // Newest first; only the rows in view (and a half-shown one at either edge) are built.
    let first = ((scroll - PAD_Y) / ROW_H).floor().max(0.0) as usize;
    let end = ((scroll + height - PAD_Y) / ROW_H).ceil().max(1.0) as usize;
    for (index, entry) in shown.iter().copied().enumerate().take(end).skip(first) {
        let key = format!("inspector.session.{}.{}", entry.agent, entry.id);
        let title = if entry.title.trim().is_empty() {
            untitled.as_str()
        } else {
            entry.title.as_str()
        };
        let mut detail = entry.agent_name().to_owned();
        if !entry.model.is_empty() {
            detail = format!("{detail} · {}", entry.model);
        }
        detail = format!("{detail} · {}", short_time_ago(entry.updated, now));
        let fill = if is_hovered(state, &key) {
            wash(fg_text(), ALPHA_ROW_HOVER)
        } else {
            Color::TRANSPARENT
        };
        let (agent, id) = (entry.agent, entry.id.clone());
        list = list.child(
            col()
                .key(key)
                .role("button")
                .label(format!("{}: {title}", tr("agents.resume")))
                .focusable(true)
                .size(Size::Fixed(inner_w), Size::Fixed(ROW_H))
                .padding(Edges::xy(8.0, 5.0))
                .gap(1.0)
                .fill(fill)
                .radius(RADIUS_MD)
                .on_press(move |s: &mut State| {
                    s.resume_agent_session(agent, &id);
                })
                .child(fixed_label(
                    &fit_text(title, FS_SMALL, text_w, false),
                    FS_SMALL,
                    fg_text(),
                    17.0,
                ))
                .child(fixed_label(
                    &fit_text(&entry.preview, FS_TINY, text_w, false),
                    FS_TINY,
                    muted(),
                    15.0,
                ))
                .child(fixed_label(
                    &fit_text(&detail, FS_TINY, text_w, false),
                    FS_TINY,
                    muted(),
                    15.0,
                ))
                .absolute(PAD_X, PAD_Y + index as f32 * ROW_H - scroll),
        );
    }
    if total > height {
        let track = (height - PAD_Y * 2.0).max(1.0);
        let thumb = thumb_len(track, height, total).round();
        let travel = (total - height).max(1.0);
        list = list.child(scroll_thumb(
            ScrollThumb::Radix,
            width - 8.0,
            PAD_Y,
            track,
            thumb,
            (track - thumb) * (scroll / travel),
        ));
    }
    body.child(list)
}

fn note(text: &str, width: f32) -> El {
    row()
        // The text sits where the search label of a filled panel does.
        .size(Size::Fixed(width + PAD_X * 2.0), Size::Fixed(34.0))
        .padding(edges(PAD_X + 8.0, PAD_Y, PAD_X + 8.0, PAD_Y))
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(text, FS_SMALL, width - 16.0, false),
            FS_SMALL,
            muted(),
            16.0,
        ))
}
