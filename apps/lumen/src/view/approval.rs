//! The tool-approval card above the composer: kind of request, compact and full layouts, answer buttons.

use crate::icons::{self, AppIcon};
use crate::view::prelude::*;
use crate::view::text::{
    fit_text, humanize_tool, mono_width, text_width, wrap_code_line, wrap_to_width,
};
use crate::view::theme::{
    FS_BODY, FS_SMALL, RADIUS_LG, accent, accent_ink, dim, edges, fg_body, fg_text, muted,
};
use crate::view::widgets::{
    blank, fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered, sized_label,
};
use lumen_framework::FontWeight;
use lumen_provider::ApprovalDecision;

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
            Self::Tool => format!("Allow {tool}?"),
            Self::Plan => "Review proposed plan".to_owned(),
            Self::SignIn => "Sign-in requested".to_owned(),
            Self::Terminal => format!("{tool} is waiting for a choice in the terminal"),
            Self::Question => format!("{tool} needs an answer"),
        }
    }

    /// Labels of the allow and the decline answer.
    pub(super) fn answers(self) -> (&'static str, &'static str) {
        match self {
            Self::Plan => ("Approve plan", "Keep planning"),
            Self::SignIn => ("Open sign-in page", "Decline"),
            Self::Tool | Self::Terminal | Self::Question => ("Allow", "Deny"),
        }
    }
}

fn first_kind(state: &State) -> Option<ApprovalKind> {
    state
        .pending_approvals()
        .first()
        .map(|item| ApprovalKind::of(&item.tool, &item.detail))
}

pub(super) fn approval_is_full(state: &State) -> bool {
    first_kind(state).is_some_and(ApprovalKind::is_full)
}

pub(super) fn approval_card_height(state: &State, chat_w: f32) -> f32 {
    approval_metrics(state, chat_w).outer_h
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
    for line in detail.lines() {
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
    let pending = state.pending_approvals();
    let Some(item) = pending.first() else {
        return ApprovalMetrics {
            card_h: 0.0,
            outer_h: 0.0,
            detail: Vec::new(),
        };
    };
    let full = approval_is_full(state);
    let extra = pending.len() > 1;
    // Lumen borders paint without taking layout space, so the 1px border joins the insets.
    let card_h = if full {
        let width = (chat_w - 2.0 - 32.0).max(80.0);
        let lines = wrap_to_width(&item.detail, FS_BODY, width, false)
            .len()
            .clamp(1, 3);
        // border + py-3 + header 20 + gap + request + gap + "Tool" line 20 + gap + buttons 32.
        2.0 + 24.0
            + 20.0
            + 8.0
            + lines as f32 * 20.0
            + 8.0
            + 20.0
            + 8.0
            + 32.0
            + if extra { 28.0 } else { 0.0 }
    } else {
        let width = (chat_w - 2.0 - 20.0 - 20.0).max(80.0);
        let lines = approval_detail_lines(&item.detail, 12.0, width, 3).len();
        // border + pt-1.5 + header 24 + gap + request + gap + actions 24 + pb-2.
        2.0 + 6.0
            + 24.0
            + 6.0
            + lines as f32 * 16.0
            + 6.0
            + 24.0
            + 8.0
            + if extra { 26.0 } else { 0.0 }
    };
    ApprovalMetrics {
        card_h,
        outer_h: 8.0 + card_h + 4.0,
        detail: if full {
            wrap_to_width(
                &item.detail,
                FS_BODY,
                (chat_w - 2.0 - 32.0).max(80.0),
                false,
            )
            .into_iter()
            .take(3)
            .collect()
        } else {
            approval_detail_lines(
                &item.detail,
                12.0,
                (chat_w - 2.0 - 20.0 - 20.0).max(80.0),
                3,
            )
        },
    }
}

/// `NativeChatApprovalOption`: quiet buttons are `h-6 px-2.5 text-xs font-medium`; full ones
/// `px-4 py-1.5 text-sm font-semibold`. The default answer fills with the primary colour; a quiet
/// alternative takes a `chat-foreground/5` wash, a full one a bordered `bg-background` face.
pub(super) fn approval_option(
    state: &State,
    key: String,
    label: &str,
    primary: bool,
    quiet: bool,
) -> El {
    let hovered = is_hovered(state, &key);
    let (size, h, pad) = if quiet {
        (12.0, 24.0, 10.0)
    } else {
        (13.0, 32.0, 16.0)
    };
    let label_w = text_width(label, size, !quiet) + 1.0;
    let fill = if primary {
        if hovered {
            crate::theme_tokens::mix(accent(), t().card, 90.0)
        } else {
            accent()
        }
    } else if quiet {
        let base = t().chat_foreground;
        Color::rgba(base.r, base.g, base.b, if hovered { 26 } else { 13 })
    } else if hovered {
        t().accent
    } else {
        t().background
    };
    let ink = if primary {
        accent_ink()
    } else if quiet {
        fg_body()
    } else if hovered {
        t().accent_foreground
    } else {
        fg_text()
    };
    let mut button = row()
        .button(key, label)
        .size(Size::Fixed(label_w + pad * 2.0), Size::Fixed(h))
        .fill(fill)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center();
    if !primary && !quiet {
        button = button.border(t().border, 1.0);
    }
    let label_el = El::text(label, size, ink).size(
        Size::Fixed(label_w),
        Size::Fixed(if quiet { 16.0 } else { 20.0 }),
    );
    button.child(if quiet {
        label_el.medium()
    } else {
        label_el.semibold()
    })
}

pub(super) fn approval_row(state: &State, chat_w: f32, height: f32) -> El {
    let pending = state.pending_approvals();
    let Some(item) = pending.first() else {
        return row().size(Size::Grow(1.0), Size::Fixed(height));
    };
    let id = item.id;
    let full = approval_is_full(state);
    let metrics = approval_metrics(state, chat_w);
    let extra = if pending.len() > 1 {
        format!("{} more waiting", pending.len() - 1)
    } else {
        String::new()
    };
    let kind = ApprovalKind::of(&item.tool, &item.detail);
    let tool_name = fit_text(
        &humanize_tool(&item.tool),
        FS_BODY,
        (chat_w * 0.5).max(80.0),
        false,
    );
    let title_text = fit_text(
        &kind.title(&tool_name),
        FS_BODY,
        (chat_w - 80.0).max(80.0),
        true,
    );
    let (allow_label, deny_label) = kind.answers();
    let approve = approval_option(
        state,
        format!("approval.approve.{id}"),
        allow_label,
        true,
        !full,
    )
    .on_press(move |s: &mut State| {
        s.decide_approval(id, ApprovalDecision::Approve);
    });
    let deny = approval_option(
        state,
        format!("approval.deny.{id}"),
        deny_label,
        false,
        !full,
    )
    .on_press(move |s: &mut State| {
        s.decide_approval(id, ApprovalDecision::Deny);
    });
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
        .gap(if full { 8.0 } else { 6.0 });
    let card = if full {
        approval_card_full(
            card,
            &metrics,
            &item.tool,
            &title_text,
            &extra,
            approve,
            deny,
        )
    } else {
        approval_card_compact(card, &metrics, &title_text, &extra, approve, deny)
    };
    // `px-3 pt-2 pb-1 sm:px-4` gutter: the card's border meets the composer's at every width.
    row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Start)
        .justify(Justify::Center)
        .padding(edges(0.0, 8.0, 0.0, 4.0))
        .child(card)
}

