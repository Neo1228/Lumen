//! Cards for external agent requests: the question card (options, multi-select, typed answer)
//! and the plan-review card. Both replace the tool approval card above the composer; typed text
//! (an answer, or "what to change") comes from the composer, so the card keeps fixed metrics.

use crate::icons::{self, AppIcon};
use crate::state::approval_reading::{approval_text_is_long, approval_text_key};
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::approval::{Excerpt, excerpt, shield_icon, show_all};
use crate::view::chat::blocks::build_markdown_items;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width, text_width_px, wrap_to_width};
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_SMALL, HAIRLINE,
    ICON_LG, ICON_MD, ICON_SM, LINE_H_BODY, LINE_H_SMALL, RADIUS_LG, RADIUS_MD, ROW_DETAIL_H,
    SPACE_4XL, TEXT_PAIR_H, accent, dim, edges, fg_body, fg_text, muted, wash,
};
use crate::view::widgets::{fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered};
use lumen_i18n::Arg;
use lumen_provider::{AgentQuestion, ApprovalKind};
use lumen_state::QUESTION_TYPED_PREFIX;

mod question_parts;
use question_parts::{footer_shadow, option_list, question_header, typed_answer};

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
            tr_args(
                "a11y_i18n.plural.chat.agent_card.more_lines",
                &[("n", Arg::Usize(hidden))],
            ),
            false,
        ));
    }
    out
}

fn card_width(chat_w: f32) -> f32 {
    (chat_w - 32.0).max(80.0)
}

/// Tallest plan body before it is cut.
const PLAN_BODY_MAX_H: f32 = 288.0;
/// Content sits 17px from the card's sides: 16px padding and the 1px border.
const PLAN_SIDE: f32 = SPACE_XL + HAIRLINE;

/// The plan rendered as the chat's Markdown at 14px, cut at the body's 288px with a trailing "more
/// lines" note. Returns the rows and their total height.
fn plan_body(state: &State, markdown: &str, chat_w: f32) -> (f32, Vec<(f32, El)>, bool) {
    let blocks = crate::markdown::parse_blocks(markdown);
    let items = build_markdown_items(
        state,
        &blocks,
        (chat_w - 2.0 * PLAN_SIDE).max(80.0),
        // Body text: the headings follow on the title and emphasis steps.
        FS_BODY,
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
    let cut = kept.len() < total;
    if cut {
        let note = tr_args(
            "a11y_i18n.plural.chat.agent_card.more_lines",
            &[("n", Arg::Usize(total - kept.len()))],
        );
        kept.push((
            20.0,
            El::text(note, FS_BODY, dim()).size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY)),
        ));
        height += 20.0;
    }
    (height, kept, cut)
}

/// The plan's words for reading it through, when the card cuts the rendered plan.
fn plan_excerpt(state: &State, markdown: &str, chat_w: f32, cut: bool) -> Option<Excerpt> {
    let width = (chat_w - 2.0 * PLAN_SIDE).max(80.0);
    let key = approval_text_key(markdown);
    if state.approval_part(key).is_some() {
        Some(excerpt(state, markdown, FS_SMALL, width))
    } else {
        (cut || approval_text_is_long(markdown)).then(|| show_all(state, markdown, FS_SMALL, width))
    }
}

/// The body's height and rows: the rendered plan, or the part of it being read; then the
/// controls of a long one.
fn plan_view(state: &State, markdown: &str, chat_w: f32) -> (f32, Vec<(f32, El)>, Option<Excerpt>) {
    let (height, items, cut) = plan_body(state, markdown, chat_w);
    // Noted before the footer is built: it keeps Approve off while something is not shown.
    state.note_approval_cut(approval_text_key(markdown), cut);
    let request = plan_excerpt(state, markdown, chat_w, cut);
    if state.approval_part(approval_text_key(markdown)).is_some() {
        let height = request.as_ref().map_or(0.0, Excerpt::height);
        return (height, Vec::new(), request);
    }
    let extra = request.as_ref().map_or(0.0, Excerpt::height);
    (height + extra, items, request)
}

pub(super) fn plan_metrics(
    state: &State,
    markdown: &str,
    chat_w: f32,
    footer_h: f32,
) -> AgentCardMetrics {
    let (body_h, _, _) = plan_view(state, markdown, chat_w);
    // Border, 12px above, header 24, gap 8, body, 12px below, footer, border.
    let card_h = 1.0 + 12.0 + 24.0 + 8.0 + body_h + 12.0 + footer_h + 1.0;
    let mut announce: Vec<String> = plan_lines(markdown, card_width(chat_w))
        .into_iter()
        .map(|(text, _)| text)
        .collect();
    announce.truncate(3);
    AgentCardMetrics { card_h, announce }
}

