//! Shared leaf widgets: buttons, section headers, scroll thumbs, labels, hairlines and spacers.

pub(in crate::view) mod blob;
pub(in crate::view) mod chip;
pub(in crate::view) mod controls;
pub(in crate::view) mod drag;
pub(in crate::view) mod enter;
pub(in crate::view) mod feedback;
pub(in crate::view) mod forms;
pub(in crate::view) mod keys;
pub(in crate::view) mod menu;
mod overlay;
pub(in crate::view) mod press;
mod segmented;
mod shadow;
mod spinner;
mod states;
pub(in crate::view) mod surfaces;
pub(in crate::view) mod tooltip;

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, slug, text_width_px, text_width_px_weight};
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, ICON_MD, ICON_SM, PICKER_ROW_H, RADIUS_MD,
    RADIUS_SM, dim, edges, fg_text, muted, sidebar_surface, wash,
};

pub(super) use forms::input_frame;
pub(super) use overlay::{
    dialog_surface, drop_shadow, lift, modal_overlay, overlay_root, pane_focus_rim,
    popover_surface, scrim, workspace_reveal_glow,
};
pub(super) use segmented::{
    checkbox, segment_group, segment_group_height, segment_group_locked,
    segment_group_natural_width, switch_control, switch_control_disabled, switch_control_with,
};
pub(super) use spinner::{disclosure_chevron, loading_spinner, progress_fill, working_spinner};
pub(super) use states::{empty_state, loading_pane, loading_row, panel_note};
pub(super) use surfaces::{DialogScaffold, group_card, shadow_card};

