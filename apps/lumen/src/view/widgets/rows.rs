//! Full-width rows: section header, disclosure header and picker choice.

use super::is_hovered;
use super::labels::fixed_label_semibold;
use super::press::Pressable;
use super::spacer;
use super::spinner::disclosure_chevron;
use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, slug, text_width_px};
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_CAPTION, FS_SMALL, HAIRLINE, ICON_MD, LINE_H_BODY,
    LINE_H_SMALL, PICKER_ROW_H, RADIUS_MD, RADIUS_PILL, ROW_DETAIL_H, ROW_H, SPACE_MD, SPACE_SM,
    SPACE_XS, TARGET_MIN, TextRole, accent, dim, disabled, edges, fg_text, muted, sidebar_surface,
    state_hover,
};

/// Sidebar section header: a 32px row with 8px above it (the sidebar's 4px stack gap plus 4px of
/// top padding); the title is 12px semibold in the muted tone at 80%.
pub(in crate::view) const SECTION_HEADER_H: f32 = CONTROL_LARGE;

pub(in crate::view) fn section_header(title: &str, right: &str) -> El {
    let group = TextRole::GroupTitle.style();
    let title_color = crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0);

    let mut key = String::with_capacity("section.".len() + title.len());
    key.push_str("section.");
    key.push_str(&slug(title));
    row()
        .key(key)
        .heading(2)
        .label(title)
        .size(Size::Grow(1.0), Size::Fixed(SECTION_HEADER_H))
        .padding(edges(SPACE_MD, SPACE_XS, SPACE_MD, 0.0))
        .align(Align::Center)
        .gap(SPACE_SM)
        .child(fixed_label_semibold(
            title,
            group.size,
            title_color,
            group.line,
        ))
        .child(spacer())
        .child(
            El::text(right, FS_CAPTION, dim())
                .fit_content()
                .height(Size::Fixed(LINE_H_SMALL)),
        )
}

/// Reasoning / tool-run header: 6px gaps, 14px faint glyph, a 13px faint label on a 20px line (a
/// 25px row) that turns to the foreground on hover. Only the reasoning row carries a trailing 14px
/// chevron: hidden until hover, always shown and rotated 90deg while open.
pub(in crate::view) const META_TOGGLE_H: f32 = CONTROL_COMPACT;

