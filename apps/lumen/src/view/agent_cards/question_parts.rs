//! The parts of the question card.

use super::*;
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, FS_BODY, FS_SMALL, ICON_MD, ICON_SM, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_XS, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS,
};

/// The question, which one of how many, and the way to step or stop.
pub(super) fn question_header(state: &State, chat_w: f32, id: u64) -> Option<El> {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let total = questions.len();
    let current = ui.current.min(total.saturating_sub(1));
    let question = questions.get(current)?;
    let picks = ui.picks.get(current);
    let current_answered = picks.is_some_and(|picks| !picks.is_empty())
        || ui
            .other
            .get(current)
            .is_some_and(|typed| !typed.trim().is_empty());
    let lines = q_lines(question, chat_w, current, total, current_answered);
    let head_h = question_head_h(lines.len());
    // Header bar.
    let mut title = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(lines.len() as f32 * 20.0 + 4.0),
        )
        .padding(edges(0.0, SPACE_2XS, 0.0, SPACE_2XS))
        .gap(0.0);
    for line in &lines {
        title = title.child(fixed_label_medium(line, FS_BODY, fg_text(), LINE_H_BODY));
    }
    let mut right = row()
        .size(
            Size::Fixed(q_header_right(
                total,
                &q_pager(current, total),
                current_answered,
            )),
            Size::Fixed(24.0),
        )
        .gap(SPACE_XS)
        .align(Align::Center);
    if total > 1 {
        if current_answered {
            right = right.child(
                row()
                    .role("img")
                    .label(tr("chat_agents.question.answered"))
                    .size(Size::Fixed(12.0), Size::Fixed(CONTROL_INNER))
                    .align(Align::Center)
                    .child(El::icon(icons::svg(AppIcon::Check), ICON_SM, t().success)),
            );
        }
        let pager = q_pager(current, total);
        let prev = q_icon_button(
            state,
            format!("agent.question.prev.{id}"),
            tr("chat.agent_card.previous_question"),
            AppIcon::ChevronLeft,
            current > 0,
        );
        let prev = if current > 0 {
            prev.on_press(move |s: &mut State| s.question_go(id, current - 1))
        } else {
            prev
        };
        let next = q_icon_button(
            state,
            format!("agent.question.next.{id}"),
            tr("chat.agent_card.next_question"),
            AppIcon::ChevronRight,
            current + 1 < total,
        );
        let next = if current + 1 < total {
            next.on_press(move |s: &mut State| s.question_go(id, current + 1))
        } else {
            next
        };
        right = right
            .child(El::text(&pager, FS_SMALL, dim()).medium().size(
                Size::Fixed(text_width_px(&pager, FS_SMALL, true).ceil() + 1.0),
                Size::Fixed(LINE_H_SMALL),
            ))
            .child(prev)
            .child(next);
    }
    right = right.child(crate::view::approval::approval_cancel(state));
    let primary = t().accent;
    Some(
        row()
            .size(Size::Grow(1.0), Size::Fixed(head_h))
            .fill(wash(primary, 23))
            // Clipping is rectangular, so the band rounds its own top corners inside the border.
            .radius_top(Q_RADIUS - 1.0)
            .padding(edges(SPACE_LG, Q_HEAD_PAD, SPACE_SM, Q_HEAD_PAD))
            .gap(SPACE_SM)
            .align(Align::Start)
            .child(
                row()
                    .size(Size::Fixed(ICON_MD), Size::Fixed(CONTROL_COMPACT))
                    .center()
                    .child(El::icon(
                        icons::svg(AppIcon::MessageCircleQuestion),
                        ICON_MD,
                        primary,
                    )),
            )
            .child(title)
            .child(right),
    )
}