/// A dashed rectangle outline built from absolute 1px/2px edge segments. Used where the
/// reference asks for `border-dashed` (empty shortcut state, folder-drop target ring) without a
/// dashed SDF border primitive.
pub(in crate::view) fn dashed_outline(
    width: f32,
    height: f32,
    radius: f32,
    thickness: f32,
    color: Color,
) -> El {
    let dash: f32 = if thickness >= 2.0 { 6.0 } else { 4.0 };
    let gap = dash;
    let inset = radius.min(width / 2.0).min(height / 2.0);
    let mut outline = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(0.0, 0.0);
    let mut x = inset;
    while x + thickness <= width - inset {
        let w = dash.min(width - inset - x);
        outline = outline.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(thickness))
                .absolute(x, 0.0)
                .fill(color),
        );
        outline = outline.child(
            row()
                .size(Size::Fixed(w), Size::Fixed(thickness))
                .absolute(x, height - thickness)
                .fill(color),
        );
        x += dash + gap;
    }
    let mut y = inset;
    while y + thickness <= height - inset {
        let h = dash.min(height - inset - y);
        outline = outline.child(
            row()
                .size(Size::Fixed(thickness), Size::Fixed(h))
                .absolute(0.0, y)
                .fill(color),
        );
        outline = outline.child(
            row()
                .size(Size::Fixed(thickness), Size::Fixed(h))
                .absolute(width - thickness, y)
                .fill(color),
        );
        y += dash + gap;
    }
    outline
}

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
        .fill(wash(m, alpha))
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
    // The label is painted medium: fit and measure it at the widest weight.
    let shown = fit_text(label, FS_SMALL, (width.max(24.0) - 8.0).max(8.0), true);
    let label_w = text_width_px(&shown, FS_SMALL, true) + 1.0;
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
pub(super) fn ghost_hover_fill() -> Color {
    let accent = t().accent;
    if t().dark { wash(accent, 128) } else { accent }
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

/// Quick Open footer keycap: an 18px pill in the muted tone with 10px medium text.
pub(super) fn keycap(key: &str) -> El {
    keys::key_cap(key, keys::KeyStyle::pill())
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
pub(super) fn msg_action_button(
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
pub(super) fn msg_action_button_toned(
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
        row_el = row_el.child(disclosure_chevron(
            format!("{key}.chevron"),
            expanded,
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
    let item = row()
        .key(key)
        .role("option")
        .label(label.clone())
        .selected(selected)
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
    // Menu row focus fill: black/8 in light mode, white/14 in dark mode.
    item.fill(if selected {
        t().accent
    } else if hovered {
        fg_u8(if t().dark { 36 } else { 20 })
    } else {
        Color::TRANSPARENT
    })
    .fade_fill()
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
    /// Pointer feedback for a hand-built pressable: a wash over the element's own fill while
    /// its key is hovered. Call it after `key` and `fill`.
    fn hover_wash(self, state: &State) -> Self;
}

impl ElExt for El {
    fn then_if(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }

    fn button(self, key: impl Into<String>, label: impl Into<String>) -> Self {
        self.key(key).role("button").label(label).focusable(true)
    }

    fn hover_wash(self, state: &State) -> Self {
        if !self
            .key
            .as_deref()
            .is_some_and(|key| is_hovered(state, key))
        {
            return self;
        }
        let wash = fg_u8(ALPHA_HOVER);
        let fill = match self.style.fill {
            Some(base) if base.a == u8::MAX => crate::view::theme::over(wash, base),
            Some(base) if base.a > 0 => {
                Color::rgba(base.r, base.g, base.b, base.a.saturating_add(ALPHA_HOVER))
            }
            _ => wash,
        };
        self.fill(fill)
    }
}

pub(super) fn spacer() -> El {
    row().size(Size::Grow(1.0), Size::Grow(1.0))
}

pub(super) fn blank(height: f32) -> El {
    row().size(Size::Grow(1.0), Size::Fixed(height))
}

/// A cell of the worker dock dot grid (`worker-dock-dot-grid`): nine 2x2 dots in a 3x3 grid
/// with 1px gaps, each running the 2 s `worker-dock-dot-wave` opacity .3 <-> .9, offset by
/// 250 ms * (row + col). Reduced motion holds the dots at .9.
pub(super) fn worker_dock_dot_grid(color: Color) -> El {
    let mut grid = col().size(Size::Fixed(11.0), Size::Fixed(11.0)).gap(1.0);
    for row_i in 0..3u32 {
        let mut dot_row = row().size(Size::Grow(1.0), Size::Fixed(3.0)).gap(1.0);
        for col_i in 0..3u32 {
            let delay = 250.0 * f32::from((row_i + col_i) as u16);
            dot_row = dot_row.child(
                row()
                    .size(Size::Fixed(3.0), Size::Fixed(3.0))
                    .fill(color)
                    .radius(1.5)
                    .pulse_wave(delay / 2000.0),
            );
        }
        grid = grid.child(dot_row);
    }
    grid
}

/// Regular label sized to its measured width (+1px slack) and fixed height `h`.
pub(super) fn fixed_label(text: &str, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color).size(
        Size::Fixed(text_width_px(text, size, false)),
        Size::Fixed(h),
    )
}

/// Medium-weight label measured at its medium width (matches the painted run).
pub(super) fn fixed_label_medium(text: &str, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color).medium().size(
        Size::Fixed(text_width_px_weight(
            text,
            size,
            lumen_framework::FontWeight::Medium,
        )),
        Size::Fixed(h),
    )
}

/// Width of a [`badge_pill`], measured with the weight it paints and symmetric padding.
#[allow(
    clippy::too_many_arguments,
    reason = "pill geometry is explicit at the call site"
)]
pub(in crate::view) fn badge_pill_width(
    label: &str,
    font: f32,
    medium: bool,
    pad_x: f32,
    dot: bool,
) -> f32 {
    let text_w = if medium {
        text_width_px_weight(label, font, lumen_framework::FontWeight::Medium) + 1.0
    } else {
        text_width_px(label, font, false) + 1.0
    };
    let dot_w = if dot { 6.0 + 6.0 } else { 0.0 };
    (text_w + dot_w + 2.0 * pad_x).ceil()
}

/// Shared compact pill/badge: measured text in a fixed-height row with symmetric horizontal
/// padding and vertical centring, optional leading 6px dot and hairline border.
#[allow(clippy::too_many_arguments, reason = "shared badge geometry")]
pub(in crate::view) fn badge_pill(
    label: &str,
    font: f32,
    medium: bool,
    fg: Color,
    fill: Color,
    border: Option<(Color, f32)>,
    pad_x: f32,
    height: f32,
    radius: f32,
    dot: Option<Color>,
) -> El {
    let has_dot = dot.is_some();
    let total_w = badge_pill_width(label, font, medium, pad_x, has_dot);
    badge_pill_sized(
        label, font, medium, fg, fill, border, pad_x, height, radius, total_w, dot,
    )
}

/// [`badge_pill`] at an explicit width; the caller fits `label` into `width - 2*pad_x`.
#[allow(clippy::too_many_arguments, reason = "shared badge geometry")]
pub(in crate::view) fn badge_pill_sized(
    label: &str,
    font: f32,
    medium: bool,
    fg: Color,
    fill: Color,
    border: Option<(Color, f32)>,
    pad_x: f32,
    height: f32,
    radius: f32,
    width: f32,
    dot: Option<Color>,
) -> El {
    let has_dot = dot.is_some();
    let total_w = width;
    let text_w = if medium {
        text_width_px_weight(label, font, lumen_framework::FontWeight::Medium) + 1.0
    } else {
        text_width_px(label, font, false) + 1.0
    };
    let line_h = text_line_height(font, height);
    let mut row_el = row()
        .size(Size::Fixed(total_w), Size::Fixed(height))
        .radius(radius)
        .fill(fill)
        .padding(Edges::xy(pad_x, 0.0))
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(if has_dot { 6.0 } else { 0.0 });
    if let Some((border_color, border_w)) = border {
        row_el = row_el.border(border_color, border_w);
    }
    if let Some(dot_color) = dot {
        row_el = row_el.child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .radius(3.0)
                .fill(dot_color),
        );
    }
    let mut text_el =
        El::text(label.to_owned(), font, fg).size(Size::Fixed(text_w), Size::Fixed(line_h));
    if medium {
        text_el = text_el.medium();
    }
    row_el.child(text_el)
}

