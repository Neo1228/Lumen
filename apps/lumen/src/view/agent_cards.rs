//! Cards for external agent requests: the question card (options, multi-select, typed answer)
//! and the plan-review card. Both replace the tool approval card above the composer; typed text
//! (an answer, or "what to change") comes from the composer, so the card keeps fixed metrics.

use crate::icons::{self, AppIcon};
use crate::state::approval_reading::{approval_text_is_long, approval_text_key};
use crate::theme_tokens::{SPACE_2XL, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::approval::{Excerpt, excerpt, shield_icon, show_all};
use crate::view::chat::blocks::build_markdown_items;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width, text_width_px, wrap_to_width};
use crate::view::theme::RADIUS_XXS;
use crate::view::theme::{FS_3XS, FS_TINY, ICON_MD, ICON_SM, RADIUS_LG, RADIUS_MD};
use crate::view::theme::{FS_BODY, FS_SMALL, accent, dim, edges, fg_body, fg_text, muted, wash};
use crate::view::theme::{HAIRLINE, ICON_LG, SPACE_6XL, SPACE_XL_PLUS};
use crate::view::widgets::{fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered};
use lumen_i18n::Arg;
use lumen_provider::{AgentQuestion, ApprovalKind};
use lumen_state::QUESTION_TYPED_PREFIX;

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

/// Plan body `max-h-72`.
const PLAN_BODY_MAX_H: f32 = 288.0;
/// Card `border p-3 px-4`: content sits 17px from the sides.
const PLAN_SIDE: f32 = 17.0;

