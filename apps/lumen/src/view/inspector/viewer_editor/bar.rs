//! The find, replace, go to line and rename bar above the editor text.

use super::*;
use crate::view::theme::{
    ALPHA_FADED, ALPHA_MUTED, ALPHA_SOFT, ALPHA_TRACK, FS_SMALL, ICON_MD, LINE_H_SMALL, RADIUS_XS,
    SPACE_MD, SPACE_SM, SPACE_XS, TARGET_MIN, fg_text,
};

pub(super) fn toggle(
    state: &State,
    label: &str,
    key: &'static str,
    help: &str,
    on: bool,
    action: BarAction,
) -> El {
    let width = (text_width_px(label, FS_SMALL, true) + COMPACT_BUTTON_PAD_X_PX).max(26.0);
    let mut button = small_button(state, label, key, width)
        .label(help)
        .on_press(move |s: &mut State| s.bar_action(action));
    if on {
        button = button
            .border(fg_u8(ALPHA_FADED), 1.0)
            .fill(fg_u8(ALPHA_SOFT));
    }
    button
}

pub(super) fn input_box(
    text: &str,
    focused: bool,
    placeholder: &str,
    width: f32,
    key: &'static str,
    action: BarAction,
) -> El {
    let shown_budget = (width - 16.0).max(20.0);
    let shown = if text.is_empty() && !focused {
        fit_text(placeholder, FS_SMALL, shown_budget, false)
    } else {
        // The tail of the text stays visible, with a caret mark when this input has the focus.
        let mut tail: String = text
            .chars()
            .rev()
            .take(((shown_budget / 7.0) as usize).max(4))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if focused {
            tail.push('\u{2502}');
        }
        tail
    };
    let color = if text.is_empty() && !focused {
        muted()
    } else {
        fg_text()
    };
    crate::view::widgets::press::Pressable::new(key, placeholder)
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(TARGET_MIN))
        .radius(RADIUS_XS)
        .border(
            if focused {
                fg_u8(ALPHA_MUTED)
            } else {
                fg_u8(ALPHA_TRACK)
            },
            1.0,
        )
        .padding(Edges::xy(SPACE_SM, 0.0))
        .align(Align::Center)
        .child(El::mono(shown, FS_SMALL, color).size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)))
        .on_press(move |s: &mut State| s.bar_action(action))
}

/// An icon button of the find bar.
pub(super) fn bar_icon(state: &State, icon: AppIcon, key: &str, label: &str) -> El {
    crate::view::widgets::icon_button(state, icon, key, label, ICON_MD, muted())
}

