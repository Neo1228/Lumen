//! The chat transcript: the scrolled column of messages (built lazily from the layout memo in [`layout`]), the jump-to-latest button and the per-message item builders.

use crate::theme_tokens::SPACE_4XL;
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_ROW_HOVER, CONTROL, CONTROL_LARGE, FS_CAPTION, FS_EMPHASIS, FS_SMALL,
    ICON_LG, ICON_SM, ICON_XL, LINE_H_BODY, LINE_H_SMALL, RADIUS_LG, RADIUS_PILL, RADIUS_SM, dim,
    edges, fg_text, muted, over, prose_measure, wash,
};
pub(super) mod blocks;
pub(super) mod code;
pub(super) mod code_block;
pub(super) mod estimate;
pub(super) mod find_bar;
pub(super) mod inline;
pub(super) mod landing;
pub(super) mod layout;
pub(super) mod mermaid_block;
pub(super) mod messages;
pub(super) mod metrics;
pub(super) mod rollup;
pub(super) mod select;
mod starters;
pub(super) mod subagents;
pub(super) mod table;
pub(super) mod tool_card;
pub(super) mod tools;
pub(super) mod tooltip;
pub(super) mod window;

use crate::icons::{self, AppIcon};
use crate::state::{Msg, RoleKind, Session};
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::chat::blocks::InChat;
use crate::view::chat::code_block::Owner;
use crate::view::chat::layout::{ScrollSource, TranscriptLayout};
use crate::view::chat::messages::{
    ASSISTANT_ACTIONS_H, USER_ACTIONS_H, assistant_actions_item, assistant_items,
    user_actions_item, user_item,
};
use crate::view::chat::window::{Column, Items, Span, hash_str};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::wrap_to_width;
use crate::view::widgets::{
    ScrollThumb, blank, fixed_label, fixed_label_medium, is_hovered, scroll_thumb, sized_label,
    spacer, thumb_len,
};
use crate::view::worker::subagent_row;
use lumen_framework::FontWeight;
use lumen_i18n::Arg;

pub(super) fn transcript_row(
    state: &State,
    pane_w: f32,
    chat_w: f32,
    height: f32,
    pane_pos: (f32, f32),
) -> El {
    let (column, scroll) = transcript_column(state, pane_w, chat_w, height, pane_pos);
    let mut transcript = row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Start)
        .child(spacer())
        .child(column)
        .child(spacer());
    // The scroll bar belongs to the full-width viewport, so the 12px lane sits on the pane's right
    // edge, not on the centred lane. The thumb uses the totals and position the column just settled
    // on (estimates included), not a second measure.
    if let Some(ColumnScroll {
        total,
        scroll_top,
        view_h,
    }) = scroll
    {
        let max_scroll = (total - view_h).max(0.0);
        if max_scroll > 0.5 {
            let thumb_h = thumb_len(height, height, total + 72.0);
            transcript = transcript.child(scroll_thumb(
                ScrollThumb::Sleek,
                (pane_w - 12.0).max(0.0),
                0.0,
                height,
                thumb_h,
                (height - thumb_h) * (scroll_top / max_scroll),
            ));
        }
    }
    if let Some(bar) = find_bar::chat_find_bar(state, pane_w) {
        transcript = transcript.child(bar);
    }
    transcript
}

/// What the scrollbar thumb of a transcript needs.
pub(super) struct ColumnScroll {
    pub(super) total: f32,
    pub(super) scroll_top: f32,
    pub(super) view_h: f32,
}

pub(super) fn transcript_column(
    state: &State,
    pane_w: f32,
    chat_w: f32,
    height: f32,
    pane_pos: (f32, f32),
) -> (El, Option<ColumnScroll>) {
    let session_index = state.active_index();
    let Some(session) = state.active_session() else {
        return (col().size(Size::Fixed(chat_w), Size::Fixed(height)), None);
    };
    let widths = state.layout_widths();
    let (column, scroll) = transcript_column_scrolled(
        state,
        session,
        session_index,
        chat_w,
        height,
        // Window position of the column's content box (below the 40px top padding): the shell
        // places the card under the header and the dock pane at `pane_pos` inside it.
        Some((
            widths.rail + widths.sidebar + pane_pos.0 + ((pane_w - chat_w) * 0.5).max(0.0),
            crate::view::app_menu::menu_bar_height(state)
                + crate::theme_tokens::APP_HEADER_H
                + pane_pos.1
                + 40.0,
        )),
        "chat.transcript",
    );
    (column, Some(scroll))
}

