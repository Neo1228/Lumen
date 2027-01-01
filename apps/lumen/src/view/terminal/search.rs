//! The find bar of the terminal.

use super::*;
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::theme::{SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_LARGE};

pub(super) const SEARCH_W: f32 = 340.0;

/// Query text size in the find card.
pub(super) const SEARCH_TEXT: f32 = 14.0;

/// Lucide `case-sensitive` and `regex`, the find bar's option toggles.
pub(super) const CASE_SENSITIVE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m3 15 4-8 4 8"/><path d="M4 13h6"/><circle cx="18" cy="12" r="3"/><path d="M21 9v6"/></svg>"#;

pub(super) const REGEX_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3v10"/><path d="m12.67 5.5 8.66 5"/><path d="m12.67 10.5 8.66-5"/><path d="M9 17a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v2a2 2 0 0 0 2 2h2a2 2 0 0 0 2-2v-2z"/></svg>"#;

pub(super) const SEARCH_H: f32 = CONTROL_LARGE;

/// The find bar, floating at the top right of the grid (it never resizes the PTY).
pub(super) fn search_bar(state: &State, bar: &SearchBarView, card_w: f32, key_prefix: &str) -> El {
    let max_w = (card_w - 16.0).max(140.0);
    let width = SEARCH_W.min(max_w);
    let x = (card_w - width - 8.0).max(8.0);
    let page = crate::theme_tokens::terminal_bg();
    let show_all = width >= 400.0;
    let show_summary = width >= 320.0;
    let mut controls_w = 24.0 * 5.0 + 2.0;
    let mut controls_n = 7.0;
    if show_all {
        controls_w += 40.0;
        controls_n += 1.0;
    }
    if show_summary {
        controls_w += 56.0;
        controls_n += 1.0;
    }
    let field_w = (width - 12.0 - controls_w - 4.0 * controls_n).max(64.0);
    let query_shown = fit_text(&bar.query, SEARCH_TEXT, field_w - 12.0, false);
    let caret_x = if query_shown.chars().count() < bar.query.chars().count() {
        None
    } else {
        let before: String = bar.query.chars().take(bar.caret).collect();
        Some(text_width_px(&before, SEARCH_TEXT, false))
    };
    let mut field = row()
        .key(format!("{key_prefix}terminal.search.field"))
        .role("searchbox")
        .label(tr("terminal.find_in_terminal"))
        .size(Size::Fixed(field_w), Size::Fixed(CONTROL_COMPACT))
        .padding(Edges::xy(SPACE_SM, 0.0))
        .align(Align::Center);
    field = if bar.query.is_empty() {
        let placeholder = fit_text(
            &tr("terminal_browser.search.placeholder"),
            SEARCH_TEXT,
            field_w - 12.0,
            false,
        );
        let placeholder_w = text_width_px(&placeholder, SEARCH_TEXT, false) + 2.0;
        field.child(
            El::text(placeholder, SEARCH_TEXT, muted())
                .size(Size::Fixed(placeholder_w), Size::Fixed(LINE_H_SMALL)),
        )
    } else {
        field.child(
            El::text(query_shown, SEARCH_TEXT, t().text)
                .size(Size::Fixed(field_w - 12.0), Size::Fixed(LINE_H_SMALL)),
        )
    };
    if bar.focused
        && let Some(caret_x) = caret_x
    {
        field = field.child(rule(6.0 + half_px(caret_x), 4.0, 1.0, 18.0, t().text));
    }
    let summary = fit_text(&bar.summary, FS_CAPTION, 56.0, false);
    row()
        .key(format!("{key_prefix}terminal.search"))
        .role("search")
        .label(tr("terminal.search_aria"))
        .size(Size::Fixed(width), Size::Fixed(SEARCH_H))
        .absolute(x, 8.0)
        .layer(2)
        .fill(over(t().surface_raised, page))
        .border(over(t().border, page), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(field)
        .child(
            search_toggle(
                state,
                CASE_SENSITIVE_SVG,
                &format!("{key_prefix}terminal.search.case"),
                &tr("terminal_browser.search.case"),
                bar.case_sensitive,
            )
            .on_press(|s: &mut State| s.terminal_search_toggle_case()),
        )
        .child(
            search_toggle(
                state,
                REGEX_SVG,
                &format!("{key_prefix}terminal.search.regex"),
                &tr("terminal_browser.search.regex"),
                bar.regex,
            )
            .on_press(|s: &mut State| s.terminal_search_toggle_regex()),
        )
        .then_if(show_all, |row_el| {
            row_el.child(search_text_toggle(
                state,
                &format!("{key_prefix}terminal.search.all_tabs"),
                &tr("terminal.search.all_tabs"),
                &tr("terminal.search.all_tabs_aria"),
                bar.all_tabs,
            ))
        })
        .then_if(show_summary, |row_el| {
            row_el.child(
                El::text(summary, FS_CAPTION, muted())
                    .key(format!("{key_prefix}terminal.search.summary"))
                    .size(Size::Fixed(56.0), Size::Fixed(LINE_H_SMALL)),
            )
        })
        .child(search_divider(page))
        .child(
            icon_button(
                state,
                AppIcon::ChevronUp,
                &format!("{key_prefix}terminal.search.prev"),
                &tr("terminal.prev_match"),
                ICON_MD,
                muted(),
            )
            .on_press(|s: &mut State| s.terminal_search_step(false)),
        )
        .child(
            icon_button(
                state,
                AppIcon::ChevronDown,
                &format!("{key_prefix}terminal.search.next"),
                &tr("terminal.next_match"),
                ICON_MD,
                muted(),
            )
            .on_press(|s: &mut State| s.terminal_search_step(true)),
        )
        .child(search_divider(page))
        .child(
            icon_button(
                state,
                AppIcon::Close,
                &format!("{key_prefix}terminal.search.close"),
                &tr("terminal.close_find"),
                ICON_SM,
                muted(),
            )
            .on_press(|s: &mut State| s.terminal_search_close()),
        )
}

/// A 1px vertical rule separating control groups in the find bar.
pub(super) fn search_divider(base: Color) -> El {
    row()
        .size(Size::Fixed(1.0), Size::Fixed(LINE_H_SMALL))
        .fill(over(t().border, base))
}

/// A labelled toggle of the find bar that keeps the accent fill while on.
pub(super) fn search_text_toggle(
    state: &State,
    key: &str,
    text: &str,
    label: &str,
    on: bool,
) -> El {
    let hovered = is_hovered(state, key);
    let filled = on || hovered;
    crate::view::widgets::press::Pressable::new(key, label)
        .rest(if filled {
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .checked(on)
                .size(Size::Fixed(40.0), Size::Fixed(CONTROL_COMPACT))
                .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                .center()
                .child(El::text(
                    text,
                    FS_CAPTION,
                    if filled { t().text } else { muted() },
                )),
            |s: &mut State| s.terminal_search_toggle_all_tabs(),
        )
}

/// An option toggle of the find bar: a 24px icon button that keeps the accent fill while on.
pub(super) fn search_toggle(
    state: &State,
    svg: &'static str,
    key: &str,
    label: &str,
    on: bool,
) -> El {
    let hovered = is_hovered(state, key);
    let filled = on || hovered;
    crate::view::widgets::press::Pressable::new(key, label)
        .frame(row())
        .checked(on)
        .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
        .fill(if filled {
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
        .center()
        .child(El::icon(
            svg,
            ICON_MD,
            if filled { t().text } else { muted() },
        ))
}
