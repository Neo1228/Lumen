//! The tool-approval card above the composer: kind of request, compact and full layouts, answer buttons.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::theme_tokens::mix_alpha;
use crate::view::agent_cards::{
    AgentCardKind, agent_card_kind, plan_card, plan_metrics, question_card, question_metrics,
};
use crate::view::approval_context::{ContextBlock, context_block};
use crate::view::approval_reply::{
    Answer, Look, answer, answer_keyed, cancel_note, footer_height, reply_footer,
};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::diff_preview;
use crate::view::prelude::*;
use crate::view::text::file_lang;
use crate::view::text::{
    fit_text, humanize_tool, mono_width, text_width_px, wrap_code_line, wrap_to_width,
};
use crate::view::theme::{
    FS_BODY, FS_MICRO, FS_SMALL, FS_TINY, RADIUS_LG, dim, edges, fg_body, fg_text, muted, wash,
};
use crate::view::user_input_card;
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    TextButtonTone, blank, fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered,
    sized_label, text_button, text_button_metrics,
};
use lumen_framework::FontWeight;
use lumen_provider::{
    ApprovalDecision, ApprovalPreview, ChangeKind, ChangeKindLine, PreviewFile, PreviewHunk,
    PreviewLine,
};

/// What the pending approval asks about. A tool call's prompt reads as a quiet transcript row;
/// plan reviews, sign-ins and prompts read off a terminal keep the full card with their own title
/// and answers (`NativeChatApprovalCard.tsx:93-110`, `en.json` `plan.*` / `urlRequest.*`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ApprovalKind {
    Tool,
    Plan,
    SignIn,
    Terminal,
    Question,
}

impl ApprovalKind {
    pub(super) fn of(tool: &str, detail: &str) -> Self {
        let tool = tool.to_ascii_lowercase();
        let detail = detail.to_ascii_lowercase();
        if tool.contains("plan") {
            Self::Plan
        } else if detail.starts_with("http://") || detail.starts_with("https://") {
            Self::SignIn
        } else if detail.contains("terminal") {
            Self::Terminal
        } else if tool.contains("question") {
            Self::Question
        } else {
            Self::Tool
        }
    }

    pub(super) fn is_full(self) -> bool {
        self != Self::Tool
    }

    /// Card title; `tool` is the humanised tool name.
    pub(super) fn title(self, tool: &str) -> String {
        match self {
            Self::Tool => tr_args("chat.approval.allow_tool", &[("tool", Arg::Str(tool))]),
            Self::Plan => tr("chat.approval.review_plan"),
            Self::SignIn => tr("chat.approval.sign_in_requested"),
            Self::Terminal => tr_args("chat.approval.terminal_choice", &[("tool", Arg::Str(tool))]),
            Self::Question => tr_args("chat.approval.needs_answer", &[("tool", Arg::Str(tool))]),
        }
    }

    /// Labels of the allow and the decline answer.
    pub(super) fn answers(self) -> (String, String) {
        match self {
            Self::Plan => (
                tr("chat.approval.approve_plan"),
                tr("chat.approval.keep_planning"),
            ),
            Self::SignIn => (
                tr("chat.approval.open_sign_in"),
                tr("chat.approval.decline"),
            ),
            Self::Tool | Self::Terminal | Self::Question => {
                (tr("chat.approval.allow"), tr("chat.approval.deny"))
            }
        }
    }
}

/// The card kind of a pending request: what the agent backend declared, else read off the tool.
fn kind_of(state: &State, id: u64, tool: &str, detail: &str) -> ApprovalKind {
    match agent_card_kind(state, id) {
        Some(AgentCardKind::Question | AgentCardKind::UserInput) => ApprovalKind::Question,
        Some(AgentCardKind::Plan(_)) => ApprovalKind::Plan,
        None => ApprovalKind::of(tool, detail),
    }
}

fn first_kind(state: &State) -> Option<ApprovalKind> {
    state
        .visible_approvals()
        .first()
        .map(|item| kind_of(state, item.id, &item.tool, &item.detail))
}

pub(super) fn approval_is_full(state: &State) -> bool {
    first_kind(state).is_some_and(ApprovalKind::is_full)
}

pub(super) fn approval_card_height(state: &State, chat_w: f32) -> f32 {
    approval_metrics(state, chat_w).outer_h + foreign_height(state)
}

/// Rows that name other chats waiting for an answer, and the most of them shown.
const FOREIGN_ROW_H: f32 = 40.0;
const FOREIGN_ROWS_MAX: usize = 3;

fn foreign_height(state: &State) -> f32 {
    state.foreign_approval_chats().len().min(FOREIGN_ROWS_MAX) as f32 * FOREIGN_ROW_H
}

