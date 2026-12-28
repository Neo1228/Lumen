//! Segmented controls and switches.

use crate::icons::{self, AppIcon};
use crate::view::prelude::*;
use crate::view::theme::{ICON_MD, RADIUS_MD, RADIUS_XS, fg_text, muted, over, wash};
use crate::view::widgets::is_hovered;

/// Segmented control (size `md`): an inline
/// `rounded-md border border-border bg-background/50 p-0.5` group of `px-3 py-1 text-sm`
/// `rounded-sm` options; active = `bg-accent text-accent-foreground font-medium`, idle =
/// `text-muted-foreground hover:text-foreground`.
fn segment_rows<T: Copy>(
    options: &[(&str, &str, bool, T)],
    width: f32,
    small: bool,
) -> Vec<Vec<usize>> {
    let inner = (width - 4.0).max(1.0);
    let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut used = 0.0f32;
    for (index, &(label, _, selected, _)) in options.iter().enumerate() {
        let w = segment_width(label, selected, small);
        if !rows[rows.len() - 1].is_empty() && used + w > inner {
            rows.push(Vec::new());
            used = 0.0;
        }
        used += w;
        if let Some(row) = rows.last_mut() {
            row.push(index);
        }
    }
    rows
}

/// The group's `bg-background/50` fill over whatever surface hosts it.
fn segment_group_fill() -> Color {
    let bg = t().background;
    wash(bg, 128)
}

fn segment_row_height(small: bool) -> f32 {
    let (_, _, height) = segment_metrics(small);
    height
}

/// Height a `segment_group` of `options` needs at `width`, wrapping onto extra lines when the
/// labels do not fit on one line.
pub(in crate::view) fn segment_group_height<T: Copy>(
    options: &[(&str, &str, bool, T)],
    width: f32,
    small: bool,
) -> f32 {
    let count = segment_rows(options, width, small).len() as f32;
    4.0 + count * segment_row_height(small) + (count - 1.0).max(0.0) * 2.0
}

/// Width a `segment_group` of `options` takes when every option sits on one line.
pub(in crate::view) fn segment_group_natural_width<T: Copy>(
    options: &[(&str, &str, bool, T)],
    small: bool,
) -> f32 {
    options
        .iter()
        .map(|&(label, _, selected, _)| segment_width(label, selected, small))
        .sum::<f32>()
        + 4.0
}

pub(in crate::view) fn segment_group<T: Copy + 'static>(
    state: &State,
    title: &str,
    options: &[(&str, &str, bool, T)],
    width: f32,
    key_prefix: &str,
    small: bool,
    action: fn(&mut State, T),
) -> El {
    segment_group_locked(state, title, options, width, key_prefix, small, action, &[])
}