/// Question card geometry: a tinted header bar, option rows, the typed answer row and a footer with
/// the buttons.
const Q_HEAD_PAD: f32 = SPACE_MD;

/// The question header band: its lines, set 2 px down so that the first one shares the centre
/// line of the 24 px glyph box and buttons.
fn question_head_h(lines: usize) -> f32 {
    2.0 * Q_HEAD_PAD + (lines as f32 * 20.0 + 4.0).max(24.0)
}
const Q_SIDE: f32 = SPACE_LG;
const Q_OPTION_H: f32 = ROW_DETAIL_H;
const Q_OPTION_DESC_H: f32 = TEXT_PAIR_H + 2.0 * SPACE_MD;
const Q_OPTION_GAP: f32 = SPACE_XS;
const Q_TYPED_H: f32 = CONTROL_LARGE;
const Q_FOOTER_H: f32 = 56.0;
const Q_RADIUS: f32 = RADIUS_LG;

/// Width of the header's pager group (`1 of 2`, previous, next, cancel) or of the lone cancel.
fn q_header_right(state_total: usize, pager: &str, answered: bool) -> f32 {
    if state_total > 1 {
        text_width_px(pager, FS_SMALL, true).ceil()
            + 1.0
            + 4.0
            + 24.0 * 2.0
            + crate::view::approval::stop_run_width()
            + 4.0 * 2.0
            + if answered { 12.0 + 4.0 } else { 0.0 }
    } else {
        crate::view::approval::stop_run_width()
    }
}

fn q_pager(current: usize, total: usize) -> String {
    tr_args(
        "chat_agents.question.step_of",
        &[
            ("current", Arg::Usize(current + 1)),
            ("total", Arg::Usize(total)),
        ],
    )
}

