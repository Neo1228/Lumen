//! Sizing the card: heights, footer layout and the preview budget.

use super::*;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::theme::{CONTROL_COMPACT, FS_BODY, FS_SMALL, LINE_H_BODY};

/// Height of everything that waits above the composer of a chat pane `pane_h` tall; `0` when
/// nothing does.
pub(in super::super) fn approval_card_height(state: &State, chat_w: f32, pane_h: f32) -> f32 {
    approval_metrics(state, chat_w, card_room(state, chat_w, pane_h)).outer_h
        + foreign_height(state)
        + attention::height(state, chat_w)
}

/// Space under the card: the composer's own when it stands in the composer's place, else the gap
/// between the two.
fn below(state: &State) -> f32 {
    if super::super::composer::composer_replaced(state) {
        SPACE_MD
    } else {
        SPACE_XS
    }
}

/// The request as the card draws it. The title already says that it runs a command, so a short one
/// shows without the internal name of the tool. A long one is read part by part under the key of
/// its whole text and stays as it is.
fn shown_request<'a>(tool: &str, detail: &'a str) -> &'a str {
    let text = approval_shown_text(detail);
    if tool != "run_command" || approval_text_is_long(text) {
        return text;
    }
    text.strip_prefix(tool)
        .and_then(|rest| rest.strip_prefix(' '))
        .unwrap_or(text)
}

/// What of a tall pane stays with the transcript above a card. A short window gives it all.
pub(super) const TRANSCRIPT_PEEK_H: f32 = CONTROL_COMPACT;

/// The least of a preview that stays in view when the rest scrolls.
pub(super) const PREVIEW_MIN_H: f32 = 48.0;

/// Fewest rows of a part while the window has room for them.
pub(super) const PART_ROWS_MIN: f32 = 6.0;

/// The height the card of the first request may take, its gutter included.
pub(super) fn card_room(state: &State, chat_w: f32, pane_h: f32) -> f32 {
    let peek = if state.panels().viewport.1 < SHORT_WINDOW_H {
        0.0
    } else {
        TRANSCRIPT_PEEK_H
    };
    pane_h
        - peek
        - composer_row_height(state, chat_w, pane_h)
        - trays(state, chat_w, pane_h).total()
        - foreign_height(state)
        - attention::height(state, chat_w)
}

pub(super) fn foreign_height(state: &State) -> f32 {
    state.foreign_approval_chats().len().min(FOREIGN_ROWS_MAX) as f32 * FOREIGN_ROW_H
}

/// Geometry of the approval card: a gutter of 8px above and [`below`] under a bordered card. Quiet
/// (a tool call's prompt): 12px sides, 6px gaps, a 24px header, the request indented 20px on
/// a code surface in 13px mono, folded when long, then a 24px action row. Full (plans, sign-ins, terminal
/// prompts): 16px sides, 12px above and below, 8px gaps, 20px title, 13px/20px prose, and 32px
/// buttons.
pub(in super::super) struct ApprovalMetrics {
    pub(in super::super) card_h: f32,
    pub(in super::super) outer_h: f32,
    pub(in super::super) detail: Vec<String>,
    /// The request's words as the card draws them; `None` for a card with its own layout.
    pub(in super::super) request: Option<Excerpt>,
    /// The diff of a card that folds it.
    pub(super) diff: Option<DiffScreen>,
    /// Height the preview of a change has; more of it scrolls.
    pub(super) preview_view: f32,
}

impl ApprovalMetrics {
    /// A card that lays itself out, `card_h` tall.
    fn own_layout(state: &State, card_h: f32, detail: Vec<String>) -> Self {
        Self {
            card_h,
            outer_h: 8.0 + card_h + below(state),
            detail,
            request: None,
            diff: None,
            preview_view: 0.0,
        }
    }
}