pub(super) fn transcript_column_for(
    state: &State,
    session: &Session,
    session_index: usize,
    chat_w: f32,
    height: f32,
    origin: Option<(f32, f32)>,
    key: &str,
) -> El {
    transcript_column_scrolled(state, session, session_index, chat_w, height, origin, key).0
}

fn transcript_column_scrolled(
    state: &State,
    session: &Session,
    session_index: usize,
    chat_w: f32,
    height: f32,
    origin: Option<(f32, f32)>,
    key: &str,
) -> (El, ColumnScroll) {
    // Only the live primary chat (the one that reports selectable text) follows the bottom and
    // offers Jump to latest.
    let show_jump = origin.is_some();
    let view_h = (height - 72.0).max(80.0);
    let source = if show_jump {
        ScrollSource::Tracked
    } else {
        ScrollSource::Fixed(state.scroll().scroll_up)
    };
    let reveal = if show_jump {
        state.take_chat_reveal(&session.id)
    } else {
        None
    };
    let resolved = if reveal.is_some() {
        TranscriptLayout::resolve_with_reveal(
            state,
            session,
            session_index,
            chat_w,
            view_h,
            source,
            reveal,
        )
    } else {
        TranscriptLayout::resolve(state, session, session_index, chat_w, view_h, source)
    };
    let layout::Resolved { layout, scroll_up } = resolved;
    if show_jump && reveal.is_some() {
        state.set_chat_scroll_resolved(&session.id, layout.total(), view_h, scroll_up);
    }
    let effective_scroll = scroll_up;
    let scroll = ColumnScroll {
        total: layout.total(),
        scroll_top: layout.scroll_top(view_h, effective_scroll),
        view_h,
    };
    let children = layout.slice(
        state,
        session,
        session_index,
        chat_w,
        layout::SliceWindow {
            view_h,
            scroll_up: effective_scroll,
            origin,
        },
    );
    let mut column = col()
        .key(key)
        .role("list")
        .label(tr("chat.transcript"))
        .size(Size::Fixed(chat_w), Size::Fixed(height))
        .padding(edges(0.0, SPACE_4XL + SPACE_MD, 0.0, SPACE_4XL))
        .clip()
        .children(children);
    if show_jump && effective_scroll > 48.0 {
        let hovered = is_hovered(state, "chat.jump_latest");
        let unread = state.chat_unread_count();
        let label = if unread > 0 {
            tr_args("chat.jump_latest_unread", &[("n", Arg::Usize(unread))])
        } else {
            tr("chat.jump_latest")
        };
        let width = if unread > 0 { 56.0 } else { 32.0 };
        let mut jump = crate::view::widgets::press::Pressable::new("chat.jump_latest", label)
            .rest(if hovered {
                t().fill
            } else {
                t().surface_raised
            })
            .build(
                row()
                    .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
                    .absolute(
                        (chat_w * 0.5 - width * 0.5).max(4.0),
                        (view_h - 42.0).max(4.0),
                    )
                    .border(
                        over(
                            t().border_strong,
                            if hovered {
                                t().fill
                            } else {
                                t().surface_raised
                            },
                        ),
                        1.0,
                    )
                    .radius(RADIUS_PILL)
                    .gap(SPACE_XS)
                    .center()
                    .child(El::icon(icons::svg(AppIcon::ArrowDown), ICON_LG, t().text)),
                |s: &mut State| s.jump_latest(),
            );
        if unread > 0 {
            let count = unread.min(99).to_string();
            jump = jump.child(
                El::text(count, FS_CAPTION, t().text)
                    .medium()
                    .size(Size::Fixed(18.0), Size::Fixed(LINE_H_SMALL)),
            );
        }
        column = column.child(jump);
    }
    (column, scroll)
}

