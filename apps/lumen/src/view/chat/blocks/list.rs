//! Bulleted, numbered and task lists.

use super::{Lines, MarkdownCtx};
use crate::icons::{self, AppIcon};
use crate::markdown::ListItem;
use crate::view::chat::inline::{rich_line, wrap_inline_to_width};
use crate::view::chat::metrics::{LIST_ITEM_GAP_PX, LIST_MARKER_GAP_PX, LIST_MARKER_W_PX};
use crate::view::chat::window::{Column, Items, MemoKey, MemoKind, Span, memo};
use crate::view::prelude::*;
use crate::view::text::text_width;
use crate::view::theme::{ICON_XS, RADIUS_XXS, SPACE_2XS_PLUS, edges, muted};
use crate::view::widgets::blank;
use std::rc::Rc;

/// A GFM task item `[ ] text` / `[x] text`: whether it is done, and the text.
fn task_item(item: &str) -> Option<(bool, &str)> {
    let (done, rest) = if let Some(rest) = item.strip_prefix("[ ]") {
        (false, rest)
    } else {
        let rest = item
            .strip_prefix("[x]") // i18n-ignore
            .or_else(|| item.strip_prefix("[X]"))?; // i18n-ignore
        (true, rest)
    };
    let text = rest.strip_prefix(' ')?.trim_start();
    (!text.is_empty()).then_some((done, text))
}

/// The read-only checkbox standing in for a task item's list marker.
fn task_marker(done: bool, inset: f32, line_h: f32) -> El {
    const BOX: f32 = 13.0;
    let mut square = row()
        .size(Size::Fixed(BOX), Size::Fixed(BOX))
        .radius(RADIUS_XXS)
        .border(if done { t().primary } else { muted() }, 1.0)
        .center();
    if done {
        square = square.fill(t().primary).child(El::icon(
            icons::svg(AppIcon::Check),
            ICON_XS,
            t().primary_foreground,
        ));
    }
    row()
        .size(Size::Fixed(inset), Size::Fixed(line_h))
        .padding(edges(
            (inset - BOX - 6.0).max(0.0),
            ((line_h - BOX) / 2.0).round(),
            0.0,
            0.0,
        ))
        .child(square)
}

/// The wrapped lines of a whole list and, per line, its item and whether it opens it.
struct ListLines {
    lines: Lines,
    owners: Vec<(usize, bool)>,
    /// Lines of each item.
    counts: Vec<usize>,
}

/// Depth and number of each item: what a memo keys a list by, besides its texts.
pub(super) fn list_shape(items: &[ListItem]) -> Vec<u64> {
    let mut shape = vec![4];
    shape.extend(items.iter().map(|item| {
        let number = item.number.map_or(0, |n| n as u64 + 1);
        number << 8 | u64::from(item.depth)
    }));
    shape
}

/// Left indent of an item: one marker cell per level, up to the depth that still leaves room.
fn list_indent(item: &ListItem, inset: f32) -> f32 {
    f32::from(item.depth.min(MAX_LIST_INDENT)) * inset
}

const MAX_LIST_INDENT: u8 = 6;

fn list_lines(ctx: &MarkdownCtx<'_>, bullets: &[ListItem], inset: f32) -> Rc<ListLines> {
    let soft = ctx.lane_w - inset;
    let hard = (ctx.chat_w - 4.0 - inset).max(ctx.lane_w - inset);
    let key = MemoKey::new(
        MemoKind::List,
        bullets.iter().map(|item| item.text.as_str()),
        &[
            u64::from(ctx.body_size.to_bits()),
            u64::from(soft.to_bits()),
            u64::from(hard.to_bits()),
            u64::from(inset.to_bits()),
        ]
        .into_iter()
        .chain(list_shape(bullets))
        .collect::<Vec<_>>(),
    );
    let cost = bullets.iter().map(|item| item.text.len() * 3 + 64).sum();
    memo(key, cost, || {
        let (mut lines, mut owners, mut counts) = (Vec::new(), Vec::new(), Vec::new());
        for (item_index, item) in bullets.iter().enumerate() {
            let text = task_item(&item.text).map_or(item.text.as_str(), |(_, text)| text);
            let indent = list_indent(item, inset);
            let wrapped = wrap_inline_to_width(
                text,
                ctx.body_size,
                (soft - indent).max(40.0),
                (hard - indent).max(40.0),
            );
            counts.push(wrapped.len());
            for (i, line) in wrapped.into_iter().enumerate() {
                owners.push((item_index, i == 0));
                lines.push(line);
            }
        }
        ListLines {
            lines: Lines::new(lines),
            owners,
            counts,
        }
    })
}