/// Full approval (plans, sign-ins, terminal prompts): 20px title, prose detail, tool line, and
/// 32px buttons.
fn approval_card_full(
    mut card: El,
    metrics: &ApprovalMetrics,
    tool: &str,
    title_text: &str,
    extra: &str,
    approve: El,
    deny: El,
) -> El {
    card = card.padding(Edges::xy(17.0, 13.0)).child(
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
            .child(fixed_label_semibold(title_text, FS_BODY, fg_text(), 20.0)),
    );
    let mut content = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(metrics.detail.len() as f32 * 20.0 + 8.0 + 20.0),
        )
        .gap(0.0);
    for line in &metrics.detail {
        content = content.child(fixed_label(line, FS_BODY, muted(), 20.0));
    }
    let tool_label = "Tool: ";
    let tool_name = humanize_tool(tool);
    content = content.child(blank(8.0)).child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(20.0))
            .align(Align::Start)
            .child(fixed_label_medium(tool_label, FS_BODY, fg_text(), 20.0))
            .child(fixed_label(&tool_name, FS_BODY, muted(), 20.0)),
    );
    card = card.child(content);
    if !extra.is_empty() {
        card = card.child(fixed_label(extra, FS_BODY, muted(), 20.0));
    }
    card = card.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(32.0))
            .gap(8.0)
            .child(approve)
            .child(deny),
    );
    card
}

/// Compact approval: one-line title, monospace detail and small buttons.
fn approval_card_compact(
    mut card: El,
    metrics: &ApprovalMetrics,
    title_text: &str,
    extra: &str,
    approve: El,
    deny: El,
) -> El {
    card = card.padding(edges(11.0, 7.0, 11.0, 9.0)).child(
        row()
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
            )),
    );
    let mut content = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(
                metrics.detail.len() as f32 * 16.0 + if extra.is_empty() { 0.0 } else { 26.0 },
            ),
        )
        .padding(edges(20.0, 0.0, 0.0, 0.0))
        .gap(0.0)
        .clip();
    for line in &metrics.detail {
        content = content.child(
            El::mono(line.clone(), FS_SMALL, t().chat_code_foreground).size(
                Size::Fixed(mono_width(line, FS_SMALL) + 1.0),
                Size::Fixed(16.0),
            ),
        );
    }
    if !extra.is_empty() {
        content = content
            .child(blank(6.0))
            .child(fixed_label(extra, FS_BODY, dim(), 20.0));
    }
    card = card.child(content).child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(24.0))
            .padding(edges(20.0, 0.0, 0.0, 0.0))
            .gap(6.0)
            .child(approve)
            .child(deny),
    );
    card
}
