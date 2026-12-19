//! Shared leaf widgets: buttons, section headers, scroll thumbs, labels, hairlines and spacers.

mod overlay;
mod segmented;

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, slug, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_NEUTRAL, FS_3XS, FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, ICON_MD, ICON_SM,
    PICKER_ROW_H, RADIUS_MD, RADIUS_SM, dim, edges, fg_text, muted, sidebar_surface,
};

pub(super) use overlay::{dialog_surface, modal_overlay, overlay_root, popover_surface, scrim};
pub(super) use segmented::{
    segment_group, segment_group_height, segment_group_natural_width, switch_control,
};

pub(super) fn is_hovered(state: &State, key: &str) -> bool {
    state.input().hovered == Some(key)
}

/// Sidebar section header: `h-8 mt-2 px-2` row (the sidebar's 4px stack gap plus
/// 4px of top padding makes the `mt-2`), title `pl-2 text-xs font-semibold text-muted-foreground/80`.
pub(super) const SECTION_HEADER_H: f32 = 36.0;

pub(super) fn section_header(title: &str, right: &str) -> El {
    let title_color = crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0);

    let mut key = String::with_capacity("section.".len() + title.len());
    key.push_str("section.");
    key.push_str(&slug(title));
    row()
        .key(key)
        .heading(2)
        .label(title)
        .size(Size::Grow(1.0), Size::Fixed(SECTION_HEADER_H))
        .padding(edges(8.0, 4.0, 8.0, 0.0))
        .align(Align::Center)
        .gap(6.0)
        .child(fixed_label_semibold(title, FS_SMALL, title_color, 16.0))
        .child(spacer())
        .child(
            El::text(right, FS_TINY, dim())
                .fit_content()
                .height(Size::Fixed(15.0)),
        )
}

/// Which scrollbar style a thumb follows.
#[derive(Clone, Copy)]
pub(super) enum ScrollThumb {
    /// `shared/styles/scrollbar-sleek.css`: 12px lane, `3px` transparent border, so a 6px square
    /// thumb tinted `muted-foreground` at 28%.
    Sleek,
    /// `ui/scroll-area.tsx:46-64`: `w-3 p-px border-l`, a 9px `rounded-full` thumb at
    /// `bg-muted-foreground/40`, track inset `py-2` (8px) top and bottom.
    Radix,
}

/// A scrollbar thumb whose 12px lane starts at `lane_x`. `track_y`/`track_h` bound the travel.
pub(super) fn scroll_thumb(
    kind: ScrollThumb,
    lane_x: f32,
    track_y: f32,
    track_h: f32,
    thumb_h: f32,
    thumb_y: f32,
) -> El {
    let m = muted();
    let (x, w, radius, alpha) = match kind {
        ScrollThumb::Sleek => (lane_x + 3.0, 6.0, 0.0, 71),
        ScrollThumb::Radix => (lane_x + 2.0, 9.0, 4.5, 102),
    };
    let travel = (track_h - thumb_h).max(0.0);
    // Whole pixels: the thumb length and offset follow the scroll fraction, the paint does not.
    row()
        .size(Size::Fixed(w), Size::Fixed(thumb_h.round()))
        .absolute(x.round(), (track_y + thumb_y.clamp(0.0, travel)).round())
        .fill(Color::rgba(m.r, m.g, m.b, alpha))
        .radius(radius)
}

/// Thumb length for a viewport showing `visible` of `total`, minimum 28px (`min-height: 28px`).
pub(super) fn thumb_len(track_h: f32, visible: f32, total: f32) -> f32 {
    (track_h * visible / total.max(visible).max(1.0)).clamp(28.0_f32.min(track_h), track_h)
}

pub(super) fn dot(color: Color) -> El {
    row()
        .size(Size::Fixed(6.0), Size::Fixed(6.0))
        .fill(color)
        .radius(3.0)
}

pub(super) fn small_button(state: &State, label: &str, key: &str, width: f32) -> El {
    let hovered = is_hovered(state, key);
    let shown = fit_text(label, FS_SMALL, (width.max(24.0) - 8.0).max(8.0), false);
    let label_w = text_width_px(&shown, FS_SMALL, false) + 1.0;
    row()
        .button(key, label)
        .size(Size::Fixed(width.max(24.0)), Size::Fixed(24.0))
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM)
        .center()
        .child(
            El::text(shown, FS_SMALL, if hovered { fg_text() } else { muted() })
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
        )
}