/// Another chat's request: named, with a way there. It takes no answer and no key from here.
fn foreign_row(state: &State, chat_w: f32, session: String, title: &str) -> El {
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
        .padding(Edges::xy(10.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(shield_icon(muted(), 14.0))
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

/// `NativeChatApprovalCard` cancel button: a `size-6` ghost icon button at the end of the header
/// that stops the turn that asked (quiet: `size-3.5` faint glyph; full: `size-4` muted glyph).
pub(super) fn approval_cancel(state: &State, quiet: bool) -> El {
    let key = "approval.cancel";
    let hovered = is_hovered(state, key);
    let fill = match (hovered, quiet) {
        (false, _) => Color::TRANSPARENT,
        (true, true) => {
            let base = t().chat_foreground;
            wash(base, 13)
        }
        (true, false) => t().accent,
    };
    let ink = match (hovered, quiet) {
        (false, true) => dim(),
        (false, false) => muted(),
        (true, true) => fg_body(),
        (true, false) => t().accent_foreground,
    };
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(key, &tr("chat.approval.cancel"), icons::svg(AppIcon::Close))
            .icon_size(if quiet { 14.0 } else { 16.0 })
            .ink(ink)
            .fill(fill)
            .radius(crate::theme_tokens::SHELL_CARD_RADIUS),
        |s: &mut State| s.stop(),
    )
}

pub(super) fn shield_icon(color: Color, size: f32) -> El {
    El::icon(icons::svg(AppIcon::ShieldQuestion), size, color)
}

/// Wrap `detail` for the quiet card's monospace request (`whitespace-pre-wrap break-words`,
/// `line-clamp-3`): hard wraps at the column count that fits, the last kept line ends in an ellipsis
/// when more would follow.
pub(super) fn approval_detail_lines(
    detail: &str,
    size: f32,
    width: f32,
    max_lines: usize,
) -> Vec<String> {
    let cell = mono_width("0", size).max(1.0);
    let columns = ((width / cell).floor() as usize).max(8);
    let mut lines: Vec<String> = Vec::new();
    // What is about to run: hidden characters are shown.
    for line in lumen_core::visible::reveal(detail).lines() {
        lines.extend(wrap_code_line(line, columns));
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            let keep: String = last.chars().take(columns.saturating_sub(1)).collect();
            *last = format!("{keep}…");
        }
    }
    lines
}

/// Preview rows shown in one approval card before the rest is folded.
const PREVIEW_MAX_LINES: usize = 14;
/// Preview files shown in one approval card.
const PREVIEW_MAX_FILES: usize = 4;
const PREVIEW_FILE_H: f32 = 28.0;
const PREVIEW_NOTE_H: f32 = 18.0;

enum PreviewItem<'a> {
    File {
        index: usize,
        file: &'a PreviewFile,
    },
    Hunk {
        hunk: &'a PreviewHunk,
    },
    Inline {
        line: &'a PreviewLine,
        digits: usize,
        lang: &'a str,
    },
    Split {
        left: Option<&'a PreviewLine>,
        right: Option<&'a PreviewLine>,
        digits: usize,
        lang: &'a str,
    },
    Note(String),
}

fn preview_items<'a>(preview: &'a ApprovalPreview, split: bool) -> Vec<PreviewItem<'a>> {
    let mut items = Vec::new();
    let mut lines_left = PREVIEW_MAX_LINES;
    let mut files_shown = 0usize;
    let mut clipped = false;
    for (index, file) in preview.files.iter().enumerate() {
        if files_shown >= PREVIEW_MAX_FILES || lines_left == 0 {
            clipped = true;
            break;
        }
        files_shown += 1;
        items.push(PreviewItem::File { index, file });
        let lang = file_lang(&file.path);
        for hunk in &file.hunks {
            if lines_left == 0 {
                clipped = true;
                break;
            }
            items.push(PreviewItem::Hunk { hunk });
            let digits = diff_preview::hunk_digits(hunk);
            if split {
                let pairs = diff_preview::split_pairs(hunk);
                let total = pairs.len();
                let shown = total.min(lines_left);
                for (left, right) in pairs.into_iter().take(shown) {
                    items.push(PreviewItem::Split {
                        left,
                        right,
                        digits,
                        lang,
                    });
                }
                lines_left -= shown;
                if shown < total {
                    items.push(PreviewItem::Note(tr_args(
                        "chat.approval.more_lines",
                        &[("count", Arg::Usize(total - shown))],
                    )));
                    clipped = true;
                }
            } else {
                let total = hunk.lines.len();
                let shown = total.min(lines_left);
                for line in hunk.lines.iter().take(shown) {
                    items.push(PreviewItem::Inline { line, digits, lang });
                }
                lines_left -= shown;
                if shown < total {
                    items.push(PreviewItem::Note(tr_args(
                        "chat.approval.more_lines",
                        &[("count", Arg::Usize(total - shown))],
                    )));
                    clipped = true;
                }
            }
        }
    }
    if files_shown < preview.files.len() {
        let hidden = preview.files.len() - files_shown;
        items.push(PreviewItem::Note(tr_args(
            "chat.approval.more_files",
            &[("count", Arg::Usize(hidden))],
        )));
    } else if clipped && lines_left == 0 {
        items.push(PreviewItem::Note(tr("chat.approval.lines_hidden")));
    }
    if preview.truncated {
        items.push(PreviewItem::Note(tr("chat.approval.preview_truncated")));
    }
    items
}

