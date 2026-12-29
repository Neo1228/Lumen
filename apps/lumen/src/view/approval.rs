//! The tool-approval card above the composer: kind of request, compact and full layouts, answer buttons.

mod attention;
mod reading;
pub(in crate::view) use attention::who_phrase;
use reading::{DiffRoom, DiffScreen, diff_screen};
pub(in crate::view) use reading::{Excerpt, excerpt, show_all};

use crate::icons::{self, AppIcon};
use crate::state::approval_reading::{
    APPROVAL_PREVIEW_FILES, APPROVAL_PREVIEW_LINES, DiffPart, approval_file_name, approval_rows,
    approval_shown_text, approval_unseen_rows,
};
use crate::state::i18n::Arg;
use crate::theme_tokens::mix_alpha;
use crate::view::agent_cards::{
    AgentCardKind, agent_card_kind, plan_card, plan_metrics, question_card, question_metrics,
};
use crate::view::approval_context::{ContextBlock, context_block};
use crate::view::approval_reply::{
    Answer, Look, answer, answer_keyed, answer_shortened, cancel_note, footer_height, reply_footer,
};
use crate::view::composer::composer_row_height;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::diff_preview;
use crate::view::inspector::fit_path::fit_middle;
use crate::view::prelude::*;
use crate::view::queue_panel::{SHORT_WINDOW_H, queue_panel_height, turn_line_height};
use crate::view::text::file_lang;
use crate::view::text::{
    fit_text, humanize_tool, mono_width, text_width_px, text_width_px_weight, wrap_to_width,
};
use crate::view::theme::{
    FS_BODY, FS_MICRO, FS_SMALL, FS_TINY, RADIUS_LG, dim, edges, fg_body, fg_text, muted,
};
use crate::view::todo_panel::todo_panel_height;
use crate::view::user_input_card;
use crate::view::widgets::chip::{Chip, ChipTone};
use crate::view::widgets::controls::{ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{
    ScrollThumb, TextButtonTone, blank, fixed_label, fixed_label_medium, fixed_label_semibold,
    is_hovered, scroll_thumb, sized_label, text_button, text_button_metrics, thumb_len,
};
use lumen_framework::FontWeight;
use lumen_provider::{
    ApprovalDecision, ApprovalPreview, ChangeKind, ChangeKindLine, PreviewFile, PreviewHunk,
    PreviewLine,
};
use lumen_state::{ApprovalSummary, Undo};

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

/// The narrowest card that names whether a call can be undone beside its title.
const BADGE_MIN_CARD_W: f32 = 560.0;
/// The same in a short window, where the header is the only place for it.
const BADGE_SHORT_CARD_W: f32 = 420.0;

fn short_window(state: &State) -> bool {
    state.panels().viewport.1 < SHORT_WINDOW_H
}

fn badge_in_header(state: &State, chat_w: f32) -> bool {
    chat_w >= BADGE_MIN_CARD_W || (short_window(state) && chat_w >= BADGE_SHORT_CARD_W)
}

fn summary_of(state: &State, id: u64, kind: ApprovalKind) -> Option<ApprovalSummary> {
    (kind == ApprovalKind::Tool)
        .then(|| state.approval_summary(id))
        .flatten()
}

fn undo_words(undo: Undo) -> String {
    tr(match undo {
        Undo::All => "ui_polish.undo_badge.yes",
        Undo::Files => "ui_polish.undo_badge.files",
        Undo::No => "ui_polish.undo_badge.no",
    })
}

/// The chip's room for its words: the text and the chip's own side padding.
fn badge_width(words: &str) -> f32 {
    text_width_px(words, FS_TINY, true).ceil() + 18.0
}

/// The chip that says whether what is asked can be taken back.
fn undo_badge(undo: Undo) -> El {
    let words = undo_words(undo);
    let ink = if undo == Undo::No {
        t().warning_text
    } else {
        muted()
    };
    let chip = Chip::new(&words)
        .tone(ChipTone::Custom(Color::TRANSPARENT, ink, t().border))
        .width(badge_width(&words))
        .view();
    // Centred on the 24px header line.
    row()
        .size(Size::Fixed(badge_width(&words)), Size::Fixed(24.0))
        .align(Align::Center)
        .child(chip)
}

/// The context rows of a card, led by why it asks.
fn card_context(
    state: &State,
    id: u64,
    kind: ApprovalKind,
    chat_w: f32,
    width: f32,
    quiet: bool,
) -> ContextBlock {
    let mut ctx = context_block(state, id, width, quiet);
    // A short window keeps its rows for the request itself.
    if kind == ApprovalKind::Tool && !short_window(state) {
        let undo = summary_of(state, id, kind)
            .and_then(|summary| summary.undo)
            .filter(|_| !badge_in_header(state, chat_w))
            .map(undo_words);
        let why = state.approval_default_why(id);
        ctx.lead_with(undo.as_deref(), why.as_deref(), width);
    }
    ctx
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

/// Height of everything that waits above the composer of a chat pane `pane_h` tall; `0` when
/// nothing does.
pub(super) fn approval_card_height(state: &State, chat_w: f32, pane_h: f32) -> f32 {
    approval_metrics(state, chat_w, card_room(state, chat_w, pane_h)).outer_h
        + foreign_height(state)
        + attention::height(state, chat_w)
}

/// What of a tall pane stays with the transcript above a card. A short window gives it all.
const TRANSCRIPT_PEEK_H: f32 = 24.0;
/// The least of a preview that stays in view when the rest scrolls.
const PREVIEW_MIN_H: f32 = 46.0;
/// Fewest rows of a part while the window has room for them.
const PART_ROWS_MIN: f32 = 6.0;

/// The height the card of the first request may take, its gutter included.
fn card_room(state: &State, chat_w: f32, pane_h: f32) -> f32 {
    let peek = if state.panels().viewport.1 < SHORT_WINDOW_H {
        0.0
    } else {
        TRANSCRIPT_PEEK_H
    };
    pane_h
        - peek
        - composer_row_height(state, chat_w, pane_h)
        - todo_panel_height(state)
        - queue_panel_height(state)
        - turn_line_height(state)
        - foreign_height(state)
        - attention::height(state, chat_w)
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

/// Width of the labelled "Stop run" control at the end of a card header.
pub(super) fn stop_run_width() -> f32 {
    let label = tr("ui_polish.stop_run");
    // Square icon, its gap and the 12px side padding of `ButtonSpec`.
    (text_width_px_weight(&label, FS_SMALL, FontWeight::Medium) + 1.0 + 24.0 + 18.0).ceil()
}

/// The control that stops the turn that asked. It is labelled and carries the stop square: an
/// unlabelled `×` read as "dismiss this card" and one stray click ended the whole run.
pub(super) fn approval_cancel(state: &State) -> El {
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

pub(super) fn shield_icon(color: Color, size: f32) -> El {
    El::icon(icons::svg(AppIcon::ShieldQuestion), size, color)
}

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
    /// A row of a file path that its own line cannot hold.
    Path(&'a str),
    /// A row of what is known of a file that cannot be drawn.
    Fact(String),
    /// The row that opens such a file, as it is now.
    Open {
        index: usize,
        path: &'a str,
    },
    Note(String),
}

const PREVIEW_OPEN_H: f32 = 28.0;

/// The rows that stand for the content of `file` no card draws, for a card `inner_w` wide.
/// Empty for a file shown whole.
fn unseen_items(index: usize, file: &PreviewFile, inner_w: f32) -> Vec<PreviewItem<'_>> {
    let cells = ((inner_w - 12.0) / mono_width("0", FS_SMALL).max(1.0)).floor();
    let mut items: Vec<PreviewItem<'_>> = approval_unseen_rows(file)
        .iter()
        .flat_map(|text| approval_rows(text, cells.max(8.0) as usize))
        .map(|(_, row)| PreviewItem::Fact(row))
        .collect();
    if file
        .unseen
        .as_ref()
        .is_some_and(|unseen| unseen.before.is_some())
    {
        items.push(PreviewItem::Open {
            index,
            path: &file.path,
        });
    }
    items
}

/// The rows of one part of a diff being read: its file, its hunk and that many of the lines.
fn part_items<'a>(
    preview: &'a ApprovalPreview,
    part: &'a DiffPart,
    inner_w: f32,
) -> Vec<PreviewItem<'a>> {
    let Some(file) = preview.files.get(part.file) else {
        return Vec::new();
    };
    // A single file's spelled-out path stands in for its row on the part that shows it.
    let path_is_row = preview.files.len() == 1 && file.unseen.is_none() && !part.path.is_empty();
    let mut items = Vec::new();
    if !path_is_row {
        items.push(PreviewItem::File {
            index: part.file,
            file,
        });
    }
    items.extend(part.path.iter().map(|row| PreviewItem::Path(row)));
    items.extend(unseen_items(part.file, file, inner_w));
    if let Some(hunk) = part.hunk.and_then(|number| file.hunks.get(number)) {
        items.push(PreviewItem::Hunk { hunk });
        let digits = diff_preview::hunk_digits(hunk);
        let lang = file_lang(&file.path);
        items.extend(
            part.lines
                .iter()
                .map(|line| PreviewItem::Inline { line, digits, lang }),
        );
    }
    items
}

/// The diff rows the card draws: the part being read, else the short form.
fn shown_items<'a>(
    preview: &'a ApprovalPreview,
    split: bool,
    screen: Option<&'a DiffScreen>,
    inner_w: f32,
) -> Vec<PreviewItem<'a>> {
    match screen.and_then(|screen| screen.parts.get(screen.part?)) {
        Some(part) => part_items(preview, part, inner_w),
        // A card with no screen folds nothing away, so the usual bound is never reached.
        None => preview_items(
            preview,
            split,
            screen.map_or(APPROVAL_PREVIEW_LINES, |screen| screen.glance),
            inner_w,
        ),
    }
}

