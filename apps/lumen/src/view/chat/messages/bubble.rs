//! The user message bubble, its fold and attachment row.

use super::*;
use crate::theme_tokens::{HAIRLINE, SPACE_LG};
use crate::theme_tokens::{SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_SMALL, ICON_SM, LINE_H_SMALL, RADIUS_LG,
    RADIUS_MD, bubble_fill, inline_code, over,
};

/// Text of a message without its reply quote header.
pub(in crate::view) fn message_body(text: &str) -> &str {
    reply_quote(text).map_or(text, |(_, _, rest)| rest)
}

/// Chip label for a reply quote head (`my earlier message` or `the earlier message from <name>`).
pub(super) fn reply_label(head: &str) -> String {
    const OWN: &str = "my earlier message"; // i18n-ignore
    const OTHER: &str = "the earlier message from "; // i18n-ignore
    if head == OWN {
        tr("chat_agents.reply.replied_to_you")
    } else if let Some(name) = head.strip_prefix(OTHER) {
        tr_args("chat_agents.reply.replied_to", &[("name", Arg::Str(name))])
    } else {
        tr("chat_agents.reply.replied_to_you")
    }
}

/// Side padding of the bubble: the text keeps clear of the painted border.
const PAD_X: f32 = SPACE_LG + HAIRLINE;
/// The reply chip line and the gap under it.
pub(in crate::view) const QUOTE_H: f32 = LINE_H_SMALL + SPACE_XS;

/// Longest body height a collapsed long prompt shows, and the height its fold button row adds (4px
/// and a 24px button).
pub(in crate::view) const USER_FOLD_MAX_H: f32 = 176.0;

pub(in crate::view) const USER_FOLD_BTN_H: f32 = CONTROL;

