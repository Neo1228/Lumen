//! Shared empty and loading states: one icon, title and hint layout, one turning spinner and
//! skeleton rows, so a surface never invents its own.
//!
//! Skeleton bars carry a highlight sweep (`El::sweep`, 1.45 s ease-in-out); reduced motion paints
//! the plain bar.

use crate::view::prelude::*;
use crate::view::text::{fit_text, wrap_to_width};
use crate::view::theme::{
    CONTROL_COMPACT, FS_BODY, FS_CAPTION, FS_SMALL, ICON_LG, LINE_H_SMALL, RADIUS_MD, RADIUS_SM,
    SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_XL, SPACE_XS, TextRole, dim, edges, fg_text, muted,
    reading_height, reading_line,
};

/// Skeleton row height and gap.
pub(in crate::view) const SKELETON_ROW_H: f32 = 12.0;
pub(in crate::view) const SKELETON_GAP: f32 = SPACE_MD;
/// Loading mark size.
const SPINNER_SIZE: f32 = ICON_LG;

/// The loading mark: a turning ring in the muted tone.
fn spinner() -> El {
    super::spinner::loading_spinner(SPINNER_SIZE, muted())
}

/// A spinner and a label on one line, for a surface waiting on an async result.
pub(in crate::view) fn loading_row(label: &str, width: f32, height: f32) -> El {
    row()
        .key("loading.row")
        .access(lumen_framework::AccessInfo::default().with_live(lumen_framework::Live::Polite))
        .label(label)
        .size(Size::Fixed(width), Size::Fixed(height))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(spinner())
        .child(
            El::text(label, FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(16.0)),
        )
}

/// The empty state inside a list or narrow panel: a muted title (at most two lines, then an
/// ellipsis) and an optional quieter, wrapped hint, centred. A whole pane uses [`empty_state`].
pub(in crate::view) fn inline_empty(title: &str, hint: &str, width: f32) -> El {
    let line = TextRole::Label.style();
    let small = TextRole::Caption.style();
    let hint_lines: Vec<String> = if hint.is_empty() {
        Vec::new()
    } else {
        crate::view::text::wrap_help(hint, small.size, (width - 2.0 * SPACE_MD).max(80.0))
    };
    let title_w = (width - 2.0 * SPACE_MD).max(80.0);
    let mut title_lines = wrap_to_width(title, line.size, title_w, false);
    if title_lines.len() > 2 {
        let rest = title_lines.split_off(1).join(" ");
        title_lines.push(fit_text(&rest, line.size, title_w, false));
    }
    let title_h = line.line * title_lines.len() as f32;
    let hint_h = if hint_lines.is_empty() {
        0.0
    } else {
        SPACE_XS + reading_height(small.size, hint_lines.len())
    };
    let mut body = col()
        .key("empty.inline")
        .enter(super::enter::state_swap(&format!("empty.inline:{title}")))
        .size(
            Size::Fixed(width),
            Size::Fixed(2.0 * SPACE_MD + title_h + hint_h),
        )
        .padding(Edges::all(SPACE_MD))
        .align(Align::Center)
        .label(title);
    let mut heading = col()
        .align(Align::Center)
        .size(Size::Fixed(width - 2.0 * SPACE_MD), Size::Fixed(title_h));
    for text in title_lines {
        heading = heading.child(
            El::text(text, line.size, muted())
                .fit_content()
                .height(Size::Fixed(line.line)),
        );
    }
    body = body.child(heading);
    if !hint_lines.is_empty() {
        let mut block = col().align(Align::Center).size(
            Size::Fixed(width - 2.0 * SPACE_MD),
            Size::Fixed(reading_height(small.size, hint_lines.len())),
        );
        let line_h = reading_line(small.size, hint_lines.len());
        for text in hint_lines {
            block = block.child(
                El::text(text, small.size, dim())
                    .fit_content()
                    .height(Size::Fixed(line_h)),
            );
        }
        body = body.gap(SPACE_XS).child(block);
    }
    body
}