/// Bulleted and numbered lists: a marker cell, `gap-2`, then the wrapped item text; a nested
/// list starts under the text of its parent.
pub(super) fn list_items(ctx: &MarkdownCtx<'_>, bullets: &[ListItem], span: Span) -> Items {
    let markers: Vec<String> = bullets
        .iter()
        .map(|item| {
            item.number
                .map_or_else(|| "•".to_owned(), |number| format!("{number}."))
        })
        .collect();
    let marker_w = bullets
        .iter()
        .zip(&markers)
        .filter(|(item, _)| item.number.is_some())
        .map(|(_, marker)| text_width(marker, ctx.body_size, false).ceil())
        .fold(LIST_MARKER_W_PX, f32::max);
    let inset = marker_w + LIST_MARKER_GAP_PX;
    let (body_size, body_color, line_h) = (ctx.body_size, ctx.body_color, ctx.line_h);
    let list = list_lines(ctx, bullets, inset);
    let plain = || {
        bullets
            .iter()
            .map(|item| crate::markdown::inline_plain(&item.text))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut items = Column::new(span);
    let mut n = 0usize;
    for (item_index, &count) in list.counts.iter().enumerate() {
        for _ in 0..count {
            let (Some(line), Some(&(_, first))) = (list.lines.lines.get(n), list.owners.get(n))
            else {
                break;
            };
            let at = items.len();
            let indent = bullets
                .get(item_index)
                .map_or(0.0, |item| list_indent(item, inset));
            items.push(line_h, |_| {
                list.lines.record(
                    n,
                    plain,
                    (at, 0.0, line_h, indent + inset),
                    body_size,
                    false,
                );
                let task = bullets
                    .get(item_index)
                    .and_then(|item| task_item(&item.text));
                let bullet = if first {
                    markers.get(item_index).map_or(" ", String::as_str)
                } else {
                    " "
                };
                // `list-disc` / `list-decimal` outside the `ms-5` item box: the disc is 4px,
                // centred 13px left of the text; a number ends 3px before it.
                let marker = if let Some((done, _)) = task.filter(|_| first) {
                    task_marker(done, inset, line_h)
                } else if bullet == "•" && task.is_none() {
                    row()
                        .size(Size::Fixed(inset), Size::Fixed(line_h))
                        .padding(edges(
                            inset - 13.0 - 2.0,
                            line_h / 2.0 - 2.0 + 0.5,
                            0.0,
                            0.0,
                        ))
                        .child(
                            row()
                                .size(Size::Fixed(4.0), Size::Fixed(4.0))
                                .radius(RADIUS_XXS)
                                .fill(body_color),
                        )
                } else {
                    let w = text_width(bullet, body_size, false).ceil() + 1.0;
                    row()
                        .size(Size::Fixed(inset), Size::Fixed(line_h))
                        .justify(Justify::End)
                        .padding(edges(0.0, 0.0, SPACE_2XS_PLUS, 0.0))
                        .child(
                            El::text(bullet, body_size, body_color)
                                .size(Size::Fixed(w), Size::Fixed(line_h)),
                        )
                };
                row()
                    .size(Size::Grow(1.0), Size::Fixed(line_h))
                    .gap(0.0)
                    .align(Align::Start)
                    .child(row().size(Size::Fixed(indent), Size::Fixed(line_h)))
                    .child(marker)
                    .child(rich_line(
                        line,
                        body_size,
                        body_color,
                        ctx.chat_w - indent - inset,
                    ))
            });
            n += 1;
        }
        if item_index + 1 < bullets.len() {
            // `space-y-0.75` between items (NativeChatMarkdown.tsx:190).
            items.push(LIST_ITEM_GAP_PX, |_| blank(LIST_ITEM_GAP_PX));
        }
    }
    let margin = ctx.block_margin();
    items.push(margin, |_| blank(margin));
    items.finish()
}