/// The question's header lines, wrapped beside the pager group.
fn q_lines(
    question: &AgentQuestion,
    chat_w: f32,
    current: usize,
    total: usize,
    answered: bool,
) -> Vec<String> {
    let right = q_header_right(total, &q_pager(current, total), answered);
    let budget = (chat_w - 2.0 - 14.0 - 14.0 - 6.0 - 6.0 - right - 8.0).max(80.0);
    let asked = lumen_core::visible::reveal_prose(&question.question);
    let mut lines = wrap_to_width(&asked, FS_BODY, budget, true);
    lines.truncate(QUESTION_LINES);
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Preview box under a picked option: indented 44px to the label, 12px from the right edge, at most
/// 224px tall, padded 10px by 8px, 12px mono on a 16px line. Returns the wrapped lines and the box
/// height (0 without a preview).
fn q_preview_lines(
    question: &AgentQuestion,
    index: usize,
    picked: bool,
    width: f32,
) -> Vec<String> {
    let Some(preview) = question
        .options
        .get(index)
        .and_then(|option| option.preview.as_deref())
        .filter(|_| picked)
    else {
        return Vec::new();
    };
    let columns = (((width - 44.0 - 12.0 - 20.0) / mono_width("0", FS_SMALL).max(1.0)).floor()
        as usize)
        .max(8);
    let mut lines: Vec<String> = Vec::new();
    for line in lumen_core::visible::reveal(preview).lines() {
        lines.extend(crate::view::text::wrap_code_line(line, columns));
    }
    lines.truncate(12);
    lines
}

fn q_preview_h(lines: &[String]) -> f32 {
    if lines.is_empty() {
        0.0
    } else {
        // 16 px of padding around the lines and 8 below the box, which is pulled up by 8.
        lines.len() as f32 * LINE_H_SMALL + 2.0 * SPACE_MD
    }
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

fn question_window(question: &AgentQuestion, scroll: usize) -> (usize, usize) {
    let total = question.options.len();
    if total == 0 || scroll >= total {
        return (0, 0);
    }
    let start = scroll;
    (start, (start + MAX_OPTION_ROWS).min(total))
}

fn q_options_h(
    question: &AgentQuestion,
    picks: Option<&std::collections::BTreeSet<usize>>,
    width: f32,
    start: usize,
) -> f32 {
    let (start, end) = question_window(question, start);
    let rows = end.saturating_sub(start);
    if rows == 0 {
        return 0.0;
    }
    let sum: f32 = (start..end)
        .map(|n| {
            let selected = picks.is_some_and(|picks| picks.contains(&n));
            q_option_h(question, n) + q_preview_h(&q_preview_lines(question, n, selected, width))
        })
        .sum();
    SPACE_MD + sum + (rows - 1) as f32 * Q_OPTION_GAP + 4.0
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
    let ui = state.question_ui(id);
    let picks = ui.picks.get(current);
    let answered = picks.is_some_and(|picks| !picks.is_empty())
        || ui
            .other
            .get(current)
            .is_some_and(|typed| !typed.trim().is_empty());
    let lines = q_lines(question, chat_w, current, questions.len(), answered);
    let head_h = question_head_h(lines.len());
    let typed_h = if question.allow_other {
        8.0 + Q_TYPED_H
    } else {
        0.0
    };
    // border + header + options + typed answer + footer + border.
    let card_h = 2.0
        + head_h
        + q_options_h(question, picks, chat_w - 2.0 - 2.0 * Q_SIDE, ui.scroll)
        + typed_h
        + Q_FOOTER_H;
    AgentCardMetrics {
        card_h,
        announce: lines,
    }
}

/// A label ending in `(Recommended)` shows the rest as the label and a green pill after it.
fn split_recommended(label: &str) -> (&str, bool) {
    let trimmed = label.trim_end();
    match trimmed.strip_suffix(')').and_then(|head| {
        let open = head.rfind('(')?;
        head[open + 1..]
            .eq_ignore_ascii_case("recommended")
            .then(|| head[..open].trim_end())
    }) {
        Some(shown) if !shown.is_empty() => (shown, true),
        _ => (label, false),
    }
}

/// One numbered option row: a 22px badge (a check once picked), the label with an optional
/// Recommended pill, the description and, while a preview option is picked, its preview box. Picked
/// rows fill with `accent` and a 1.5px inset ring.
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
    let base = t().text_body;
    let fill = if selected {
        t().selected
    } else {
        wash(base, if hovered { 20 } else { 13 })
    };
    let ink = if selected { t().text } else { fg_text() };
    let height = q_option_h(question, o_index);
    let text_w = (width - 12.0 - 22.0 - 10.0 - 12.0).max(40.0);
    let (shown, recommended) = split_recommended(&option.label);
    let pill_label = tr("chat.agent_card.recommended");
    let pill_w = text_width_px(&pill_label, FS_CAPTION, true).ceil() + 1.0 + 12.0;
    let label_budget = if recommended {
        (text_w - pill_w - 6.0).max(40.0)
    } else {
        text_w
    };
    let shown = lumen_core::visible::reveal_prose(shown);
    let label = fit_text(&shown, FS_BODY, label_budget, true);
    let badge_fill = if selected {
        accent()
    } else {
        t().surface_raised
    };
    let badge_ink = if selected {
        crate::view::theme::accent_ink()
    } else {
        fg_text()
    };
    let mut badge = row()
        .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
        .fill(badge_fill)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center();
    if !selected {
        badge = badge.border(t().border, 1.0);
    }
    let badge = badge.child(if selected {
        El::icon(icons::svg(AppIcon::Check), ICON_MD, badge_ink)
    } else {
        El::text(format!("{}", o_index + 1), FS_SMALL, badge_ink)
            .semibold()
            .size(Size::Fixed(8.0), Size::Fixed(LINE_H_SMALL))
    });
    let mut label_row = row()
        .size(Size::Fixed(text_w), Size::Fixed(CONTROL_INNER))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(fixed_label_medium(&label, FS_BODY, ink, LINE_H_BODY));
    if recommended {
        let success = t().success;
        label_row = label_row.child(
            row()
                .size(Size::Fixed(pill_w), Size::Fixed(LINE_H_SMALL))
                .fill(wash(success, 41))
                .radius(RADIUS_MD)
                .center()
                .child(
                    El::text(&pill_label, FS_CAPTION, success)
                        .semibold()
                        .size(Size::Fixed(pill_w - 12.0), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    // One line sits in the middle of its row; two fill it.
    let pad_y = if option.description.is_empty() {
        SPACE_LG
    } else {
        SPACE_MD
    };
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(height - 2.0 * pad_y))
        .gap(0.0)
        .child(label_row);
    if !option.description.is_empty() {
        let description = lumen_core::visible::reveal_prose(&option.description);
        text = text.child(fixed_label(
            &fit_text(&description, FS_SMALL, text_w, false),
            FS_SMALL,
            if selected { ink } else { muted() },
            LINE_H_SMALL,
        ));
    }
    let lines = q_preview_lines(question, o_index, selected, width);
    // With a preview the box is pulled up 8px: the row ends 8px early.
    let (button_h, pad_bottom) = if lines.is_empty() {
        (height, pad_y)
    } else {
        (height - SPACE_MD, pad_y - SPACE_MD)
    };
    let mut button = crate::view::widgets::press::Pressable::new(key, &option.label)
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(button_h))
        .fill(fill)
        .fade_fill()
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .padding(edges(SPACE_LG, pad_y, SPACE_LG, pad_bottom))
        .align(Align::Start)
        .gap(SPACE_MD);
    if selected {
        button = button.border(wash(base, 115), 1.5);
    }
    let button = button
        .child(badge)
        .child(text)
        .on_press(move |s: &mut State| s.question_pick(id, q_index, o_index));
    if lines.is_empty() {
        return button;
    }
    let preview_h = q_preview_h(&lines);
    let mut preview = col()
        .size(
            Size::Fixed(width - 44.0 - 12.0),
            Size::Fixed(lines.len() as f32 * 16.0 + 16.0),
        )
        .fill(t().surface_side)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, SPACE_MD))
        .clip();
    for line in &lines {
        preview = preview.child(El::mono(line.clone(), FS_SMALL, t().text_body).size(
            Size::Fixed(mono_width(line, FS_SMALL) + 1.0),
            Size::Fixed(LINE_H_SMALL),
        ));
    }
    // One tile holds both, which ties the preview to the option it belongs to.
    col()
        .size(Size::Fixed(width), Size::Fixed(height + preview_h))
        .fill(fill)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .child(button.fill(Color::TRANSPARENT))
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(preview_h + 8.0))
                .padding(edges(SPACE_4XL + SPACE_LG, 0.0, SPACE_LG, 0.0))
                .child(preview),
        )
}

