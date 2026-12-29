//! The terminal toolbar and its floating buttons.

use super::*;

/// Title (standalone terminal only), tabs, split controls, floating toggle, quick commands,
/// history, broadcast, find, copy, restart, close/back and the overflow menu.
pub(super) fn terminal_toolbar(
    state: &State,
    embedded: bool,
    split_mode: bool,
    key_prefix: &str,
    title: Option<&str>,
    rename: Option<&RenameView>,
    card_w: f32,
) -> El {
    // The program's own title (`OSC 2`: the shell's cwd, vim's file) beats the generic name;
    // a split pane without a custom title names its workspace folder like the reference header.
    let fallback = if embedded {
        state
            .cwd()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| tr("terminal.title"))
    } else {
        tr("terminal.title")
    };
    let label = title.map_or_else(|| fallback, |title| fit_text(title, FS_TINY, 360.0, false));
    let tabs = state.terminal_tab_info();
    let compact = card_w < 520.0;
    // A pane this narrow cannot hold every icon: the floating toggle and split-right drop out
    // (both stay in the more menu) so the remaining targets keep their full 24px.
    let tight = card_w < 340.0;
    let broadcast_available = !compact && state.terminal_broadcast_available();
    // Reserve the right-hand controls first so the title and tabs only take what is left.
    let mut right_w = 0.0;
    let mut right_n = 0.0;
    let mut add_button = |w: f32| {
        right_w += w;
        right_n += 1.0;
    };
    add_button(24.0); // more
    add_button(24.0); // find
    if !tight {
        add_button(24.0); // floating toggle
        add_button(24.0); // split right
        add_button(24.0); // split down
    }
    add_button(24.0); // new tab
    if tabs.len() > 1 {
        add_button(24.0); // close tab
    }
    if !compact {
        add_button(142.0); // quick commands run + menu
        add_button(24.0); // history
        add_button(24.0); // copy
        add_button(24.0); // restart
    }
    if broadcast_available {
        add_button(76.0);
    }
    if !embedded {
        add_button(24.0);
    }
    let left_budget = (card_w - 18.0 - right_w - 6.0 * (right_n + 2.0)).max(0.0);
    let mut toolbar = row()
        .size(Size::Grow(1.0), Size::Fixed(TERMINAL_TOOLBAR_H))
        .padding(edges(4.0, 0.0, 6.0, 0.0))
        .gap(6.0)
        .align(Align::Center);
    let icon_w = 14.0;
    let title_budget =
        (left_budget - icon_w - 6.0 - if tabs.len() > 1 { 6.0 } else { 0.0 }).max(0.0);
    if rename.is_some() {
        toolbar = toolbar.child(El::icon(icons::svg(AppIcon::Terminal), ICON_MD, muted()));
        let field_w = (left_budget - icon_w - 6.0).clamp(80.0, 260.0);
        let rename = rename.filter(|_| field_w >= 80.0);
        if let Some(rename) = rename {
            let shown = fit_text(&rename.text, FS_SMALL, (field_w - 14.0).max(24.0), false);
            let caret_x = if shown.chars().count() < rename.text.chars().count() {
                None
            } else {
                let before: String = rename.text.chars().take(rename.caret).collect();
                Some(text_width_px(&before, FS_SMALL, false))
            };
            let mut field = row()
                .key(format!("{key_prefix}terminal.rename.field"))
                .role("textbox")
                .label(tr("terminal.rename_placeholder"))
                .size(Size::Fixed(field_w), Size::Fixed(24.0))
                .padding(Edges::xy(6.0, 0.0))
                .border(t().primary, 1.0)
                .radius(RADIUS_SM)
                .align(Align::Center);
            if rename.text.is_empty() {
                field = field.child(
                    El::text(tr("terminal.rename_placeholder"), FS_SMALL, muted())
                        .size(Size::Fixed((field_w - 12.0).max(20.0)), Size::Fixed(16.0)),
                );
            } else {
                field = field.child(
                    El::text(shown, FS_SMALL, t().foreground)
                        .size(Size::Fixed((field_w - 12.0).max(20.0)), Size::Fixed(16.0)),
                );
            }
            if let Some(caret_x) = caret_x {
                field = field.child(rule(6.0 + half_px(caret_x), 4.0, 1.0, 16.0, t().foreground));
            }
            toolbar = toolbar.child(field);
        }
    } else if tabs.len() <= 1 {
        toolbar = toolbar.child(El::icon(icons::svg(AppIcon::Terminal), ICON_MD, muted()));
        if title_budget >= 36.0 {
            let title_key = format!("{key_prefix}terminal.title");
            let hovered = is_hovered(state, &title_key);
            let shown = fit_text(&label, FS_TINY, title_budget - 20.0, false);
            let title_row = crate::view::widgets::press::Pressable::new(
                title_key,
                tr("terminal.rename_title_aria"),
            )
            .rest(if hovered {
                crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(title_budget), Size::Fixed(24.0))
                    .radius(RADIUS_SM)
                    .padding(Edges::xy(4.0, 0.0))
                    .gap(4.0)
                    .align(Align::Center)
                    .child(fixed_label_medium(
                        &shown,
                        FS_TINY,
                        if hovered { t().foreground } else { muted() },
                        16.0,
                    ))
                    .child(El::icon(
                        icons::svg(AppIcon::Pencil),
                        ICON_XS,
                        if hovered { t().foreground } else { dim() },
                    )),
                |s: &mut State| {
                    s.focus_terminal();
                    s.terminal_rename_open();
                },
            );
            toolbar = toolbar.child(title_row);
        }
    } else {
        toolbar = toolbar.child(El::icon(icons::svg(AppIcon::Terminal), ICON_MD, muted()));
    }
    let tab_budget = title_budget;
    // The floating panel shows the tabs in its own header strip.
    let floating = key_prefix == "floating.";
    if rename.is_none() && tabs.len() > 1 && !floating {
        let gap = 6.0;
        let natural: Vec<f32> = tabs
            .iter()
            .map(|tab| {
                (text_width_px(&tab.title, FS_SMALL, false)
                    + 26.0
                    + if tab.exited { 8.0 } else { 0.0 })
                .clamp(44.0, 140.0)
            })
            .collect();
        let total_natural: f32 =
            natural.iter().sum::<f32>() + gap * tabs.len().saturating_sub(1) as f32;
        let mut widths = natural.clone();
        let mut shown = vec![true; tabs.len()];
        if total_natural > tab_budget {
            let per = ((tab_budget - gap * tabs.len().saturating_sub(1) as f32)
                / tabs.len() as f32)
                .floor();
            if per >= 44.0 {
                widths = natural.iter().map(|w| w.min(per).max(44.0)).collect();
            } else {
                let active = tabs.iter().position(|tab| tab.active).unwrap_or(0);
                shown = vec![false; tabs.len()];
                if tab_budget >= 44.0 {
                    shown[active] = true;
                    widths[active] = tab_budget.min(140.0);
                }
            }
        }
        for (index, tab) in tabs.iter().enumerate() {
            if !shown[index] {
                continue;
            }
            let w = widths[index];
            let label_budget = (w - 16.0 - if tab.exited { 9.0 } else { 0.0 }).max(12.0);
            let label = fit_text(&tab.title, FS_SMALL, label_budget, false);
            let key = format!("{key_prefix}terminal.tab.{index}");
            let hovered = is_hovered(state, &key);
            let mut cell = crate::view::widgets::press::Pressable::new(
                key,
                tr_args("terminal.tab_aria", &[("title", Arg::Str(&tab.title))]),
            )
            .rest(if tab.active {
                crate::theme_tokens::fg_u8(ALPHA_SOFT)
            } else if hovered {
                crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(w), Size::Fixed(24.0))
                    .padding(Edges::xy(8.0, 0.0))
                    .gap(5.0)
                    .radius(RADIUS_SM)
                    .align(Align::Center),
                move |s: &mut State| {
                    s.focus_terminal();
                    s.terminal_select_tab(index);
                },
            );
            if tab.active {
                cell = cell.border(crate::theme_tokens::fg_u8(ALPHA_FADED), 1.0);
            }
            if tab.exited {
                cell = cell.child(
                    row()
                        .size(Size::Fixed(6.0), Size::Fixed(6.0))
                        .radius(RADIUS_CHIP)
                        .fill(red()),
                );
            }
            cell = cell.child(El::text(
                label,
                FS_SMALL,
                if tab.active { t().foreground } else { muted() },
            ));
            toolbar = toolbar.child(cell);
        }
    }
    toolbar = toolbar
        .then_if(!floating, |row_el| {
            row_el.child(
                icon_button(
                    state,
                    AppIcon::Plus,
                    &format!("{key_prefix}terminal.new_tab"),
                    &tr("terminal.new_tab"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| {
                    s.focus_terminal();
                    s.terminal_new_tab();
                }),
            )
        })
        .then_if(tabs.len() > 1 && !floating, |row_el| {
            row_el.child(
                icon_button(
                    state,
                    AppIcon::Close,
                    &format!("{key_prefix}terminal.close_tab"),
                    &tr("terminal.close_tab"),
                    12.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.terminal_close_active_tab()),
            )
        })
        .child(spacer());
    toolbar = toolbar
        .then_if(!compact, |row_el| {
            row_el
                .child(crate::view::shell::popovers::quick_commands_button(
                    state, key_prefix,
                ))
                .child(
                    icon_button(
                        state,
                        AppIcon::History,
                        &format!("{key_prefix}terminal.history"),
                        &tr("terminal.history.title"),
                        13.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| {
                        s.focus_terminal();
                        s.terminal_history_open();
                    }),
                )
        })
        .then_if(broadcast_available, |row_el| {
            row_el.child(broadcast_button(state, key_prefix))
        })
        .child(
            icon_button(
                state,
                AppIcon::Search,
                &format!("{key_prefix}terminal.find"),
                &tr("terminal.find_in_terminal"),
                13.0,
                muted(),
            )
            .on_press(|s: &mut State| {
                s.focus_terminal();
                s.terminal_search_open();
            }),
        )
        .then_if(!compact, |row_el| {
            row_el
                .child(
                    icon_button(
                        state,
                        AppIcon::Copy,
                        &format!("{key_prefix}terminal.copy"),
                        &tr("terminal.copy_output"),
                        13.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.terminal_copy()),
                )
                .child(
                    icon_button(
                        state,
                        AppIcon::Refresh,
                        &format!("{key_prefix}terminal.restart"),
                        &tr("terminal.restart_aria"),
                        13.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.terminal_restart()),
                )
        })
        .then_if(!tight, |row_el| {
            row_el
                .children(state.floating_terminal_enabled().then(|| {
                    floating_toggle_button(state, key_prefix)
                        .on_press(|s: &mut State| s.toggle_floating_terminal())
                }))
                .child(
                    icon_button(
                        state,
                        AppIcon::SplitRight,
                        &format!("{key_prefix}terminal.split_right"),
                        &tr("terminal.split_right"),
                        13.0,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.split_terminal_right()),
                )
        })
        .then_if(!tight, |row_el| {
            row_el.child(
                icon_button(
                    state,
                    AppIcon::SplitDown,
                    &format!("{key_prefix}terminal.split_down"),
                    &tr("terminal.split_down"),
                    13.0,
                    muted(),
                )
                .on_press(|s: &mut State| s.split_terminal_down()),
            )
        })
        .child(
            icon_button(
                state,
                AppIcon::More,
                &format!("{key_prefix}terminal.more"),
                &tr("terminal.more"),
                13.0,
                muted(),
            )
            .on_press(|s: &mut State| s.open_terminal_more_menu()),
        )
        .then_if(!embedded, |row_el| {
            let chat_label = if split_mode {
                tr("terminal.close_split")
            } else {
                tr("terminal.back_to_chat")
            };
            row_el.child(
                icon_button(
                    state,
                    AppIcon::Close,
                    &format!("{key_prefix}terminal.chat"),
                    &chat_label,
                    13.0,
                    muted(),
                )
                .on_press(move |s: &mut State| {
                    if split_mode {
                        s.toggle_split_terminal();
                    } else {
                        s.select_center_chat();
                    }
                }),
            )
        });
    toolbar
}

