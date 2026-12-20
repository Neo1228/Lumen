//! Cards for external agent requests: the question card (options, multi-select, typed answer)
//! and the plan-review card. Both replace the tool approval card above the composer; typed text
//! (an answer, or "what to change") comes from the composer, so the card keeps fixed metrics.

use crate::state::i18n::Arg;
use crate::view::approval::{approval_cancel, approval_option, shield_icon};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{FS_BODY, FS_SMALL, accent, dim, edges, fg_body, fg_text, muted};
use crate::view::widgets::{fixed_label, fixed_label_semibold, is_hovered};
use lumen_provider::{AgentQuestion, ApprovalKind};

/// Plan body lines shown before the rest is summarised.
const PLAN_LINES: usize = 10;
/// Question text lines shown.
const QUESTION_LINES: usize = 3;
/// Option rows shown per question.
const MAX_OPTION_ROWS: usize = 6;
const OPTION_H: f32 = 30.0;
const OPTION_GAP: f32 = 4.0;

/// Heights and text of one agent card.
pub(super) struct AgentCardMetrics {
    pub card_h: f32,
    pub announce: Vec<String>,
}

/// Markdown reduced to display lines: heading markers and code ticks dropped, headings first
/// semibold in the card, long text wrapped. Returns `(text, heading)`.
pub(super) fn plan_lines(markdown: &str, width: f32) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for raw in markdown.lines() {
        let trimmed = raw.trim_end();
        if trimmed.trim().is_empty() {
            continue;
        }
        let heading = trimmed.trim_start().starts_with('#');
        let text = trimmed
            .trim_start()
            .trim_start_matches('#')
            .trim_start()
            .replace('`', "")
            .replace("**", "");
        for line in wrap_to_width(&text, FS_BODY, width, heading) {
            out.push((line, heading));
        }
    }
    if out.len() > PLAN_LINES {
        let hidden = out.len() - (PLAN_LINES - 1);
        out.truncate(PLAN_LINES - 1);
        out.push((
            tr_args("chat.agent_card.more_lines", &[("n", Arg::Usize(hidden))]),
            false,
        ));
    }
    out
}

fn card_width(chat_w: f32) -> f32 {
    (chat_w - 32.0).max(80.0)
}

pub(super) fn plan_metrics(markdown: &str, chat_w: f32) -> AgentCardMetrics {
    let lines = plan_lines(markdown, card_width(chat_w));
    // border + py-3, header 20, gap, body, gap, hint 20, gap, buttons 32.
    let card_h = 24.0 + 20.0 + 8.0 + lines.len().max(1) as f32 * 20.0 + 8.0 + 20.0 + 8.0 + 32.0;
    let mut announce: Vec<String> = lines.into_iter().map(|(text, _)| text).collect();
    announce.truncate(3);
    AgentCardMetrics { card_h, announce }
}