pub(in super::super) fn approval_metrics(state: &State, chat_w: f32, room: f32) -> ApprovalMetrics {
    let pending = state.visible_approvals();
    let Some(item) = pending.first() else {
        return ApprovalMetrics {
            card_h: 0.0,
            outer_h: 0.0,
            detail: Vec::new(),
            request: None,
            diff: None,
            preview_view: 0.0,
        };
    };
    match agent_card_kind(state, item.id) {
        Some(AgentCardKind::Question) => {
            let m = question_metrics(state, item.id, chat_w);
            return ApprovalMetrics::own_layout(state, m.card_h, m.announce);
        }
        Some(AgentCardKind::UserInput) => {
            let (card_h, detail) =
                user_input_card::metrics(state, item.id, chat_w, pending.len() > 1);
            return ApprovalMetrics::own_layout(state, card_h, detail);
        }
        Some(AgentCardKind::Plan(markdown)) => {
            let footer_h = footer_height(
                false,
                chat_w - 2.0,
                &footer_spec(state, item.id, ApprovalKind::Plan, None).widths(),
            );
            let m = plan_metrics(state, &markdown, chat_w, footer_h);
            return ApprovalMetrics::own_layout(state, m.card_h, m.announce);
        }
        None => {}
    }
    let full = approval_is_full(state);
    let extra = pending.len() > 1;
    let kind = kind_of(state, item.id, &item.tool, &item.detail);
    let ctx_width = if full { chat_w - 34.0 } else { chat_w - 42.0 };
    let ctx = card_context(state, item.id, kind, chat_w, ctx_width.max(80.0), !full);
    let footer_of = || {
        footer_height(
            !full,
            chat_w - 2.0,
            &footer_spec(state, item.id, kind, item.diff()).widths(),
        )
    };
    if let Some(preview) = item.diff() {
        let split = state.approval_layout_split(item.id);
        let inner_w = inner_width(chat_w);
        // border + pt 8 + header 24 + gap + [context] + [more waiting] + gap + mt 2, and the
        // footer: what the card and its gutter take around the preview.
        let around = 2.0
            + SPACE_MD
            + CONTROL_COMPACT
            + SPACE_MD
            + ctx.height()
            + if extra { SPACE_MD + LINE_H_BODY } else { 0.0 }
            + SPACE_MD;
        let preview_room = room - 8.0 - below(state) - around - footer_of();
        let rows = part_rows(
            state,
            ctx.height() + foreign_height(state) + attention::height(state, chat_w),
            preview_room,
        );
        // Two rows stand for the headers of the further hunks the short form names.
        let glance = APPROVAL_PREVIEW_LINES.min(rows.saturating_sub(2).max(2));
        // Before the footer is built: it keeps Allow off while something is not shown.
        let hides_lines = preview.files.iter().any(|file| !file.hunks.is_empty())
            && preview_items_h(&preview_items(preview, split, glance, inner_w)) > preview_room;
        let cut = hides_lines
            || preview_is_cut(
                preview,
                split,
                inner_w,
                glance,
                state.approval_chooses_parts(item.id),
            );
        state.note_approval_cut(state.approval_diff_key(item.id, preview).0, cut);
        let footer_h = footer_of();
        let screen = preview_screen(state, item.id, preview, inner_w, glance, rows);
        let natural = preview_height(preview, split, screen.as_ref(), inner_w);
        let preview_room = room - 8.0 - below(state) - around - footer_h;
        let preview_view = natural.min(preview_room.max(PREVIEW_MIN_H));
        let card_h = around + preview_view + footer_h;
        let mut detail = preview_announce(preview, split);
        detail.extend(ctx.announce());
        return ApprovalMetrics {
            card_h,
            outer_h: 8.0 + card_h + below(state),
            detail,
            request: None,
            diff: screen,
            preview_view,
        };
    }
    let footer_h = footer_of();
    let (card_h, detail, request) = if full {
        let width = (chat_w - 34.0).max(80.0);
        let prose = lumen_core::visible::reveal(approval_shown_text(&item.detail));
        let prose = wrap_to_width(&prose, FS_BODY, width, false);
        // Prose as long as three lines is drawn as such; anything longer is read in mono.
        let request = (prose.len() > 3)
            .then(|| excerpt(state, approval_shown_text(&item.detail), FS_SMALL, width));
        let request_h = request
            .as_ref()
            .map_or(prose.len().max(1) as f32 * 20.0, Excerpt::height);
        // Border, 12px padding, header, context, request, "Tool" line, footer, with their gaps.
        let card_h = 2.0
            + 12.0
            + 24.0
            + 8.0
            + ctx.height()
            + request_h
            + if names_tool(&item.tool) { 28.0 } else { 0.0 }
            + if extra { 28.0 } else { 0.0 }
            + 12.0
            + footer_h;
        let mut detail = ctx.announce();
        detail.extend(
            request
                .as_ref()
                .map_or(prose, |excerpt| excerpt.rows.clone()),
        );
        (card_h, detail, request)
    } else {
        let width = ctx_width.max(80.0);
        let room = (width - 2.0 * REQUEST_PAD_X).max(64.0);
        let request = excerpt(
            state,
            shown_request(&item.tool, &item.detail),
            FS_BODY,
            room,
        );
        // border + pt 6 + header 24 + gap 6 + request and its padding + context + [more waiting] + gap 6 + mt 2 + footer.
        let card_h = 2.0
            + SPACE_MD
            + CONTROL_COMPACT
            + SPACE_MD
            + ctx.height()
            + request.height()
            + 2.0 * REQUEST_PAD_Y
            + if extra { SPACE_MD + LINE_H_BODY } else { 0.0 }
            + SPACE_MD
            + footer_h;
        let mut detail = ctx.announce();
        detail.extend(request.rows.iter().cloned());
        (card_h, detail, Some(request))
    };
    ApprovalMetrics {
        card_h,
        outer_h: 8.0 + card_h + below(state),
        detail,
        request,
        diff: None,
        preview_view: 0.0,
    }
}