/// Item-level visibility rule shared by every slicing path: pushes the positioned wrapper of
/// the item spanning `[acc, acc + item_h)` when it intersects the viewport, advances `acc`, and
/// returns `false` once the item starts below the viewport (nothing further can be visible).
pub(in crate::view) fn push_visible_item(
    children: &mut Vec<El>,
    acc: &mut f32,
    (item_h, element): (f32, El),
    chat_w: f32,
    scroll_top: f32,
    visible_end: f32,
) -> bool {
    let start = *acc;
    let end = start + item_h;
    *acc = end;
    if end <= scroll_top + 0.5 {
        return true;
    }
    if start >= visible_end - 0.5 {
        return false;
    }
    children.push(
        row()
            .size(Size::Fixed(chat_w), Size::Fixed(item_h))
            .absolute(0.0, start - scroll_top)
            .child(element),
    );
    true
}

/// Reference slicer over fully built items (tests/benchmarks compare the lazy path against it).
#[cfg(test)]
pub(super) fn slice_items(
    items: Vec<(f32, El)>,
    chat_w: f32,
    view_h: f32,
    scroll_up: f32,
) -> Vec<El> {
    let total: f32 = items.iter().map(|(h, _)| *h).sum();
    let max_scroll = (total - view_h).max(0.0);
    let scroll_top = (total - view_h - scroll_up).clamp(0.0, max_scroll);
    let visible_end = scroll_top + view_h;
    let mut children: Vec<El> = Vec::new();
    let mut acc = 0.0_f32;
    for item in items {
        if !push_visible_item(
            &mut children,
            &mut acc,
            item,
            chat_w,
            scroll_top,
            visible_end,
        ) {
            break;
        }
    }
    children
}

/// Per-transcript facts every message needs and that do not vary between messages.
pub(in crate::view) struct MessageCtx {
    /// Row actions belong to the live conversation: a read-only split pane offers none.
    pub(in crate::view) interactive: bool,
    pub(in crate::view) latest_assistant: Option<usize>,
}

pub(in crate::view) fn message_ctx(
    state: &State,
    session: &Session,
    session_index: usize,
) -> MessageCtx {
    MessageCtx {
        interactive: session_index == state.active_index() && !state.turn_is_here(),
        latest_assistant: session
            .messages
            .iter()
            .rposition(|msg| msg.role == RoleKind::Assistant),
    }
}

/// Whether message `index` carries its hover action row (changes the message's heights).
pub(in crate::view) fn message_has_actions(msg: &Msg, streaming: bool, ctx: &MessageCtx) -> bool {
    match msg.role {
        RoleKind::User => ctx.interactive && !msg.text.trim().is_empty(),
        RoleKind::Assistant => ctx.interactive && !streaming && !msg.text.trim().is_empty(),
        RoleKind::System => false,
    }
}

/// Subtle band behind the message keyboard navigation last focused.
fn nav_focus_fill() -> Color {
    let accent = t().selected;
    wash(accent, 27)
}

/// Every item of message `index`, top to bottom, as `(height, element)`. Items outside `span`
/// (message coordinates) keep their height and are not built.
pub(in crate::view) fn message_items(
    state: &State,
    session: &Session,
    session_index: usize,
    chat_w: f32,
    index: usize,
    ctx: &MessageCtx,
    span: Span,
) -> Items {
    let Some(msg) = session.messages.get(index) else {
        return Items::default();
    };
    let streaming = state.streaming() == Some((session_index, index));
    let actions = message_has_actions(msg, streaming, ctx);
    let mark = select::mark();
    let active = state
        .chat_find_active()
        .filter(|(at, _)| *at == index && session_index == state.active_index())
        .map(|(_, offset)| offset);
    let mut items = message_items_inner(
        state,
        (session, session_index),
        chat_w,
        index,
        msg,
        streaming,
        actions,
        ctx,
        active,
        span,
    );
    if select::enabled() {
        let lines = select::finish_message(mark, index);
        let find_spans = if session_index == state.active_index() {
            state.chat_find_spans(index)
        } else {
            Vec::new()
        };
        items.map_built(|n, _, height, mut element| {
            let selection = select::item_highlights(state, &lines, n);
            let found = select::find_highlights(&lines, n, &find_spans);
            if !selection.is_empty() {
                element = select::with_selection(element, chat_w, height, &selection);
            }
            if !found.is_empty() {
                let layers: Vec<(select::Highlight, Color)> = found
                    .into_iter()
                    .map(|(highlight, active)| (highlight, select::find_fill(active)))
                    .collect();
                element = select::with_highlights_above(element, chat_w, height, &layers);
            }
            element
        });
        select::stash(lines);
    }
    if session_index == state.active_index() && state.chat_focused_message() == Some(index) {
        let fill = nav_focus_fill();
        items.map_built(|_, _, height, element| {
            row()
                .size(Size::Fixed(chat_w), Size::Fixed(height))
                .fill(fill)
                .child(element)
        });
    }
    items
}