fn question_lines(question: &AgentQuestion, chat_w: f32) -> Vec<String> {
    let mut lines = wrap_to_width(&question.question, FS_BODY, card_width(chat_w), false);
    lines.truncate(QUESTION_LINES);
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn option_rows(question: &AgentQuestion) -> usize {
    question.options.len().min(MAX_OPTION_ROWS)
}

pub(super) fn question_metrics(state: &State, id: u64, chat_w: f32) -> AgentCardMetrics {
    let questions = state.approval_questions(id);
    let current = state
        .question_ui(id)
        .current
        .min(questions.len().saturating_sub(1));
    let Some(question) = questions.get(current) else {
        return AgentCardMetrics {
            card_h: 24.0 + 20.0 + 8.0 + 32.0,
            announce: Vec::new(),
        };
    };
    let lines = question_lines(question, chat_w);
    let rows = option_rows(question);
    let tabs = questions.len() > 1;
    let options_h = if rows == 0 {
        0.0
    } else {
        rows as f32 * OPTION_H + (rows - 1) as f32 * OPTION_GAP + 8.0
    };
    // border + py-3, header 20, [tabs 24], question, options, hint 20, buttons 32; 8px gaps.
    let card_h = 24.0
        + 20.0
        + 8.0
        + if tabs { 24.0 + 8.0 } else { 0.0 }
        + lines.len() as f32 * 20.0
        + 8.0
        + options_h
        + 20.0
        + 8.0
        + 32.0;
    AgentCardMetrics {
        card_h,
        announce: lines,
    }
}

fn pad(label: &str, size: f32, bold: bool) -> f32 {
    text_width_px(label, size, bold) + 1.0
}

/// One numbered option row.
fn option_row(
    state: &State,
    id: u64,
    q_index: usize,
    o_index: usize,
    question: &AgentQuestion,
    selected: bool,
    width: f32,
) -> El {
    let option = &question.options[o_index];
    let key = format!("agent.question.{id}.{q_index}.{o_index}");
    let hovered = is_hovered(state, &key);
    let base = t().chat_foreground;
    let fill = if selected {
        Color::rgba(accent().r, accent().g, accent().b, 38)
    } else {
        Color::rgba(base.r, base.g, base.b, if hovered { 26 } else { 13 })
    };
    let marker = if question.multi_select {
        if selected { "[x]" } else { "[ ]" }
    } else {
        ""
    };
    let number = format!("{}", o_index + 1);
    let label_budget = (width - 20.0 - 18.0 - 8.0).max(60.0);
    let label = fit_text(&option.label, FS_BODY, label_budget * 0.55, true);
    let label_w = pad(&label, FS_BODY, true);
    let desc_w =
        (label_budget - label_w - 8.0 - if marker.is_empty() { 0.0 } else { 28.0 }).max(0.0);
    let description = if option.description.is_empty() {
        String::new()
    } else {
        fit_text(&option.description, FS_SMALL, desc_w, false)
    };
    let mut button = row()
        .button(key, &option.label)
        .size(Size::Fixed(width), Size::Fixed(OPTION_H))
        .fill(fill)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .padding(edges(10.0, 0.0, 10.0, 0.0))
        .align(Align::Center)
        .gap(8.0);
    if selected {
        button = button.border(accent(), 1.0);
    }
    button =
        button.child(El::text(&number, FS_SMALL, dim()).size(Size::Fixed(10.0), Size::Fixed(20.0)));
    if !marker.is_empty() {
        button = button
            .child(El::mono(marker, FS_SMALL, muted()).size(Size::Fixed(28.0), Size::Fixed(20.0)));
    }
    button = button.child(fixed_label_semibold(&label, FS_BODY, fg_text(), 20.0));
    if !description.is_empty() {
        button = button.child(fixed_label(&description, FS_SMALL, muted(), 20.0));
    }
    button.on_press(move |s: &mut State| s.question_pick(id, q_index, o_index))
}

fn header(title: &str, cancel: El) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(20.0))
        .align(Align::Start)
        .gap(8.0)
        .child(
            row()
                .size(Size::Fixed(16.0), Size::Fixed(20.0))
                .padding(edges(0.0, 2.0, 0.0, 0.0))
                .child(shield_icon(muted(), 16.0)),
        )
        .child(fixed_label_semibold(title, FS_BODY, fg_text(), 20.0))
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(cancel)
}

