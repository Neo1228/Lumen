//! The full and compact forms of the card.

use super::*;
use crate::theme_tokens::HAIRLINE;
use crate::theme_tokens::{SPACE_2XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL};
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, FS_BODY, FS_SMALL, ICON_LG, ICON_MD, LINE_H_BODY, RADIUS_SM,
    code_bg, code_border, dim, edges, fg_body, fg_text, muted, over,
};

/// Space between the code surface's edge and the request on it.
pub(super) const REQUEST_PAD_X: f32 = SPACE_MD;
pub(super) const REQUEST_PAD_Y: f32 = SPACE_SM;

/// Whether the full card names the tool: not for plans and questions, whose title says it and
/// whose tool id is an internal name.
pub(super) fn names_tool(tool: &str) -> bool {
    !matches!(
        ApprovalKind::of(tool, ""),
        ApprovalKind::Plan | ApprovalKind::Question
    )
}

/// Full approval (sign-ins, terminal prompts): 20px title, context rows, prose detail, tool line
/// and the reply footer. 16px sides, 12px above and below, 8px between parts; the footer runs edge
/// to edge.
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
    // Glyph, title and the 24 px button share one centre line.
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(shield_icon(muted(), ICON_LG))
        .child(fixed_label_semibold(
            title_text,
            FS_BODY,
            fg_text(),
            LINE_H_BODY,
        ))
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
        .padding(edges(SPACE_XL, SPACE_LG, SPACE_XL, 0.0))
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
            top = top.child(fixed_label(line, FS_BODY, muted(), LINE_H_BODY));
        }
    }
    if names_tool(tool) {
        let tool_label = tr("chat.approval.tool_prefix");
        let tool_name = lumen_core::visible::reveal(&humanize_tool(tool)).into_owned();
        top = top.child(blank(8.0)).child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER))
                .align(Align::Start)
                .child(fixed_label_medium(
                    &tool_label,
                    FS_BODY,
                    fg_text(),
                    LINE_H_BODY,
                ))
                .child(fixed_label(&tool_name, FS_BODY, muted(), LINE_H_BODY)),
        );
    }
    if !extra.is_empty() {
        top = top
            .child(blank(8.0))
            .child(fixed_label(extra, FS_BODY, muted(), LINE_H_BODY));
    }
    card.padding(edges(HAIRLINE, HAIRLINE, HAIRLINE, HAIRLINE))
        .gap(0.0)
        .child(top)
        .child(blank(12.0))
        .child(footer)
}

/// Compact approval (a tool call's prompt): one-line title, the request in mono on a code surface,
/// what is known about it and the reply footer. 12px sides, 6px above and between parts; the footer runs edge to edge.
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
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
        .align(Align::Center)
        .gap(SPACE_SM)
        .child(shield_icon(dim(), ICON_MD))
        .child(sized_label(
            title_text.to_owned(),
            FS_BODY,
            fg_body(),
            LINE_H_BODY,
            FontWeight::Medium,
        ))
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(badge.unwrap_or_else(|| row().size(Size::Fixed(0.0), Size::Fixed(1.0))))
        .child(cancel);
    let ctx_h = ctx.height();
    let request_h = metrics.request.as_ref().map_or(0.0, Excerpt::height) + 2.0 * REQUEST_PAD_Y;
    let mut top = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(
                SPACE_MD
                    + CONTROL_COMPACT
                    + ctx_h
                    + SPACE_MD
                    + request_h
                    + if extra.is_empty() {
                        0.0
                    } else {
                        SPACE_MD + LINE_H_BODY
                    },
            ),
        )
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, 0.0))
        .gap(0.0)
        .child(header);
    let mut request = col()
        .size(Size::Grow(1.0), Size::Fixed(request_h))
        .fill(code_bg())
        .border(over(code_border(), code_bg()), HAIRLINE)
        .radius(RADIUS_SM)
        .padding(Edges::xy(REQUEST_PAD_X, REQUEST_PAD_Y))
        .gap(0.0)
        .clip();
    if let Some(excerpt) = &metrics.request {
        for el in excerpt.elements(state, FS_BODY, fg_text(), 0.0) {
            request = request.child(el);
        }
    }
    top = top.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(SPACE_MD + request_h))
            .padding(edges(SPACE_2XL, SPACE_MD, 0.0, 0.0))
            .child(request),
    );
    for el in ctx.rows(20.0) {
        top = top.child(el);
    }
    if !extra.is_empty() {
        top = top.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(SPACE_MD + LINE_H_BODY))
                .padding(edges(SPACE_2XL, SPACE_MD, 0.0, 0.0))
                .child(fixed_label(extra, FS_BODY, dim(), LINE_H_BODY)),
        );
    }
    card.padding(edges(HAIRLINE, HAIRLINE, HAIRLINE, HAIRLINE))
        .gap(0.0)
        .child(top)
        .child(blank(8.0))
        .child(footer)
}