/// Compact glyph badge (`rounded-full border px-2 py-0.5 text-[10px] font-medium`): optional
/// leading icon plus medium text fitted to `max_w`, all centred with symmetric padding.
#[allow(clippy::too_many_arguments, reason = "shared badge geometry")]
pub(in crate::view) fn badge_pill_glyph(
    label: &str,
    font: f32,
    glyph: Option<(&'static str, Color)>,
    fg: Color,
    fill: Color,
    border: Option<(Color, f32)>,
    pad_x: f32,
    height: f32,
    radius: f32,
    max_w: f32,
) -> El {
    let glyph_w = if glyph.is_some() { 12.0 + 4.0 } else { 0.0 };
    let room = (max_w - 2.0 * pad_x - glyph_w).max(12.0);
    let shown = fit_text(label, font, room, true);
    let text_w = text_width_px_weight(&shown, font, lumen_framework::FontWeight::Medium) + 1.0;
    let mut el = row()
        .size(
            Size::Fixed(text_w + glyph_w + 2.0 * pad_x),
            Size::Fixed(height),
        )
        .fill(fill)
        .radius(radius)
        .padding(Edges::xy(pad_x, 0.0))
        .gap(if glyph.is_some() { 4.0 } else { 0.0 })
        .align(Align::Center)
        .justify(Justify::Center);
    if let Some((border_color, border_w)) = border {
        el = el.border(border_color, border_w);
    }
    if let Some((key, color)) = glyph {
        el = el.child(El::icon(key, 12.0, color));
    }
    el.child(
        El::text(shown, font, fg)
            .medium()
            .size(Size::Fixed(text_w), Size::Fixed((font * 1.4).ceil())),
    )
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

/// Width of a compact `xs` button (24px tall): 12px text, 6px side padding with a 12px icon and
/// 4px gap, 8px side padding without an icon.
pub(in crate::view) fn xs_button_width(label: &str, font: f32, with_icon: bool) -> f32 {
    let text_w = text_width_px_weight(label, font, lumen_framework::FontWeight::Medium);
    (text_w + if with_icon { 12.0 + 4.0 + 12.0 } else { 16.0 }).ceil()
}

/// Compact `xs` button matching the reference `size="xs"` control: 24px tall, radius 6, measured
/// medium text centred vertically in its 17px line box.
pub(in crate::view) fn xs_button(
    state: &State,
    key: &str,
    label: &str,
    tone: TextButtonTone,
    icon: Option<AppIcon>,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    const FONT: f32 = 12.0;
    const HEIGHT: f32 = 24.0;
    let font_h = (FONT * 1.35).ceil();
    let text_w = text_width_px_weight(label, FONT, lumen_framework::FontWeight::Medium);
    let width = xs_button_width(label, FONT, icon.is_some());
    let pad_x = if icon.is_some() { 6.0 } else { 8.0 };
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
            if hovered { fg_text() } else { muted() },
        ),
    };
    let mut button = row()
        .button(key.to_owned(), label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(HEIGHT))
        .radius(6.0)
        .fill(fill)
        .border(
            border,
            if tone == TextButtonTone::Ghost {
                0.0
            } else {
                1.0
            },
        )
        .padding(Edges::xy(pad_x, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .on_press(on_press);
    if let Some(icon) = icon {
        button = button.child(El::icon(icons::svg(icon), 12.0, fg));
    }
    button.child(
        El::text(label.to_owned(), FONT, fg)
            .medium()
            .size(Size::Fixed(text_w), Size::Fixed(font_h)),
    )
}

/// Shared text button: exact-weight text measurement, >=12px symmetric horizontal padding,
/// full-height vertical centring, fixed line box and never clipped to the label.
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
    let (width, text_w) = text_button_metrics(label, font, min_w);
    let pad_x = 12.0;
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
        .border(
            border,
            if tone == TextButtonTone::Ghost {
                0.0
            } else {
                1.0
            },
        )
        .padding(Edges::xy(pad_x, 0.0))
        .align(Align::Center)
        .justify(Justify::Center)
        .on_press(on_press)
        .child(
            El::text(label.to_owned(), font, fg)
                .medium()
                .size(Size::Fixed(text_w), Size::Fixed(line_h)),
        )
}

/// Line box for a single-line text control: clamped to the 1.3–1.7 font ratio band and never
/// taller than the control box, so vertical centring leaves equal slack above and below.
pub(in crate::view) fn text_line_height(font: f32, box_h: f32) -> f32 {
    let lo = (font * 1.3).ceil();
    let hi = (font * 1.7).floor().max(lo);
    ((font * 1.45).ceil().clamp(lo, hi))
        .min(box_h)
        .max(lo.min(box_h))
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

/// Shared quoted-prompt card used by Settings "Try it" sections: wrapped text lines beside a
/// trailing action icon, vertically centred with symmetric padding and no border slack.
#[allow(
    clippy::too_many_arguments,
    reason = "card geometry is explicit at the call site"
)]
pub(in crate::view) fn prompt_card(
    lines: &[String],
    font: f32,
    line_h: f32,
    pad_x: f32,
    pad_y: f32,
    fill: Color,
    border: Color,
    trailing: El,
) -> El {
    let text_h = line_h * lines.len().max(1) as f32;
    let content_h = text_h.max(24.0);
    let mut text = col()
        .size(Size::Grow(1.0), Size::Fixed(text_h))
        .justify(Justify::Center);
    for line in lines {
        text = text.child(fixed_label(line, font, fg_text(), line_h));
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(content_h + 2.0 * pad_y))
        .align(Align::Center)
        .gap(8.0)
        .radius(8.0)
        .padding(Edges::xy(pad_x, pad_y))
        .fill(fill)
        .border(border, 1.0)
        .child(text)
        .child(trailing)
}