fn preview_items_h(items: &[PreviewItem<'_>]) -> f32 {
    items
        .iter()
        .map(|item| match item {
            PreviewItem::File { .. } => PREVIEW_FILE_H,
            PreviewItem::Hunk { .. } => diff_preview::PREVIEW_HUNK_H,
            PreviewItem::Inline { .. } | PreviewItem::Split { .. } => diff_preview::PREVIEW_LINE_H,
            PreviewItem::Note(_) => PREVIEW_NOTE_H,
        })
        .sum()
}

fn preview_announce(preview: &ApprovalPreview, split: bool) -> Vec<String> {
    let mut out = Vec::new();
    for file in preview.files.iter().take(3) {
        let kind = match file.kind {
            ChangeKind::Added => tr("chat.approval.new_file"),
            ChangeKind::Modified => tr("chat.approval.changed"),
            ChangeKind::Deleted => tr("chat.approval.deleted"),
        };
        out.push(tr_args(
            "chat.approval.kind_stats",
            &[
                ("kind", Arg::Str(&kind)),
                ("path", Arg::Str(&lumen_core::visible::reveal(&file.path))),
                (
                    "added",
                    Arg::Usize(usize::try_from(file.added).unwrap_or(0)),
                ),
                (
                    "removed",
                    Arg::Usize(usize::try_from(file.removed).unwrap_or(0)),
                ),
            ],
        ));
    }
    if preview.files.len() > 3 {
        out.push(tr_args(
            "chat.approval.more_files",
            &[("count", Arg::Usize(preview.files.len() - 3))],
        ));
    }
    out.push(if split {
        tr("chat.approval.split_diff")
    } else {
        tr("chat.approval.inline_diff")
    });
    out
}

fn mini_label_width(label: &str) -> f32 {
    (text_width_px(label, FS_MICRO, true) + 12.0).ceil()
}

/// Geometry of the approval card (`native-chat-approval-card-frame.ts`): the gutter is `pt-2 pb-1`
/// around a bordered card. Quiet (a tool call's prompt): `gap-1.5 px-2.5 pt-1.5 pb-2`, a `min-h-6`
/// header, the request at `pl-5` in 12px/16px mono clamped to three lines, then a `h-6` action row.
/// Full (plans, sign-ins, terminal prompts): `gap-2 px-4 py-3`, 20px title, 13px/20px prose, and
/// `py-1.5` 32px buttons.
pub(super) struct ApprovalMetrics {
    pub(super) card_h: f32,
    pub(super) outer_h: f32,
    pub(super) detail: Vec<String>,
}

pub(super) fn approval_metrics(state: &State, chat_w: f32) -> ApprovalMetrics {
    let pending = state.visible_approvals();
    let Some(item) = pending.first() else {
        return ApprovalMetrics {
            card_h: 0.0,
            outer_h: 0.0,
            detail: Vec::new(),
        };
    };
    match agent_card_kind(state, item.id) {
        Some(AgentCardKind::Question) => {
            let m = question_metrics(state, item.id, chat_w);
            return ApprovalMetrics {
                card_h: m.card_h,
                outer_h: 8.0 + m.card_h + 4.0,
                detail: m.announce,
            };
        }
        Some(AgentCardKind::UserInput) => {
            let (card_h, detail) =
                user_input_card::metrics(state, item.id, chat_w, pending.len() > 1);
            return ApprovalMetrics {
                card_h,
                outer_h: 8.0 + card_h + 4.0,
                detail,
            };
        }
        Some(AgentCardKind::Plan(markdown)) => {
            let footer_h = footer_height(
                false,
                chat_w - 2.0,
                &footer_spec(state, item.id, ApprovalKind::Plan, None).widths(),
            );
            let m = plan_metrics(state, &markdown, chat_w, footer_h);
            return ApprovalMetrics {
                card_h: m.card_h,
                outer_h: 8.0 + m.card_h + 4.0,
                detail: m.announce,
            };
        }
        None => {}
    }
    let full = approval_is_full(state);
    let extra = pending.len() > 1;
    let kind = kind_of(state, item.id, &item.tool, &item.detail);
    let footer_h = footer_height(
        !full,
        chat_w - 2.0,
        &footer_spec(state, item.id, kind, item.preview.as_ref()).widths(),
    );
    let ctx_width = if full { chat_w - 34.0 } else { chat_w - 42.0 };
    let ctx = context_block(state, item.id, ctx_width.max(80.0), !full);
    if let Some(preview) = &item.preview {
        let split = state.approval_layout_split(item.id);
        let items = preview_items(preview, split);
        let preview_h = preview_items_h(&items);
        // border + pt 8 + header 24 + gap + diff + [context] + [more waiting] + gap + mt 2 + footer.
        let card_h = 2.0
            + 8.0
            + 24.0
            + 6.0
            + preview_h
            + ctx.height()
            + if extra { 6.0 + 20.0 } else { 0.0 }
            + 6.0
            + 2.0
            + footer_h;
        let mut detail = preview_announce(preview, split);
        detail.extend(ctx.announce());
        return ApprovalMetrics {
            card_h,
            outer_h: 8.0 + card_h + 4.0,
            detail,
        };
    }
    let (card_h, detail) = if full {
        let width = (chat_w - 34.0).max(80.0);
        let request = lumen_core::visible::reveal(&item.detail);
        let request = wrap_to_width(&request, FS_BODY, width, false);
        let lines = request.len().clamp(1, 3);
        // border + py-3 + header 24 + gap 8 + context + request + gap 8 + "Tool" line 20 + gap 12 + footer.
        let card_h = 2.0
            + 12.0
            + 24.0
            + 8.0
            + ctx.height()
            + lines as f32 * 20.0
            + if names_tool(&item.tool) { 28.0 } else { 0.0 }
            + if extra { 28.0 } else { 0.0 }
            + 12.0
            + footer_h;
        let mut detail = ctx.announce();
        detail.extend(request.into_iter().take(3));
        (card_h, detail)
    } else {
        let width = ctx_width.max(80.0);
        let request = approval_detail_lines(&item.detail, 12.0, width, 3);
        // border + pt 6 + header 24 + gap 6 + context + request + [more waiting] + gap 6 + mt 2 + footer.
        let card_h = 2.0
            + 6.0
            + 24.0
            + 6.0
            + ctx.height()
            + request.len() as f32 * 16.0
            + if extra { 26.0 } else { 0.0 }
            + 6.0
            + 2.0
            + footer_h;
        let mut detail = ctx.announce();
        detail.extend(request);
        (card_h, detail)
    };
    ApprovalMetrics {
        card_h,
        outer_h: 8.0 + card_h + 4.0,
        detail,
    }
}

/// The reply footer's answers (left to right, the default last) and its placeholder.
pub(super) struct FooterSpec {
    pub(super) answers: Vec<Answer>,
    pub(super) placeholder: String,
}

impl FooterSpec {
    pub(super) fn widths(&self) -> Vec<f32> {
        self.answers.iter().map(|answer| answer.w).collect()
    }
}

/// `NativeChatApprovalActions` with words: Deny (quiet link), the provider's "always" choice,
/// then the default. With words typed, only the decline stays, relabelled, beside `Cancel Esc`.
pub(super) fn footer_spec(
    state: &State,
    id: u64,
    kind: ApprovalKind,
    preview: Option<&ApprovalPreview>,
) -> FooterSpec {
    let quiet = !kind.is_full();
    let plan = kind == ApprovalKind::Plan;
    let (allow_default, deny_label) = kind.answers();
    let has_preview = preview.is_some();
    let allow_label = match preview {
        Some(preview)
            if preview
                .files
                .iter()
                .flat_map(|file| file.hunks.iter())
                .any(|hunk| state.approval_hunk_denied(id, &hunk.id)) =>
        {
            tr("chat.approval.approve_selected")
        }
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
    let placeholder = tr_args(
        if plan {
            "chat.approval.decline_words_plan"
        } else {
            "chat.approval.decline_words"
        },
        &[("agent", Arg::Str(&agent))],
    );
    let typed = !state.approval_reply(id).trim().is_empty();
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
        answers.push(
            answer_keyed(
                state,
                format!("approval.deny.{id}"),
                &deny_label,
                Look::Ghost,
                quiet,
                false,
                &chord("approval.deny"),
            )
            .on_press(move |s: &mut State| s.deny_with_draft(id)),
        );
        if let Some(label) = state
            .approval_extra(id)
            .always_label
            .filter(|_| !has_preview && quiet)
        {
            let label = fit_text(&always_text(&label), 12.0, 260.0, false);
            answers.push(
                answer(
                    state,
                    format!("approval.always.{id}"),
                    &label,
                    Look::Plain,
                    quiet,
                    false,
                )
                .on_press(move |s: &mut State| {
                    s.decide_approval(id, ApprovalDecision::ApproveAlways)
                }),
            );
        }
        answers.push(
            answer_keyed(
                state,
                format!("approval.approve.{id}"),
                &allow_label,
                Look::Primary,
                quiet,
                plan,
                &chord("approval.approve"),
            )
            .on_press(move |s: &mut State| {
                if has_preview {
                    s.approve_selected_approval(id);
                } else {
                    s.decide_approval(id, ApprovalDecision::Approve);
                }
            }),
        );
    }
    FooterSpec {
        answers,
        placeholder,
    }
}

pub(super) fn approval_row(state: &State, chat_w: f32, height: f32) -> El {
    let foreign = state.foreign_approval_chats();
    if foreign.is_empty() {
        return own_approval_row(state, chat_w, height);
    }
    let own_h = (height - foreign_height(state)).max(0.0);
    let mut stack = col().size(Size::Grow(1.0), Size::Fixed(height)).gap(0.0);
    if !state.visible_approvals().is_empty() {
        stack = stack.child(own_approval_row(state, chat_w, own_h));
    }
    for (session, title) in foreign.into_iter().take(FOREIGN_ROWS_MAX) {
        stack = stack.child(foreign_row(state, chat_w, session, &title));
    }
    stack
}

fn own_approval_row(state: &State, chat_w: f32, height: f32) -> El {
    let pending = state.visible_approvals();
    let Some(item) = pending.first() else {
        return row().size(Size::Grow(1.0), Size::Fixed(height));
    };
    let id = item.id;
    let full = approval_is_full(state);
    let metrics = approval_metrics(state, chat_w);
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
    // A patch is a thing to apply, so its question does not read "Allow Apply patch?".
    let title = if kind == ApprovalKind::Tool && item.tool == "apply_patch" {
        tr("chat.approval.apply_patch_title")
    } else {
        kind.title(&tool_name)
    };
    let title_text = fit_text(&title, FS_BODY, (chat_w - 80.0).max(80.0), true);
    let spec = footer_spec(state, id, kind, item.preview.as_ref());
    let footer = reply_footer(
        state,
        id,
        !full,
        chat_w - 2.0,
        &spec.placeholder,
        spec.answers,
    );
    let ctx_width = if full { chat_w - 34.0 } else { chat_w - 42.0 };
    let ctx = context_block(state, id, ctx_width.max(80.0), !full);
    let dark_surface = if t().dark {
        crate::theme_tokens::mix(t().foreground, t().card, 4.5)
    } else {
        t().card
    };
    // An `alert`: assistive technology announces the request when it appears, with what it asks.
    let mut announce = title_text.clone();
    for part in metrics
        .detail
        .iter()
        .map(String::as_str)
        .chain((!extra.is_empty()).then_some(extra.as_str()))
    {
        announce.push_str(". ");
        announce.push_str(part);
    }
    let card = col()
        .key(format!("approval.card.{id}"))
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
            AgentCardKind::UserInput => user_input_card::card(
                card,
                state,
                chat_w,
                id,
                &extra,
                approval_cancel(state, false),
            ),
            AgentCardKind::Plan(markdown) => plan_card(
                card,
                state,
                chat_w,
                &markdown,
                &title_text,
                approval_cancel(state, false),
                footer,
            ),
        }
    } else if let Some(preview) = &item.preview {
        approval_card_preview(
            card,
            state,
            chat_w,
            id,
            preview,
            PreviewCard {
                title_text: &title_text,
                extra: &extra,
                ctx,
                footer,
                cancel: approval_cancel(state, true),
            },
        )
    } else if full {
        approval_card_full(
            card,
            &metrics,
            &item.tool,
            &title_text,
            &extra,
            ctx,
            footer,
            approval_cancel(state, false),
        )
    } else {
        approval_card_compact(
            card,
            &metrics,
            &title_text,
            &extra,
            ctx,
            footer,
            approval_cancel(state, true),
        )
    };
    // `px-3 pt-2 pb-1 sm:px-4` gutter: the card's border meets the composer's at every width.
    row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Start)
        .justify(Justify::Center)
        .padding(edges(0.0, 8.0, 0.0, 4.0))
        .child(card)
}