/// [`segment_group`] with the options marked in `locked` dimmed and inert, for choices an
/// administrator does not allow.
#[allow(
    clippy::too_many_arguments,
    reason = "the group's arguments plus the lock of each option"
)]
pub(in crate::view) fn segment_group_locked<T: Copy + 'static>(
    state: &State,
    title: &str,
    options: &[(&str, &str, bool, T)],
    width: f32,
    key_prefix: &str,
    small: bool,
    action: fn(&mut State, T),
    locked: &[bool],
) -> El {
    let natural: f32 = options
        .iter()
        .map(|&(label, _, selected, _)| segment_width(label, selected, small))
        .sum::<f32>()
        + 4.0;
    let group_w = natural.min(width.max(natural.min(60.0)));
    // One `group` named by the setting; each option is a `radio` that is on when selected.
    let group_key = options
        .first()
        .map(|&(_, key, _, _)| format!("{key_prefix}{key}.group"))
        .unwrap_or_else(|| format!("{key_prefix}group"));
    let lines = segment_rows(options, group_w, small);
    let height = segment_group_height(options, group_w, small);
    let make_button = |state: &State, index: usize| -> El {
        let &(label, key, selected, value) = &options[index];
        let key = format!("{key_prefix}{key}");
        if locked.get(index).copied().unwrap_or(false) {
            return locked_segment(label, &key, selected, small);
        }
        let hovered = is_hovered(state, &key);
        segment_button(
            hovered,
            label,
            &key,
            selected,
            small,
            move |s: &mut State| {
                action(s, value);
            },
        )
    };
    if lines.len() == 1 {
        let mut group = row()
            .key(group_key)
            .role("group")
            .label(title.to_owned())
            .size(Size::Fixed(group_w), Size::Fixed(height))
            .fill(segment_group_fill())
            .border(t().border, 1.0)
            .radius(RADIUS_MD)
            .padding(Edges::all(2.0))
            .gap(0.0)
            .align(Align::Center);
        for &index in &lines[0] {
            group = group.child(make_button(state, index));
        }
        return group;
    }
    let mut group = col()
        .key(group_key)
        .role("group")
        .label(title.to_owned())
        .size(Size::Fixed(group_w), Size::Fixed(height))
        .fill(segment_group_fill())
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(2.0))
        .gap(2.0)
        .align(Align::Start);
    for line in lines {
        let mut line_row = row()
            .size(Size::Grow(1.0), Size::Fixed(segment_row_height(small)))
            .gap(0.0)
            .align(Align::Center);
        for index in line {
            line_row = line_row.child(make_button(state, index));
        }
        group = group.child(line_row);
    }
    group
}

/// Switch (`ui/switch.tsx`): a 36x20 pill track with a 14px thumb, the foreground colour when on
/// and a faint muted track when off. The 1px transparent border plus 2px padding of the CSS
/// box are folded into a 3px inset because Lumen does not spend layout space on borders.
pub(in crate::view) const SWITCH_W: f32 = 36.0;
const SWITCH_H: f32 = 20.0;
/// The pointer target around the 20px track (WCAG 2.5.8).
const SWITCH_TARGET_H: f32 = 24.0;
const SWITCH_INSET: f32 = 3.0;
const SWITCH_THUMB: f32 = 14.0;

fn switch_track_fill(on: bool, hovered: bool) -> Color {
    if on {
        t().foreground
    } else if hovered {
        crate::theme_tokens::mix(t().foreground, t().control_off, 10.0)
    } else {
        t().control_off
    }
}

pub(in crate::view) fn switch_control(
    state: &State,
    key: &str,
    label: &str,
    on: bool,
    action: fn(&mut State, bool),
) -> El {
    switch_control_with(state, key, label, on, action)
}

/// A disabled switch: dimmed track and thumb, no press handler, accessible disabled state.
pub(in crate::view) fn switch_control_disabled(
    state: &State,
    key: &str,
    label: &str,
    on: bool,
) -> El {
    let _ = state;
    let travel = SWITCH_W - 2.0 * SWITCH_INSET - SWITCH_THUMB;
    let foreground = t().foreground;
    // Clearly fainter than an enabled switch that is off.
    let dim_fg = wash(foreground, 56);
    let background = t().background;
    let thumb = row()
        .key(format!("{key}.thumb"))
        .size(Size::Fixed(SWITCH_THUMB), Size::Fixed(SWITCH_THUMB))
        .absolute(
            if on { travel } else { 0.0 },
            (SWITCH_H - 2.0 * SWITCH_INSET - SWITCH_THUMB) / 2.0,
        )
        .radius(SWITCH_THUMB / 2.0)
        .fill(wash(background, 200));
    let track = switch_track(key, dim_fg, thumb);
    switch_target(key, label, on, track).access(
        lumen_framework::AccessInfo::default()
            .with_disabled(true)
            .with_value(if on { "on" } else { "off" }),
    )
}

