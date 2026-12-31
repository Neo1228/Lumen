//! The composer's text area, its accessibility facts and the staged image chips.

use super::{selection_fill, selection_ink};
use crate::icons::{self, AppIcon};
use crate::state::{
    COMPOSER_FONT_PX, COMPOSER_LINE_H, ComposerGeometry, ComposerPaint, FIELD_PAD_Y,
    composer_measure,
};
use crate::theme_tokens::{SPACE_2XS, SPACE_SM, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{ALPHA_DIM, RADIUS_CHIP};
use crate::view::theme::{FS_BODY, FS_TINY, RADIUS_MD, dim, edges, fg_text, inline_code, muted};
use crate::view::theme::{ICON_SM, ICON_XS, RADIUS_LG};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::spacer;
use lumen_framework::{AccessInfo, TextLine, TextLines};
use lumen_i18n::Arg;

/// Staged image chips above the composer field: name, size and a remove button.
pub(super) fn composer_image_chips(state: &State, chat_w: f32) -> El {
    let images = state.pending_images();
    let inner_w = (chat_w - 16.0).max(80.0);
    let gap = 6.0;
    let chip_w = ((inner_w - gap * (images.len().saturating_sub(1) as f32))
        / images.len().max(1) as f32)
        .clamp(96.0, 190.0)
        .floor();
    let mut line = row()
        .key("composer.images")
        .role("list")
        .label(tr("chat.composer.attached_images"))
        .size(Size::Grow(1.0), Size::Fixed(crate::state::COMPOSER_CHIPS_H))
        .gap(gap)
        .align(Align::Center);
    for (index, image) in images.iter().enumerate() {
        let bytes = image.data.len() * 3 / 4;
        let size = if bytes >= 1024 * 1024 {
            tr_args(
                "chat.composer.image_mb",
                &[(
                    "size",
                    Arg::Str(&format!("{:.1}", bytes as f32 / (1024.0 * 1024.0))),
                )],
            )
        } else {
            let size = (bytes / 1024).max(1).to_string();
            tr_args("chat.composer.image_kb", &[("size", Arg::Str(&size))])
        };
        // Icon, name, optional size and remove button all sit inside the chip: icon 12, remove 20,
        // padding 8 and a 4px gap between neighbours; the size column drops out when tight.
        let show_size = chip_w >= 140.0;
        let size_w = if show_size {
            text_width_px(&size, FS_TINY, false) + 1.0
        } else {
            0.0
        };
        let fixed = 12.0 + 24.0 + 8.0 + 4.0 * 2.0 + if show_size { size_w + 4.0 } else { 0.0 };
        let name_w = (chip_w - fixed).max(16.0);
        let name = fit_text(&image.name, FS_TINY, name_w, false);
        // The chip hugs its content; `chip_w` is only the most it may take.
        let name_w = (text_width_px(&name, FS_TINY, false) + 1.0).min(name_w);
        let chip_w = fixed + name_w;
        let remove_key = format!("composer.image.remove.{index}");
        let remove = crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                &remove_key,
                &tr_args(
                    "chat.composer.remove_image",
                    &[("name", Arg::Str(&image.name))],
                ),
                icons::svg(AppIcon::Close),
            )
            .icon_size(ICON_XS)
            .ink(dim())
            .radius(RADIUS_LG),
            move |s: &mut State| s.remove_pending_image(index),
        );
        line = line.child(
            row()
                .key(format!("composer.image.{index}"))
                .role("listitem")
                .focusable(true)
                .label(tr_args(
                    "chat.composer.image_aria",
                    &[("name", Arg::Str(&image.name)), ("size", Arg::Str(&size))],
                ))
                .size(Size::Fixed(chip_w), Size::Fixed(28.0))
                .gap(SPACE_XS)
                .align(Align::Center)
                .padding(edges(SPACE_SM, 0.0, SPACE_2XS, 0.0))
                .fill(inline_code())
                .border(t().chat_inline_code_border, 1.0)
                .radius(RADIUS_MD)
                .on_press(move |s: &mut State| s.open_pending_image(index))
                .hover_wash(state)
                .child(El::icon(icons::svg(AppIcon::FileText), ICON_SM, muted()))
                .child(
                    El::text(name, FS_TINY, fg_text()).size(Size::Fixed(name_w), Size::Fixed(16.0)),
                )
                .child(if show_size {
                    El::text(size, FS_TINY, dim()).size(Size::Fixed(size_w), Size::Fixed(16.0))
                } else {
                    spacer().size(Size::Fixed(0.0), Size::Fixed(16.0))
                })
                .child(remove),
        );
    }
    line
}