/// Label sized from the face it is painted with. `measure_bold` is kept for call-site
/// compatibility; the width always follows `weight`.
pub(super) fn sized_label(
    text: impl Into<String>,
    size: f32,
    color: Color,
    h: f32,
    weight: lumen_framework::FontWeight,
    _measure_bold: bool,
) -> El {
    let text = text.into();
    let width = text_width_px_weight(&text, size, weight) + 1.0;
    El::text(text, size, color)
        .weight(weight)
        .size(Size::Fixed(width), Size::Fixed(h))
}

/// Semibold label measured at semibold width.
pub(super) fn fixed_label_semibold(text: &str, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color)
        .semibold()
        .size(Size::Fixed(text_width_px(text, size, true)), Size::Fixed(h))
}

/// The 24x24 pointer target around a painted 20x20 chip (the reference's `size-5` button): the
/// chip keeps the reference look, the hit area keeps the 24px floor.
pub(in crate::view) fn hit_target(button: El, chip: El) -> El {
    button
        .size(Size::Fixed(24.0), Size::Fixed(24.0))
        .center()
        .child(chip)
}

#[cfg(test)]
mod align_tests {
    use super::*;
    use crate::theme_tokens::set_dark;

    #[test]
    fn badge_pill_has_symmetric_padding_and_measured_text() {
        set_dark(true);
        let pill = badge_pill(
            "Beta",
            10.0,
            true,
            fg_text(),
            Color::TRANSPARENT,
            None,
            5.0,
            16.0,
            4.0,
            None,
        );
        assert_eq!(pill.style.align, Align::Center);
        assert_eq!(pill.style.justify, Justify::Center);
        assert_eq!(pill.style.padding.left, 5.0);
        assert_eq!(pill.style.padding.right, 5.0);
        assert_eq!(pill.style.padding.top, 0.0);
        assert_eq!(pill.style.padding.bottom, 0.0);
        let Size::Fixed(w) = pill.style.width else {
            panic!("pill width fixed");
        };
        let Size::Fixed(h) = pill.style.height else {
            panic!("pill height fixed");
        };
        assert_eq!(w, badge_pill_width("Beta", 10.0, true, 5.0, false));
        let child = &pill.children[0];
        let Size::Fixed(child_w) = child.style.width else {
            panic!("text width fixed");
        };
        let Size::Fixed(child_h) = child.style.height else {
            panic!("text height fixed");
        };
        assert!((child_w + 2.0 * 5.0 - w).abs() <= 1.0);
        let ratio = child_h / 10.0;
        assert!((1.3..=1.7).contains(&ratio), "line-height ratio {ratio}");
        assert!(child_h <= h);
    }