fn header(title: &str, cancel: El) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(shield_icon(muted(), ICON_LG))
        .child(fixed_label_semibold(title, FS_BODY, fg_text(), LINE_H_BODY))
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(cancel)
}

/// A 24px ghost icon button of the question header.
fn q_icon_button(state: &State, key: String, label: String, icon: AppIcon, enabled: bool) -> El {
    use crate::view::widgets::controls::{IconButtonSpec, icon_button};
    let spec = IconButtonSpec::new(&key, &label, icons::svg(icon))
        .enabled(enabled)
        .icon_size(ICON_SM)
        .rest_ink(dim())
        .disabled_ink(wash(t().text_body, 70))
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS);
    icon_button(state, spec, |_: &mut State| {})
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
    let base = t().text_body;
    let picks = ui.picks.get(current);
    let current_answered = picks.is_some_and(|picks| !picks.is_empty())
        || ui
            .other
            .get(current)
            .is_some_and(|typed| !typed.trim().is_empty());
    let header_bar = question_header(state, chat_w, id);
    let mut card = card
        .padding(edges(HAIRLINE, HAIRLINE, HAIRLINE, HAIRLINE))
        .gap(0.0)
        .radius(Q_RADIUS)
        .clip()
        .children(header_bar);
    card = card.children(option_list(state, chat_w, id));
    card = card.children(typed_answer(state, chat_w, id));
    // Footer: Back (after the first question), then Skip / Next / Submit / Skip and submit.
    let last = current + 1 >= total;
    let any_answered = state.question_any_answered(id);
    let submit = last && any_answered;
    let skip_and_submit = submit && !current_answered && total > 1;
    let label = if skip_and_submit {
        tr("chat.agent_card.skip_and_submit")
    } else if submit || (!last && current_answered) {
        if last {
            tr("chat.agent_card.submit")
        } else {
            tr("chat.agent_card.next")
        }
    } else {
        tr("chat.agent_card.skip")
    };
    let answered_look = (submit || (!last && current_answered)) && !skip_and_submit;
    let hint = current_answered && !question.multi_select;
    let confirm_key = format!("agent.question.submit.{id}");
    let confirm_hovered = is_hovered(state, &confirm_key);
    let size = FS_BODY;
    let label_w = text_width_px(&label, size, true).ceil() + 1.0;
    let confirm_w = (label_w + if hint { 6.0 + 8.0 } else { 0.0 } + 28.0).max(92.0);
    let (fill, ink) = if answered_look {
        (
            if confirm_hovered {
                crate::theme_tokens::mix(accent(), t().surface_raised, 90.0)
            } else {
                accent()
            },
            crate::view::theme::accent_ink(),
        )
    } else {
        (
            if confirm_hovered {
                wash(base, 13)
            } else {
                Color::TRANSPARENT
            },
            fg_text(),
        )
    };
    let mut confirm = crate::view::widgets::press::Pressable::new(confirm_key, &label)
        .rest(fill)
        .build(
            row()
                .size(Size::Fixed(confirm_w), Size::Fixed(CONTROL_LARGE))
                .radius(RADIUS_MD)
                .center()
                .gap(SPACE_SM)
                .child(
                    El::text(&label, size, ink)
                        .semibold()
                        .size(Size::Fixed(label_w), Size::Fixed(CONTROL_INNER)),
                ),
            move |s: &mut State| s.question_confirm(id),
        );
    confirm = if answered_look {
        confirm.border(accent(), 1.0)
    } else {
        confirm.border(wash(base, 51), 1.0)
    };
    if hint {
        confirm = confirm.child(
            El::text("\u{21b5}", FS_CAPTION, wash(ink, 178))
                .medium()
                .size(Size::Fixed(8.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    card = card.children(footer_shadow(state, chat_w, id));
    let mut buttons = row()
        .size(Size::Grow(1.0), Size::Fixed(Q_FOOTER_H))
        .padding(edges(Q_SIDE, SPACE_LG, Q_SIDE, SPACE_LG))
        .gap(SPACE_MD)
        .align(Align::Center);
    if current > 0 {
        let back_key = format!("agent.question.back.{id}");
        let back_label = tr("chat.agent_card.back");
        let back_w = text_width_px(&back_label, size, true).ceil() + 1.0;
        let back_hovered = is_hovered(state, &back_key);
        buttons = buttons.child(
            crate::view::widgets::press::Pressable::new(back_key, &back_label)
                .rest(if back_hovered {
                    wash(base, 13)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(back_w + 24.0), Size::Fixed(CONTROL_LARGE))
                        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                        .center()
                        .child(
                            El::text(
                                &back_label,
                                size,
                                if back_hovered { fg_text() } else { muted() },
                            )
                            .semibold()
                            .size(Size::Fixed(back_w), Size::Fixed(CONTROL_INNER)),
                        ),
                    move |s: &mut State| s.question_back(id),
                ),
        );
    }
    if !extra.is_empty() {
        buttons = buttons.child(fixed_label(extra, FS_BODY, muted(), 32.0));
    }
    buttons = buttons
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(confirm);
    card.child(buttons)
}

/// The full-size plan-review card: header with the cancel button, the plan as Markdown and the
/// reply footer (field, Keep planning, Approve plan).
pub(super) fn plan_card(
    card: El,
    state: &State,
    chat_w: f32,
    markdown: &str,
    title: &str,
    cancel: El,
    footer: El,
) -> El {
    let (body_h, items, request) = plan_view(state, markdown, chat_w);
    let top = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(12.0 + 24.0 + 8.0 + body_h + 12.0),
        )
        .padding(edges(SPACE_XL, SPACE_LG, SPACE_XL, SPACE_LG))
        .gap(SPACE_MD)
        .child(header(title, cancel));
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(0.0)
        .clip();
    for (h, el) in items {
        body = body.child(el.size(Size::Grow(1.0), Size::Fixed(h)));
    }
    if let Some(request) = &request {
        for el in request.elements(state, FS_SMALL, fg_body(), 0.0) {
            body = body.child(el);
        }
    }
    card.padding(edges(HAIRLINE, HAIRLINE, HAIRLINE, HAIRLINE))
        .gap(0.0)
        .child(top.child(body))
        .child(footer)
}

/// Kind of agent card a pending request needs, when it is one.
pub(super) enum AgentCardKind {
    Question,
    Plan(String),
    /// A secret or a manual step (`user_input_card`).
    UserInput,
}

pub(super) fn agent_card_kind(state: &State, id: u64) -> Option<AgentCardKind> {
    match state.approval_extra(id).kind {
        ApprovalKind::Questions(_) => Some(AgentCardKind::Question),
        ApprovalKind::PlanReview { markdown } => Some(AgentCardKind::Plan(markdown)),
        ApprovalKind::Secret(_) | ApprovalKind::ManualStep { .. } => Some(AgentCardKind::UserInput),
        ApprovalKind::Tool => None,
    }
}