/// The reply footer's answers (left to right, the default last) and its placeholder.
pub(in super::super) struct FooterSpec {
    pub(in super::super) answers: Vec<Answer>,
    pub(in super::super) placeholder: String,
}

impl FooterSpec {
    pub(in super::super) fn widths(&self) -> Vec<f32> {
        self.answers.iter().map(|answer| answer.w).collect()
    }
}

/// The answers in words: Deny, the provider's "always" choice, then the default. With
/// words typed, only the decline stays, relabelled, beside `Cancel Esc`.
pub(in super::super) fn footer_spec(
    state: &State,
    id: u64,
    kind: ApprovalKind,
    preview: Option<&ApprovalPreview>,
) -> FooterSpec {
    let quiet = !kind.is_full();
    let plan = kind == ApprovalKind::Plan;
    let (allow_default, deny_label) = kind.answers();
    let has_preview = preview.is_some();
    let (kept, total) = state.approval_parts_kept(id);
    let allow_label = match preview {
        // Said with the numbers: the choices themselves may be folded away again.
        Some(_) if kept < total => tr_args(
            "permission.card.allow_parts",
            &[("n", Arg::Usize(kept)), ("total", Arg::Usize(total))],
        ),
        Some(preview) if kind == ApprovalKind::Tool && preview.files.len() == 1 => {
            tr("chat.approval.allow_file")
        }
        Some(preview) if kind == ApprovalKind::Tool && preview.files.len() > 1 => tr_args(
            "shell_ux.approval.allow_all_many",
            &[("n", Arg::Usize(preview.files.len()))],
        ),
        _ => allow_default,
    };
    let agent = state.provider_label();
    let decline_words = tr_args(
        if plan {
            "chat.approval.decline_words_plan"
        } else {
            "chat.approval.decline_words"
        },
        &[("agent", Arg::Str(&agent))],
    );
    let typed = !state.approval_reply(id).trim().is_empty();
    let placeholder = if kind == ApprovalKind::Tool {
        tr("ui_polish.choice.note")
    } else {
        decline_words
    };
    // Off while part is unread, and briefly after this request replaced another in the dock.
    // Off too when every part is skipped: nothing is left to allow.
    let unread = state.approval_unread(id) || !state.approval_armed(id) || (total > 0 && kept == 0);
    let allow_look = |look: Look| if unread { Look::Blocked } else { look };
    // What is risky, or unknown and not to be taken back, is not offered as the bright default.
    let allow_face = if state.approval_risk(id).is_some() || state.approval_is_unknown(id) {
        Look::Plain
    } else {
        Look::Primary
    };
    let mut answers = Vec::new();
    if typed {
        answers.push(cancel_note(
            state,
            id,
            quiet,
            &tr("chat.approval.cancel"),
            &tr("chat.approval.esc_key"),
            &tr("chat.approval.cancel_note"),
        ));
        let label = if plan {
            tr("chat.approval.send_keep_planning")
        } else {
            tr("chat.approval.deny_and_send")
        };
        answers.push(
            answer(
                state,
                format!("approval.deny.{id}"),
                &label,
                Look::Primary,
                quiet,
                true,
            )
            .on_press(move |s: &mut State| s.send_approval_reply(id)),
        );
    } else {
        // The keys answer only while the composer is empty; otherwise Enter sends.
        let chord = |action: &str| {
            if plan || !state.approval_keys_answer() {
                String::new()
            } else {
                state.shortcut_label(action)
            }
        };
        let tool_call = kind == ApprovalKind::Tool;
        answers.push(
            answer_keyed(
                state,
                format!("approval.deny.{id}"),
                &deny_label,
                if tool_call { Look::Plain } else { Look::Ghost },
                quiet,
                false,
                &chord("approval.deny"),
            )
            .on_press(move |s: &mut State| {
                if tool_call {
                    // The composer's draft is the person's next message and stays theirs.
                    s.decide_approval(id, ApprovalDecision::Deny);
                } else {
                    s.deny_with_draft(id);
                }
            }),
        );
        let unseen = state.approval_unseen(id);
        if let Some(label) = state
            .approval_extra(id)
            .always_label
            .filter(|_| !has_preview && quiet)
        {
            let label = fit_text(&always_text(&label), FS_SMALL, 340.0, false);
            answers.push(
                answer(
                    state,
                    format!("approval.always.{id}"),
                    &label,
                    allow_look(Look::Plain),
                    quiet,
                    false,
                )
                .press_if(!unread, move |s: &mut State| {
                    s.decide_approval(id, ApprovalDecision::ApproveAlways)
                }),
            );
        }
        if unseen.is_empty() {
            answers.push(
                answer_keyed(
                    state,
                    format!("approval.approve.{id}"),
                    &allow_label,
                    allow_look(allow_face),
                    quiet,
                    plan,
                    &if unread {
                        String::new()
                    } else {
                        chord("approval.approve")
                    },
                )
                .press_if(!unread, move |s: &mut State| {
                    if has_preview {
                        s.approve_selected_approval(id);
                    } else {
                        s.decide_approval(id, ApprovalDecision::Approve);
                    }
                }),
            );
        } else {
            answers.push(unseen_answer(state, id, &unseen, quiet));
        }
    }
    FooterSpec {
        answers,
        placeholder,
    }
}

/// Width of the code cell of an inline diff row whose line numbers take `digits`.
pub(super) fn inline_budget(inner_w: f32, micro_w: f32, digits: usize) -> f32 {
    let gutter = (micro_w * digits as f32 + 12.0).ceil();
    (inner_w - gutter * 2.0 - 14.0 - 6.0).max(20.0)
}

pub(super) fn preview_height(
    preview: &ApprovalPreview,
    split: bool,
    screen: Option<&DiffScreen>,
    inner_w: f32,
) -> f32 {
    preview_items_h(&shown_items(preview, split, screen, inner_w))
        + screen.map_or(0.0, |screen| screen.nav.height())
}