fn preview_items<'a>(
    preview: &'a ApprovalPreview,
    split: bool,
    lines: usize,
    inner_w: f32,
) -> Vec<PreviewItem<'a>> {
    let mut items = Vec::new();
    let mut lines_left = lines;
    let mut files_shown = 0usize;
    let mut clipped = false;
    for (index, file) in preview.files.iter().enumerate() {
        if files_shown >= APPROVAL_PREVIEW_FILES || lines_left == 0 {
            clipped = true;
            break;
        }
        files_shown += 1;
        items.push(PreviewItem::File { index, file });
        items.extend(unseen_items(index, file, inner_w));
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
        items.push(PreviewItem::Note(tr("surfaces.approval.cut_short")));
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
            PreviewItem::Path(_) | PreviewItem::Fact(_) | PreviewItem::Note(_) => PREVIEW_NOTE_H,
            PreviewItem::Open { .. } => PREVIEW_OPEN_H,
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
                (
                    "path",
                    Arg::Str(&lumen_core::visible::reveal(&approval_file_name(file))),
                ),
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
        out.extend(approval_unseen_rows(file));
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
    /// The request's words as the card draws them; `None` for a card with its own layout.
    pub(super) request: Option<Excerpt>,
    /// The diff of a card that folds it.
    diff: Option<DiffScreen>,
    /// Height the preview of a change has; more of it scrolls.
    preview_view: f32,
}