/// A centred loading state for a whole pane: spinner, label and, in tall panes, skeleton rows.
pub(in crate::view) fn loading_pane(label: &str, width: f32, height: f32) -> El {
    let mut pane = col()
        .key("loading.pane")
        .enter(super::enter::state_swap(&format!("loading.pane:{label}")))
        .access(lumen_framework::AccessInfo::default().with_live(lumen_framework::Live::Polite))
        .label(label)
        .size(Size::Fixed(width), Size::Fixed(height))
        .center()
        .gap(SPACE_MD)
        .child(spinner())
        .child(
            El::text(label, FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(16.0)),
        );
    // Tall panes also show placeholder rows for the list that is coming.
    if height >= 140.0 {
        // The block is centred: leave an even remainder so it starts on a whole pixel.
        let block = (width - 48.0).clamp(80.0, 320.0);
        let side = ((width - block) / 2.0).ceil();
        pane = pane.child(skeleton_rows(3, width - 2.0 * side));
    }
    pane
}

/// Placeholder rows that stand in for a list while it loads: bars at 7% of the
/// foreground with the highlight band sweeping across each one. Widths taper so the block reads
/// as text.
fn skeleton_rows(count: usize, width: f32) -> El {
    let mut block = col()
        .key("loading.skeleton")
        .size(Size::Fixed(width), Size::Auto)
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, SPACE_MD))
        .gap(SKELETON_GAP);
    let inner = (width - 24.0).max(40.0);
    for index in 0..count {
        let share = [1.0, 0.82, 0.64][index % 3];
        block = block.child(
            row()
                .size(
                    Size::Fixed((inner * share).max(24.0).round()),
                    Size::Fixed(SKELETON_ROW_H),
                )
                .fill(crate::theme_tokens::fg_u8(18))
                .radius(RADIUS_SM)
                .sweep(crate::theme_tokens::fg_u8(18)),
        );
    }
    block
}

/// `(key, label, handler)` of the optional empty-state action.
pub(in crate::view) type EmptyAction<'a> = (&'a str, &'a str, fn(&mut State));

/// The empty state every pane uses: a centred title in muted text, an optional wrapped hint
/// and one optional plain text action (no icon, no outline). `action` is `(key, label, handler)`.
pub(in crate::view) fn empty_state(
    title: &str,
    hint: &str,
    action: Option<EmptyAction<'_>>,
    width: f32,
    height: f32,
) -> El {
    let mut body = col()
        .key("empty.state")
        .enter(super::enter::state_swap(&format!("empty.state:{title}")))
        .size(Size::Fixed(width), Size::Fixed(height))
        .center()
        .gap(SPACE_XS);
    body = body.child(
        El::text(title, FS_BODY, muted())
            .fit_content()
            .height(Size::Fixed(20.0)),
    );
    for line in crate::view::text::wrap_help(hint, FS_CAPTION, (width - 32.0).max(80.0))
        .into_iter()
        .take(4)
    {
        body = body.child(
            El::text(line, FS_CAPTION, dim())
                .fit_content()
                .height(Size::Fixed(16.0)),
        );
    }
    if let Some((key, label, on_press)) = action {
        body = body.child(
            row()
                .button(key, label)
                .size(Size::Auto, Size::Fixed(CONTROL_COMPACT))
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .fill(Color::TRANSPARENT)
                .fade_fill()
                .radius(RADIUS_MD)
                .center()
                .on_press(move |s: &mut State| on_press(s))
                .child(
                    El::text(label, FS_SMALL, muted())
                        .medium()
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                ),
        );
    }
    body
}

/// A `(key, label, handler)` button under a panel message.
pub(in crate::view) type PanelAction<'a> = Option<(&'a str, &'a str, fn(&mut State))>;

/// A left-aligned note filling a side panel, with an optional `(key, label, handler)` action.
pub(in crate::view) fn panel_note(
    width: f32,
    height: f32,
    title: &str,
    detail: &str,
    action: PanelAction<'_>,
) -> El {
    let mut body = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(edges(SPACE_XL, SPACE_3XL, SPACE_XL, 0.0))
        .gap(SPACE_XS)
        .child(
            El::text(title, FS_SMALL, fg_text())
                .medium()
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
    for line in crate::view::text::wrap_help(detail, FS_CAPTION, (width - 32.0).max(80.0))
        .into_iter()
        .take(8)
    {
        body = body.child(
            El::text(line, FS_CAPTION, muted()).size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    if let Some((key, label, press)) = action {
        body = body.child(
            crate::view::widgets::press::Pressable::new(key, label)
                .frame(row())
                .size(Size::Fixed(64.0), Size::Fixed(CONTROL_COMPACT))
                .border(t().border, 1.0)
                .radius(RADIUS_MD)
                .center()
                .on_press(move |s: &mut State| press(s))
                .child(
                    El::text(label, FS_CAPTION, fg_text())
                        .medium()
                        .fit_content(),
                ),
        );
    }
    body
}
