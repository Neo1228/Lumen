//! Shared empty and loading states: one icon, title and hint layout, one pulsing spinner and
//! skeleton rows, so a surface never invents its own.
//!
//! The pulses ride on the runtime's loading clock ([`El::pulse`]); reduced motion holds them
//! still, so a loading state is always legible without motion.

use crate::view::prelude::*;
use crate::view::text::wrap_to_width;
use crate::view::theme::{FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, dim, edges, muted};

/// Skeleton row height and gap.
pub(in crate::view) const SKELETON_ROW_H: f32 = 12.0;
pub(in crate::view) const SKELETON_GAP: f32 = 10.0;
/// Spinner dot size and gap.
const SPINNER_DOT: f32 = 4.0;
const SPINNER_GAP: f32 = 3.0;

/// Width of the three-dot spinner.
pub(in crate::view) const SPINNER_W: f32 = SPINNER_DOT * 3.0 + SPINNER_GAP * 2.0;

/// Three dots that breathe one after the other.
fn spinner() -> El {
    let dot = |index: u8| {
        row()
            .size(Size::Fixed(SPINNER_DOT), Size::Fixed(SPINNER_DOT))
            .fill(muted())
            .radius(SPINNER_DOT / 2.0)
            .pulse(f32::from(index) * -0.18)
    };
    row()
        .key("loading.spinner")
        .size(Size::Fixed(SPINNER_W), Size::Fixed(SPINNER_DOT))
        .gap(SPINNER_GAP)
        .align(Align::Center)
        .child(dot(0))
        .child(dot(1))
        .child(dot(2))
}

/// A spinner and a label on one line, for a surface waiting on an async result.
pub(in crate::view) fn loading_row(label: &str, width: f32, height: f32) -> El {
    row()
        .key("loading.row")
        .label(label)
        .size(Size::Fixed(width), Size::Fixed(height))
        .align(Align::Center)
        .gap(8.0)
        .child(spinner())
        .child(
            El::text(label, FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(16.0)),
        )
}

/// A centred loading state for a whole pane: spinner, label and, in tall panes, skeleton rows.
pub(in crate::view) fn loading_pane(label: &str, width: f32, height: f32) -> El {
    let mut pane = col()
        .key("loading.pane")
        .label(label)
        .size(Size::Fixed(width), Size::Fixed(height))
        .center()
        .gap(10.0)
        .child(spinner())
        .child(
            El::text(label, FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(16.0)),
        );
    // Tall panes also show placeholder rows for the list that is coming.
    if height >= 140.0 {
        pane = pane.child(skeleton_rows(3, (width - 48.0).clamp(80.0, 320.0)));
    }
    pane
}

/// Placeholder rows that stand in for a list while it loads. Widths taper so the block reads
/// as text; the pulses are staggered.
fn skeleton_rows(count: usize, width: f32) -> El {
    let mut block = col()
        .key("loading.skeleton")
        .size(Size::Fixed(width), Size::Auto)
        .padding(edges(12.0, 8.0, 12.0, 8.0))
        .gap(SKELETON_GAP);
    let inner = (width - 24.0).max(40.0);
    for index in 0..count {
        let share = [1.0, 0.82, 0.64][index % 3];
        block = block.child(
            row()
                .size(
                    Size::Fixed((inner * share).max(24.0)),
                    Size::Fixed(SKELETON_ROW_H),
                )
                .fill(crate::theme_tokens::fg_u8(if t().dark { 18 } else { 14 }))
                .radius(RADIUS_SM)
                .pulse(index as f32 * 0.12),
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
        .size(Size::Fixed(width), Size::Fixed(height))
        .center()
        .gap(6.0);
    body = body.child(
        El::text(title, FS_BODY, muted())
            .fit_content()
            .height(Size::Fixed(20.0)),
    );
    for line in wrap_to_width(hint, FS_TINY, (width - 32.0).max(80.0), false)
        .into_iter()
        .take(4)
    {
        body = body.child(
            El::text(line, FS_TINY, dim())
                .fit_content()
                .height(Size::Fixed(16.0)),
        );
    }
    if let Some((key, label, on_press)) = action {
        body = body.child(
            row()
                .button(key, label)
                .size(Size::Auto, Size::Fixed(24.0))
                .padding(edges(8.0, 0.0, 8.0, 0.0))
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
