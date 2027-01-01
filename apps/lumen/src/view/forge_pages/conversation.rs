//! The pull request description and comment timeline.

use super::*;
use crate::view::theme::{
    CONTROL_COMPACT, FS_BODY, FS_EMPHASIS, FS_SMALL, ICON_MD, ICON_SM, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_MD, ROW_DETAIL_H, SPACE_LG, SPACE_MD, SPACE_XL, divider, edges, muted,
};

/// Left conversation column: description card, comments list and the comment composer.
pub(super) fn conversation_left(
    state: &State,
    detail: &lumen_integrations::forge::PrDetail,
    width: f32,
    key_prefix: &str,
) -> (El, f32) {
    let mut column = col()
        .key(format!("{key_prefix}pr.conversation_left"))
        .size(Size::Fixed(width), Size::Auto)
        .gap(SPACE_XL);
    let mut total_h = 0.0_f32;
    let mut parts = 0.0_f32;

    // Description card: card surface, 44px header row (28px edit control), 16px body padding.
    let author = if detail.author.is_empty() {
        tr("forge.pr.unknown_author")
    } else {
        detail.author.clone()
    };
    let body_lines = if detail.body.trim().is_empty() {
        vec![tr("forge.tasks.no_description")]
    } else {
        wrap_to_width(
            detail.body.trim(),
            FS_EMPHASIS,
            (width - 34.0).max(80.0),
            false,
        )
    };
    let desc_body_h = body_lines.len().max(1) as f32 * LINE_H_BODY + 32.0;
    let body_reactions = super::super::forge_pr_edit::reaction_bar(
        state,
        crate::state::ReactSpot::Body,
        &state.forge_pr().body_reactions,
        state.forge_pr_react_supported(),
        (width - 34.0).max(60.0),
        key_prefix,
    );
    let react_h = body_reactions.as_ref().map_or(0.0, |(_, h)| h + 12.0);
    let desc_h = 2.0 + 44.0 + 1.0 + desc_body_h + react_h;
    let desc_edit =
        super::super::forge_pr_edit::edit_pencil(state, PrEditScope::Description, key_prefix, 28.0);
    let mut desc = col()
        .key(format!("{key_prefix}pr.description_card"))
        .size(Size::Fixed(width), Size::Fixed(desc_h))
        .fill(t().surface_raised)
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .clip()
        .child(
            row()
                .size(Size::Fixed(width - 2.0), Size::Fixed(ROW_DETAIL_H))
                .padding(Edges::xy(SPACE_LG, SPACE_MD))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child({
                    let w = text_width(&author, FS_SMALL, true).ceil() + 2.0;
                    El::text(author, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
                })
                .child(spacer())
                .then_if(desc_edit.is_some(), |el| match desc_edit {
                    Some(pencil) => el.child(pencil),
                    None => el,
                }),
        )
        .child(
            col()
                .size(Size::Fixed(width - 2.0), Size::Fixed(1.0))
                .fill(divider()),
        )
        .child({
            let mut body_col = col()
                .size(Size::Fixed(width - 2.0), Size::Fixed(desc_body_h))
                .padding(Edges::xy(SPACE_XL, SPACE_XL))
                .gap(0.0);
            for text in body_lines {
                body_col = body_col.child(
                    El::text(text, FS_EMPHASIS, fg_text())
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY)),
                );
            }
            body_col
        })
        .then_if(body_reactions.is_some(), |el| match body_reactions {
            Some((bar, bar_h)) => el.child(
                row()
                    .size(Size::Fixed(width - 2.0), Size::Fixed(bar_h + 12.0))
                    .padding(edges(SPACE_XL, 0.0, SPACE_XL, SPACE_LG))
                    .child(bar),
            ),
            None => el,
        });
    desc = desc.size(Size::Fixed(width), Size::Fixed(desc_h));
    let (desc, desc_h) =
        match super::super::forge_pr_edit::description_editor(state, width, key_prefix) {
            Some(editor) => editor,
            None => (desc, desc_h),
        };
    column = column.child(desc);
    total_h += desc_h;
    parts += 1.0;

    // Comments heading + list / empty state.
    let comments_label = tr("git.forge.pr.comments");
    let comments_w = text_width(&comments_label, FS_BODY, true).ceil() + 2.0;
    let heading = row()
        .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(El::icon(
            icons::svg(AppIcon::MessageSquare),
            ICON_MD,
            muted(),
        ))
        .child(
            El::text(comments_label, FS_BODY, fg_text())
                .semibold()
                .size(Size::Fixed(comments_w), Size::Fixed(LINE_H_BODY)),
        );
    column = column.child(heading);
    total_h += 24.0;
    parts += 1.0;
    if detail.comments.is_empty() {
        column = column.child(
            row()
                .key(format!("{key_prefix}pr.comments_empty"))
                .size(Size::Fixed(width), Size::Fixed(72.0))
                .border(divider(), 1.0)
                .radius(RADIUS_MD)
                .padding(Edges::xy(SPACE_LG, 0.0))
                .align(Align::Center)
                .child(
                    El::text(tr("git.forge.pr.no_comments"), FS_BODY, muted())
                        .fit_content()
                        .height(Size::Fixed(LINE_H_BODY)),
                ),
        );
        total_h += 72.0;
        parts += 1.0;
    } else {
        let mut list = col()
            .key(format!("{key_prefix}pr.comments"))
            .role("list")
            .label(tr_args(
                "forge.pr.comments_heading",
                &[("n", Arg::Usize(detail.comments.len()))],
            ))
            .gap(SPACE_MD);
        for (index, comment) in detail.comments.iter().enumerate() {
            list = list.child(comment_block(state, comment, index, width, key_prefix));
        }
        let list_h: f32 = list
            .children
            .iter()
            .filter_map(|c| match c.style.height {
                Size::Fixed(h) => Some(h),
                _ => None,
            })
            .sum::<f32>()
            + list.children.len().saturating_sub(1) as f32 * 8.0;
        column = column.child(list.size(Size::Fixed(width), Size::Fixed(list_h)));
        total_h += list_h;
        parts += 1.0;
    }

    // Comment composer card (placeholder + send affordance).
    column = column.child(
        row()
            .key(format!("{key_prefix}pr.composer"))
            .size(Size::Fixed(width), Size::Fixed(80.0))
            .fill(t().surface_raised)
            .border(t().border_strong, 1.0)
            .radius(RADIUS_MD)
            .padding(Edges::xy(SPACE_LG, SPACE_MD))
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(56.0))
                    .child(
                        El::text(tr("git.forge.pr.add_comment"), FS_BODY, muted())
                            .fit_content()
                            .height(Size::Fixed(LINE_H_BODY)),
                    )
                    .child(spacer())
                    .child(
                        row()
                            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                            .justify(Justify::End)
                            .child(
                                crate::view::widgets::press::Pressable::new(
                                    format!("{key_prefix}pr.send"),
                                    tr("git.forge.pr.send_comment"),
                                )
                                .frame(row())
                                .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                                .fill(t().fill)
                                .radius(RADIUS_MD)
                                .center()
                                .child(El::icon(
                                    icons::svg(AppIcon::ArrowRight),
                                    ICON_SM,
                                    muted(),
                                )),
                            ),
                    ),
            ),
    );

    total_h += 80.0;
    parts += 1.0;
    let h = total_h + (parts - 1.0).max(0.0) * 16.0;
    column = column.size(Size::Fixed(width), Size::Fixed(h));
    (column, h)
}