/// The plan rendered as the chat's Markdown (`variant="document"`, `text-sm`), cut at the body's
/// `max-h-72` with a trailing "more lines" note. Returns the rows and their total height.
fn plan_body(state: &State, markdown: &str, chat_w: f32) -> (f32, Vec<(f32, El)>, bool) {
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
    let cut = kept.len() < total;
    if cut {
        let note = tr_args(
            "a11y_i18n.plural.chat.agent_card.more_lines",
            &[("n", Arg::Usize(total - kept.len()))],
        );
        kept.push((
            20.0,
            El::text(note, FS_BODY, dim()).size(Size::Grow(1.0), Size::Fixed(20.0)),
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
    // border + pt-3 + header 24 + gap 8 + body + pb-3 + footer + border.
    let card_h = 1.0 + 12.0 + 24.0 + 8.0 + body_h + 12.0 + footer_h + 1.0;
    let mut announce: Vec<String> = plan_lines(markdown, card_width(chat_w))
        .into_iter()
        .map(|(text, _)| text)
        .collect();
    announce.truncate(3);
    AgentCardMetrics { card_h, announce }
}

/// Question card geometry (`NativeChatQuestionCard`): a tinted header bar, option rows, the typed
/// answer row and a footer with the buttons.
const Q_HEAD_PAD: f32 = SPACE_MD;

/// The question header band: its lines, set 2 px down so that the first one shares the centre
/// line of the 24 px glyph box and buttons.
fn question_head_h(lines: usize) -> f32 {
    2.0 * Q_HEAD_PAD + (lines as f32 * 20.0 + 4.0).max(24.0)
}
const Q_SIDE: f32 = 14.0;
const Q_OPTION_H: f32 = 42.0;
const Q_OPTION_DESC_H: f32 = 58.0;
const Q_OPTION_GAP: f32 = SPACE_SM;
const Q_TYPED_H: f32 = 38.0;
const Q_FOOTER_H: f32 = 58.0;
const Q_RADIUS: f32 = 14.0;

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

/// Preview box under a picked option: `-mt-2 mr-3 mb-2.5 ml-11 max-h-56`, `px-2.5 py-2`, 12px
/// mono on a 16px line. Returns the wrapped lines and the box height (0 without a preview).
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
        // `-mt-2` pulls it up 8px, `mb-2.5` leaves 10 below, `py-2` pads 16 around the lines.
        lines.len() as f32 * 16.0 + 16.0 + 10.0 - 8.0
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

/// One numbered option row (`NativeChatQuestionOption`): a `size-5.5` badge (a check once picked),
/// the label with an optional Recommended pill, the description and, while a preview option is
/// picked, its preview box. Picked rows fill with `accent` and a 1.5px inset ring.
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
        t().accent
    } else {
        wash(base, if hovered { 20 } else { 13 })
    };
    let ink = if selected {
        t().accent_foreground
    } else {
        fg_text()
    };
    let height = q_option_h(question, o_index);
    let text_w = (width - 12.0 - 22.0 - 10.0 - 12.0).max(40.0);
    let (shown, recommended) = split_recommended(&option.label);
    let pill_label = tr("chat.agent_card.recommended");
    let pill_w = text_width_px(&pill_label, 11.0, true).ceil() + 1.0 + 12.0;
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
        t().chat_composer_surface
    };
    let badge_ink = if selected {
        crate::view::theme::accent_ink()
    } else {
        fg_text()
    };
    let mut badge = row()
        .size(Size::Fixed(22.0), Size::Fixed(22.0))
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
            .size(Size::Fixed(8.0), Size::Fixed(16.0))
    });
    let mut label_row = row()
        .size(Size::Fixed(text_w), Size::Fixed(20.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(fixed_label_medium(&label, FS_BODY, ink, 20.0));
    if recommended {
        let success = t().success;
        label_row = label_row.child(
            row()
                .size(Size::Fixed(pill_w), Size::Fixed(16.0))
                .fill(wash(success, 41))
                .radius(RADIUS_MD)
                .center()
                .child(
                    El::text(&pill_label, FS_TINY, success)
                        .semibold()
                        .size(Size::Fixed(pill_w - 12.0), Size::Fixed(16.0)),
                ),
        );
    }
    let mut text = col()
        .size(Size::Fixed(text_w), Size::Fixed(height - 20.0))
        .gap(SPACE_2XS)
        .child(label_row);
    if !option.description.is_empty() {
        let description = lumen_core::visible::reveal_prose(&option.description);
        text = text.child(fixed_label(
            &fit_text(&description, FS_SMALL, text_w, false),
            FS_SMALL,
            if selected { ink } else { muted() },
            16.0,
        ));
    }
    let lines = q_preview_lines(question, o_index, selected, width);
    // With a preview the box is pulled up 8px (`-mt-2`): the row ends 8px early.
    let (button_h, pad_bottom) = if lines.is_empty() {
        (height, 10.0)
    } else {
        (height - 8.0, 2.0)
    };
    let mut button = crate::view::widgets::press::Pressable::new(key, &option.label)
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(button_h))
        .fill(fill)
        .fade_fill()
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .padding(edges(SPACE_XL, SPACE_LG, SPACE_XL, pad_bottom))
        .align(Align::Start)
        .gap(SPACE_LG);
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
        .fill(t().chat_code_surface)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .clip();
    for line in &lines {
        preview = preview.child(
            El::mono(line.clone(), FS_SMALL, t().chat_code_foreground).size(
                Size::Fixed(mono_width(line, FS_SMALL) + 1.0),
                Size::Fixed(16.0),
            ),
        );
    }
    // The tile wraps the row and its preview, so the preview reads as part of the picked option.
    col()
        .size(Size::Fixed(width), Size::Fixed(height + preview_h))
        .fill(fill)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .child(button.fill(Color::TRANSPARENT))
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(preview_h + 8.0))
                .padding(edges(SPACE_6XL + SPACE_XL, 0.0, SPACE_XL, 0.0))
                .child(preview),
        )
}

