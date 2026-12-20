//! Cards for external agent requests: the question card (options, multi-select, typed answer)
//! and the plan-review card. Both replace the tool approval card above the composer; typed text
//! (an answer, or "what to change") comes from the composer, so the card keeps fixed metrics.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::view::approval::{approval_option, shield_icon};
use crate::view::chat::blocks::build_markdown_items;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{FS_BODY, FS_SMALL, accent, dim, edges, fg_body, fg_text, muted};
use crate::view::widgets::{fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered};
use lumen_provider::{AgentQuestion, ApprovalKind};

/// Plan body lines shown before the rest is summarised.
const PLAN_LINES: usize = 10;
/// Question text lines shown.
const QUESTION_LINES: usize = 3;
/// Option rows shown per question.
const MAX_OPTION_ROWS: usize = 6;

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

/// Plan body `max-h-72`.
const PLAN_BODY_MAX_H: f32 = 288.0;
/// Plan footer: `border-t` plus `py-2` around a 32px row.
const PLAN_FOOTER_H: f32 = 49.0;
/// Card `border p-3 px-4`: content sits 17px from the sides.
const PLAN_SIDE: f32 = 17.0;

/// The plan rendered as the chat's Markdown (`variant="document"`, `text-sm`), cut at the body's
/// `max-h-72` with a trailing "more lines" note. Returns the rows and their total height.
fn plan_body(state: &State, markdown: &str, chat_w: f32) -> (f32, Vec<(f32, El)>) {
    let blocks = crate::markdown::parse_blocks(markdown);
    let items = build_markdown_items(
        state,
        &blocks,
        (chat_w - 2.0 * PLAN_SIDE).max(80.0),
        // `text-sm`: the headings follow at 18, 16 and 15 px.
        14.0,
        fg_body(),
    );
    let total = items.len();
    let mut kept: Vec<(f32, El)> = Vec::new();
    let mut height = 0.0;
    for (h, el) in items {
        if height + h > PLAN_BODY_MAX_H - 20.0 && kept.len() + 1 < total {
            break;
        }
        if height + h > PLAN_BODY_MAX_H {
            break;
        }
        height += h;
        kept.push((h, el));
    }
    if kept.len() < total {
        let note = tr_args(
            "chat.agent_card.more_lines",
            &[("n", Arg::Usize(total - kept.len()))],
        );
        kept.push((
            20.0,
            El::text(note, FS_BODY, dim()).size(Size::Grow(1.0), Size::Fixed(20.0)),
        ));
        height += 20.0;
    }
    (height, kept)
}

pub(super) fn plan_metrics(state: &State, markdown: &str, chat_w: f32) -> AgentCardMetrics {
    let (body_h, _) = plan_body(state, markdown, chat_w);
    // border + pt-3 + header 24 + gap 8 + body + pb-3 + footer + border.
    let card_h = 1.0 + 12.0 + 24.0 + 8.0 + body_h + 12.0 + PLAN_FOOTER_H + 1.0;
    let mut announce: Vec<String> = plan_lines(markdown, card_width(chat_w))
        .into_iter()
        .map(|(text, _)| text)
        .collect();
    announce.truncate(3);
    AgentCardMetrics { card_h, announce }
}

fn option_rows(question: &AgentQuestion) -> usize {
    question.options.len().min(MAX_OPTION_ROWS)
}

/// Question card geometry (`NativeChatQuestionCard`): a tinted header bar, option rows, the typed
/// answer row and a footer with the buttons.
const Q_HEAD_PAD: f32 = 8.0;
const Q_SIDE: f32 = 14.0;
const Q_OPTION_H: f32 = 42.0;
const Q_OPTION_DESC_H: f32 = 58.0;
const Q_OPTION_GAP: f32 = 6.0;
const Q_TYPED_H: f32 = 38.0;
const Q_FOOTER_H: f32 = 58.0;
const Q_RADIUS: f32 = 14.0;