/// `2026-12-18T09:12:00Z` as `2026-12-18 09:12`; any other text stays as it came.
pub(in crate::view) fn short_stamp(raw: &str) -> String {
    match raw.get(..16) {
        Some(head) if raw.as_bytes().get(10) == Some(&b'T') => head.replace('T', " "),
        _ => raw.to_owned(),
    }
}

pub(super) fn comment_block(
    state: &State,
    comment: &lumen_integrations::forge::CommentItem,
    index: usize,
    width: f32,
    key_prefix: &str,
) -> El {
    let author = if comment.author.is_empty() {
        tr("forge.comment_unknown")
    } else {
        comment.author.clone()
    };
    let meta = if comment.created_at.is_empty() {
        author
    } else {
        tr_args(
            "forge.comment_meta",
            &[
                ("author", Arg::Str(&author)),
                ("created_at", Arg::Str(&short_stamp(&comment.created_at))),
            ],
        )
    };
    let lines = wrap_to_width(&comment.body, FS_EMPHASIS, (width - 34.0).max(80.0), false);
    let body_h = lines.len().max(1) as f32 * LINE_H_BODY + 2.0 * SPACE_XL;
    let reactions = super::super::forge_pr_edit::reaction_bar(
        state,
        crate::state::ReactSpot::Comment(index),
        &comment.reactions,
        state.forge_pr_react_supported() && !comment.url.is_empty(),
        (width - 34.0).max(60.0),
        key_prefix,
    );
    let react_h = reactions.as_ref().map_or(0.0, |(_, h)| h + 12.0);
    let total_h = 2.0 + 44.0 + 1.0 + body_h + react_h;
    let mut card = col()
        .key(format!("{key_prefix}pr.comment.{index}"))
        .role("listitem")
        .label(meta.clone())
        .size(Size::Fixed(width), Size::Fixed(total_h))
        .fill(t().surface_raised)
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .clip()
        .child(
            row()
                .size(Size::Fixed(width - 2.0), Size::Fixed(ROW_DETAIL_H))
                .padding(Edges::xy(SPACE_XL, SPACE_MD))
                .align(Align::Center)
                .child(
                    El::text(
                        fit_text(&meta, FS_SMALL, width - 34.0, true),
                        FS_SMALL,
                        muted(),
                    )
                    .fit_content()
                    .height(Size::Fixed(16.0)),
                ),
        )
        .child(
            col()
                .size(Size::Fixed(width - 2.0), Size::Fixed(1.0))
                .fill(divider()),
        )
        .child({
            let mut body = col()
                .size(Size::Fixed(width - 2.0), Size::Fixed(body_h))
                .padding(Edges::xy(SPACE_XL, SPACE_XL))
                .gap(0.0);
            for text in lines {
                body = body.child(
                    El::text(text, FS_EMPHASIS, fg_text())
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY)),
                );
            }
            body
        });
    if let Some((bar, bar_h)) = reactions {
        card = card.child(
            row()
                .key(format!("{key_prefix}pr.comment_reactions.{index}"))
                .size(Size::Fixed(width - 2.0), Size::Fixed(bar_h + 12.0))
                .padding(edges(SPACE_XL, 0.0, SPACE_XL, SPACE_LG))
                .child(bar),
        );
    }
    card
}
