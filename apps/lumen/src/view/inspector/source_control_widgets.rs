//! Small pieces the depth views of the Source Control tab share: text pills, windowed lists with
//! a scrollbar, and the section label.

use crate::theme_tokens::mix_alpha;
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{FS_CAPTION, RADIUS_MD, SPACE_MD, SPACE_LG, divider_strong, edges, fg_text, muted, over};
use crate::view::widgets::{ScrollThumb, is_hovered, scroll_thumb, thumb_len};
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL, CONTROL_COMPACT};

/// Height of a text pill.
pub(super) const PILL_H: f32 = CONTROL_COMPACT;

/// Look of a text pill.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PillTone {
    Plain,
    Primary,
    Danger,
}

/// Width a pill with `label` needs.
pub(super) fn pill_w(label: &str) -> f32 {
    crate::view::widgets::badge_pill_width(label, FS_CAPTION, true, 10.0, false)
}

/// A bordered text pill, 24px high with a 12px medium label.
pub(super) fn pill(
    state: &State,
    key: &str,
    label: &str,
    tone: PillTone,
    disabled: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key) && !disabled;
    let (fill, border, color) = match tone {
        PillTone::Primary => (
            if hovered {
                mix_alpha(t().accent, 85.0, 255)
            } else {
                t().accent
            },
            t().accent,
            t().on_accent,
        ),
        PillTone::Danger => (
            if hovered {
                mix_alpha(t().danger, 12.0, 255)
            } else {
                Color::TRANSPARENT
            },
            over(t().border_raised, t().surface_raised),
            t().danger,
        ),
        PillTone::Plain => (
            if hovered {
                mix_alpha(t().wash, 50.0, t().wash.a)
            } else {
                Color::TRANSPARENT
            },
            over(t().border_raised, t().surface_raised),
            fg_text(),
        ),
    };
    let color = if disabled { muted() } else { color };
    let el = crate::view::widgets::badge_pill(
        label,
        FS_CAPTION,
        true,
        color,
        fill,
        Some((border, 1.0)),
        10.0,
        PILL_H,
        RADIUS_MD,
        None,
    );
    crate::view::widgets::press::Pressable::new(key, label)
        .enabled(!disabled)
        .build(el, on_press)
}

/// A muted section label row (`Local`, `Remote`, `Changed files`).
pub(super) fn section_label(width: f32, text: &str) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(CONTROL))
        .padding(edges(SPACE_LG, SPACE_MD, SPACE_LG, 0.0))
        .align(Align::Center)
        .child(
            El::text(
                fit_text(text, FS_CAPTION, width - 24.0, true),
                FS_CAPTION,
                muted(),
            )
            .semibold()
            .size(Size::Fixed(width - 24.0), Size::Fixed(LINE_H_SMALL)),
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