// The prompt bubble: at most 80% of the lane; the border adds to the side padding because Lumen
// borders paint only.
pub(in crate::view) fn user_item(
    state: &State,
    msg: &Msg,
    chat_w: f32,
    with_actions: bool,
    fold_key: &str,
    revealed: bool,
    span: Span,
) -> (f32, El) {
    let quote = reply_quote(&msg.text);
    let body = quote.map_or(msg.text.as_str(), |(_, _, rest)| rest);
    let max_bubble = (chat_w * 0.80)
        .clamp(140.0, (chat_w - 4.0).max(140.0))
        .floor();
    let text_w = max_bubble - 2.0 * PAD_X;
    let bubble_text = bubble_text(body, text_w);
    let (lines, longest) = (&bubble_text.lines, bubble_text.longest);
    // At most 80% of the lane with no minimum: the bubble hugs its text.
    let mut bubble_w = (longest + 2.0 * PAD_X).ceil().min(max_bubble);
    if let Some((head, excerpt, _)) = quote {
        let label = reply_label(head);
        let natural = 12.0
            + 4.0
            + text_width_px(&label, FS_SMALL, false).ceil()
            + 1.0
            + 4.0
            + 4.0
            + 4.0
            + text_width_px(excerpt, FS_SMALL, false).ceil()
            + 1.0;
        bubble_w = bubble_w.max((natural + 2.0 * PAD_X).ceil().min(max_bubble));
    }
    let line_h = 20.0_f32;
    let quote_h = if quote.is_some() { QUOTE_H } else { 0.0 };
    let body_h = lines.lines.len() as f32 * line_h;
    let foldable = body_h > USER_FOLD_MAX_H;
    // A prompt holding the active find match shows all of itself.
    let expanded = state.is_detail_expanded(fold_key) || revealed;
    let folded = foldable && !expanded;
    let shown_body_h = if folded { USER_FOLD_MAX_H } else { body_h };
    let fold_h = if foldable { USER_FOLD_BTN_H } else { 0.0 };
    let bubble_h = quote_h + shown_body_h + fold_h + 2.0 * SPACE_LG;
    // Attached images sit in a chip row above the bubble.
    let attach_h = if msg.images.is_empty() {
        0.0
    } else {
        ATTACH_ROW_H
    };
    // The hover action row below the bubble carries the message's trailing space.
    let outer_h = attach_h + bubble_h + if with_actions { 0.0 } else { 16.0 };
    // Only measuring, or the message is out of view: the height is all that is wanted.
    if !span.hits(0.0, outer_h) {
        return (outer_h, row());
    }
    // The rows of a long prompt that are in view (a folded one shows its first ones only).
    let line_count = lines.lines.len();
    let body_top = attach_h + SPACE_LG + quote_h;
    let mut shown = span.rows(body_top, line_h, line_count);
    if folded && line_count > WHOLE_ROWS {
        shown.end = shown.end.min((shown_body_h / line_h).ceil() as usize + 1);
        shown.start = shown.start.min(shown.end);
    }
    let mut bubble = col()
        .size(Size::Fixed(bubble_w), Size::Fixed(bubble_h))
        .fill(bubble_fill())
        .border(over(t().border, bubble_fill()), 1.0)
        .radius(RADIUS_LG)
        .padding(Edges::xy(PAD_X, SPACE_LG))
        .gap(0.0);
    // The bubble hugs the right edge; its text starts after the padding.
    let left = chat_w - bubble_w + PAD_X;
    for n in shown.clone() {
        lines.record(
            n,
            || crate::markdown::inline_plain(body),
            (0, body_top + n as f32 * line_h, line_h, left),
            FS_BODY,
            false,
        );
    }
    if let Some((head, excerpt, _)) = quote {
        let inner_w = (bubble_w - 2.0 * PAD_X).max(20.0);
        let full_label = reply_label(head);
        let label = fit_text(&full_label, FS_SMALL, (inner_w * 0.55).max(24.0), false);
        let label_w = (text_width_px(&label, FS_SMALL, false) + 1.0).ceil();
        let excerpt_w = (inner_w - 12.0 - 4.0 - label_w - 4.0 - 4.0 - 4.0).max(10.0);
        let excerpt_shown = fit_text(excerpt, FS_SMALL, excerpt_w, false);
        bubble = bubble
            .child(
                row()
                    .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_SMALL))
                    .gap(SPACE_XS)
                    .align(Align::Center)
                    .label(excerpt)
                    .child(El::icon(icons::svg(AppIcon::Reply), ICON_SM, muted()))
                    .child(
                        El::text(label, FS_SMALL, muted())
                            .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::text("·", FS_SMALL, muted())
                            .size(Size::Fixed(4.0), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::text(excerpt_shown, FS_SMALL, muted())
                            .size(Size::Fixed(excerpt_w), Size::Fixed(LINE_H_SMALL)),
                    ),
            )
            .child(blank(SPACE_XS));
    }
    let mut body_col = col()
        .size(
            Size::Fixed((bubble_w - 2.0 * PAD_X).max(20.0)),
            Size::Fixed(shown_body_h),
        )
        .gap(0.0);
    if folded {
        body_col = body_col.clip();
    }
    if shown.start > 0 {
        body_col = body_col.child(blank(shown.start as f32 * line_h));
    }
    for line in lines.lines.get(shown.clone()).unwrap_or_default() {
        body_col = body_col.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(line_h))
                .align(Align::Center)
                .child(rich_line(
                    line,
                    FS_BODY,
                    t().text,
                    (bubble_w - 2.0 * PAD_X).max(20.0),
                )),
        );
    }
    if shown.end < line_count {
        body_col = body_col.child(blank((line_count - shown.end) as f32 * line_h));
    }
    // Lines that are not built are not there to read (a folded prompt hides them on purpose).
    if !folded && shown.len() < line_count {
        body_col = body_col.label(crate::markdown::inline_plain(body));
    }
    bubble = bubble.child(body_col);
    if foldable {
        let button_key = format!("msg.fold.{fold_key}");
        let hovered = is_hovered(state, &button_key);
        let label = if expanded {
            tr("chat_agents.user.show_less")
        } else {
            tr("chat_agents.user.show_full")
        };
        let label_w = text_width_px(&label, FS_SMALL, true).ceil() + 1.0;
        let toggle = button_key.clone();
        bubble = bubble.child(blank(4.0)).child(
            row()
                .size(
                    Size::Fixed((bubble_w - 2.0 * PAD_X).max(20.0)),
                    Size::Fixed(CONTROL_COMPACT),
                )
                .justify(Justify::End)
                .child(
                    crate::view::widgets::press::Pressable::new(button_key, label.clone())
                        .rest(if hovered {
                            ghost_hover_fill()
                        } else {
                            Color::TRANSPARENT
                        })
                        .focusable(true)
                        .build(
                            row()
                                .checked(expanded)
                                .size(Size::Fixed(label_w + 16.0), Size::Fixed(CONTROL_COMPACT))
                                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                                .radius(RADIUS_MD)
                                .align(Align::Center)
                                .child(
                                    El::text(
                                        label,
                                        FS_SMALL,
                                        if hovered { fg_text() } else { fg_body() },
                                    )
                                    .medium()
                                    .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
                                ),
                            move |s: &mut State| s.toggle_details(toggle.clone()),
                        ),
                ),
        );
    }
    let bubble_row = row()
        .size(Size::Grow(1.0), Size::Fixed(bubble_h))
        .align(Align::Start)
        .child(spacer())
        .child(bubble);
    if attach_h == 0.0 {
        let element = bubble_row.size(Size::Grow(1.0), Size::Fixed(outer_h));
        return (outer_h, element);
    }
    let element = col()
        .size(Size::Grow(1.0), Size::Fixed(outer_h))
        .gap(0.0)
        .child(attachment_row(msg, chat_w))
        .child(bubble_row);
    (outer_h, element)
}