/// Width of the header's pager group (`1 of 2`, previous, next, cancel) or of the lone cancel.
fn q_header_right(state_total: usize, pager: &str) -> f32 {
    if state_total > 1 {
        text_width_px(pager, FS_SMALL, true).ceil() + 1.0 + 4.0 + 24.0 * 3.0 + 4.0 * 2.0
    } else {
        24.0
    }
}

fn q_pager(current: usize, total: usize) -> String {
    tr_args(
        "chat.agent_card.pager",
        &[("n", Arg::Usize(current + 1)), ("total", Arg::Usize(total))],
    )
}

/// The question's header lines, wrapped beside the pager group.
fn q_lines(question: &AgentQuestion, chat_w: f32, current: usize, total: usize) -> Vec<String> {
    let right = q_header_right(total, &q_pager(current, total));
    let budget = (chat_w - 2.0 - 14.0 - 14.0 - 6.0 - 6.0 - right - 8.0).max(80.0);
    let mut lines = wrap_to_width(&question.question, FS_BODY, budget, true);
    lines.truncate(QUESTION_LINES);
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn q_option_h(question: &AgentQuestion, index: usize) -> f32 {
    if question
        .options
        .get(index)
        .is_some_and(|option| !option.description.is_empty())
    {
        Q_OPTION_DESC_H
    } else {
        Q_OPTION_H
    }
}

fn q_options_h(question: &AgentQuestion) -> f32 {
    let rows = option_rows(question);
    if rows == 0 {
        return 0.0;
    }
    let sum: f32 = (0..rows).map(|n| q_option_h(question, n)).sum();
    10.0 + sum + (rows - 1) as f32 * Q_OPTION_GAP + 4.0
}

pub(super) fn question_metrics(state: &State, id: u64, chat_w: f32) -> AgentCardMetrics {
    let questions = state.approval_questions(id);
    let current = state
        .question_ui(id)
        .current
        .min(questions.len().saturating_sub(1));
    let Some(question) = questions.get(current) else {
        return AgentCardMetrics {
            card_h: 2.0 + 40.0 + Q_FOOTER_H,
            announce: Vec::new(),
        };
    };
    let lines = q_lines(question, chat_w, current, questions.len());
    let head_h = 2.0 * Q_HEAD_PAD + (lines.len() as f32 * 20.0).max(24.0);
    let typed_h = if question.allow_other {
        8.0 + Q_TYPED_H
    } else {
        0.0
    };
    // border + header + options + typed answer + footer + border.
    let card_h = 2.0 + head_h + q_options_h(question) + typed_h + Q_FOOTER_H;
    AgentCardMetrics {
        card_h,
        announce: lines,
    }
}

/// One numbered option row: a `size-5.5` number badge (a check once a multi-select option is
/// picked), the label and, below it, the option's description.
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
        Color::rgba(base.r, base.g, base.b, if hovered { 26 } else { 14 })
    };
    let height = q_option_h(question, o_index);
    let text_w = (width - 12.0 - 22.0 - 10.0 - 12.0).max(40.0);
    let label = fit_text(&option.label, FS_BODY, text_w, true);
    let badge = row()
        .size(Size::Fixed(22.0), Size::Fixed(22.0))
        .fill(Color::rgba(base.r, base.g, base.b, 20))
        .border(Color::rgba(base.r, base.g, base.b, 40), 1.0)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .child(if question.multi_select && selected {
            El::icon(icons::svg(AppIcon::Check), 12.0, fg_text())
        } else {
            El::text(format!("{}", o_index + 1), FS_SMALL, fg_text())
                .semibold()
                .size(Size::Fixed(8.0), Size::Fixed(16.0))
        });
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(height - 20.0))
        .gap(2.0)
        .child(fixed_label_medium(&label, FS_BODY, fg_text(), 20.0));
    if !option.description.is_empty() {
        text = text.child(fixed_label(
            &fit_text(&option.description, FS_SMALL, text_w, false),
            FS_SMALL,
            muted(),
            16.0,
        ));
    }
    let mut button = row()
        .button(key, &option.label)
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(fill)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .padding(edges(12.0, 10.0, 12.0, 10.0))
        .align(Align::Start)
        .gap(10.0);
    if selected {
        button = button.border(accent(), 1.0);
    }
    button
        .child(badge)
        .child(text)
        .on_press(move |s: &mut State| s.question_pick(id, q_index, o_index))
}