#[expect(
    clippy::too_many_arguments,
    reason = "one call site; the arguments are the per-message facts `message_items` already holds"
)]
fn message_items_inner(
    state: &State,
    (session, session_index): (&Session, usize),
    chat_w: f32,
    index: usize,
    msg: &Msg,
    streaming: bool,
    actions: bool,
    ctx: &MessageCtx,
    active_find: Option<usize>,
    span: Span,
) -> Items {
    match msg.role {
        RoleKind::User => {
            let fold_key = format!("user-message:{}:{index}", session.id);
            let (height, element) = user_item(
                state,
                msg,
                chat_w,
                actions,
                &fold_key,
                active_find.is_some(),
                span,
            );
            let mut items = Column::new(span);
            items.push(height, |_| {
                row()
                    .key(format!("msg.hit.{index}.{}.user", session.id))
                    .role("listitem")
                    .label(tr("chat.user_message"))
                    .size(Size::Fixed(chat_w), Size::Fixed(height))
                    .child(element)
            });
            if actions {
                items.push(USER_ACTIONS_H, |_| {
                    user_actions_item(state, &session.id, index, msg, chat_w).1
                });
            }
            items.finish()
        }
        RoleKind::Assistant => {
            let blocks = state.markdown_blocks(&msg.text);
            let mut reply = assistant_items(
                state,
                &session.id,
                index,
                msg,
                streaming,
                chat_w,
                &blocks,
                InChat {
                    owner: Some(Owner::new(
                        hash_str(0, &session.id),
                        session_index,
                        Owner::ordinal(session.messages.get(..index).unwrap_or_default()),
                    )),
                    focus: active_find,
                    live: streaming,
                    ..InChat::default()
                },
                span,
            );
            // The trailing spacer closes the message: the action row and the changed-files
            // rollup go before it.
            let spacer_item = reply.pop();
            let mut items = Column::new(span);
            items.append(reply);
            if actions {
                items.push(ASSISTANT_ACTIONS_H, |_| {
                    let latest = ctx.latest_assistant == Some(index);
                    assistant_actions_item(state, &session.id, index, msg, latest).1
                });
            }
            if state.turn_diffs_shown() {
                items.extend(rollup::rollup_item(state, &session.id, index, chat_w));
            }
            items.append(spacer_item);
            let mut items = items.finish();
            if actions {
                // The hover group is the whole message: each item reports it.
                items.map_built(|n, _, height, element| {
                    row()
                        .key(format!("msg.hit.{index}.{}.{n}", session.id))
                        .role("listitem")
                        .label(tr("chat.assistant_message"))
                        .size(Size::Fixed(chat_w), Size::Fixed(height))
                        .child(element)
                });
            }
            items
        }
        RoleKind::System => {
            let (height, element) = system_item(msg, chat_w);
            let mut items = Items::default();
            items.add(height, element);
            items
        }
    }
}

/// The reference full build: every message plus the trailing items. The production path builds
/// only the visible slice (`TranscriptLayout`); tests compare the two.
#[cfg(test)]
pub(super) fn build_items(
    state: &State,
    session: &Session,
    session_index: usize,
    chat_w: f32,
) -> Vec<(f32, El)> {
    let ctx = message_ctx(state, session, session_index);
    let mut items = Vec::new();
    for index in 0..session.messages.len() {
        items.extend(
            message_items(
                state,
                session,
                session_index,
                chat_w,
                index,
                &ctx,
                Span::ALL,
            )
            .into_pairs(),
        );
    }
    items.extend(tail_items(state, session, chat_w));
    items
}