/// The words behind each glyph of the terminal header, by the key suffix its button carries (a
/// docked pane prefixes the key). The same message names the button for assistive technology.
pub(super) const TOOLBAR_LABELS: [(&str, &str); 12] = [
    ("terminal.new_tab", "terminal.new_tab"),
    ("terminal.close_tab", "terminal.close_tab"),
    ("terminal.history", "terminal.history.title"),
    ("terminal.find", "terminal.find_in_terminal"),
    ("terminal.copy", "terminal.copy_output"),
    ("terminal.restart", "terminal.restart_aria"),
    ("terminal.split_right", "terminal.split_right"),
    ("terminal.split_down", "terminal.split_down"),
    ("terminal.more", "terminal.more"),
    ("terminal.floating", "terminal.floating_toggle_aria"),
    ("terminal.broadcast", "terminal.broadcast_aria"),
    ("terminal.quick", "shell.popovers.quick_commands"),
];

/// The tooltip of a terminal header glyph.
pub(in crate::view) fn toolbar_tooltip(key: &str) -> Option<String> {
    TOOLBAR_LABELS
        .iter()
        .find(|(suffix, _)| key.ends_with(suffix))
        .map(|(_, message)| tr(message))
}

/// Toolbar toggle for the floating terminal panel; filled while the panel is open.
pub(super) fn floating_toggle_button(state: &State, key_prefix: &str) -> El {
    use crate::view::widgets::controls::{IconButtonSpec, icon_button};
    let key = format!("{key_prefix}terminal.floating");
    let label = tr("terminal.floating_toggle_aria");
    let on = state.floating_terminal_open();
    let mut spec = IconButtonSpec::new(&key, &label, icons::svg(AppIcon::PanelTopLeft))
        .icon_size(ICON_MD)
        .checked(on);
    if on {
        spec = spec
            .fill(crate::theme_tokens::fg_u8(ALPHA_SOFT))
            .ink(t().foreground);
    }
    icon_button(state, spec, |_: &mut State| {})
}

/// Toolbar toggle that selects this terminal pane for broadcast input.
pub(super) fn broadcast_button(state: &State, key_prefix: &str) -> El {
    use crate::view::widgets::controls::{Button, ButtonSemantics, ButtonSpec, ButtonVariant};
    let key = format!("{key_prefix}terminal.broadcast");
    let label = tr("terminal.broadcast");
    let name = tr("terminal.broadcast_aria");
    let on = state.terminal_broadcast();
    let mut spec = ButtonSpec::new(&key, &label)
        .name(&name)
        .variant(ButtonVariant::Ghost)
        .semantics(ButtonSemantics::Checked, on)
        .height(24.0)
        .width(76.0)
        .font(FS_SMALL)
        .radius(crate::theme_tokens::RADIUS_SM);
    if on {
        spec = spec.fill(t().accent).ink(t().accent_foreground);
    }
    Button::new(spec)
        .on_press(|s: &mut State| s.terminal_toggle_broadcast())
        .build(state)
}
