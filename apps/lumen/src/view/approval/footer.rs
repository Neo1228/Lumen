//! The answer buttons and the rows of other sessions.

use super::*;
use crate::theme_tokens::{SPACE_2XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::theme::ICON_MD;
use crate::view::widgets::enter::{self, Side};

/// Rows that name other chats waiting for an answer, and the most of them shown.
pub(super) const FOREIGN_ROW_H: f32 = 40.0;

pub(super) const FOREIGN_ROWS_MAX: usize = 3;

/// Another chat's request: named, with a way there. It takes no answer and no key from here.
pub(super) fn foreign_row(state: &State, chat_w: f32, session: String, title: &str) -> El {
    let key = format!("approval.foreign.{session}");
    let open = tr("chat.approval.open_chat");
    let (button_w, _) = text_button_metrics(&open, FS_SMALL, 0.0);
    let text_w = (chat_w - button_w - 40.0).max(40.0);
    let title = lumen_core::visible::reveal_prose(title);
    let text = fit_text(
        &tr_args("chat.approval.other_chat", &[("title", Arg::Str(&title))]),
        FS_SMALL,
        text_w,
        false,
    );
    let card = row()
        .size(Size::Fixed(chat_w), Size::Fixed(FOREIGN_ROW_H - 6.0))
        .fill(t().card)
        .border(t().border, 1.0)
        .radius(RADIUS_LG)
        .padding(Edges::xy(SPACE_LG, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(shield_icon(muted(), ICON_MD))
        .child(sized_label(
            &text,
            FS_SMALL,
            fg_body(),
            text_w,
            FontWeight::Regular,
            false,
        ))
        .child(text_button(
            state,
            &key,
            &open,
            TextButtonTone::Outline,
            FS_SMALL,
            24.0,
            0.0,
            move |s: &mut State| s.open_waiting_chat(&session),
        ));
    row()
        .size(Size::Grow(1.0), Size::Fixed(FOREIGN_ROW_H))
        .align(Align::Center)
        .justify(Justify::Center)
        .child(card)
}

/// Width of the labelled "Stop run" control at the end of a card header.
pub(in super::super) fn stop_run_width() -> f32 {
    let label = tr("ui_polish.stop_run");
    // Square icon, its gap and the 12px side padding of `ButtonSpec`.
    (text_width_px_weight(&label, FS_SMALL, FontWeight::Medium) + 1.0 + 24.0 + 18.0).ceil()
}

/// The control that stops the turn that asked. It is labelled and carries the stop square: an
/// unlabelled `×` read as "dismiss this card" and one stray click ended the whole run.
pub(in super::super) fn approval_cancel(state: &State) -> El {
    let label = tr("ui_polish.stop_run");
    crate::view::widgets::controls::Button::new(
        ButtonSpec::new("approval.cancel", &label)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm24)
            .icon(AppIcon::Stop)
            .width(stop_run_width()),
    )
    .on_press(|s: &mut State| s.stop())
    .build(state)
}

/// The answer that allows a change some of which cannot be shown. It takes the place of Allow,
/// has no shortcut and names what goes unseen.
pub(super) fn unseen_answer(state: &State, id: u64, unseen: &[String], quiet: bool) -> Answer {
    // The button's name keeps the whole file name; a long one is cut in its middle on screen,
    // so that its extension stays readable.
    let said = |name: &str| {
        tr_args(
            "surfaces.approval.approve_unseen",
            &[("name", Arg::Str(name))],
        )
    };
    let (label, shown) = match unseen {
        [path] => {
            let name = lumen_core::visible::reveal(path.rsplit('/').next().unwrap_or(path));
            let room = 360.0 - text_width_px(&said(""), FS_BODY, true);
            let short = fit_middle(&name, FS_BODY, room.max(80.0), true);
            (said(&name), said(&short))
        }
        many => {
            let label = tr_args(
                "surfaces.approval.approve_unseen_many",
                &[("n", Arg::Usize(many.len()))],
            );
            (label.clone(), label)
        }
    };
    let blocked = state.approval_words_unread(id) || !state.approval_armed(id);
    answer_shortened(
        state,
        format!("approval.unseen.{id}"),
        (&label, &shown),
        if blocked { Look::Blocked } else { Look::Plain },
        quiet,
    )
    .press_if(!blocked, move |s: &mut State| s.approve_without_viewing(id))
}

pub(in super::super) fn approval_row(state: &State, chat_w: f32, height: f32, pane_h: f32) -> El {
    let foreign = state.foreign_approval_chats();
    let others_h = attention::height(state, chat_w);
    let room = card_room(state, chat_w, pane_h);
    if foreign.is_empty() && others_h == 0.0 {
        return own_approval_row(state, chat_w, height, room);
    }
    let own_h = (height - foreign_height(state) - others_h).max(0.0);
    let mut stack = col().size(Size::Grow(1.0), Size::Fixed(height)).gap(0.0);
    for el in attention::rows(state, chat_w) {
        stack = stack.child(el);
    }
    if !state.visible_approvals().is_empty() {
        stack = stack.child(own_approval_row(state, chat_w, own_h, room));
    }
    for (session, title) in foreign.into_iter().take(FOREIGN_ROWS_MAX) {
        stack = stack.child(foreign_row(state, chat_w, session, &title));
    }
    stack
}

pub(super) fn own_approval_row(state: &State, chat_w: f32, height: f32, room: f32) -> El {
    let pending = state.visible_approvals();
    let Some(item) = pending.first() else {
        return row().size(Size::Grow(1.0), Size::Fixed(height));
    };
    let id = item.id;
    state.place_answers("dock", id);
    let full = approval_is_full(state);
    let metrics = approval_metrics(state, chat_w, room);
    let extra = if pending.len() > 1 {
        tr_args(
            "chat.approval.more_waiting",
            &[("n", Arg::Usize(pending.len() - 1))],
        )
    } else {
        String::new()
    };
    let kind = kind_of(state, id, &item.tool, &item.detail);
    let tool_name = fit_text(
        &lumen_core::visible::reveal(&humanize_tool(&item.tool)),
        FS_BODY,
        (chat_w * 0.5).max(80.0),
        false,
    );
    let summary = summary_of(state, id, kind);
    let title = match &summary {
        Some(summary) => summary.headline.clone(),
        None => kind.title(&tool_name),
    };
    let undo = summary.and_then(|summary| summary.undo);
    let badge = undo.filter(|_| badge_in_header(state, chat_w));
    // What the header's padding, glyph, badge, button and gaps leave the title. The full card has
    // 16 px sides, a 16 px glyph and 8 px gaps; the quiet one 10, 14 and 6.
    let title_room = if full {
        chat_w - 2.0 - 2.0 * SPACE_2XL - 16.0 - 3.0 * SPACE_MD - stop_run_width()
    } else {
        let badge_w = badge.map_or(0.0, |undo| badge_width(&undo_words(undo)));
        chat_w - 2.0 - 2.0 * SPACE_LG - 14.0 - 4.0 * SPACE_SM - stop_run_width() - badge_w
    };
    let title_text = fit_text(&title, FS_BODY, title_room.max(24.0), true);
    let spec = footer_spec(state, id, kind, item.diff());
    let footer = reply_footer(
        state,
        id,
        !full,
        chat_w - 2.0,
        &spec.placeholder,
        spec.answers,
    );
    let ctx_width = if full { chat_w - 34.0 } else { chat_w - 42.0 };
    let ctx = card_context(state, id, kind, chat_w, ctx_width.max(80.0), !full);
    let dark_surface = if t().dark {
        crate::theme_tokens::mix(t().foreground, t().card, 4.5)
    } else {
        t().card
    };
    // An `alert`: assistive technology announces the request when it appears, with what it asks.
    // The title is whole here, however short the header cuts it.
    let mut announce = title.clone();
    // The key is on no button of a tool call, so the card names it.
    let deny_key = state.shortcut_label("approval.deny");
    if kind == ApprovalKind::Tool && state.approval_keys_answer() && !deny_key.is_empty() {
        announce.push_str(". ");
        announce.push_str(&tr("chat.approval.deny"));
        announce.push_str(": ");
        announce.push_str(&deny_key);
    }
    if let Some(undo) = badge {
        announce.push_str(". ");
        announce.push_str(&undo_words(undo));
    }
    for part in metrics
        .detail
        .iter()
        .map(String::as_str)
        .chain((!extra.is_empty()).then_some(extra.as_str()))
    {
        announce.push_str(". ");
        announce.push_str(part);
    }
    let card_key = format!("approval.card.{id}");
    let card = col()
        .enter(enter::panel(&card_key, Side::Top))
        .key(card_key)
        .role("alert")
        .label(announce)
        .size(Size::Fixed(chat_w), Size::Fixed(metrics.card_h))
        .fill(dark_surface)
        .border(t().border, 1.0)
        .radius(RADIUS_LG) // `rounded-lg`
        .gap(0.0);
    let card = if let Some(agent_kind) = agent_card_kind(state, id) {
        match agent_kind {
            AgentCardKind::Question => question_card(card, state, chat_w, id, &extra),
            AgentCardKind::UserInput => {
                user_input_card::card(card, state, chat_w, id, &extra, approval_cancel(state))
            }
            AgentCardKind::Plan(markdown) => plan_card(
                card,
                state,
                chat_w,
                &markdown,
                &title_text,
                approval_cancel(state),
                footer,
            ),
        }
    } else if let Some(preview) = item.diff() {
        approval_card_preview(
            card,
            state,
            chat_w,
            id,
            preview,
            PreviewCard {
                title_text: &title,
                extra: &extra,
                ctx,
                footer,
                cancel: approval_cancel(state),
                screen: metrics.diff.as_ref(),
                view_h: metrics.preview_view,
                badge: badge.map(undo_badge),
            },
        )
    } else if full {
        approval_card_full(
            card,
            state,
            &metrics,
            &item.tool,
            &title_text,
            &extra,
            ctx,
            footer,
            approval_cancel(state),
        )
    } else {
        approval_card_compact(
            card,
            state,
            &metrics,
            &title_text,
            &extra,
            ctx,
            footer,
            (badge.map(undo_badge), approval_cancel(state)),
        )
    };
    // `px-3 pt-2 pb-1 sm:px-4` gutter: the card's border meets the composer's at every width.
    row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Start)
        .justify(Justify::Center)
        .padding(edges(0.0, SPACE_MD, 0.0, SPACE_XS))
        .child(card)
}

/// Wire words of the backends' "always allow" labels, matched rather than shown.
pub(super) const ALWAYS_ALLOW_PREFIX: &str = "Always allow "; // i18n-ignore

pub(super) const ALWAYS_ALLOW_SIMILAR: &str = "similar commands this session"; // i18n-ignore

/// The backend's "always allow" label in the interface language; the tool or command it names
/// stays as sent.
pub(super) fn always_text(label: &str) -> String {
    match label.strip_prefix(ALWAYS_ALLOW_PREFIX) {
        Some(what) if what != ALWAYS_ALLOW_SIMILAR => {
            lumen_i18n::tr_with("korean.browser.always_allow", &[("what", &what)])
        }
        _ => lumen_i18n::tr_source(label),
    }
}
