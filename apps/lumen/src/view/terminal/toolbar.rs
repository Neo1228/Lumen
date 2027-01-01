//! The terminal toolbar and its floating buttons.

use super::*;
use crate::view::theme::{
    ALPHA_FADED, ALPHA_ROW_HOVER, ALPHA_SOFT, CONTROL_COMPACT, FS_CAPTION, FS_SMALL, ICON_MD,
    ICON_SM, LINE_H_SMALL, RADIUS_SM, RADIUS_XS, SPACE_MD, SPACE_SM, SPACE_XS, dim, edges, muted,
    red,
};

/// Title (standalone terminal only), tabs, split controls, floating toggle, quick commands,
/// history, broadcast, find, copy, restart and the overflow menu. A terminal in its own centre
/// tab is left and closed from the tab strip, so the toolbar has no close button of its own.
pub(super) fn terminal_toolbar(
    state: &State,
    embedded: bool,
    key_prefix: &str,
    title: Option<&str>,
    rename: Option<&RenameView>,
    card_w: f32,
) -> El {
    // The program's own title (`OSC 2`: the shell's cwd, vim's file) beats the generic name; a
    // split pane without a custom title names its workspace folder, so that two panes can be told
    // apart.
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
    let label = title.map_or_else(
        || fallback,
        |title| fit_text(title, FS_CAPTION, 360.0, false),
    );
    let tabs = state.terminal_tab_info();
    let compact = card_w < 520.0;
    // A pane this narrow cannot hold every icon: the floating toggle and split-right drop out
    // (both stay in the more menu) so the remaining targets keep their full 24px.
    let tight = card_w < 340.0;
    // Its generic name would only repeat that tab; a program's own title still shows.
    let named_by_tab = !embedded && title.is_none();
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
    let left_budget = (card_w - 18.0 - right_w - 6.0 * (right_n + 2.0)).max(0.0);
    let mut toolbar = row()
        .size(Size::Grow(1.0), Size::Fixed(TERMINAL_TOOLBAR_H))
        .padding(edges(SPACE_XS, 0.0, SPACE_SM, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center);
    let icon_w = 14.0;
    let title_budget =
        (left_budget - icon_w - 6.0 - if tabs.len() > 1 { 6.0 } else { 0.0 }).max(0.0);
    toolbar = toolbar.children(title_parts(
        state,
        key_prefix,
        (label, named_by_tab),
        rename,
        title_budget,
    ));
    // The floating panel shows the tabs in its own header strip.
    let floating = key_prefix == "floating.";
    if rename.is_none() && tabs.len() > 1 && !floating {
        toolbar = toolbar.children(tab_cells(state, key_prefix, title_budget));
    }
    toolbar_buttons(state, toolbar, (key_prefix, card_w), floating)
}

/// The glyph and, while there is room, the pane's name or its rename field.
fn title_parts(
    state: &State,
    key_prefix: &str,
    (label, named_by_tab): (String, bool),
    rename: Option<&RenameView>,
    title_budget: f32,
) -> Vec<El> {
    let tabs = state.terminal_tab_info();
    let icon_w = 14.0;
    let left_budget = title_budget + icon_w + 6.0 + if tabs.len() > 1 { 6.0 } else { 0.0 };
    let mut parts = Vec::new();
    if rename.is_some() {
        parts.push(El::icon(icons::svg(AppIcon::Terminal), ICON_MD, muted()));
        let field_w = (left_budget - icon_w - 6.0).clamp(80.0, 260.0);
        let rename = rename.filter(|_| field_w >= 80.0);
        if let Some(rename) = rename {
            parts.push(
                crate::view::widgets::inline_edit::InlineEdit {
                    key: &format!("{key_prefix}terminal.rename.field"),
                    label: &tr("terminal.rename_placeholder"),
                    text: &rename.text,
                    caret: rename.caret,
                    width: field_w,
                }
                .view(),
            );
        }
    } else if tabs.len() <= 1 {
        parts.push(El::icon(icons::svg(AppIcon::Terminal), ICON_MD, muted()));
        if title_budget >= 36.0 && !named_by_tab {
            let title_key = format!("{key_prefix}terminal.title");
            let hovered = is_hovered(state, &title_key);
            let shown = fit_text(&label, FS_CAPTION, title_budget - 20.0, false);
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
                    .size(Size::Fixed(title_budget), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_SM)
                    .padding(Edges::xy(SPACE_XS, 0.0))
                    .gap(SPACE_XS)
                    .align(Align::Center)
                    .child(fixed_label_medium(
                        &shown,
                        FS_CAPTION,
                        if hovered { t().text } else { muted() },
                        LINE_H_SMALL,
                    ))
                    .child(El::icon(
                        icons::svg(AppIcon::Pencil),
                        ICON_SM,
                        if hovered { t().text } else { dim() },
                    )),
                |s: &mut State| {
                    s.focus_terminal();
                    s.terminal_rename_open();
                },
            );
            parts.push(title_row);
        }
    } else {
        parts.push(El::icon(icons::svg(AppIcon::Terminal), ICON_MD, muted()));
    }
    parts
}