struct PreviewCard<'a> {
    title_text: &'a str,
    extra: &'a str,
    ctx: ContextBlock,
    footer: El,
    cancel: El,
}

/// Approval card for a file-editing tool: real diff rows in inline or split layout, with
/// per-file and per-hunk approve/deny toggles. The bottom buttons approve the selection or deny all.
fn approval_card_preview(
    mut card: El,
    state: &State,
    chat_w: f32,
    id: u64,
    preview: &ApprovalPreview,
    parts: PreviewCard<'_>,
) -> El {
    let PreviewCard {
        title_text,
        extra,
        ctx,
        footer,
        cancel,
    } = parts;
    let split = state.approval_layout_split(id);
    // Card border 1 + the 9px padding of the preview card, on each side: tinted rows sit at an
    // even 10px inset.
    let inner_w = (chat_w - 20.0).max(160.0);
    let items = preview_items(preview, split);
    let preview_h = preview_items_h(&items);
    let layout_key = format!("approval.layout.{id}");
    let layout_label = if split {
        tr("chat.approval.inline")
    } else {
        tr("chat.approval.split")
    };
    let layout_button = diff_preview::mini_button(
        layout_key.clone(),
        &layout_label,
        false,
        false,
        mini_label_width(&layout_label),
        is_hovered(state, &layout_key),
    )
    .on_press(move |s: &mut State| s.toggle_approval_layout(id));
    let header_title = fit_text(title_text, FS_BODY, (inner_w - 90.0).max(80.0), true);
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(24.0))
        .align(Align::Center)
        .gap(6.0)
        .child(
            row()
                .size(Size::Fixed(14.0), Size::Fixed(24.0))
                .padding(edges(0.0, 5.0, 0.0, 0.0))
                .child(shield_icon(dim(), 14.0)),
        )
        .child(
            sized_label(
                header_title,
                FS_BODY,
                fg_body(),
                21.0,
                FontWeight::Medium,
                true,
            )
            .size(Size::Grow(1.0), Size::Fixed(20.0)),
        )
        .child(layout_button)
        .child(cancel);
    let mut body = col()
        .size(Size::Fixed(inner_w), Size::Fixed(preview_h))
        .gap(0.0)
        .clip();
    let editable = !preview.truncated;
    // One width per button column, so the file and hunk rows line up on both edges.
    let column_w = |file_key: &str, hunk_key: &str| {
        crate::view::widgets::column_width(&[&tr(file_key), &tr(hunk_key)], mini_label_width)
    };
    let deny_w = column_w("chat.approval.deny_file", "chat.approval.skip");
    let allow_w = column_w("chat.approval.allow_file", "shell_ux.approval.allow_hunk");
    for entry in items {
        match entry {
            PreviewItem::File { index, file } => {
                let hunk_ids: Vec<String> = file.hunks.iter().map(|hunk| hunk.id.clone()).collect();
                let all_denied = !hunk_ids.is_empty()
                    && hunk_ids
                        .iter()
                        .all(|hunk| state.approval_hunk_denied(id, hunk));
                let any_denied = hunk_ids
                    .iter()
                    .any(|hunk| state.approval_hunk_denied(id, hunk));
                let kind_label = match file.kind {
                    ChangeKind::Added => "new",
                    ChangeKind::Modified => "modified",
                    ChangeKind::Deleted => "deleted",
                };
                let counts = format!("+{} −{}", file.added, file.removed);
                // Path budget: what the status, counts and file buttons leave of the row; a long
                // path keeps its tail (the file name) and the full path stays in the tooltip.
                let compact_file = inner_w < 360.0;
                // With one file the footer already answers for it; a second pair would only
                // repeat those buttons.
                let has_file_buttons = editable && !hunk_ids.is_empty() && preview.files.len() > 1;
                let buttons_sum = if has_file_buttons {
                    deny_w + allow_w
                } else {
                    0.0
                };
                let child_count: f32 = 1.0
                    + if compact_file { 0.0 } else { 2.0 }
                    + if has_file_buttons { 2.0 } else { 0.0 };
                let gaps_w = (child_count - 1.0).max(0.0) * 6.0;
                let fixed_w = if compact_file {
                    0.0
                } else {
                    48.0 + diff_preview::PREVIEW_COUNTS_W
                } + buttons_sum;
                let path_w = (inner_w - 10.0 - gaps_w - fixed_w).max(0.0);
                let mut file_row = row()
                    .key(format!("approval.path.{id}.{index}"))
                    .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_FILE_H))
                    .fill(mix_alpha(t().foreground, 9.0, 255))
                    .padding(edges(6.0, 0.0, 4.0, 0.0))
                    .gap(6.0)
                    .align(Align::Center)
                    .child(
                        El::text(
                            crate::view::text::fit_mono_left(&file.path, FS_SMALL, path_w),
                            FS_SMALL,
                            fg_text(),
                        )
                        .medium()
                        .size(Size::Fixed(path_w), Size::Fixed(18.0)),
                    );
                if !compact_file {
                    file_row = file_row
                        .child(
                            El::text(crate::state::i18n::tr_source(kind_label), FS_MICRO, muted())
                                .size(Size::Fixed(48.0), Size::Fixed(16.0)),
                        )
                        .child(El::text(counts, FS_MICRO, muted()).size(
                            Size::Fixed(diff_preview::PREVIEW_COUNTS_W),
                            Size::Fixed(16.0),
                        ));
                }
                if has_file_buttons {
                    let deny_key = format!("approval.file.{id}.{index}.deny");
                    let allow_key = format!("approval.file.{id}.{index}.allow");
                    let deny_ids = hunk_ids.clone();
                    let allow_ids = hunk_ids.clone();
                    let deny_btn = diff_preview::mini_button(
                        deny_key.clone(),
                        &tr("chat.approval.deny_file"),
                        all_denied,
                        true,
                        deny_w,
                        is_hovered(state, &deny_key),
                    )
                    .size(
                        Size::Fixed(deny_w),
                        Size::Fixed(diff_preview::PREVIEW_BUTTON_H),
                    )
                    .on_press(move |s: &mut State| s.set_approval_file(id, &deny_ids, false));
                    let allow_btn = diff_preview::mini_button(
                        allow_key.clone(),
                        &tr("chat.approval.allow_file"),
                        !any_denied,
                        false,
                        allow_w,
                        is_hovered(state, &allow_key),
                    )
                    .size(
                        Size::Fixed(allow_w),
                        Size::Fixed(diff_preview::PREVIEW_BUTTON_H),
                    )
                    .on_press(move |s: &mut State| s.set_approval_file(id, &allow_ids, true));
                    file_row = file_row.child(deny_btn).child(allow_btn);
                }
                body = body.child(file_row);
            }
            PreviewItem::Hunk { hunk } => {
                let added = hunk
                    .lines
                    .iter()
                    .filter(|line| line.kind == ChangeKindLine::Added)
                    .count() as u32;
                let removed = hunk
                    .lines
                    .iter()
                    .filter(|line| line.kind == ChangeKindLine::Removed)
                    .count() as u32;
                let denied = state.approval_hunk_denied(id, &hunk.id);
                let hunk_row = if editable {
                    let skip_key = format!("approval.hunk.{id}.{}.skip", hunk.id);
                    let allow_key = format!("approval.hunk.{id}.{}.allow", hunk.id);
                    let skip_label = tr("chat.approval.skip");
                    let allow_label = tr("shell_ux.approval.allow_hunk");
                    let action_w = deny_w + allow_w + 6.0;
                    let hunk_id = hunk.id.clone();
                    let skip = diff_preview::mini_button(
                        skip_key.clone(),
                        &skip_label,
                        denied,
                        denied,
                        deny_w,
                        is_hovered(state, &skip_key),
                    )
                    .size(
                        Size::Fixed(deny_w),
                        Size::Fixed(diff_preview::PREVIEW_BUTTON_H),
                    )
                    .on_press(move |s: &mut State| {
                        s.set_approval_hunk_denied(id, &hunk_id, true);
                    });
                    let allow_id = hunk.id.clone();
                    let allow = diff_preview::mini_button(
                        allow_key.clone(),
                        &allow_label,
                        !denied,
                        false,
                        allow_w,
                        is_hovered(state, &allow_key),
                    )
                    .size(
                        Size::Fixed(allow_w),
                        Size::Fixed(diff_preview::PREVIEW_BUTTON_H),
                    )
                    .on_press(move |s: &mut State| {
                        s.set_approval_hunk_denied(id, &allow_id, false);
                    });
                    let action = row()
                        .size(
                            Size::Fixed(action_w),
                            Size::Fixed(diff_preview::PREVIEW_HUNK_H),
                        )
                        .gap(6.0)
                        .align(Align::Center)
                        .child(skip)
                        .child(allow);
                    diff_preview::hunk_header(
                        inner_w,
                        &hunk.header,
                        added,
                        removed,
                        action,
                        action_w,
                    )
                } else {
                    diff_preview::hunk_header(inner_w, &hunk.header, added, removed, row(), 0.0)
                };
                body = body.child(hunk_row);
            }
            PreviewItem::Inline { line, digits, lang } => {
                body = body.child(diff_preview::inline_row(state, line, inner_w, lang, digits));
            }
            PreviewItem::Split {
                left,
                right,
                digits,
                lang,
            } => {
                body = body.child(diff_preview::split_row(left, right, inner_w, lang, digits));
            }
            PreviewItem::Note(text) => {
                body = body.child(
                    El::text(
                        fit_text(&text, FS_TINY, inner_w - 12.0, false),
                        FS_TINY,
                        muted(),
                    )
                    .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_NOTE_H))
                    .padding(edges(6.0, 0.0, 0.0, 0.0)),
                );
            }
        }
    }
    let body_h =
        8.0 + 24.0 + 6.0 + preview_h + ctx.height() + if extra.is_empty() { 0.0 } else { 26.0 };
    let mut col_body = col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(0.0)
        .padding(edges(9.0, 8.0, 9.0, 0.0))
        .child(header)
        .child(blank(6.0))
        .child(body);
    for el in ctx.rows(20.0) {
        col_body = col_body.child(el);
    }
    if !extra.is_empty() {
        col_body = col_body
            .child(blank(6.0))
            .child(fixed_label(extra, FS_BODY, dim(), 20.0));
    }
    // The footer sits outside the padded column, so its divider spans the card like the others.
    card = card
        .padding(Edges::all(1.0))
        .child(col_body)
        .child(blank(8.0))
        .child(footer);
    card
}