/// Items after the messages: the empty-session intro and the background-task rows. Cheap, and
/// they depend on live state (hover, agents), so they are rebuilt every frame.
pub(in crate::view) fn tail_items(state: &State, session: &Session, chat_w: f32) -> Vec<(f32, El)> {
    let mut items = Vec::new();
    // A card waiting for an answer or a running task is what the pane is about: no empty state.
    let empty = session.messages.is_empty()
        && state.pending_approvals().is_empty()
        && state.agents().is_empty();
    let landing = empty && landing::wanted(state);
    if landing {
        items.push(landing::no_project_landing(state, chat_w));
    }
    let first_steps = state.starter_tasks();
    if empty && !landing && !first_steps.is_empty() {
        items.push(starters::item(state, chat_w, first_steps));
    } else if empty && !landing {
        // A 48px icon disc, a 14px medium title and a 12px muted line.
        let heading = tr("chat.empty.heading");
        let hint = tr("chat.empty.hint");
        let hint_lines = wrap_to_width(&hint, FS_SMALL, chat_w - 24.0, false);
        let mut intro = col()
            .size(Size::Grow(1.0), Size::Fixed(180.0))
            .center()
            .gap(SPACE_MD)
            .child(
                row()
                    .size(Size::Fixed(48.0), Size::Fixed(48.0))
                    .radius(RADIUS_PILL)
                    .fill(fg_u8(ALPHA_HOVER))
                    .center()
                    .child(El::icon(
                        icons::svg(AppIcon::MessageSquare),
                        ICON_XL,
                        muted(),
                    )),
            )
            .child(sized_label(
                &heading,
                FS_EMPHASIS,
                fg_text(),
                LINE_H_BODY,
                FontWeight::Medium,
            ));
        for line in hint_lines {
            intro = intro.child(fixed_label(&line, FS_SMALL, muted(), LINE_H_SMALL));
        }
        items.push((180.0, intro));
    }
    if !state.agents().is_empty() {
        let total = state.agents().len();
        let active = state.active_agents();
        if total == 1 {
            items.push((34.0, subagent_row(&state.agents()[0], chat_w, state)));
        } else {
            let expanded = state.is_detail_expanded("background-tasks");
            let summary = tr_args(
                "chat.background_summary",
                &[("active", Arg::Usize(active)), ("total", Arg::Usize(total))],
            );
            let label = tr("chat.background_tasks");
            let mut header = row()
                .button("subagents.toggle", label.clone()) // token-ignore: disclosure header row
                .checked(expanded)
                .size(Size::Fixed(chat_w), Size::Fixed(CONTROL))
                .radius(crate::view::theme::RADIUS_MD)
                .gap(SPACE_MD)
                .align(Align::Center)
                .on_press(|s: &mut State| s.toggle_details("background-tasks".into()))
                .child(crate::view::widgets::disclosure_chevron(
                    "subagents.toggle.chevron",
                    expanded,
                    ICON_SM,
                    dim(),
                ))
                .child(fixed_label_medium(
                    &label,
                    FS_SMALL,
                    fg_text(),
                    LINE_H_SMALL,
                ))
                .child(fixed_label(&summary, FS_SMALL, muted(), LINE_H_SMALL));
            if active > 0 {
                header = header.child(crate::view::widgets::worker_dock_dot_grid(
                    crate::view::shell::agents::run_state_color(crate::state::RunState::Running),
                ));
            }
            if is_hovered(state, "subagents.toggle") {
                header = header.fill(fg_u8(ALPHA_ROW_HOVER)).radius(RADIUS_SM);
            }
            items.push((28.0, header));
            if expanded {
                for run in state.agents() {
                    items.push((34.0, subagent_row(run, chat_w, state)));
                }
            }
        }
        items.push((12.0, blank(12.0)));
    }
    items
}

pub(super) fn system_item(msg: &Msg, chat_w: f32) -> (f32, El) {
    let lines = blocks::wrapped_plain(
        &msg.text,
        FS_SMALL,
        (chat_w - 28.0).min(prose_measure(FS_SMALL)),
    );
    let h = lines.len() as f32 * 20.0 + 16.0;
    let mut col_el = col()
        .size(Size::Grow(1.0), Size::Fixed(h))
        .padding(Edges::xy(SPACE_MD, SPACE_MD))
        .gap(0.0);
    for line in lines.iter() {
        col_el = col_el.child(El::text(line.clone(), FS_SMALL, muted()).height(Size::Fixed(20.0)));
    }
    (h, col_el)
}