fn header(title: &str, cancel: El) -> El {
    row()
        .size(Size::Grow(1.0), Size::Fixed(24.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(shield_icon(muted(), ICON_LG))
        .child(fixed_label_semibold(title, FS_BODY, fg_text(), 20.0))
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
        .disabled_ink(wash(t().chat_foreground, 70))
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
    let base = t().chat_foreground;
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
    let size = FS_SMALL + 1.0;
    let label_w = text_width_px(&label, size, true).ceil() + 1.0;
    let confirm_w = (label_w + if hint { 6.0 + 8.0 } else { 0.0 } + 28.0).max(92.0);
    let (fill, ink) = if answered_look {
        (
            if confirm_hovered {
                crate::theme_tokens::mix(accent(), t().card, 90.0)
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
                .size(Size::Fixed(confirm_w), Size::Fixed(32.0))
                .radius(RADIUS_LG)
                .center()
                .gap(SPACE_SM)
                .child(
                    El::text(&label, size, ink)
                        .semibold()
                        .size(Size::Fixed(label_w), Size::Fixed(20.0)),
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
            El::text("\u{21b5}", FS_3XS, wash(ink, 178))
                .medium()
                .size(Size::Fixed(8.0), Size::Fixed(14.0)),
        );
    }
    card = card.children(footer_shadow(state, chat_w, id));
    let mut buttons = row()
        .size(Size::Grow(1.0), Size::Fixed(Q_FOOTER_H))
        .padding(edges(Q_SIDE, SPACE_XL, Q_SIDE, SPACE_XL_PLUS))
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
                        .size(Size::Fixed(back_w + 24.0), Size::Fixed(32.0))
                        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                        .center()
                        .child(
                            El::text(
                                &back_label,
                                size,
                                if back_hovered { fg_text() } else { muted() },
                            )
                            .semibold()
                            .size(Size::Fixed(back_w), Size::Fixed(20.0)),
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

/// The question, which one of how many, and the way to step or stop.
fn question_header(state: &State, chat_w: f32, id: u64) -> Option<El> {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let total = questions.len();
    let current = ui.current.min(total.saturating_sub(1));
    let Some(question) = questions.get(current) else {
        return None;
    };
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
        title = title.child(fixed_label_medium(line, FS_BODY, fg_text(), 20.0));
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
                    .size(Size::Fixed(12.0), Size::Fixed(20.0))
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
                Size::Fixed(16.0),
            ))
            .child(prev)
            .child(next);
    }
    right = right.child(crate::view::approval::approval_cancel(state));
    let primary = t().primary;
    Some(
        row()
            .size(Size::Grow(1.0), Size::Fixed(head_h))
            .fill(wash(primary, 23))
            // Clipping is rectangular, so the band rounds its own top corners inside the border.
            .radius_top(Q_RADIUS - 1.0)
            .padding(edges(SPACE_XL_PLUS, Q_HEAD_PAD, SPACE_SM, Q_HEAD_PAD))
            .gap(SPACE_SM)
            .align(Align::Start)
            .child(
                row()
                    .size(Size::Fixed(ICON_MD), Size::Fixed(24.0))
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
fn option_list(state: &State, chat_w: f32, id: u64) -> Option<El> {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let total = questions.len();
    let current = ui.current.min(total.saturating_sub(1));
    let Some(question) = questions.get(current) else {
        return None;
    };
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
        .padding(edges(Q_SIDE, SPACE_LG, Q_SIDE, SPACE_XS))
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
        let base = t().card;
        let mut fade = col()
            .key(format!("agent.question.fade.{id}"))
            .size(Size::Fixed(width + 2.0 * Q_SIDE), Size::Fixed(14.0))
            .absolute(0.0, (options_h - 14.0).max(0.0));
        for alpha in [40u8, 84, 128, 176] {
            fade = fade.child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(3.5))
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
                .radius(RADIUS_XXS)
                .fill(wash(base, 70))
                .absolute(inner_w - 5.0, 8.0 + (track_h - thumb_h) * pos),
        );
    }
    Some(shell)
}

/// The field for an answer of one's own.
fn typed_answer(state: &State, chat_w: f32, id: u64) -> Option<El> {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let total = questions.len();
    let current = ui.current.min(total.saturating_sub(1));
    let Some(question) = questions.get(current) else {
        return None;
    };
    let inner_w = chat_w - 2.0;
    let base = t().chat_foreground;
    let width = inner_w - 2.0 * Q_SIDE;
    if !question.allow_other {
        return None;
    }
    let typed = ui.other.get(current).cloned().unwrap_or_default();
    let chosen = !typed.trim().is_empty();
    let text_w = (width - 12.0 - 22.0 - 10.0 - 12.0).max(40.0);
    let badge = if chosen {
        row()
            .size(Size::Fixed(22.0), Size::Fixed(22.0))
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
            .size(Size::Fixed(22.0), Size::Fixed(22.0))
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
    .size(Size::Fixed(text_w), Size::Fixed(20.0))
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
                    .padding(edges(SPACE_XL, SPACE_MD, SPACE_XL, SPACE_MD))
                    .gap(SPACE_LG)
                    .align(Align::Center)
                    .child(badge)
                    .child(field),
            ),
    )
}

/// A shadow above the footer while more choices are below it.
fn footer_shadow(state: &State, chat_w: f32, id: u64) -> Option<El> {
    let questions = state.approval_questions(id);
    let ui = state.question_ui(id);
    let total = questions.len();
    let current = ui.current.min(total.saturating_sub(1));
    let Some(question) = questions.get(current) else {
        return None;
    };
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
        let base = t().card;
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

/// The plan-review card (`NativeChatApprovalCard` full layout): header with the cancel button, the
/// plan as Markdown and the reply footer (field, Keep planning, Approve plan).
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
        .padding(edges(SPACE_2XL, SPACE_XL, SPACE_2XL, SPACE_XL))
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
