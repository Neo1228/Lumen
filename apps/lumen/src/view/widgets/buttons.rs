//! Buttons: icon, ghost, text and row action buttons, their metrics and action groups.

use super::controls;
use super::is_hovered;
use super::labels::text_line_height;
use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px_weight};
use crate::view::theme::{
    ALPHA_HOVER, FS_SMALL, ICON_MD, ICON_SM, RADIUS_MD, RADIUS_SM, dim, fg_text, muted, wash,
};

/// The quiet 24px button: [`controls::Button`] without fill or border. Its ink is full strength,
/// so it never reads like a disabled control.
pub(in crate::view) fn small_button(state: &State, label: &str, key: &str, width: f32) -> El {
    controls::Button::new(
        controls::ButtonSpec::new(key, label)
            .variant(controls::ButtonVariant::Text)
            .size(controls::ButtonSize::Sm24)
            .width(width.max(24.0)),
    )
    .build(state)
}

pub(in crate::view) fn icon_button(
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
        .fade_fill()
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
pub(in crate::view) fn ghost_hover_fill() -> Color {
    let accent = t().accent;
    if t().dark { wash(accent, 128) } else { accent }
}

/// 24px ghost icon button over a raw SVG path; `active` keeps the glyph at the foreground.
pub(in crate::view) fn ghost_svg_button(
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
        .fade_fill()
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

pub(in crate::view) fn small_button_with_icon(
    state: &State,
    label: &str,
    icon: AppIcon,
    key: &str,
    width: f32,
) -> El {
    let hovered = is_hovered(state, key);
    // `xs` with a leading glyph: `px-1.5` (6px sides), `gap-1` (4px) and a 12px icon.
    // Fitted and measured at the medium weight it is painted with.
    let medium = lumen_framework::FontWeight::Medium;
    let room = (width.max(24.0) - ICON_SM - 4.0 - 12.0).max(8.0);
    let mut shown = fit_text(label, FS_SMALL, room, false);
    let mut limit = room;
    while text_width_px_weight(&shown, FS_SMALL, medium) > room && limit > 8.0 {
        limit -= 2.0;
        shown = fit_text(label, FS_SMALL, limit, false);
    }
    let label_w = text_width_px_weight(&shown, FS_SMALL, medium) + 1.0;
    let color = if hovered { fg_text() } else { muted() };
    row()
        .button(key, label)
        .size(Size::Fixed(width.max(24.0)), Size::Fixed(24.0))
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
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
pub(in crate::view) fn msg_action_button(
    state: &State,
    key: String,
    label: &str,
    icon: AppIcon,
    shown: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    msg_action_button_toned(state, key, label, icon, shown, dim(), press)
}

/// [`msg_action_button`] with the glyph colour it shows at rest (the agent row's actions sit a
/// step paler than faint text, `text-chat-hint`).
pub(in crate::view) fn msg_action_button_toned(
    state: &State,
    key: String,
    label: &str,
    icon: AppIcon,
    shown: bool,
    idle: Color,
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
        .fade_fill()
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .child(El::icon(
            icons::svg(icon),
            ICON_MD,
            if hovered { t().accent_foreground } else { idle },
        ))
        .on_press(press)
}

/// One square 20px hover action used in compact hover pills; hidden controls keep their slot
/// while painting nothing and staying out of the focus order.
#[allow(
    clippy::too_many_arguments,
    reason = "icon button geometry is explicit at the call site"
)]
pub(in crate::view) fn icon_pill_button(
    state: &State,
    key: String,
    label: impl FnOnce() -> String,
    icon: AppIcon,
    size: f32,
    visible: bool,
    filled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = visible && is_hovered(state, &key);
    let base = if visible {
        row().button(key, label()).on_press(press)
    } else {
        row().focusable(false)
    };
    base.size(Size::Fixed(size), Size::Fixed(size))
        .fill(if !visible {
            Color::TRANSPARENT
        } else if filled || hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .child(El::icon(
            icons::svg(icon),
            (size * 0.7).round(),
            if !visible {
                Color::TRANSPARENT
            } else if filled || hovered {
                t().accent_foreground
            } else {
                fg_text()
            },
        ))
}

/// Tone of [`text_button`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::view) enum TextButtonTone {
    Primary,
    Outline,
    Ghost,
}

/// One width for buttons that sit in the same column: the widest label's, so stacked rows share
/// both edges whatever the language or state.
pub(in crate::view) fn column_width(labels: &[&str], width_of: impl Fn(&str) -> f32) -> f32 {
    labels
        .iter()
        .map(|label| width_of(label))
        .fold(0.0, f32::max)
}

/// Shared text button metrics: measured medium text, 12px symmetric side padding, minimum width.
pub(in crate::view) fn text_button_metrics(label: &str, font: f32, min_w: f32) -> (f32, f32) {
    let text_w = text_width_px_weight(label, font, lumen_framework::FontWeight::Medium) + 1.0;
    let width = (text_w + 24.0).ceil().max(min_w);
    (width, text_w)
}

/// Width of a compact `xs` button (24px tall): 12px text with 8px side padding, or 6px sides
/// around a 14px icon and its 6px gap.
pub(in crate::view) fn xs_button_width(label: &str, font: f32, with_icon: bool) -> f32 {
    let text_w = text_width_px_weight(label, font, lumen_framework::FontWeight::Medium);
    (text_w + if with_icon { 12.0 + 4.0 + 12.0 } else { 16.0 }).ceil()
}

impl TextButtonTone {
    /// The tone as a variant of the one button set.
    const fn variant(self) -> controls::ButtonVariant {
        match self {
            Self::Primary => controls::ButtonVariant::Primary,
            Self::Outline => controls::ButtonVariant::Outline,
            Self::Ghost => controls::ButtonVariant::Text,
        }
    }
}

/// The 24px form of [`controls::Button`], with an optional leading icon.
pub(in crate::view) fn xs_button(
    state: &State,
    key: &str,
    label: &str,
    tone: TextButtonTone,
    icon: Option<AppIcon>,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let mut spec = controls::ButtonSpec::new(key, label)
        .variant(tone.variant())
        .size(controls::ButtonSize::Sm24)
        .font(12.0)
        .width(xs_button_width(label, 12.0, icon.is_some()));
    if let Some(icon) = icon {
        spec = spec.icon(icon);
    }
    controls::Button::new(spec).on_press(on_press).build(state)
}

/// [`controls::Button`] at a caller's font, height and minimum width: exact-weight text
/// measurement, >=12px symmetric side padding, never clipped to the label.
#[allow(
    clippy::too_many_arguments,
    reason = "button metrics are explicit at the call site"
)]
pub(in crate::view) fn text_button(
    state: &State,
    key: &str,
    label: &str,
    tone: TextButtonTone,
    font: f32,
    height: f32,
    min_w: f32,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let (width, _) = text_button_metrics(label, font, min_w);
    let spec = controls::ButtonSpec::new(key, label)
        .variant(tone.variant())
        .font(font)
        .height(height)
        .width(width);
    controls::Button::new(spec).on_press(on_press).build(state)
}

