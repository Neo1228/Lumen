//! Small pieces the depth views of the Source Control tab share: text pills, windowed lists with
//! a scrollbar, and the section label.

use super::fit_path::text_width;
use crate::theme_tokens::mix_alpha;
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{FS_TINY, RADIUS_MD, divider_strong, edges, fg_text, muted, over};
use crate::view::widgets::{ScrollThumb, is_hovered, scroll_thumb, thumb_len};

/// Height of a text pill.
pub(super) const PILL_H: f32 = 22.0;

/// Look of a text pill.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PillTone {
    Plain,
    Primary,
    Danger,
}

/// Width a pill with `label` needs.
pub(super) fn pill_w(label: &str) -> f32 {
    (text_width(label, FS_TINY, true) + 20.0).ceil()
}

/// A bordered text pill (`h-[22px] rounded-md border text-xs font-medium`).
pub(super) fn pill(
    state: &State,
    key: &str,
    label: &str,
    tone: PillTone,
    disabled: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key) && !disabled;
    let width = pill_w(label);
    let (fill, border, color) = match tone {
        PillTone::Primary => (
            if hovered {
                mix_alpha(t().primary, 85.0, 255)
            } else {
                t().primary
            },
            t().primary,
            t().primary_foreground,
        ),
        PillTone::Danger => (
            if hovered {
                mix_alpha(t().destructive, 12.0, 255)
            } else {
                Color::TRANSPARENT
            },
            over(t().input, t().popover),
            t().destructive,
        ),
        PillTone::Plain => (
            if hovered {
                mix_alpha(t().input, 50.0, t().input.a)
            } else {
                Color::TRANSPARENT
            },
            over(t().input, t().popover),
            fg_text(),
        ),
    };
    let color = if disabled { muted() } else { color };
    let mut el = row()
        .button(key.to_owned(), label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(PILL_H))
        .fill(fill)
        .border(border, 1.0)
        .radius(RADIUS_MD)
        .center()
        .child(
            El::text(label.to_owned(), FS_TINY, color).medium().size(
                Size::Fixed(
                    lumen_framework::render::measure_text_weight(
                        label,
                        FS_TINY,
                        false,
                        lumen_framework::FontWeight::Medium,
                    )
                    .ceil()
                        + 1.0,
                ),
                Size::Fixed(16.0),
            ),
        );
    if disabled {
        el = el
            .focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true));
    } else {
        el = el.on_press(on_press);
    }
    el
}

/// A muted section label row (`Local`, `Remote`, `Changed files`).
pub(super) fn section_label(width: f32, text: &str) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .padding(edges(12.0, 8.0, 12.0, 0.0))
        .align(Align::Center)
        .child(
            El::text(
                fit_text(text, FS_TINY, width - 24.0, true),
                FS_TINY,
                muted(),
            )
            .semibold()
            .size(Size::Fixed(width - 24.0), Size::Fixed(16.0)),
        )
}

/// A thin divider across `width`.
pub(super) fn divider(width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(1.0))
        .fill(divider_strong())
}

/// Rows of known heights in a clipped window of `height`, scrolled by `scroll`; only the rows in
/// view are built. Reports the content height so the wheel can clamp.
pub(super) fn windowed(
    state: &State,
    width: f32,
    height: f32,
    heights: &[f32],
    build: &dyn Fn(usize) -> El,
) -> El {
    let total: f32 = heights.iter().sum::<f32>() + 8.0;
    state.report_scm_depth_extent(total, height);
    let scroll = state
        .scm_depth()
        .scroll()
        .clamp(0.0, (total - height).max(0.0));
    let mut list = col().size(Size::Fixed(width), Size::Fixed(height)).clip();
    let mut y = 0.0_f32;
    for (index, h) in heights.iter().enumerate() {
        if y + h > scroll && y < scroll + height {
            list = list.child(build(index).absolute(0.0, y - scroll));
        }
        y += h;
    }
    if total > height {
        let track = (height - 16.0).max(1.0);
        let thumb = thumb_len(track, height, total).round();
        let travel = (total - height).max(1.0);
        list = list.child(scroll_thumb(
            ScrollThumb::Radix,
            width - 12.0,
            8.0,
            track,
            thumb,
            (track - thumb) * (scroll / travel),
        ));
    }
    list
}
