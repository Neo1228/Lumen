//! Segmented controls and switches.

use crate::view::prelude::*;
use crate::view::theme::{fg_text, muted};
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
    let inner = (width - 6.0).max(1.0);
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
    6.0 + count * segment_row_height(small) + (count - 1.0).max(0.0) * 2.0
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
    let lines = segment_rows(options, group_w, small);
    let height = segment_group_height(options, group_w, small);
    let make_button = |state: &State, index: usize| -> El {
        let &(label, key, selected, value) = &options[index];
        let key = format!("{key_prefix}{key}");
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
            .fill(t().background)
            .border(t().border, 1.0)
            .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
            .padding(Edges::all(3.0))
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
        .fill(t().background)
        .border(t().border, 1.0)
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .padding(Edges::all(3.0))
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
