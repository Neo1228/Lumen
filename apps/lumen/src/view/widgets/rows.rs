//! Full-width rows: section header, disclosure header and picker choice.

use super::labels::fixed_label_semibold;
use super::spacer;
use super::spinner::disclosure_chevron;
use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::{fit_text, slug, text_width_px};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_TINY, ICON_MD, PICKER_ROW_H, RADIUS_MD, TextRole, dim, edges, fg_text,
    muted, sidebar_surface,
};

/// Sidebar section header: `h-8 mt-2 px-2` row (the sidebar's 4px stack gap plus
/// 4px of top padding makes the `mt-2`), title `pl-2 text-xs font-semibold text-muted-foreground/80`.
pub(in crate::view) const SECTION_HEADER_H: f32 = 36.0;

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
        .padding(edges(8.0, 4.0, 8.0, 0.0))
        .align(Align::Center)
        .gap(6.0)
        .child(fixed_label_semibold(
            title,
            group.size,
            title_color,
            group.line,
        ))
        .child(spacer())
        .child(
            El::text(right, FS_TINY, dim())
                .fit_content()
                .height(Size::Fixed(15.0)),
        )
}

/// Reasoning / tool-run header:
/// `min-h-6 py-0.5 gap-1.5 rounded-md`, 14px faint glyph, `text-sm leading-relaxed` (13px on a
/// 21px line, so a 25px row) faint label that turns to the foreground on hover. Only the reasoning
/// row carries a trailing 14px chevron (`NativeChatReasoningChevron`): hidden until hover, always
/// shown and rotated 90deg while open.
pub(in crate::view) const META_TOGGLE_H: f32 = 25.0;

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