/// The bar above the text: one row for find, go to line and rename, two for replace.
pub(in crate::view::inspector) fn editor_bar(state: &State, view: &BarView, width: f32) -> El {
    let bar = &view.bar;
    let inner = (width - 20.0).max(120.0);
    let mut first = row()
        .size(Size::Grow(1.0), Size::Fixed(EDITOR_BAR_H))
        .gap(SPACE_XS)
        .align(Align::Center);
    match bar.kind {
        BarKind::GotoLine => {
            first = first
                .child(
                    El::text(tr("inspector.editor.go_to_line"), FS_SMALL, muted())
                        .size(Size::Fixed(64.0), Size::Fixed(LINE_H_SMALL)),
                )
                .child(input_box(
                    &bar.goto,
                    true,
                    &tr("inspector.editor.placeholder_goto"),
                    (inner - 140.0).clamp(80.0, 240.0),
                    "bar.goto",
                    BarAction::FocusQuery,
                ));
        }
        BarKind::Rename => {
            first = first
                .child(
                    El::text(tr("inspector.editor.rename_to"), FS_SMALL, muted())
                        .size(Size::Fixed(64.0), Size::Fixed(LINE_H_SMALL)),
                )
                .child(input_box(
                    &bar.query,
                    true,
                    &tr("inspector.editor.new_name"),
                    (inner - 140.0).clamp(80.0, 240.0),
                    "bar.rename",
                    BarAction::FocusQuery,
                ));
        }
        BarKind::Find | BarKind::Replace => {
            let focused_query = bar.focus == crate::state::BarField::Query;
            let count = match (view.current, view.total) {
                _ if bar.error.is_some() => tr("inspector.editor.invalid"),
                (_, 0) if bar.query.is_empty() => String::new(),
                (_, 0) => tr("inspector.editor.no_match"),
                (Some(current), total) => tr_args(
                    "inspector.editor.match_count",
                    &[
                        ("current", Arg::Usize(current)),
                        ("total", Arg::Usize(total)),
                        ("plus", Arg::Str(if view.capped { "+" } else { "" })),
                    ],
                ),
                (None, total) => format!("{total}{}", if view.capped { "+" } else { "" }),
            };
            let count_w = 52.0;
            // Toggles (up to 30 each), the count, prev/next/select-all/close buttons and all
            // nine gaps: the field takes what is left so the close button stays inside the bar.
            let field_w =
                (inner - 3.0 * 30.0 - count_w - 4.0 * 26.0 - 9.0 * 4.0).clamp(40.0, 260.0);
            first = first
                .child(input_box(
                    &bar.query,
                    focused_query,
                    &tr("inspector.editor.find"),
                    field_w,
                    "bar.query",
                    BarAction::FocusQuery,
                ))
                .child(toggle(
                    state,
                    "Aa",
                    "bar.case",
                    &tr("inspector.editor.match_case"),
                    bar.options.case_sensitive,
                    BarAction::ToggleCase,
                ))
                .child(toggle(
                    state,
                    "W",
                    "bar.word",
                    &tr("inspector.editor.whole_word"),
                    bar.options.whole_word,
                    BarAction::ToggleWord,
                ))
                .child(toggle(
                    state,
                    ".*",
                    "bar.regex",
                    &tr("inspector.editor.regular_expression"),
                    bar.options.regex,
                    BarAction::ToggleRegex,
                ))
                .child(
                    El::text(
                        count,
                        FS_SMALL,
                        if bar.error.is_some() || (view.total == 0 && !bar.query.is_empty()) {
                            t().danger
                        } else {
                            muted()
                        },
                    )
                    .size(Size::Fixed(count_w), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    bar_icon(
                        state,
                        AppIcon::ArrowUp,
                        "bar.prev",
                        &tr("inspector.editor.prev_match"),
                    )
                    .on_press(|s: &mut State| s.bar_action(BarAction::Previous)),
                )
                .child(
                    bar_icon(
                        state,
                        AppIcon::ArrowDown,
                        "bar.next",
                        &tr("inspector.editor.next_match"),
                    )
                    .on_press(|s: &mut State| s.bar_action(BarAction::Next)),
                )
                .child(
                    bar_icon(
                        state,
                        AppIcon::ListChecks,
                        "bar.select_all",
                        &tr("inspector.editor.select_all_matches"),
                    )
                    .on_press(|s: &mut State| s.bar_action(BarAction::SelectAllMatches)),
                );
        }
    }
    first = first.child(spacer()).child(
        bar_icon(
            state,
            AppIcon::Close,
            "bar.close",
            &tr("inspector.editor.close"),
        )
        .on_press(|s: &mut State| s.bar_action(BarAction::Close)),
    );
    let mut bar_col = col()
        .key("editor.bar")
        .role("group")
        .label(match bar.kind {
            BarKind::Find => tr("inspector.editor.find_in_file"),
            BarKind::Replace => tr("inspector.editor.find_and_replace"),
            BarKind::GotoLine => tr("inspector.editor.go_to_line"),
            BarKind::Rename => tr("inspector.editor.rename_symbol"),
        })
        .size(Size::Grow(1.0), Size::Fixed(bar.height()))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .fill(fg_u8(ALPHA_SOFT))
        .child(first);
    if bar.kind == BarKind::Replace {
        let focused = bar.focus == crate::state::BarField::Replacement;
        let field_w = (inner - 2.0 * 66.0 - 3.0 * 6.0).clamp(60.0, 260.0);
        bar_col = bar_col.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(EDITOR_BAR_H - 4.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(input_box(
                    &bar.replacement,
                    focused,
                    &tr("inspector.editor.replace"),
                    field_w,
                    "bar.replacement",
                    BarAction::FocusReplacement,
                ))
                .child(
                    small_button(state, &tr("inspector.editor.replace"), "bar.replace", 62.0)
                        .on_press(|s: &mut State| s.bar_action(BarAction::Replace)),
                )
                .child(
                    small_button(state, &tr("inspector.editor.all"), "bar.replace_all", 40.0)
                        .label(tr("inspector.editor.replace_all"))
                        .on_press(|s: &mut State| s.bar_action(BarAction::ReplaceAll)),
                ),
        );
    }
    if let Some(error) = bar
        .error
        .as_deref()
        .filter(|_| matches!(bar.kind, BarKind::Find | BarKind::Replace))
    {
        let message = tr_args(
            "editor_files.search.invalid_pattern",
            &[("error", Arg::Str(error))],
        );
        bar_col = bar_col.child(
            row()
                .key("bar.error")
                .role("status")
                .label(message.clone())
                .size(Size::Grow(1.0), Size::Fixed(EDITOR_BAR_ERROR_H))
                .child(
                    El::text(
                        fit_text(&message, FS_SMALL, inner, false),
                        FS_SMALL,
                        t().danger,
                    )
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    bar_col
}