    #[test]
    fn text_button_reserves_equal_padding_and_fits_content() {
        for (label, font, min_w) in [
            ("Add site", 13.0, 64.0),
            ("Import", 13.0, 64.0),
            ("Re-import", 13.0, 64.0),
        ] {
            let (w, text_w) = text_button_metrics(label, font, min_w);
            assert!(w >= min_w);
            assert!(
                w - text_w >= 24.0 - 0.01,
                "{label}: width {w} text {text_w}"
            );
            assert!((w - text_w - 24.0).abs() <= 1.0 || w == min_w);
        }
    }

    #[test]
    fn responsive_actions_stacks_when_measured_widths_do_not_fit() {
        let make = || {
            vec![
                (88.0, row().size(Size::Fixed(88.0), Size::Fixed(28.0))),
                (64.0, row().size(Size::Fixed(64.0), Size::Fixed(28.0))),
            ]
        };
        let (_, wide_h) = responsive_actions(200.0, 6.0, 28.0, make());
        assert_eq!(wide_h, 28.0);
        let (_, narrow_h) = responsive_actions(120.0, 6.0, 28.0, make());
        assert_eq!(narrow_h, 62.0);
    }

    #[test]
    fn shared_controls_keep_four_sided_padding_and_line_height() {
        set_dark(true);
        let pill = badge_pill_sized(
            "Beta",
            10.0,
            true,
            fg_text(),
            Color::TRANSPARENT,
            None,
            5.0,
            16.0,
            4.0,
            40.0,
            None,
        );
        assert_eq!(pill.style.padding.left, pill.style.padding.right);
        assert_eq!(pill.style.align, Align::Center);
        assert_eq!(pill.style.justify, Justify::Center);
        let Size::Fixed(h) = pill.style.height else {
            panic!("height");
        };
        let Size::Fixed(label_h) = pill.children[0].style.height else {
            panic!("label height");
        };
        assert!(label_h <= h);
        assert!((0.0..=(h - label_h) / 2.0 + 0.01).contains(&0.0));
        for (font, box_h) in [(10.0, 16.0), (12.0, 28.0), (14.0, 32.0)] {
            let line_h = text_line_height(font, box_h);
            let ratio = line_h / font;
            assert!((1.3..=1.7).contains(&ratio), "{font}/{box_h}: {ratio}");
            assert!(line_h <= box_h);
        }
    }
}