/// One cell per open tab, narrowed or dropped to fit.
fn tab_cells(state: &State, key_prefix: &str, title_budget: f32) -> Vec<El> {
    let tabs = state.terminal_tab_info();
    let tab_budget = title_budget;
    let mut cells = Vec::new();
    let gap = 6.0;
    let natural: Vec<f32> = tabs
        .iter()
        .map(|tab| {
            (text_width_px(&tab.title, FS_SMALL, false) + 26.0 + if tab.exited { 8.0 } else { 0.0 })
                .clamp(44.0, 140.0)
        })
        .collect();
    let total_natural: f32 =
        natural.iter().sum::<f32>() + gap * tabs.len().saturating_sub(1) as f32;
    let mut widths = natural.clone();
    let mut shown = vec![true; tabs.len()];
    if total_natural > tab_budget {
        let per =
            ((tab_budget - gap * tabs.len().saturating_sub(1) as f32) / tabs.len() as f32).floor();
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
                .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
                .padding(Edges::xy(SPACE_MD, 0.0))
                .gap(SPACE_XS)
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
                    .radius(RADIUS_XS)
                    .fill(red()),
            );
        }
        cell = cell.child(El::text(
            label,
            FS_SMALL,
            if tab.active { t().text } else { muted() },
        ));
        cells.push(cell);
    }
    cells
}

/// New and close tab, then the actions on the right.
fn toolbar_buttons(
    state: &State,
    toolbar: El,
    (key_prefix, card_w): (&str, f32),
    floating: bool,
) -> El {
    let tabs = state.terminal_tab_info();
    let compact = card_w < 520.0;
    let tight = card_w < 340.0;
    let broadcast_available = !compact && state.terminal_broadcast_available();
    let toolbar = toolbar
        .then_if(!floating, |row_el| {
            row_el.child(
                icon_button(
                    state,
                    AppIcon::Plus,
                    &format!("{key_prefix}terminal.new_tab"),
                    &tr("terminal.new_tab"),
                    ICON_MD,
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
                    ICON_MD,
                    muted(),
                )
                .on_press(|s: &mut State| s.terminal_close_active_tab()),
            )
        })
        .child(spacer());
    toolbar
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
                        ICON_MD,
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
                ICON_MD,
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
                        ICON_MD,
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
                        ICON_MD,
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
                        ICON_MD,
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
                    ICON_MD,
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
                ICON_MD,
                muted(),
            )
            .on_press(|s: &mut State| s.open_terminal_more_menu()),
        )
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
            .ink(t().text);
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
        .height(CONTROL_COMPACT)
        .width(76.0)
        .font(FS_SMALL)
        .radius(RADIUS_SM);
    if on {
        spec = spec.fill(t().selected).ink(t().text);
    }
    Button::new(spec)
        .on_press(|s: &mut State| s.terminal_toggle_broadcast())
        .build(state)
}