/// The choices: a six row window with a fade and thumb when more are below.
pub(super) fn option_list(state: &State, chat_w: f32, id: u64) -> Option<El> {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let total = questions.len();
    let current = ui.current.min(total.saturating_sub(1));
    let question = questions.get(current)?;
    let inner_w = chat_w - 2.0;
    let picks = ui.picks.get(current);
    let width = inner_w - 2.0 * Q_SIDE;
    let (start, end) = question_window(question, ui.scroll);
    let options_h = q_options_h(question, picks, width, ui.scroll);
    let more_below = end < question.options.len();
    if question.options.is_empty() {
        return None;
    }
    let mut list = col()
        .key(format!("agent.question.options.{id}"))
        .role("list")
        .label(if question.question.trim().is_empty() {
            question.header.clone()
        } else {
            question.question.clone()
        })
        .size(Size::Grow(1.0), Size::Fixed(options_h))
        .padding(edges(Q_SIDE, SPACE_MD, Q_SIDE, SPACE_XS))
        .gap(Q_OPTION_GAP)
        .clip();
    for index in start..end {
        let selected = ui.picks.get(current).is_some_and(|p| p.contains(&index));
        list = list.child(option_row(
            state, id, current, index, question, selected, width,
        ));
    }
    let mut shell = col()
        .size(Size::Grow(1.0), Size::Fixed(options_h))
        .child(list);
    if more_below {
        let base = t().surface_raised;
        let mut fade = col()
            .key(format!("agent.question.fade.{id}"))
            .size(Size::Fixed(width + 2.0 * Q_SIDE), Size::Fixed(SPACE_XL))
            .absolute(0.0, (options_h - SPACE_XL).max(0.0));
        for alpha in [40u8, 84, 128, 176] {
            fade = fade.child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(SPACE_XS))
                    .fill(wash(base, alpha)),
            );
        }
        shell = shell.child(fade);
        let track_h = options_h - 18.0;
        let ratio = MAX_OPTION_ROWS as f32 / question.options.len() as f32;
        let thumb_h = (track_h * ratio).max(16.0);
        let pos = (ui.scroll as f32
            / question
                .options
                .len()
                .saturating_sub(MAX_OPTION_ROWS)
                .max(1) as f32)
            .clamp(0.0, 1.0);
        shell = shell.child(
            row()
                .size(Size::Fixed(3.0), Size::Fixed(thumb_h))
                .radius(RADIUS_XS)
                .fill(wash(base, 70))
                .absolute(inner_w - 5.0, 8.0 + (track_h - thumb_h) * pos),
        );
    }
    Some(shell)
}

/// The field for an answer of one's own.
pub(super) fn typed_answer(state: &State, chat_w: f32, id: u64) -> Option<El> {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let total = questions.len();
    let current = ui.current.min(total.saturating_sub(1));
    let question = questions.get(current)?;
    let inner_w = chat_w - 2.0;
    let base = t().text_body;
    let width = inner_w - 2.0 * Q_SIDE;
    if !question.allow_other {
        return None;
    }
    let typed = ui.other.get(current).cloned().unwrap_or_default();
    let chosen = !typed.trim().is_empty();
    let text_w = (width - 12.0 - 22.0 - 10.0 - 12.0).max(40.0);
    let badge = if chosen {
        row()
            .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
            .fill(accent())
            .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
            .center()
            .child(El::icon(
                icons::svg(AppIcon::Check),
                ICON_MD,
                crate::view::theme::accent_ink(),
            ))
    } else {
        row()
            .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
            .center()
            .child(El::icon(icons::svg(AppIcon::Pencil), ICON_MD, dim()))
    };
    let placeholder = tr("chat.agent_card.type_answer");
    let field = El::text_input(
        format!("{QUESTION_TYPED_PREFIX}{id}"),
        typed,
        FS_BODY,
        if chosen || ui.other.get(current).is_none_or(String::is_empty) {
            fg_text()
        } else {
            muted()
        },
    )
    .placeholder(placeholder.clone())
    .label(placeholder)
    .fill(Color::TRANSPARENT)
    .border(Color::TRANSPARENT, 0.0)
    .padding(edges(0.0, 0.0, 0.0, 0.0))
    .size(Size::Fixed(text_w), Size::Fixed(CONTROL_INNER))
    .on_input(move |s: &mut State, text: &str| s.set_question_typed(id, text))
    .on_submit(move |s: &mut State, _text: &str| s.question_confirm(id));
    Some(
        row()
            .size(Size::Grow(1.0), Size::Fixed(8.0 + Q_TYPED_H))
            .padding(edges(Q_SIDE, SPACE_MD, Q_SIDE, 0.0))
            .child(
                row()
                    .size(Size::Fixed(width), Size::Fixed(Q_TYPED_H))
                    .fill(wash(base, 13))
                    .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                    .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(badge)
                    .child(field),
            ),
    )
}

/// A shadow above the footer while more choices are below it.
pub(super) fn footer_shadow(state: &State, chat_w: f32, id: u64) -> Option<El> {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let total = questions.len();
    let current = ui.current.min(total.saturating_sub(1));
    let question = questions.get(current)?;
    let inner_w = chat_w - 2.0;
    let picks = ui.picks.get(current);
    let current_answered = picks.is_some_and(|picks| !picks.is_empty())
        || ui
            .other
            .get(current)
            .is_some_and(|typed| !typed.trim().is_empty());
    let lines = q_lines(question, chat_w, current, total, current_answered);
    let head_h = question_head_h(lines.len());
    let width = inner_w - 2.0 * Q_SIDE;
    let (_, end) = question_window(question, ui.scroll);
    let options_h = q_options_h(question, picks, width, ui.scroll);
    let more_below = end < question.options.len();
    if more_below {
        let typed_h = if question.allow_other {
            8.0 + Q_TYPED_H
        } else {
            0.0
        };
        let base = t().surface_raised;
        let shadow_y = 1.0 + head_h + options_h + typed_h - 4.0;
        return Some(
            row()
                .key(format!("agent.question.footer_shadow.{id}"))
                .size(Size::Fixed(inner_w - 2.0), Size::Fixed(4.0))
                .fill(wash(base, 70))
                .absolute(1.0, shadow_y),
        );
    }
    None
}