/// Width of [`text_button_icon`] for `label`: icon, gap, symmetric padding and measured text.
pub(in crate::view) fn text_button_icon_metrics(label: &str, font: f32, min_w: f32) -> f32 {
    let text_w = text_width_px_weight(label, font, lumen_framework::FontWeight::Medium) + 1.0;
    (text_w + 14.0 + 6.0 + 24.0).ceil().max(min_w)
}

/// Responsive action group: one row when the measured widths and gaps fit, otherwise a vertical
/// stack of full-width rows. Returns the element and the height it occupies so cards can size
/// themselves instead of clipping a compressed button.
pub(in crate::view) fn responsive_actions(
    width: f32,
    gap: f32,
    row_h: f32,
    items: Vec<(f32, El)>,
) -> (El, f32) {
    let count = items.len() as f32;
    let needed = items.iter().map(|(w, _)| *w).sum::<f32>() + gap * (count - 1.0).max(0.0);
    if needed <= width {
        let mut row_el = row()
            .size(Size::Fixed(width), Size::Fixed(row_h))
            .align(Align::Center)
            .gap(gap);
        for (_, el) in items {
            row_el = row_el.child(el);
        }
        return (row_el, row_h);
    }
    let height = count * row_h + gap * (count - 1.0).max(0.0);
    let mut col_el = col().size(Size::Fixed(width), Size::Fixed(height)).gap(gap);
    for (_, el) in items {
        col_el = col_el.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(row_h))
                .align(Align::Center)
                .child(el),
        );
    }
    (col_el, height)
}

/// [`text_button`] with a leading icon: icon + gap + measured medium text, symmetric padding.
#[allow(
    clippy::too_many_arguments,
    reason = "button geometry is explicit at the call site"
)]
pub(in crate::view) fn text_button_icon(
    state: &State,
    key: &str,
    label: &str,
    icon: AppIcon,
    tone: TextButtonTone,
    font: f32,
    height: f32,
    min_w: f32,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let text_w = text_width_px_weight(label, font, lumen_framework::FontWeight::Medium) + 1.0;
    let icon_w = 14.0;
    let gap = 6.0;
    let pad_x = 12.0;
    let width = text_button_icon_metrics(label, font, min_w);
    let line_h = text_line_height(font, height);
    let hovered = is_hovered(state, key);
    let (fill, border, fg) = match tone {
        TextButtonTone::Primary => (
            if hovered {
                crate::theme_tokens::mix(t().primary, t().background, 90.0)
            } else {
                t().primary
            },
            t().primary,
            t().primary_foreground,
        ),
        TextButtonTone::Outline => (
            if hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            },
            t().border,
            fg_text(),
        ),
        TextButtonTone::Ghost => (
            if hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            },
            Color::TRANSPARENT,
            fg_text(),
        ),
    };
    row()
        .button(key.to_owned(), label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(height))
        .radius(8.0)
        .fill(fill)
        .fade_fill()
        .border(
            border,
            if tone == TextButtonTone::Ghost {
                0.0
            } else {
                1.0
            },
        )
        .padding(Edges::xy(pad_x, 0.0))
        .gap(gap)
        .align(Align::Center)
        .justify(Justify::Center)
        .on_press(on_press)
        .child(El::icon(icons::svg(icon), icon_w, fg))
        .child(
            El::text(label.to_owned(), font, fg)
                .medium()
                .size(Size::Fixed(text_w), Size::Fixed(line_h)),
        )
}

/// The 24x24 pointer target around a painted 20x20 chip (the reference's `size-5` button): the
/// chip keeps the reference look, the hit area keeps the 24px floor.
pub(in crate::view) fn hit_target(button: El, chip: El) -> El {
    button
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .center()
        .child(chip)
}