pub(super) fn icon_button(
    state: &State,
    icon: AppIcon,
    key: &str,
    label: &str,
    size: f32,
    color: Color,
) -> El {
    let hovered = is_hovered(state, key);
    row()
        .button(key, label)
        .size(Size::Fixed((size + 12.0).max(24.0)), Size::Fixed(24.0))
        .fill(if hovered {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        // `ui/button.tsx:182`: `icon-xs` is `size-6 rounded-md` (radius-md = 8px).
        .radius(RADIUS_MD)
        .center()
        .child(El::icon(
            icons::svg(icon),
            size,
            if hovered {
                t().accent_foreground
            } else {
                color
            },
        ))
}

/// `ui/button.tsx:68,93` ghost hover: `hover:bg-accent dark:hover:bg-accent/50`.
pub(super) fn ghost_hover_fill() -> Color {
    let accent = t().accent;
    if t().dark {
        Color::rgba(accent.r, accent.g, accent.b, 128)
    } else {
        accent
    }
}

/// 24px ghost icon button over a raw SVG path; `active` keeps the glyph at the foreground.
pub(super) fn ghost_svg_button(
    state: &State,
    svg: &'static str,
    key: impl Into<String>,
    label: impl Into<String>,
    icon_size: f32,
    active: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let key = key.into();
    let hovered = is_hovered(state, &key);
    row()
        .button(key, label)
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .radius(RADIUS_SM)
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .center()
        .on_press(press)
        .child(El::icon(
            svg,
            icon_size,
            if active || hovered {
                fg_text()
            } else {
                muted()
            },
        ))
}

/// Quick Open footer keycap: an 18px pill in the muted tone with 10px medium text.
pub(super) fn keycap(key: &str) -> El {
    let key_w = text_width_px(key, FS_3XS, false) + 16.0;
    row()
        .size(Size::Fixed(key_w), Size::Fixed(18.0))
        .fill(Color::rgba(
            t().muted_foreground.r,
            t().muted_foreground.g,
            t().muted_foreground.b,
            24,
        ))
        .border(crate::view::theme::over(t().border, t().panel_surface), 1.0)
        .radius(9.0)
        .center()
        .child(
            El::text(key, FS_3XS, fg_text())
                .medium()
                .size(Size::Fixed(key_w - 15.0), Size::Fixed(14.0)),
        )
}

pub(super) fn small_button_with_icon(
    state: &State,
    label: &str,
    icon: AppIcon,
    key: &str,
    width: f32,
) -> El {
    let hovered = is_hovered(state, key);
    // `xs` with a leading glyph: `px-1.5` (6px sides), `gap-1` (4px) and a 12px icon.
    let shown = fit_text(
        label,
        FS_SMALL,
        (width.max(24.0) - ICON_SM - 4.0 - 12.0).max(8.0),
        false,
    );
    let label_w = text_width_px(&shown, FS_SMALL, false) + 1.0;
    let color = if hovered { fg_text() } else { muted() };
    row()
        .button(key, label)
        .size(Size::Fixed(width.max(24.0)), Size::Fixed(24.0))
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM)
        .gap(4.0)
        .center()
        .child(El::icon(icons::svg(icon), ICON_SM, color))
        .child(
            El::text(shown, FS_SMALL, color)
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
        )
}

/// Row action button: `size-6 rounded-md`, a 14px faint glyph,
/// `hover:bg-accent hover:text-accent-foreground`. Hidden actions keep their slot but are not
/// keyed, focusable or hit-testable (`can-hover:pointer-events-none can-hover:opacity-0`).
pub(super) fn msg_action_button(
    state: &State,
    key: String,
    label: &str,
    icon: AppIcon,
    shown: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    if !(shown || hovered) {
        // Hidden actions keep their slot but carry no key, focus or press target.
        return row().size(Size::Fixed(24.0), Size::Fixed(24.0));
    }
    row()
        .button(key, label)
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .child(El::icon(
            icons::svg(icon),
            ICON_MD,
            if hovered {
                t().accent_foreground
            } else {
                dim()
            },
        ))
        .on_press(press)
}

/// Reasoning / tool-run header:
/// `min-h-6 py-0.5 gap-1.5 rounded-md`, 14px faint glyph, `text-sm leading-relaxed` (13px on a
/// 21px line, so a 25px row) faint label that turns to the foreground on hover. Only the reasoning
/// row carries a trailing 14px chevron (`NativeChatReasoningChevron`): hidden until hover, always
/// shown and rotated 90deg while open.
pub(super) const META_TOGGLE_H: f32 = 25.0;

pub(super) fn meta_toggle(
    icon: AppIcon,
    label: &str,
    key: &str,
    detail_key: String,
    expanded: bool,
    hovered: bool,
    chevron: bool,
) -> El {
    let mut row_el = row()
        .key(key)
        .role("button")
        .label(label)
        .checked(expanded)
        .focusable(true)
        .size(Size::Grow(1.0), Size::Fixed(META_TOGGLE_H))
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .gap(6.0)
        .align(Align::Center)
        .on_press(move |s: &mut State| s.toggle_details(detail_key.clone()))
        .child(El::icon(icons::svg(icon), ICON_MD, dim()))
        .child(
            El::text(label, FS_BODY, if hovered { fg_text() } else { dim() }).size(
                Size::Fixed(text_width_px(label, FS_BODY, false) + 1.0),
                Size::Fixed(21.0),
            ),
        );
    if chevron && (hovered || expanded) {
        row_el = row_el.child(El::icon(
            icons::svg(if expanded {
                AppIcon::ChevronDown
            } else {
                AppIcon::ChevronRight
            }),
            ICON_MD,
            dim(),
        ));
    }
    row_el
}

pub(super) fn choice_row<F: Fn(&mut State) + 'static>(
    selected: bool,
    hovered: bool,
    label: &str,
    note: &str,
    key: String,
    row_w: f32,
    action: F,
) -> El {
    let note_budget = if row_w >= 300.0 {
        (row_w * 0.34).max(36.0)
    } else if row_w >= 200.0 {
        row_w * 0.26
    } else {
        0.0
    };
    let note = if note_budget < 24.0 {
        String::new()
    } else {
        fit_text(note, FS_CAPTION, note_budget, false)
    };
    let note_w = if note.is_empty() {
        0.0
    } else {
        text_width_px(&note, FS_CAPTION, false) + 1.0
    };
    let label_budget = (row_w - 64.0 - note_w).max(32.0);
    let label = fit_text(label, FS_BODY, label_budget, false);
    let label_w = text_width_px(&label, FS_BODY, false) + 1.0;
    let mut item = row()
        .key(key)
        .role("option")
        .label(label.clone())
        .checked(selected)
        // Roving focus: `hovered` is the keyboard-active row, the only one in the focus order.
        .focusable(hovered)
        .size(Size::Grow(1.0), Size::Fixed(PICKER_ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(10.0, 4.0))
        .gap(8.0)
        .align(Align::Center)
        .child(if selected {
            El::icon(icons::svg(AppIcon::Check), ICON_MD, t().accent_foreground)
        } else {
            row().size(Size::Fixed(ICON_MD), Size::Fixed(ICON_MD))
        })
        .child(El::text(label, FS_BODY, fg_text()).size(Size::Fixed(label_w), Size::Fixed(18.0)))
        .child(spacer())
        .child(
            El::text(
                note,
                FS_CAPTION,
                if selected {
                    t().accent_foreground
                } else {
                    dim()
                },
            )
            .size(Size::Fixed(note_w.max(1.0)), Size::Fixed(17.0)),
        )
        .on_press(action);
    if selected {
        item = item.fill(t().accent);
    } else if hovered {
        // Menu row focus fill: black/8 in light mode, white/14 in dark mode.
        item = item.fill(fg_u8(if t().dark { 36 } else { 20 }));
    }
    item
}

pub(super) fn selector(state: &State, label: &str, key: &str, width: f32) -> El {
    let hovered = is_hovered(state, key);
    let label_w = text_width_px(label, FS_SMALL, false) + 1.0;
    row()
        .button(key, label)
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .fill(if hovered {
            fg_u8(ALPHA_NEUTRAL)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM)
        .gap(4.0)
        .center()
        .child(
            El::text(label, FS_SMALL, if hovered { fg_text() } else { muted() })
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
        )
        .child(El::icon(
            icons::svg(AppIcon::ChevronDown),
            ICON_SM,
            if hovered { muted() } else { dim() },
        ))
}

pub(super) fn hairline(color: Color, height: f32) -> El {
    row().size(Size::Grow(1.0), Size::Fixed(height)).fill(color)
}

pub(super) trait ElExt {
    fn then_if(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self
    where
        Self: Sized;
    /// Keyed, labelled, focusable `button` role.
    fn button(self, key: impl Into<String>, label: impl Into<String>) -> Self;
}

impl ElExt for El {
    fn then_if(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }

    fn button(self, key: impl Into<String>, label: impl Into<String>) -> Self {
        self.key(key).role("button").label(label).focusable(true)
    }
}

pub(super) fn spacer() -> El {
    row().size(Size::Grow(1.0), Size::Grow(1.0))
}

pub(super) fn blank(height: f32) -> El {
    row().size(Size::Grow(1.0), Size::Fixed(height))
}

/// Regular label sized to its measured width (+1px slack) and fixed height `h`.
pub(super) fn fixed_label(text: &str, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color).size(
        Size::Fixed(text_width_px(text, size, false) + 1.0),
        Size::Fixed(h),
    )
}

/// Medium-weight label measured at regular width (matches the painted run).
pub(super) fn fixed_label_medium(text: &str, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color).medium().size(
        Size::Fixed(text_width_px(text, size, false) + 1.0),
        Size::Fixed(h),
    )
}

/// Label whose painted weight and measured weight are chosen independently. Some medium and
/// semibold runs measure at the regular advance (`fixed_label_medium`), others at the
/// semibold one (`fixed_label_semibold`); this is the general form for the odd pairings.
pub(super) fn sized_label(
    text: impl Into<String>,
    size: f32,
    color: Color,
    h: f32,
    weight: lumen_framework::FontWeight,
    measure_bold: bool,
) -> El {
    let text = text.into();
    let width = text_width_px(&text, size, measure_bold) + 1.0;
    El::text(text, size, color)
        .weight(weight)
        .size(Size::Fixed(width), Size::Fixed(h))
}

/// Semibold label measured at semibold width.
pub(super) fn fixed_label_semibold(text: &str, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color).semibold().size(
        Size::Fixed(text_width_px(text, size, true) + 1.0),
        Size::Fixed(h),
    )
}