pub(in crate::view) fn meta_toggle(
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
        .control()
        .label(label)
        .checked(expanded)
        .focusable(true)
        .size(Size::Grow(1.0), Size::Fixed(META_TOGGLE_H))
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .gap(SPACE_SM)
        .align(Align::Center)
        .on_press(move |s: &mut State| s.toggle_details(detail_key.clone()))
        .child(El::icon(icons::svg(icon), ICON_MD, dim()))
        .child(
            El::text(label, FS_BODY, if hovered { fg_text() } else { dim() }).size(
                Size::Fixed(text_width_px(label, FS_BODY, false) + 1.0),
                Size::Fixed(LINE_H_BODY),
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

pub(in crate::view) fn choice_row<F: Fn(&mut State) + 'static>(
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
        fit_text(note, FS_SMALL, note_budget, false)
    };
    let note_w = if note.is_empty() {
        0.0
    } else {
        text_width_px(&note, FS_SMALL, false) + 1.0
    };
    let label_budget = (row_w - 64.0 - note_w).max(32.0);
    let label = fit_text(label, FS_BODY, label_budget, false);
    let label_w = text_width_px(&label, FS_BODY, false) + 1.0;
    let item = row()
        .key(key)
        .role("option")
        .control()
        .label(label.clone())
        .selected(selected)
        // Roving focus: `hovered` is the keyboard-active row, the only one in the focus order.
        .focusable(hovered)
        .size(Size::Grow(1.0), Size::Fixed(PICKER_ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, SPACE_XS))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(if selected {
            El::icon(icons::svg(AppIcon::Check), ICON_MD, t().text)
        } else {
            row().size(Size::Fixed(ICON_MD), Size::Fixed(ICON_MD))
        })
        .child(
            El::text(label, FS_BODY, fg_text())
                .size(Size::Fixed(label_w), Size::Fixed(LINE_H_BODY)),
        )
        .child(spacer())
        .child(
            El::text(note, FS_SMALL, if selected { t().text } else { dim() })
                .size(Size::Fixed(note_w.max(1.0)), Size::Fixed(LINE_H_SMALL)),
        )
        .on_press(action);
    // Menu row focus fill: black/8 in light mode, white/14 in dark mode.
    item.fill(if selected {
        t().selected
    } else if hovered {
        fg_u8(if t().dark { 36 } else { 20 })
    } else {
        Color::TRANSPARENT
    })
    .fade_fill()
}

/// One option of a single choice: a round mark, the label and an optional second line. The
/// caller keeps which option is `selected`.
#[allow(dead_code, reason = "the conversion groups add the call sites")]
pub(in crate::view) fn radio_row(
    state: &State,
    key: &str,
    label: &str,
    detail: Option<&str>,
    selected: bool,
    width: f32,
    press: impl Fn(&mut State) + 'static,
) -> El {
    radio(state, key, label, detail, selected, width, true).build(press)
}

/// A [`radio_row`] that cannot be chosen now: dimmed, out of the focus order, no press.
#[allow(dead_code, reason = "the conversion groups add the call sites")]
pub(in crate::view) fn radio_row_disabled(
    state: &State,
    key: &str,
    label: &str,
    detail: Option<&str>,
    selected: bool,
    width: f32,
) -> El {
    radio(state, key, label, detail, selected, width, false).build(|_| {})
}

struct Radio {
    pressable: Pressable,
    body: El,
    selected: bool,
}

impl Radio {
    fn build(self, press: impl Fn(&mut State) + 'static) -> El {
        self.pressable
            .build(self.body, press)
            .role("radio")
            .checked(self.selected)
    }
}

fn radio(
    state: &State,
    key: &str,
    label: &str,
    detail: Option<&str>,
    selected: bool,
    width: f32,
    enabled: bool,
) -> Radio {
    let tone = |color: Color| if enabled { color } else { disabled(color) };
    let height = if detail.is_some() {
        ROW_DETAIL_H
    } else {
        ROW_H
    };
    let text_w = (width - 2.0 * SPACE_MD - ICON_MD - SPACE_MD).max(TARGET_MIN);
    let mut mark = row()
        .size(Size::Fixed(ICON_MD), Size::Fixed(ICON_MD))
        .radius(RADIUS_PILL)
        .border(tone(if selected { accent() } else { muted() }), HAIRLINE)
        .center();
    if selected {
        mark = mark.child(
            row()
                .size(Size::Fixed(SPACE_SM), Size::Fixed(SPACE_SM))
                .radius(RADIUS_PILL)
                .fill(tone(accent())),
        );
    }
    let line = |text: &str, size: f32, color: Color, line: f32| {
        El::text(fit_text(text, size, text_w, false), size, tone(color))
            .size(Size::Fixed(text_w), Size::Fixed(line))
    };
    let mut words = col()
        .size(Size::Fixed(text_w), Size::Auto)
        .gap(0.0)
        .child(line(label, FS_BODY, fg_text(), LINE_H_BODY));
    if let Some(detail) = detail {
        words = words.child(line(detail, FS_SMALL, muted(), LINE_H_SMALL));
    }
    let body = row()
        .size(Size::Fixed(width), Size::Fixed(height))
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(mark)
        .child(words);
    let name = detail.map_or_else(|| label.to_owned(), |detail| format!("{label} · {detail}"));
    let rest = if enabled && is_hovered(state, key) {
        state_hover()
    } else {
        Color::TRANSPARENT
    };
    Radio {
        pressable: Pressable::new(key, name).enabled(enabled).rest(rest),
        body,
        selected,
    }
}