pub(super) fn approval_metrics(state: &State, chat_w: f32, room: f32) -> ApprovalMetrics {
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
            return ApprovalMetrics {
                card_h: m.card_h,
                outer_h: 8.0 + m.card_h + 4.0,
                detail: m.announce,
                request: None,
                diff: None,
                preview_view: 0.0,
            };
        }
        Some(AgentCardKind::UserInput) => {
            let (card_h, detail) =
                user_input_card::metrics(state, item.id, chat_w, pending.len() > 1);
            return ApprovalMetrics {
                card_h,
                outer_h: 8.0 + card_h + 4.0,
                detail,
                request: None,
                diff: None,
                preview_view: 0.0,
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
                request: None,
                diff: None,
                preview_view: 0.0,
            };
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
            + 8.0
            + 24.0
            + 6.0
            + ctx.height()
            + if extra { 6.0 + 20.0 } else { 0.0 }
            + 6.0
            + 2.0;
        let preview_room = room - 8.0 - 4.0 - around - footer_of();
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
        let cut = hides_lines || preview_is_cut(preview, split, inner_w, glance);
        state.note_approval_cut(state.approval_diff_key(item.id, preview).0, cut);
        let footer_h = footer_of();
        let screen = preview_screen(state, item.id, preview, inner_w, glance, rows);
        let natural = preview_height(preview, split, screen.as_ref(), inner_w);
        let preview_room = room - 8.0 - 4.0 - around - footer_h;
        let preview_view = natural.min(preview_room.max(PREVIEW_MIN_H));
        let card_h = around + preview_view + footer_h;
        let mut detail = preview_announce(preview, split);
        detail.extend(ctx.announce());
        return ApprovalMetrics {
            card_h,
            outer_h: 8.0 + card_h + 4.0,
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
        // border + py-3 + header 24 + gap 8 + context + request + gap 8 + "Tool" line 20 + gap 12 + footer.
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
        let request = excerpt(state, approval_shown_text(&item.detail), 12.0, width);
        // border + pt 6 + header 24 + gap 6 + context + request + [more waiting] + gap 6 + mt 2 + footer.
        let card_h = 2.0
            + 6.0
            + 24.0
            + 6.0
            + ctx.height()
            + request.height()
            + if extra { 26.0 } else { 0.0 }
            + 6.0
            + 2.0
            + footer_h;
        let mut detail = ctx.announce();
        detail.extend(request.rows.iter().cloned());
        (card_h, detail, Some(request))
    };
    ApprovalMetrics {
        card_h,
        outer_h: 8.0 + card_h + 4.0,
        detail,
        request,
        diff: None,
        preview_view: 0.0,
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
    let decline_words = tr_args(
        if plan {
            "chat.approval.decline_words_plan"
        } else {
            "chat.approval.decline_words"
        },
        &[("agent", Arg::Str(&agent))],
    );
    let typed = !state.approval_reply(id).trim().is_empty();
    // A tool call is declined by steering: another approach, or none for this step.
    let steers = kind == ApprovalKind::Tool;
    // Short enough to stay whole beside the answers.
    let placeholder = if steers {
        tr("ui_polish.choice.note")
    } else {
        decline_words
    };
    // Off while part is unread, and briefly after this request replaced another in the dock.
    let unread = state.approval_unread(id) || !state.approval_armed(id);
    let allow_look = |look: Look| if unread { Look::Blocked } else { look };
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
        } else if steers {
            tr("ui_polish.choice.try_other")
        } else {
            tr("chat.approval.deny_and_send")
        };
        if steers {
            answers.push(
                answer(
                    state,
                    format!("approval.skip.{id}"),
                    &tr("ui_polish.choice.skip"),
                    Look::Plain,
                    quiet,
                    false,
                )
                .on_press(move |s: &mut State| s.skip_step(id)),
            );
        }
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
        if steers {
            answers.push(
                answer(
                    state,
                    format!("approval.other.{id}"),
                    &tr("ui_polish.choice.try_other"),
                    Look::Ghost,
                    quiet,
                    false,
                )
                .on_press(move |s: &mut State| s.try_another_way(id)),
            );
        }
        let deny_label = if steers {
            tr("ui_polish.choice.skip")
        } else {
            deny_label
        };
        // The Deny key sends a plain denial, so the button that says more does not wear it.
        let deny_chord = if steers {
            String::new()
        } else {
            chord("approval.deny")
        };
        let mut deny = answer_keyed(
            state,
            format!("approval.deny.{id}"),
            &deny_label,
            Look::Ghost,
            quiet,
            false,
            &deny_chord,
        );
        if steers {
            // Assistive technology hears the word it expects.
            deny.el = deny.el.label(tr("ui_polish.choice.skip_name"));
        }
        answers.push(deny.on_press(move |s: &mut State| {
            if steers {
                s.skip_step(id);
            } else {
                s.deny_with_draft(id);
            }
        }));
        let unseen = state.approval_unseen(id);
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
                    allow_look(Look::Primary),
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

/// The answer that allows a change some of which cannot be shown. It takes the place of Allow,
/// has no shortcut and names what goes unseen.
fn unseen_answer(state: &State, id: u64, unseen: &[String], quiet: bool) -> Answer {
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

pub(super) fn approval_row(state: &State, chat_w: f32, height: f32, pane_h: f32) -> El {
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

fn own_approval_row(state: &State, chat_w: f32, height: f32, room: f32) -> El {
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
    let badge_w = badge.map_or(0.0, |undo| badge_width(&undo_words(undo)) + 6.0);
    let title_text = fit_text(
        &title,
        FS_BODY,
        (chat_w - 56.0 - stop_run_width() - badge_w).max(80.0),
        true,
    );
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
    let mut announce = title_text.clone();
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
                title_text: &title_text,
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
        .padding(edges(0.0, 8.0, 0.0, 4.0))
        .child(card)
}

struct PreviewCard<'a> {
    title_text: &'a str,
    extra: &'a str,
    ctx: ContextBlock,
    footer: El,
    cancel: El,
    screen: Option<&'a DiffScreen>,
    /// Height the preview has.
    view_h: f32,
    badge: Option<El>,
}

/// Width of the rows inside a preview card: the card border and its 9px padding on each side.
fn inner_width(chat_w: f32) -> f32 {
    (chat_w - 20.0).max(160.0)
}

/// Rows of diff that keep the card's hunk, controls and footer inside the window; `around` is
/// the height of what shares the dock with it and `preview_room` what the preview may take.
/// A short window gives up the transcript before it goes under [`PART_ROWS_MIN`] rows.
fn part_rows(state: &State, around: f32, preview_room: f32) -> usize {
    // Window chrome, the transcript's floor and the working line, then the card without its rows.
    const TAKEN: f32 = 332.0;
    let line = diff_preview::PREVIEW_LINE_H;
    let comfortable = ((state.panels().viewport.1 - TAKEN - around) / line).floor();
    // The file row, the hunk header and the part controls frame the lines of a part.
    let frame = PREVIEW_FILE_H + diff_preview::PREVIEW_HUNK_H + reading::NAV_H;
    let fit = ((preview_room - frame) / line).floor().max(2.0);
    let rows = comfortable.max(fit.min(PART_ROWS_MIN)).min(fit);
    (rows as usize).min(state.approval_rows_at_once())
}

/// The paging of a diff the card folds, `glance` lines in the short form and `rows` in a part.
fn preview_screen(
    state: &State,
    id: u64,
    preview: &ApprovalPreview,
    inner_w: f32,
    glance: usize,
    rows: usize,
) -> Option<DiffScreen> {
    let code_w = mono_width("0", 12.0).max(1.0);
    let micro_w = mono_width("0", FS_MICRO).max(1.0);
    let cells = |hunk: &PreviewHunk| {
        let budget = inline_budget(inner_w, micro_w, diff_preview::hunk_digits(hunk));
        ((budget / code_w).floor() as usize).max(8)
    };
    // A part of a file that cannot be drawn whole keeps room for what is said about it.
    let said = preview
        .files
        .iter()
        .map(|file| unseen_items(0, file, inner_w).len())
        .max()
        .unwrap_or(0);
    let rows = rows.saturating_sub(said).max(2);
    let buttons = preview.files.len() > 1;
    let path_w = path_width(inner_w, buttons);
    let path_cells = (path_w / mono_width("0", FS_SMALL).max(1.0)).floor() as usize;
    let room = DiffRoom {
        glance,
        rows,
        width: inner_w as usize,
        cells: &cells,
        path_cells,
    };
    diff_screen(state, id, preview, &room)
}

/// Width of the code cell of an inline diff row whose line numbers take `digits`.
fn inline_budget(inner_w: f32, micro_w: f32, digits: usize) -> f32 {
    let gutter = (micro_w * digits as f32 + 12.0).ceil();
    (inner_w - gutter * 2.0 - 14.0 - 6.0).max(20.0)
}

fn preview_height(
    preview: &ApprovalPreview,
    split: bool,
    screen: Option<&DiffScreen>,
    inner_w: f32,
) -> f32 {
    preview_items_h(&shown_items(preview, split, screen, inner_w))
        + screen.map_or(0.0, |screen| screen.nav.height())
}

/// Width left for a file's path in its row, after its status, counts and file buttons.
fn path_width(inner_w: f32, has_file_buttons: bool) -> f32 {
    let compact_file = inner_w < 360.0;
    let (deny_w, allow_w) = file_button_widths();
    let buttons_sum = if has_file_buttons {
        deny_w + allow_w
    } else {
        0.0
    };
    let child_count: f32 =
        1.0 + if compact_file { 0.0 } else { 2.0 } + if has_file_buttons { 2.0 } else { 0.0 };
    let gaps_w = (child_count - 1.0).max(0.0) * 6.0;
    let fixed_w = if compact_file {
        0.0
    } else {
        48.0 + diff_preview::PREVIEW_COUNTS_W
    } + buttons_sum;
    (inner_w - 10.0 - gaps_w - fixed_w).max(0.0)
}

/// One width per button column, so the file and hunk rows line up on both edges.
fn file_button_widths() -> (f32, f32) {
    let column = |file_key: &str, hunk_key: &str| {
        crate::view::widgets::column_width(&[&tr(file_key), &tr(hunk_key)], mini_label_width)
    };
    (
        column("chat.approval.deny_file", "chat.approval.skip"),
        column("chat.approval.allow_file", "shell_ux.approval.allow_hunk"),
    )
}

/// With one file the footer already answers for it; a second pair would only repeat those
/// buttons.
fn has_file_buttons(preview: &ApprovalPreview, file: &PreviewFile) -> bool {
    !preview.truncated && file.unseen.is_none() && !file.hunks.is_empty() && preview.files.len() > 1
}

/// Whether the card draws less than all of the diff: a row or a path shortened at this width,
/// or lines a short window leaves out.
fn preview_is_cut(preview: &ApprovalPreview, split: bool, inner_w: f32, glance: usize) -> bool {
    let code_w = mono_width("0", 12.0).max(1.0);
    let micro_w = mono_width("0", FS_MICRO).max(1.0);
    // A short window draws fewer lines than the usual bound.
    let lines: usize = preview
        .files
        .iter()
        .flat_map(|file| &file.hunks)
        .map(|hunk| hunk.lines.len())
        .sum();
    lines > glance
        || preview_items(preview, split, glance, inner_w)
            .iter()
            .any(|item| match item {
                PreviewItem::File { file, .. } => {
                    mono_width(&file.path, FS_SMALL)
                        > path_width(inner_w, has_file_buttons(preview, file))
                }
                PreviewItem::Inline { line, digits, .. } => {
                    line_is_cut(&line.text, inline_budget(inner_w, micro_w, *digits), code_w)
                }
                PreviewItem::Split {
                    left,
                    right,
                    digits,
                    ..
                } => {
                    let gutter = (micro_w * *digits as f32 + 12.0).ceil();
                    let half_w = ((inner_w - 1.0) / 2.0).floor();
                    let budget = (half_w - gutter - 10.0).max(20.0);
                    [left, right]
                        .into_iter()
                        .flatten()
                        .any(|line| line_is_cut(&line.text, budget, code_w))
                }
                PreviewItem::Hunk { .. }
                | PreviewItem::Path(_)
                | PreviewItem::Fact(_)
                | PreviewItem::Open { .. }
                | PreviewItem::Note(_) => false,
            })
}

/// Whether `text` overruns a code cell of `budget` px: hidden characters shown, tabs four wide,
/// wide characters two.
fn line_is_cut(text: &str, budget: f32, char_w: f32) -> bool {
    let columns: usize = lumen_core::visible::reveal(text.trim_end_matches(['\n', '\r']))
        .chars()
        .map(|c| match c {
            '\t' => 4,
            c if c.is_ascii() => 1,
            _ => 2,
        })
        .sum();
    columns > ((budget / char_w).floor().max(1.0)) as usize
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
        screen,
        view_h,
        badge,
    } = parts;
    let split = state.approval_layout_split(id);
    let reading = screen.is_some_and(|screen| screen.part.is_some());
    // Card border 1 + the 9px padding of the preview card, on each side: tinted rows sit at an
    // even 10px inset.
    let inner_w = inner_width(chat_w);
    let items = shown_items(preview, split, screen, inner_w);
    let items_h = preview_items_h(&items);
    // The part controls stay put under the rows; the rows scroll when they do not fit.
    let nav_h = screen.map_or(0.0, |screen| screen.nav.height());
    let rows_view = (view_h - nav_h).max(0.0).min(items_h);
    let scrolled = state.report_approval_body(id, items_h, rows_view);
    let layout_key = format!("approval.layout.{id}");
    let layout_label = if split {
        tr("chat.approval.inline")
    } else {
        tr("chat.approval.split")
    };
    let layout_button = diff_preview::mini_button(
        state,
        layout_key.clone(),
        &layout_label,
        false,
        false,
        mini_label_width(&layout_label),
        is_hovered(state, &layout_key),
    )
    .on_press(move |s: &mut State| s.toggle_approval_layout(id));
    let badge_w = badge.as_ref().map_or(0.0, |el| match el.style.width {
        Size::Fixed(width) => width + 6.0,
        _ => 0.0,
    });
    let header_title = fit_text(
        title_text,
        FS_BODY,
        (inner_w - 66.0 - stop_run_width() - badge_w).max(80.0),
        true,
    );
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
        // A diff being read part by part is laid out inline; with no hunk there is no layout.
        .child(
            if reading || preview.files.iter().all(|file| file.hunks.is_empty()) {
                row()
            } else {
                layout_button
            },
        )
        .child(badge.unwrap_or_else(|| row().size(Size::Fixed(0.0), Size::Fixed(1.0))))
        .child(cancel);
    let mut body = col()
        .size(Size::Fixed(inner_w), Size::Fixed(items_h))
        .gap(0.0);
    let mut editable = !preview.truncated;
    let (deny_w, allow_w) = file_button_widths();
    for entry in items {
        match entry {
            PreviewItem::File { index, file } => {
                // What is not all shown is allowed or denied whole.
                editable = !preview.truncated && file.unseen.is_none();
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
                // Lines of content that is not drawn are not counted.
                let counts = if file.unseen.is_some() {
                    String::new()
                } else {
                    format!("+{} −{}", file.added, file.removed)
                };
                // A long path keeps its tail (the file name); the full path stays in the
                // tooltip and in the text read through before allowing.
                let compact_file = inner_w < 360.0;
                let has_file_buttons = has_file_buttons(preview, file);
                let path_w = path_width(inner_w, has_file_buttons);
                let mut file_row = row()
                    .key(format!("approval.path.{id}.{index}"))
                    .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_FILE_H))
                    .fill(mix_alpha(t().foreground, 9.0, 255))
                    .padding(edges(6.0, 0.0, 4.0, 0.0))
                    .gap(6.0)
                    .align(Align::Center)
                    .child(
                        El::text(
                            crate::view::text::fit_mono_left(
                                &approval_file_name(file),
                                FS_SMALL,
                                path_w,
                            ),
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
                        state,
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
                        state,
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
                        state,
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
                        state,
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
            PreviewItem::Path(path) => {
                body = body.child(
                    El::mono(path.to_owned(), FS_SMALL, fg_text())
                        .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_NOTE_H))
                        .padding(edges(6.0, 0.0, 0.0, 0.0)),
                );
            }
            PreviewItem::Fact(text) => {
                body = body.child(
                    El::mono(text, FS_SMALL, fg_text())
                        .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_NOTE_H))
                        .padding(edges(6.0, 0.0, 0.0, 0.0)),
                );
            }
            PreviewItem::Open { index, path } => {
                let label = tr("surfaces.approval.unseen_open");
                let path = path.to_owned();
                body = body.child(
                    row()
                        .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_OPEN_H))
                        .padding(edges(6.0, 0.0, 0.0, 0.0))
                        .align(Align::Center)
                        .child(
                            crate::view::widgets::controls::Button::new(
                                ButtonSpec::new(&format!("approval.open.{id}.{index}"), &label)
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Sm24)
                                    .width((text_width_px(&label, FS_SMALL, true) + 24.0).ceil()),
                            )
                            .on_press(move |s: &mut State| s.open_unseen_file(id, &path))
                            .build(state),
                        ),
                );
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
    let mut viewport = col()
        .key(format!("approval.preview.{id}"))
        .size(Size::Fixed(inner_w), Size::Fixed(rows_view))
        .clip()
        .child(body.absolute(0.0, -scrolled));
    if items_h > rows_view {
        let thumb_h = thumb_len(rows_view, rows_view, items_h);
        let thumb_y = (rows_view - thumb_h) * (scrolled / (items_h - rows_view));
        viewport = viewport.child(scroll_thumb(
            ScrollThumb::Sleek,
            inner_w - 6.0,
            0.0,
            rows_view,
            thumb_h,
            thumb_y,
        ));
    }
    let preview_h = rows_view + nav_h;
    let mut body = col()
        .size(Size::Fixed(inner_w), Size::Fixed(preview_h))
        .gap(0.0)
        .child(viewport);
    if let Some(screen) = screen {
        for el in screen
            .nav
            .elements(state, FS_SMALL, t().chat_code_foreground, 6.0)
        {
            body = body.child(el);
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
    state: &State,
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
    let request_h = metrics
        .request
        .as_ref()
        .map_or(detail_lines as f32 * 20.0, Excerpt::height);
    let mut top = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(
                12.0 + 24.0
                    + 8.0
                    + ctx_h
                    + request_h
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
    if let Some(request) = &metrics.request {
        for el in request.elements(state, FS_SMALL, muted(), 0.0) {
            top = top.child(el);
        }
    } else {
        for line in metrics.detail.iter().skip(ctx_n) {
            top = top.child(fixed_label(line, FS_BODY, muted(), 20.0));
        }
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
#[allow(clippy::too_many_arguments)]
fn approval_card_compact(
    card: El,
    state: &State,
    metrics: &ApprovalMetrics,
    title_text: &str,
    extra: &str,
    ctx: ContextBlock,
    footer: El,
    (badge, cancel): (Option<El>, El),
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
        .child(badge.unwrap_or_else(|| row().size(Size::Fixed(0.0), Size::Fixed(1.0))))
        .child(cancel);
    let ctx_h = ctx.height();
    let request_h = metrics.request.as_ref().map_or(0.0, Excerpt::height);
    let mut top = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(
                6.0 + 24.0 + ctx_h + 6.0 + request_h + if extra.is_empty() { 0.0 } else { 26.0 },
            ),
        )
        .padding(edges(10.0, 6.0, 10.0, 0.0))
        .gap(0.0)
        .child(header);
    for el in ctx.rows(20.0) {
        top = top.child(el);
    }
    let mut request = col()
        .size(Size::Grow(1.0), Size::Fixed(6.0 + request_h))
        .padding(edges(20.0, 6.0, 0.0, 0.0))
        .gap(0.0)
        .clip();
    if let Some(excerpt) = &metrics.request {
        for el in excerpt.elements(state, FS_SMALL, t().chat_code_foreground, 0.0) {
            request = request.child(el);
        }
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