/// The question card: tabs, the current question, numbered options, a typed-answer hint and the
/// Next/Submit and Dismiss buttons.
pub(super) fn question_card(card: El, state: &State, chat_w: f32, id: u64, extra: &str) -> El {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let current = ui.current.min(questions.len().saturating_sub(1));
    let Some(question) = questions.get(current) else {
        return card;
    };
    let width = card_width(chat_w);
    let title = tr_args(
        "chat.agent_card.question_title",
        &[
            ("n", Arg::Usize(current + 1)),
            ("total", Arg::Usize(questions.len())),
        ],
    );
    let header_text = if question.header.is_empty() {
        title
    } else {
        format!("{title} · {}", question.header)
    };
    let mut card = card
        .padding(Edges::xy(16.0, 12.0))
        .gap(8.0)
        .child(header(
            &fit_text(&header_text, FS_BODY, width - 56.0, true),
            approval_cancel(state, false),
        ));
    if questions.len() > 1 {
        let mut tabs = row()
            .size(Size::Grow(1.0), Size::Fixed(24.0))
            .gap(6.0)
            .align(Align::Center);
        for (index, tab) in questions.iter().enumerate() {
            let answered = ui.picks.get(index).is_some_and(|p| !p.is_empty())
                || ui.other.get(index).is_some_and(|t| !t.trim().is_empty());
            let label = format!(
                "{}{} {}",
                if answered { "✓ " } else { "" },
                index + 1,
                fit_text(&tab.header, FS_SMALL, 90.0, false)
            );
            let key = format!("agent.question.tab.{id}.{index}");
            let hovered = is_hovered(state, &key);
            let base = t().chat_foreground;
            let fill = if index == current {
                Color::rgba(accent().r, accent().g, accent().b, 48)
            } else {
                Color::rgba(base.r, base.g, base.b, if hovered { 26 } else { 13 })
            };
            tabs = tabs.child(
                row()
                    .button(key, &label)
                    .size(
                        Size::Fixed(pad(&label, FS_SMALL, false) + 16.0),
                        Size::Fixed(24.0),
                    )
                    .fill(fill)
                    .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                    .center()
                    .child(fixed_label(&label, FS_SMALL, fg_body(), 16.0))
                    .on_press(move |s: &mut State| s.question_go(id, index)),
            );
        }
        card = card.child(tabs);
    }
    for line in question_lines(question, chat_w) {
        card = card.child(fixed_label(&line, FS_BODY, fg_body(), 20.0));
    }
    if !question.options.is_empty() {
        let mut list = col()
            .size(
                Size::Grow(1.0),
                Size::Fixed(
                    option_rows(question) as f32 * OPTION_H
                        + option_rows(question).saturating_sub(1) as f32 * OPTION_GAP,
                ),
            )
            .gap(OPTION_GAP);
        for index in 0..option_rows(question) {
            let selected = ui.picks.get(current).is_some_and(|p| p.contains(&index));
            list = list.child(option_row(
                state, id, current, index, question, selected, width,
            ));
        }
        card = card.child(list);
    }
    let typed = ui
        .other
        .get(current)
        .map(|t| t.trim().to_string())
        .unwrap_or_default();
    let hint = if !typed.is_empty() {
        tr_args(
            "chat.agent_card.typed_answer",
            &[(
                "text",
                Arg::Str(&fit_text(&typed, FS_BODY, width * 0.6, false)),
            )],
        )
    } else if question.allow_other {
        tr("chat.agent_card.type_answer_hint")
    } else {
        tr("chat.agent_card.pick_option_hint")
    };
    card = card.child(fixed_label(
        &fit_text(&hint, FS_BODY, width, false),
        FS_BODY,
        dim(),
        20.0,
    ));
    let last = current + 1 >= questions.len();
    let complete = state.question_complete(id);
    let primary_label = if complete || last && complete {
        tr("chat.agent_card.submit")
    } else {
        tr("chat.agent_card.next")
    };
    let primary = approval_option(
        state,
        format!("agent.question.submit.{id}"),
        &primary_label,
        true,
        false,
    )
    .on_press(move |s: &mut State| {
        if s.question_complete(id) {
            s.question_submit(id);
        } else {
            s.question_advance(id);
        }
    });
    let dismiss = approval_option(
        state,
        format!("agent.question.dismiss.{id}"),
        &tr("chat.agent_card.dismiss"),
        false,
        false,
    )
    .on_press(move |s: &mut State| s.question_dismiss(id));
    let mut buttons = row()
        .size(Size::Grow(1.0), Size::Fixed(32.0))
        .gap(8.0)
        .child(primary)
        .child(dismiss);
    if !extra.is_empty() {
        buttons = buttons.child(fixed_label(extra, FS_BODY, muted(), 32.0));
    }
    card.child(buttons)
}

/// The plan-review card: the plan, a hint about typing feedback, Approve plan / Keep planning.
pub(super) fn plan_card(
    card: El,
    chat_w: f32,
    markdown: &str,
    title: &str,
    (approve, deny, cancel): (El, El, El),
    extra: &str,
) -> El {
    let mut card = card
        .padding(Edges::xy(16.0, 12.0))
        .gap(8.0)
        .child(header(title, cancel));
    let lines = plan_lines(markdown, card_width(chat_w));
    let mut body = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(lines.len().max(1) as f32 * 20.0),
        )
        .gap(0.0);
    for (text, heading) in lines {
        body = body.child(if heading {
            fixed_label_semibold(&text, FS_BODY, fg_text(), 20.0)
        } else {
            fixed_label(&text, FS_BODY, fg_body(), 20.0)
        });
    }
    card = card.child(body);
    card = card.child(fixed_label(
        &fit_text(
            &tr("chat.agent_card.plan_hint"),
            FS_BODY,
            card_width(chat_w),
            false,
        ),
        FS_BODY,
        dim(),
        20.0,
    ));
    let mut buttons = row()
        .size(Size::Grow(1.0), Size::Fixed(32.0))
        .gap(8.0)
        .child(approve)
        .child(deny);
    if !extra.is_empty() {
        buttons = buttons.child(fixed_label(extra, FS_BODY, muted(), 32.0));
    }
    card.child(buttons)
}

/// Kind of agent card a pending request needs, when it is one.
pub(super) enum AgentCardKind {
    Question,
    Plan(String),
}

pub(super) fn agent_card_kind(state: &State, id: u64) -> Option<AgentCardKind> {
    match state.approval_extra(id).kind {
        ApprovalKind::Questions(_) => Some(AgentCardKind::Question),
        ApprovalKind::PlanReview { markdown } => Some(AgentCardKind::Plan(markdown)),
        ApprovalKind::Tool => None,
    }
}
