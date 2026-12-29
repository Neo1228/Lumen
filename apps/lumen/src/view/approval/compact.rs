//! The full and compact forms of the card.

use super::*;
use crate::theme_tokens::{
    SPACE_2XL, SPACE_2XS, SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL,
};

/// Whether the full card names the tool: not for plans and questions, whose title says it and
/// whose tool id is an internal name.
pub(super) fn names_tool(tool: &str) -> bool {
    !matches!(
        ApprovalKind::of(tool, ""),
        ApprovalKind::Plan | ApprovalKind::Question
    )
}

/// Full approval (sign-ins, terminal prompts): 20px title, context rows, prose detail, tool line
/// and the reply footer (`gap-2 px-4 py-3`, footer `-mx-4 -mb-3 mt-1`).
#[allow(clippy::too_many_arguments)]
pub(super) fn approval_card_full(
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
        .gap(SPACE_MD)
        .child(
            row()
                .size(Size::Fixed(16.0), Size::Fixed(20.0))
                .padding(edges(0.0, SPACE_2XS, 0.0, 0.0))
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
        .padding(edges(SPACE_2XL, SPACE_XL, SPACE_2XL, 0.0))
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
pub(super) fn approval_card_compact(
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
        .gap(SPACE_SM)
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
        .padding(edges(SPACE_LG, SPACE_SM, SPACE_LG, 0.0))
        .gap(0.0)
        .child(header);
    for el in ctx.rows(20.0) {
        top = top.child(el);
    }
    let mut request = col()
        .size(Size::Grow(1.0), Size::Fixed(6.0 + request_h))
        .padding(edges(SPACE_3XL, SPACE_SM, 0.0, 0.0))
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
                .padding(edges(SPACE_3XL, SPACE_SM, 0.0, 0.0))
                .child(fixed_label(extra, FS_BODY, dim(), 20.0)),
        );
    }
    card.padding(edges(1.0, 1.0, 1.0, 1.0))
        .gap(0.0)
        .child(top)
        .child(blank(8.0))
        .child(footer)
}