/// The wrapped lines of a prompt and the widest one, which the bubble hugs.
pub(super) struct BubbleText {
    pub(super) lines: Lines,
    pub(super) longest: f32,
}

/// Inline markdown (`**bold**`, `code`, `*italic*`) resolves per wrapped line in the user bubble.
pub(super) fn bubble_text(body: &str, text_w: f32) -> std::rc::Rc<BubbleText> {
    let key = MemoKey::new(MemoKind::Bubble, [body], &[u64::from(text_w.to_bits())]);
    memo(key, body.len() * 3 + 64, || {
        let lines = wrap_inline_to_width(body, FS_BODY, text_w, text_w);
        let longest = lines
            .iter()
            .map(|line| {
                rich_line_boundaries(line, FS_BODY)
                    .1
                    .last()
                    .copied()
                    .unwrap_or(0.0)
                    // `rich_line` pads every plain run by 0.6px; measure like its row does.
                    + 1.0
            })
            .fold(0.0_f32, f32::max);
        BubbleText {
            lines: Lines::new(lines),
            longest,
        }
    })
}

/// Height of the attachment chip row above a user bubble: 28px chips and a 6px gap.
pub(in crate::view) const ATTACH_ROW_H: f32 = CONTROL_LARGE;

/// Chips for a user message's stored images, end-aligned; pressing one opens the lightbox.
pub(super) fn attachment_row(msg: &Msg, chat_w: f32) -> El {
    let count = msg.images.len().max(1);
    let gap = 6.0;
    let chip_w = ((chat_w - gap * (count - 1) as f32) / count as f32)
        .clamp(72.0, 168.0)
        .floor();
    let set: Vec<(String, String)> = msg
        .images
        .iter()
        .map(|image| (image.name.clone(), image.sha256.clone()))
        .collect();
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(ATTACH_ROW_H))
        .gap(gap)
        .align(Align::Start)
        .child(spacer());
    for (index, image) in msg.images.iter().enumerate() {
        let name_w = (chip_w - 12.0 - 6.0 - 8.0 - 8.0).max(24.0);
        let shown = fit_text(&image.name, FS_SMALL, name_w, false);
        let set = set.clone();
        line = line.child(
            crate::view::widgets::press::Pressable::new(
                format!(
                    "msg.image.{index}.{}",
                    &image.sha256[..image.sha256.len().min(12)]
                ),
                tr_args(
                    "chat.composer.open_image",
                    &[("name", Arg::Str(&image.name))],
                ),
            )
            .frame(row())
            .size(Size::Fixed(chip_w), Size::Fixed(CONTROL))
            .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center)
            .fill(inline_code())
            .border(t().border, 1.0)
            .radius(RADIUS_MD)
            .on_press(move |s: &mut State| s.open_stored_image(set.clone(), index))
            .child(El::icon(icons::svg(AppIcon::FileText), ICON_SM, muted()))
            .child(
                El::text(shown, FS_SMALL, fg_text())
                    .size(Size::Fixed(name_w), Size::Fixed(LINE_H_SMALL)),
            ),
        );
    }
    line
}