/// Whether the full card names the tool: not for plans and questions, whose title says it and
/// whose tool id is an internal name.
fn names_tool(tool: &str) -> bool {
    !matches!(
        ApprovalKind::of(tool, ""),
        ApprovalKind::Plan | ApprovalKind::Question
    )
}

/// Full approval (sign-ins, terminal prompts): 20px title, context rows, prose detail, tool line
/// and the reply footer (`gap-2 px-4 py-3`, footer `-mx-4 -mb-3 mt-1`).
#[allow(clippy::too_many_arguments)]
fn approval_card_full(
    card: El,
    metrics: &ApprovalMetrics,
    tool: &str,
    title_text: &str,
    extra: &str,
    ctx: ContextBlock,
    footer: El,
    cancel: El,
) -> El {
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(24.0))
        .align(Align::Start)
        .gap(8.0)
        .child(
            row()
                .size(Size::Fixed(16.0), Size::Fixed(20.0))
                .padding(edges(0.0, 2.0, 0.0, 0.0))
                .child(shield_icon(muted(), 16.0)),
        )
        .child(fixed_label_semibold(title_text, FS_BODY, fg_text(), 20.0))
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(cancel);
    let ctx_h = ctx.height();
    let ctx_n = ctx.announce().len();
    let detail_lines = metrics.detail.len().saturating_sub(ctx_n);
    let mut top = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(
                12.0 + 24.0
                    + 8.0
                    + ctx_h
                    + detail_lines as f32 * 20.0
                    + if names_tool(tool) { 28.0 } else { 0.0 }
                    + if extra.is_empty() { 0.0 } else { 28.0 },
            ),
        )
        .padding(edges(16.0, 12.0, 16.0, 0.0))
        .gap(0.0)
        .child(header);
    // Context rows carry their own gap above; the request sits 8 below the last of them.
    for el in ctx.rows(0.0) {
        top = top.child(el);
    }
    top = top.child(blank(8.0));
    for line in metrics.detail.iter().skip(ctx_n) {
        top = top.child(fixed_label(line, FS_BODY, muted(), 20.0));
    }
    if names_tool(tool) {
        let tool_label = tr("chat.approval.tool_prefix");
        let tool_name = lumen_core::visible::reveal(&humanize_tool(tool)).into_owned();
        top = top.child(blank(8.0)).child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .align(Align::Start)
                .child(fixed_label_medium(&tool_label, FS_BODY, fg_text(), 20.0))
                .child(fixed_label(&tool_name, FS_BODY, muted(), 20.0)),
        );
    }
    if !extra.is_empty() {
        top = top
            .child(blank(8.0))
            .child(fixed_label(extra, FS_BODY, muted(), 20.0));
    }
    card.padding(edges(1.0, 1.0, 1.0, 1.0))
        .gap(0.0)
        .child(top)
        .child(blank(12.0))
        .child(footer)
}