/// Accessibility facts of the composer: draft value, caret/selection and placeholder.
pub(super) fn composer_access(paint: &ComposerPaint) -> AccessInfo {
    let display = &paint.geometry.display;
    let caret = paint.caret.min(display.len());
    let (anchor, focus) = match &paint.selection {
        Some(selection) if selection.start < caret => (selection.start.min(display.len()), caret),
        Some(selection) => (selection.end.min(display.len()), caret),
        None => (caret, caret),
    };
    let lines = &paint.geometry.layout.lines;
    // A line's bytes run to the next line's start, so the break or the wrap
    // space belongs to the line it ends.
    let boxes = lines
        .iter()
        .enumerate()
        .map(|(index, line)| TextLine {
            range: line.start
                ..lines
                    .get(index + 1)
                    .map_or(display.len(), |next| next.start),
            anchor: Some(FIELD_KEY.to_owned()),
            x: FIELD_PAD_X,
            y: FIELD_PAD_Y + index as f32 * COMPOSER_LINE_H - paint.scroll,
            h: COMPOSER_LINE_H,
        })
        .collect();
    AccessInfo::default()
        .with_wheel_scroll()
        .with_text_lines(TextLines {
            lines: boxes,
            font_size: COMPOSER_FONT_PX,
            holds_caret: paint.caret_visible,
            ..TextLines::default()
        })
        .with_value(display.clone())
        .with_selection(anchor, focus)
        .with_multiline(true)
        .with_description(tr("chat.composer.placeholder"))
}

/// Key of the painted text area, which line boxes are measured from.
const FIELD_KEY: &str = "composer.field";
/// 8px of editor padding inside the card's 7 px edge, less [`FIELD_EDGE`].
const FIELD_PAD_X: f32 = 7.0;
/// Brings the card's edge to the 8 px step around the field.
const FIELD_EDGE: f32 = 1.0;

