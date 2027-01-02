//! What kind of request a card shows, with its badge and context line.

use super::*;
use crate::view::theme::{CONTROL_COMPACT, FS_CAPTION, muted};

/// What the pending approval asks about. A tool call is a small row in the transcript. A plan, a
/// sign-in or a terminal prompt gets the full card, because each has a title and answers of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum ApprovalKind {
    Tool,
    Plan,
    SignIn,
    Terminal,
    Question,
}

impl ApprovalKind {
    pub(in super::super) fn of(tool: &str, detail: &str) -> Self {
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

    pub(in super::super) fn is_full(self) -> bool {
        self != Self::Tool
    }

    /// Card title; `tool` is the humanised tool name.
    pub(in super::super) fn title(self, tool: &str) -> String {
        match self {
            Self::Tool => tr_args("chat.approval.allow_tool", &[("tool", Arg::Str(tool))]),
            Self::Plan => tr("chat.approval.review_plan"),
            Self::SignIn => tr("chat.approval.sign_in_requested"),
            Self::Terminal => tr_args("chat.approval.terminal_choice", &[("tool", Arg::Str(tool))]),
            Self::Question => tr_args("chat.approval.needs_answer", &[("tool", Arg::Str(tool))]),
        }
    }

    /// Labels of the allow and the decline answer.
    pub(in super::super) fn answers(self) -> (String, String) {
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
pub(super) fn kind_of(state: &State, id: u64, tool: &str, detail: &str) -> ApprovalKind {
    match agent_card_kind(state, id) {
        Some(AgentCardKind::Question | AgentCardKind::UserInput) => ApprovalKind::Question,
        Some(AgentCardKind::Plan(_)) => ApprovalKind::Plan,
        None => ApprovalKind::of(tool, detail),
    }
}

/// The narrowest card that names whether a call can be undone beside its title.
pub(super) const BADGE_MIN_CARD_W: f32 = 560.0;

/// The same in a short window, where the header is the only place for it.
pub(super) const BADGE_SHORT_CARD_W: f32 = 420.0;

pub(super) fn short_window(state: &State) -> bool {
    state.panels().viewport.1 < SHORT_WINDOW_H
}

pub(super) fn badge_in_header(state: &State, chat_w: f32) -> bool {
    chat_w >= BADGE_MIN_CARD_W || (short_window(state) && chat_w >= BADGE_SHORT_CARD_W)
}

pub(super) fn summary_of(state: &State, id: u64, kind: ApprovalKind) -> Option<ApprovalSummary> {
    (kind == ApprovalKind::Tool)
        .then(|| state.approval_summary(id))
        .flatten()
}

pub(super) fn undo_words(undo: Undo) -> String {
    tr(match undo {
        Undo::All => "ui_polish.undo_badge.yes",
        Undo::Files => "ui_polish.undo_badge.files",
        Undo::No => "ui_polish.undo_badge.no",
    })
}

/// The chip's room for its words: the text and the chip's own side padding. Fitting a label
/// keeps 3% of its room back, so long words ask for that much more.
pub(super) fn badge_width(words: &str) -> f32 {
    (text_width_px(words, FS_CAPTION, true) / 0.97).ceil() + 18.0
}

/// The chip that says whether what is asked can be taken back.
pub(super) fn undo_badge(undo: Undo) -> El {
    let words = undo_words(undo);
    let ink = if undo == Undo::No {
        t().warning
    } else {
        muted()
    };
    let chip = Chip::new(&words)
        .tone(ChipTone::Custom(Color::TRANSPARENT, ink, t().border))
        .width(badge_width(&words))
        .view();
    // Centred on the 24px header line.
    row()
        .size(
            Size::Fixed(badge_width(&words)),
            Size::Fixed(CONTROL_COMPACT),
        )
        .align(Align::Center)
        .child(chip)
}

/// The context rows of a card, led by why it asks.
pub(super) fn card_context(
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

pub(in super::super) fn shield_icon(color: Color, size: f32) -> El {
    El::icon(icons::svg(AppIcon::ShieldQuestion), size, color)
}