/// Compact approval (a tool call's prompt): one-line title, context rows, the monospace request and
/// the reply footer (`gap-1.5 px-2.5 pt-1.5`, footer `-mx-2.5 -mb-2 mt-0.5`).
fn approval_card_compact(
    card: El,
    metrics: &ApprovalMetrics,
    title_text: &str,
    extra: &str,
    ctx: ContextBlock,
    footer: El,
    cancel: El,
) -> El {
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(24.0))
        .align(Align::Start)
        .gap(6.0)
        .child(
            row()
                .size(Size::Fixed(14.0), Size::Fixed(24.0))
                .padding(edges(0.0, 5.0, 0.0, 0.0))
                .child(shield_icon(dim(), 14.0)),
        )
        .child(sized_label(
            title_text.to_owned(),
            FS_BODY,
            fg_body(),
            21.0,
            FontWeight::Medium,
            true,
        ))
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(cancel);
    let ctx_h = ctx.height();
    let ctx_lines_n = ctx.announce().len();
    let request_lines = metrics.detail.len().saturating_sub(ctx_lines_n);
    let mut top = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(
                6.0 + 24.0
                    + ctx_h
                    + 6.0
                    + request_lines as f32 * 16.0
                    + if extra.is_empty() { 0.0 } else { 26.0 },
            ),
        )
        .padding(edges(10.0, 6.0, 10.0, 0.0))
        .gap(0.0)
        .child(header);
    for el in ctx.rows(20.0) {
        top = top.child(el);
    }
    let mut request = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(6.0 + request_lines as f32 * 16.0),
        )
        .padding(edges(20.0, 6.0, 0.0, 0.0))
        .gap(0.0)
        .clip();
    for line in metrics.detail.iter().skip(ctx_lines_n) {
        request = request.child(
            El::mono(line.clone(), FS_SMALL, t().chat_code_foreground).size(
                Size::Fixed(mono_width(line, FS_SMALL) + 1.0),
                Size::Fixed(16.0),
            ),
        );
    }
    top = top.child(request);
    if !extra.is_empty() {
        top = top.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(26.0))
                .padding(edges(20.0, 6.0, 0.0, 0.0))
                .child(fixed_label(extra, FS_BODY, dim(), 20.0)),
        );
    }
    card.padding(edges(1.0, 1.0, 1.0, 1.0))
        .gap(0.0)
        .child(top)
        .child(blank(8.0))
        .child(footer)
}
/// Wire words of the backends' "always allow" labels, matched rather than shown.
const ALWAYS_ALLOW_PREFIX: &str = "Always allow "; // i18n-ignore
const ALWAYS_ALLOW_SIMILAR: &str = "similar commands this session"; // i18n-ignore

/// The backend's "always allow" label in the interface language; the tool or command it names
/// stays as sent.
fn always_text(label: &str) -> String {
    match label.strip_prefix(ALWAYS_ALLOW_PREFIX) {
        Some(what) if what != ALWAYS_ALLOW_SIMILAR => {
            crate::state::i18n::tr_with("korean.browser.always_allow", &[("what", &what)])
        }
        _ => crate::state::i18n::tr_source(label),
    }
}