/// The text area: wrapped lines, selection, IME underline and caret, clipped to the field and
/// scrolled by `paint.scroll`. Positions come from the same `ComposerGeometry` the pointer
/// handlers hit-test with.
pub(super) fn composer_field(state: &State, paint: &ComposerPaint) -> El {
    let geometry = &paint.geometry;
    let draft = state.composer().draft;
    let empty = draft.is_empty() && state.composer().preedit.is_empty();
    // `placeholder:text-chat-foreground-faint` / `text-chat-foreground-strong` (:366-367).
    let color = if empty {
        dim()
    } else {
        t().chat_foreground_strong
    };
    let x0 = FIELD_PAD_X;
    let top = FIELD_PAD_Y;
    let mut field = row()
        .key(FIELD_KEY)
        .size(Size::Grow(1.0), Size::Fixed(geometry.field_h))
        .align(Align::Start)
        .clip();
    if empty {
        let placeholder = fit_text(
            &tr("chat.composer.placeholder"),
            FS_BODY,
            geometry.text_w,
            false,
        );
        field = field.child(
            El::text(placeholder, FS_BODY, color)
                .size(
                    Size::Fixed(geometry.text_w + 24.0),
                    Size::Fixed(COMPOSER_LINE_H),
                )
                .absolute(x0, top),
        );
    }
    let lines = &geometry.layout.lines;
    let first = (paint.scroll / COMPOSER_LINE_H).floor().max(0.0) as usize;
    let last = (((paint.scroll + geometry.viewport_h()) / COMPOSER_LINE_H).ceil() as usize)
        .min(lines.len());
    let measure = &composer_measure;
    let mentions = crate::state::mention_spans(&geometry.display);
    for (index, line) in lines.iter().enumerate().take(last).skip(first) {
        let y = top + index as f32 * COMPOSER_LINE_H - paint.scroll;
        if let Some(sel) = &paint.selection {
            let from = sel.start.max(line.start);
            let to = sel.end.min(line.end);
            let spans_break = sel.end > line.end && line.hard;
            if from < to || (spans_break && sel.start <= line.end) {
                let left = measure(&geometry.display[line.start..from.max(line.start)]);
                let right = measure(&geometry.display[line.start..to.max(from)])
                    + if spans_break { 6.0 } else { 0.0 };
                field = field.child(
                    row()
                        .size(
                            Size::Fixed((right - left).max(2.0)),
                            Size::Fixed(COMPOSER_LINE_H),
                        )
                        .fill(selection_fill())
                        .absolute(x0 + left, y),
                );
            }
        }
        if let Some(pre) = &paint.preedit {
            let from = pre.start.max(line.start);
            let to = pre.end.min(line.end);
            if from < to {
                let left = measure(&geometry.display[line.start..from]);
                let right = measure(&geometry.display[line.start..to]);
                field = field.child(
                    row()
                        .size(Size::Fixed(right - left), Size::Fixed(1.0))
                        .fill(color)
                        .absolute(x0 + left, y + COMPOSER_LINE_H - 3.0),
                );
            }
        }
        if !empty && line.end > line.start {
            let mut segments: Vec<(usize, usize, Option<usize>)> = Vec::new();
            let mut cursor = line.start;
            for (mention_index, &(start, end)) in mentions.iter().enumerate() {
                if end <= line.start {
                    continue;
                }
                if start >= line.end {
                    break;
                }
                let from = start.max(line.start);
                let to = end.min(line.end);
                if from > cursor {
                    segments.push((cursor, from, None));
                }
                if to > from {
                    segments.push((from, to, Some(mention_index)));
                }
                cursor = to.max(cursor);
            }
            if cursor < line.end {
                segments.push((cursor, line.end, None));
            }
            for (mention_index, &(start, end)) in mentions.iter().enumerate() {
                let from = start.max(line.start);
                let to = end.min(line.end);
                if from >= to {
                    continue;
                }
                let left = measure(&geometry.display[line.start..from]);
                let right = measure(&geometry.display[line.start..to]);
                field = field.child(
                    row()
                        .key(format!("composer.mention.{mention_index}.{index}"))
                        .role("mark")
                        .label(geometry.display[from..to].to_owned())
                        .size(
                            Size::Fixed((right - left + 4.0).max(2.0)),
                            Size::Fixed(COMPOSER_LINE_H - 2.0),
                        )
                        .fill(inline_code())
                        .border(t().chat_inline_code_border, 1.0)
                        .radius(crate::theme_tokens::RADIUS_SM)
                        .absolute(x0 + left - 2.0, y + 1.0),
                );
            }
            for (start, end, mention) in segments {
                let seg_color = if mention.is_some() {
                    t().callout_note
                } else {
                    color
                };
                let mut parts: Vec<(usize, usize, Color)> = Vec::new();
                if let Some(sel) = paint.selection.as_ref()
                    && sel.start < end
                    && sel.end > start
                {
                    let from = sel.start.clamp(start, end);
                    let to = sel.end.clamp(start, end);
                    if from > start {
                        parts.push((start, from, seg_color));
                    }
                    if to > from {
                        parts.push((from, to, selection_ink()));
                    }
                    if end > to {
                        parts.push((to, end, seg_color));
                    }
                } else {
                    parts.push((start, end, seg_color));
                }
                for (part_start, part_end, color) in parts {
                    let content = geometry.display[part_start..part_end].to_owned();
                    let left = measure(&geometry.display[line.start..part_start]);
                    let width = measure(&geometry.display[line.start..part_end]) - left;
                    field = field.child(
                        El::text(content, FS_BODY, color)
                            .size(
                                Size::Fixed((width + 2.0).max(2.0)),
                                Size::Fixed(COMPOSER_LINE_H),
                            )
                            .absolute(x0 + left, y),
                    );
                }
            }
        }
    }
    if paint.caret_visible {
        let line_index = geometry.layout.line_of(paint.caret);
        let line = lines[line_index];
        let caret_x =
            measure(&geometry.display[line.start..paint.caret.clamp(line.start, line.end)]);
        let y = top + line_index as f32 * COMPOSER_LINE_H - paint.scroll + 2.0;
        // At the start of a line the caret stands left of the first glyph, not on its ink.
        let lead = if paint.caret == line.start { 1.5 } else { 0.0 };
        if y >= top - 2.0 && y + 16.0 <= top + geometry.viewport_h() + 2.0 {
            field = field.child(
                row()
                    .size(Size::Fixed(1.5), Size::Fixed(16.0))
                    .fill(fg_text())
                    .absolute(((x0 + caret_x - lead) * 2.0).round() / 2.0, y)
                    .blink(),
            );
        }
    }
    if geometry.max_scroll() > 0.0 {
        field = field.child(field_thumb(geometry, paint.scroll));
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(geometry.field_h))
        .padding(edges(FIELD_EDGE, 0.0, FIELD_EDGE, 0.0))
        .child(field)
}

/// The scroll thumb of a draft taller than its field.
fn field_thumb(geometry: &ComposerGeometry, scroll: f32) -> El {
    let track = geometry.viewport_h();
    let thumb = (track * track / geometry.content_h)
        .clamp(24.0, track)
        .round();
    let range = (track - thumb).max(0.0);
    let at = (range * (scroll / geometry.max_scroll())).round();
    row()
        .size(Size::Fixed(5.0), Size::Fixed(thumb))
        .fill(crate::theme_tokens::fg_u8(ALPHA_DIM))
        .radius(RADIUS_CHIP)
        .absolute(
            (geometry.text_w + 2.0 * FIELD_PAD_X - 5.0).max(0.0),
            FIELD_PAD_Y + at,
        )
}