fn header(title: &str, cancel: El) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(24.0))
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

/// A 24px ghost icon button of the question header.
fn q_icon_button(state: &State, key: String, label: String, icon: AppIcon, enabled: bool) -> El {
    let hovered = enabled && is_hovered(state, &key);
    let base = t().chat_foreground;
    let ink = if !enabled {
        Color::rgba(base.r, base.g, base.b, 70)
    } else if hovered {
        fg_text()
    } else {
        dim()
    };
    let face = if enabled {
        row().button(key, label)
    } else {
        row()
    };
    face.size(Size::Fixed(24.0), Size::Fixed(24.0))
        .fill(if hovered {
            Color::rgba(base.r, base.g, base.b, 13)
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .child(El::icon(icons::svg(icon), 12.0, ink))
}

/// The question header's cancel button: stops the turn that asked.
fn approval_cancel_icon(state: &State) -> El {
    q_icon_button(
        state,
        "approval.cancel".to_owned(),
        tr("chat.approval.cancel"),
        AppIcon::Close,
        true,
    )
    .on_press(|s: &mut State| s.stop())
}

/// The question card: header bar (question, pager, cancel), numbered options, the typed-answer
/// row (it shows what the composer holds; pressing it focuses the composer) and the footer buttons.
pub(super) fn question_card(card: El, state: &State, chat_w: f32, id: u64, extra: &str) -> El {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let total = questions.len();
    let current = ui.current.min(total.saturating_sub(1));
    let Some(question) = questions.get(current) else {
        return card;
    };
    let inner_w = chat_w - 2.0;
    let base = t().chat_foreground;
    let lines = q_lines(question, chat_w, current, total);
    let head_h = 2.0 * Q_HEAD_PAD + (lines.len() as f32 * 20.0).max(24.0);
    // Header bar.
    let mut title = col()
        .size(Size::Grow(1.0), Size::Fixed(lines.len() as f32 * 20.0))
        .gap(0.0);
    for line in &lines {
        title = title.child(fixed_label_medium(line, FS_BODY, fg_text(), 20.0));
    }
    let mut right = row()
        .size(
            Size::Fixed(q_header_right(total, &q_pager(current, total))),
            Size::Fixed(24.0),
        )
        .gap(4.0)
        .align(Align::Center);
    if total > 1 {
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
                Size::Fixed(16.0),
            ))
            .child(prev)
            .child(next);
    }
    right = right.child(approval_cancel_icon(state));
    let header_bar = row()
        .size(Size::Grow(1.0), Size::Fixed(head_h))
        .fill(Color::rgba(base.r, base.g, base.b, 20))
        .padding(edges(14.0, Q_HEAD_PAD, 6.0, Q_HEAD_PAD))
        .gap(6.0)
        .align(Align::Start)
        .child(
            row()
                .size(Size::Fixed(14.0), Size::Fixed(20.0))
                .center()
                .child(El::icon(
                    icons::svg(AppIcon::MessageCircleQuestion),
                    14.0,
                    fg_text(),
                )),
        )
        .child(title)
        .child(right);
    let mut card = card
        .padding(edges(1.0, 1.0, 1.0, 1.0))
        .gap(0.0)
        .radius(Q_RADIUS)
        .clip()
        .child(header_bar);
    // Options.
    let width = inner_w - 2.0 * Q_SIDE;
    if !question.options.is_empty() {
        let mut list = col()
            .size(Size::Grow(1.0), Size::Fixed(q_options_h(question)))
            .padding(edges(Q_SIDE, 10.0, Q_SIDE, 4.0))
            .gap(Q_OPTION_GAP);
        for index in 0..option_rows(question) {
            let selected = ui.picks.get(current).is_some_and(|p| p.contains(&index));
            list = list.child(option_row(
                state, id, current, index, question, selected, width,
            ));
        }
        card = card.child(list);
    }
    // Typed answer row.
    if question.allow_other {
        let draft = state
            .composer()
            .draft
            .trim()
            .lines()
            .next()
            .unwrap_or("")
            .to_owned();
        let typed = ui
            .other
            .get(current)
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
        let (text, color) = if !draft.is_empty() {
            (draft, fg_text())
        } else if !typed.is_empty() {
            (typed, fg_text())
        } else {
            (tr("chat.agent_card.type_answer"), dim())
        };
        let key = format!("agent.question.typed.{id}");
        let hovered = is_hovered(state, &key);
        let text_w = (width - 12.0 - 22.0 - 10.0 - 12.0).max(40.0);
        card = card.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(8.0 + Q_TYPED_H))
                .padding(edges(Q_SIDE, 8.0, Q_SIDE, 0.0))
                .child(
                    row()
                        .button(key, tr("chat.agent_card.type_answer"))
                        .size(Size::Fixed(width), Size::Fixed(Q_TYPED_H))
                        .fill(Color::rgba(
                            base.r,
                            base.g,
                            base.b,
                            if hovered { 26 } else { 14 },
                        ))
                        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                        .padding(edges(12.0, 9.0, 12.0, 9.0))
                        .gap(10.0)
                        .align(Align::Center)
                        .on_press(|s: &mut State| s.focus_composer())
                        .child(
                            row()
                                .size(Size::Fixed(22.0), Size::Fixed(20.0))
                                .center()
                                .child(El::icon(icons::svg(AppIcon::Pencil), 14.0, dim())),
                        )
                        .child(
                            El::text(fit_text(&text, FS_BODY, text_w, false), FS_BODY, color)
                                .size(Size::Fixed(text_w), Size::Fixed(20.0)),
                        ),
                ),
        );
    }
    // Footer.
    let last = current + 1 >= total;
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
    // `Skip`: an outlined 32px button, at least `min-w-23` wide, `rounded-[10px]`.
    let dismiss_key = format!("agent.question.dismiss.{id}");
    let dismiss_label = tr("chat.agent_card.dismiss");
    let dismiss_text_w = text_width_px(&dismiss_label, FS_SMALL + 1.0, true).ceil() + 1.0;
    let dismiss_hovered = is_hovered(state, &dismiss_key);
    let dismiss = row()
        .button(dismiss_key, &dismiss_label)
        .size(
            Size::Fixed((dismiss_text_w + 28.0).max(92.0)),
            Size::Fixed(32.0),
        )
        .fill(if dismiss_hovered {
            Color::rgba(base.r, base.g, base.b, 13)
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
        .border(Color::rgba(base.r, base.g, base.b, 51), 1.0)
        .radius(10.0)
        .center()
        .on_press(move |s: &mut State| s.question_dismiss(id))
        .child(
            El::text(&dismiss_label, FS_SMALL + 1.0, fg_text())
                .semibold()
                .size(Size::Fixed(dismiss_text_w), Size::Fixed(20.0)),
        );
    let mut buttons = row()
        .size(Size::Grow(1.0), Size::Fixed(Q_FOOTER_H))
        .padding(edges(Q_SIDE, 12.0, Q_SIDE, 14.0))
        .gap(8.0)
        .align(Align::Center);
    if !extra.is_empty() {
        buttons = buttons.child(fixed_label(extra, FS_BODY, muted(), 32.0));
    }
    buttons = buttons
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(dismiss)
        .child(primary);
    card.child(buttons)
}

/// A footer answer of the plan card (`px-4 py-1.5 text-sm font-semibold`, 32px): the default fills
/// with the primary colour, the other stays a quiet text button.
pub(super) fn plan_option(state: &State, key: String, label: &str, primary: bool) -> El {
    let hovered = is_hovered(state, &key);
    let label_w = text_width_px(label, FS_BODY, true).ceil() + 1.0;
    let fill = if primary {
        if hovered {
            crate::theme_tokens::mix(accent(), t().card, 90.0)
        } else {
            accent()
        }
    } else if hovered {
        t().accent
    } else {
        Color::TRANSPARENT
    };
    let ink = if primary {
        crate::view::theme::accent_ink()
    } else if hovered {
        t().accent_foreground
    } else {
        dim()
    };
    row()
        .button(key, label)
        .size(Size::Fixed(label_w + 32.0), Size::Fixed(32.0))
        .fill(fill)
        .fade_fill()
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .child(
            El::text(label, FS_BODY, ink)
                .semibold()
                .size(Size::Fixed(label_w), Size::Fixed(20.0)),
        )
}

/// Width of a [`plan_option`] button.
pub(super) fn plan_option_width(label: &str) -> f32 {
    text_width_px(label, FS_BODY, true).ceil() + 1.0 + 32.0
}

/// The answers of the plan card and their widths.
pub(super) struct PlanButtons {
    pub(super) approve: El,
    pub(super) deny: El,
    pub(super) cancel: El,
    pub(super) approve_w: f32,
    pub(super) deny_w: f32,
}

/// The plan-review card (`NativeChatApprovalCard` full layout): header with the cancel button, the
/// plan as Markdown, and a footer that carries the reply line (what the composer holds, else its
/// hint) beside Keep planning and Approve plan.
pub(super) fn plan_card(
    card: El,
    state: &State,
    chat_w: f32,
    markdown: &str,
    title: &str,
    buttons: PlanButtons,
    extra: &str,
) -> El {
    let PlanButtons {
        approve,
        deny,
        cancel,
        approve_w,
        deny_w,
    } = buttons;
    let (body_h, items) = plan_body(state, markdown, chat_w);
    let top = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(12.0 + 24.0 + 8.0 + body_h + 12.0),
        )
        .padding(edges(16.0, 12.0, 16.0, 12.0))
        .gap(8.0)
        .child(header(title, cancel));
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(0.0)
        .clip();
    for (h, el) in items {
        body = body.child(el.size(Size::Grow(1.0), Size::Fixed(h)));
    }
    let top = top.child(body);
    let inner_w = chat_w - 2.0;
    let hint_w = (inner_w - 32.0 - approve_w - deny_w - 16.0).max(40.0);
    let draft = state
        .composer()
        .draft
        .trim()
        .lines()
        .next()
        .unwrap_or("")
        .to_owned();
    let (hint, hint_color) = if draft.is_empty() {
        (tr("chat.agent_card.plan_hint"), dim())
    } else {
        (draft, fg_body())
    };
    let hint = if extra.is_empty() {
        hint
    } else {
        format!("{extra} \u{b7} {hint}")
    };
    let hint = fit_text(&hint, FS_BODY, hint_w, false);
    let footer = col()
        .size(Size::Grow(1.0), Size::Fixed(PLAN_FOOTER_H))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(1.0))
                .fill(t().border),
        )
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(PLAN_FOOTER_H - 1.0))
                .padding(edges(16.0, 8.0, 16.0, 8.0))
                .gap(8.0)
                .align(Align::Center)
                .child(
                    El::text(hint, FS_BODY, hint_color)
                        .size(Size::Fixed(hint_w), Size::Fixed(20.0)),
                )
                .child(deny)
                .child(approve),
        );
    card.padding(edges(1.0, 1.0, 1.0, 1.0))
        .gap(0.0)
        .child(top)
        .child(footer)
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