/// The painted pill inside the switch target.
fn switch_track(key: &str, fill: Color, thumb: El) -> El {
    row()
        .key(format!("{key}.track"))
        .size(Size::Fixed(SWITCH_W), Size::Fixed(SWITCH_H))
        .radius(SWITCH_H / 2.0)
        .fill(fill)
        .padding(Edges::xy(SWITCH_INSET, SWITCH_INSET))
        .child(thumb)
}

/// The keyed, named switch node: a 24px target centring the track.
fn switch_target(key: &str, label: &str, on: bool, track: El) -> El {
    row()
        .key(key)
        .role("switch")
        .label(label.to_owned())
        .checked(on)
        .size(Size::Fixed(SWITCH_W), Size::Fixed(SWITCH_TARGET_H))
        .radius(SWITCH_TARGET_H / 2.0)
        .center()
        .child(track)
}

/// [`switch_control`] whose change handler may capture (a switch per list entry).
pub(in crate::view) fn switch_control_with(
    state: &State,
    key: &str,
    label: &str,
    on: bool,
    action: impl Fn(&mut State, bool) + 'static,
) -> El {
    let hovered = is_hovered(state, key);
    // The thumb slides 16px (`translate-x-4`) on a spring that settles in about 150 ms: it is
    // absolute and keyed, so the runtime moves it between the two rests.
    let travel = SWITCH_W - 2.0 * SWITCH_INSET - SWITCH_THUMB;
    let thumb = row()
        .key(format!("{key}.thumb"))
        .size(Size::Fixed(SWITCH_THUMB), Size::Fixed(SWITCH_THUMB))
        .absolute(
            if on { travel } else { 0.0 },
            (SWITCH_H - 2.0 * SWITCH_INSET - SWITCH_THUMB) / 2.0,
        )
        .motion(lumen_framework::motion::SWITCH)
        .radius(SWITCH_THUMB / 2.0)
        .shadow(lumen_framework::Shadow::sm())
        .fill(t().background);
    let track = switch_track(key, switch_track_fill(on, hovered), thumb).fade_fill();
    switch_target(key, label, on, track)
        .focusable(true)
        .on_press(move |s: &mut State| action(s, !on))
}

/// `SettingsSegmentedControl` sizes: `md` is `px-3 text-sm`, `sm` is `px-2.5 py-0.5 text-xs`.
fn segment_metrics(small: bool) -> (f32, f32, f32) {
    if small {
        (12.0, 20.0, 24.0)
    } else {
        (14.0, 24.0, 28.0)
    }
}

pub(in crate::view) fn segment_width(label: &str, selected: bool, small: bool) -> f32 {
    let weight = if selected {
        lumen_framework::FontWeight::Medium
    } else {
        lumen_framework::FontWeight::Regular
    };
    let (size, pad, _) = segment_metrics(small);
    lumen_framework::render::measure_text_weight(label, size, false, weight).ceil() + pad
}

pub(in crate::view) fn segment_button(
    hovered: bool,
    label: &str,
    key: &str,
    selected: bool,
    small: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let (font, pad, height) = segment_metrics(small);
    let weight = if selected {
        lumen_framework::FontWeight::Medium
    } else {
        lumen_framework::FontWeight::Regular
    };
    let color = if selected {
        t().accent_foreground
    } else if hovered {
        fg_text()
    } else {
        muted()
    };
    let text_w = lumen_framework::render::measure_text_weight(label, font, false, weight).ceil();
    let mut button = row()
        .key(key)
        .role("radio")
        .label(label.to_owned())
        .checked(selected)
        .focusable(true)
        .size(Size::Fixed(text_w + pad), Size::Fixed(height))
        .radius(crate::theme_tokens::RADIUS_SM)
        .center()
        .on_press(action)
        .child(El::text(label.to_owned(), font, color).weight(weight).size(
            Size::Fixed(text_w + 1.0),
            Size::Fixed(if small { 16.0 } else { 20.0 }),
        ));
    if selected {
        button = button.fill(t().accent).fade_fill();
    }
    button
}

