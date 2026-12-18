//! Segmented controls and switches.

use crate::view::prelude::*;
use crate::view::theme::{fg_text, muted};
use crate::view::widgets::is_hovered;

/// Segmented control (size `md`): an inline
/// `rounded-md border border-border bg-background/50 p-0.5` group of `px-3 py-1 text-sm`
/// `rounded-sm` options; active = `bg-accent text-accent-foreground font-medium`, idle =
/// `text-muted-foreground hover:text-foreground`.
pub(in crate::view) fn segment_group<T: Copy + 'static>(
    state: &State,
    title: &str,
    options: &[(&str, &str, bool, T)],
    width: f32,
    key_prefix: &str,
    small: bool,
    action: fn(&mut State, T),
) -> El {
    let natural: f32 = options
        .iter()
        .map(|&(label, _, selected, _)| segment_width(label, selected, small))
        .sum::<f32>()
        + 6.0;
    let group_w = natural.min(width.max(natural.min(60.0)));
    // One `group` named by the setting; each option is a `radio` that is on when selected.
    let group_key = options
        .first()
        .map(|&(_, key, _, _)| format!("{key_prefix}{key}.group"))
        .unwrap_or_else(|| format!("{key_prefix}group"));
    let mut group = row()
        .key(group_key)
        .role("group")
        .label(title.to_owned())
        .size(
            Size::Fixed(group_w),
            Size::Fixed(if small { 26.0 } else { 34.0 }),
        )
        .fill(t().background)
        .border(t().border, 1.0)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .padding(Edges::all(3.0))
        .gap(0.0)
        .align(Align::Center);
    for &(label, key, selected, value) in options {
        let key = format!("{key_prefix}{key}");
        let hovered = is_hovered(state, &key);
        group = group.child(segment_button(
            hovered,
            label,
            &key,
            selected,
            small,
            move |s: &mut State| {
                action(s, value);
            },
        ));
    }
    group
}

/// Switch: a 32x18 pill track with a 16px thumb, `bg-primary` when on and
/// `bg-input` when off.
pub(in crate::view) fn switch_control(
    state: &State,
    key: &str,
    label: &str,
    on: bool,
    action: fn(&mut State, bool),
) -> El {
    let _ = state;
    let track = if on { t().primary } else { t().input };
    let thumb = row()
        .size(Size::Fixed(16.0), Size::Fixed(16.0))
        .radius(8.0)
        .fill(if on {
            t().primary_foreground
        } else {
            t().foreground
        });
    row()
        .key(key)
        .role("switch")
        .label(label.to_owned())
        .checked(on)
        .focusable(true)
        .size(Size::Fixed(32.0), Size::Fixed(18.0))
        .radius(9.0)
        .fill(track)
        .padding(Edges::xy(1.0, 1.0))
        .align(Align::Center)
        .justify(if on { Justify::End } else { Justify::Start })
        .on_press(move |s: &mut State| action(s, !on))
        .child(thumb)
}

/// `SettingsSegmentedControl` sizes: `md` is `px-3 text-sm`, `sm` is `px-2.5 py-0.5 text-xs`.
fn segment_metrics(small: bool) -> (f32, f32, f32) {
    if small {
        (12.0, 20.0, 20.0)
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
    lumen_framework::render::measure_text_weight(label, size, false, weight) + pad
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
    let text_w = lumen_framework::render::measure_text_weight(label, font, false, weight);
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
        button = button.fill(t().accent);
    }
    button
}