/// A segment that cannot be chosen: dimmed, not focusable, no press.
fn locked_segment(label: &str, key: &str, selected: bool, small: bool) -> El {
    let (font, pad, height) = segment_metrics(small);
    let weight = if selected {
        lumen_framework::FontWeight::Medium
    } else {
        lumen_framework::FontWeight::Regular
    };
    let color = if selected {
        t().accent_foreground
    } else {
        wash(t().muted_foreground, 110)
    };
    let text_w = lumen_framework::render::measure_text_weight(label, font, false, weight).ceil();
    let button = row()
        .key(key)
        .role("radio")
        .label(label.to_owned())
        .checked(selected)
        .access(lumen_framework::AccessInfo::default().with_disabled(true))
        .size(Size::Fixed(text_w + pad), Size::Fixed(height))
        .radius(crate::theme_tokens::RADIUS_SM)
        .center()
        .child(El::text(label.to_owned(), font, color).weight(weight).size(
            Size::Fixed(text_w + 1.0),
            Size::Fixed(if small { 16.0 } else { 20.0 }),
        ));
    if selected {
        button.fill(t().accent)
    } else {
        button
    }
}

/// A tick box (`ui/checkbox.tsx`: 16px, `rounded-[4px]`, primary when checked).
pub(in crate::view) fn checkbox(checked: bool, disabled: bool) -> El {
    let opacity = |c: Color| -> Color {
        if disabled {
            Color::rgba(c.r, c.g, c.b, (f32::from(c.a) * 0.5).round() as u8)
        } else {
            c
        }
    };
    let mut boxed = row()
        .size(Size::Fixed(16.0), Size::Fixed(16.0))
        .radius(RADIUS_XS)
        .shadow(lumen_framework::Shadow::xs())
        .center();
    if checked {
        boxed = boxed
            .fill(opacity(t().primary))
            .border(opacity(t().primary), 1.0)
            .child(El::icon(
                icons::svg(AppIcon::Check),
                ICON_MD,
                opacity(t().primary_foreground),
            ));
    } else {
        // An unchecked box is its border alone: 3:1 against the surface (WCAG 1.4.11).
        let border = wash(t().muted_foreground, 194);
        boxed = boxed
            .fill(opacity(t().background))
            .border(opacity(over(border, t().background)), 1.0);
    }
    boxed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_tokens::{set_dark, tokens};

    #[test]
    fn segment_metrics_follow_the_two_settings_sizes() {
        // sm: `px-2.5 py-0.5 text-xs` -> 12px text, 20px horizontal padding, 20px high.
        assert_eq!(segment_metrics(true), (12.0, 20.0, 24.0));
        // md: `px-3 py-1 text-sm` -> 14px text, 24px horizontal padding, 28px high.
        assert_eq!(segment_metrics(false), (14.0, 24.0, 28.0));
        // One 28px row wrapped in a 2px-padded `p-0.5` group (border folded into the padding).
        assert_eq!(
            segment_group_height(&[("A", "a", false, 0u8)], 400.0, false),
            32.0
        );
    }

    #[test]
    fn switch_follows_track_thumb_and_ink_tokens() {
        assert_eq!(SWITCH_W, 36.0);
        assert_eq!(SWITCH_H, 20.0);
        assert_eq!(SWITCH_INSET, 3.0);
        assert_eq!(SWITCH_THUMB, 14.0);
        set_dark(true);
        assert_eq!(switch_track_fill(true, false), tokens().foreground);
        assert_eq!(switch_track_fill(false, false), tokens().control_off);
        assert_ne!(switch_track_fill(false, true), tokens().control_off);
        set_dark(false);
        assert_eq!(switch_track_fill(true, false), tokens().foreground);
        assert_eq!(switch_track_fill(false, false), tokens().control_off);
        assert_eq!(segment_group_fill(), Color::rgba(255, 255, 255, 128));
        set_dark(true);
        assert_eq!(segment_group_fill(), Color::rgba(10, 10, 10, 128));
    }
}
