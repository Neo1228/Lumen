//! The Appearance pane.

use super::*;
use crate::view::theme::ICON_LG;
use crate::view::theme::SPACE_MD;
use crate::view::theme::{FS_EMPHASIS, LINE_H_BODY};
use crate::view::theme::{CONTROL_LARGE, ROW_DETAIL_H};
use crate::view::theme::FS_BODY;

/// The Theme row's three modes: follow the OS, or force dark or light.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum ThemeMode {
    System,
    Dark,
    Light,
}

pub(super) fn theme_mode(state: &State) -> ThemeMode {
    if state.settings_ui().prefs().follow_system_theme {
        ThemeMode::System
    } else if state.settings().theme_dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

pub(super) fn set_theme_mode(state: &mut State, mode: ThemeMode) {
    match mode {
        ThemeMode::System => state.set_theme_follow_system(true),
        ThemeMode::Dark => state.set_theme(true),
        ThemeMode::Light => state.set_theme(false),
    }
}

pub(super) fn theme_slot_row(state: &State, cols: SettingsCols, kp: &str, dark: bool) -> El {
    let choices = state.theme_slot_choices(dark);
    let labels: Vec<String> = choices.iter().map(|(name, _)| name.clone()).collect();
    let keys: Vec<String> = (0..choices.len())
        .map(|index| format!("settings.theme-slot.{index}"))
        .collect();
    let options: Vec<(&str, &str, bool, u8)> = choices
        .iter()
        .enumerate()
        .map(|(index, (_, selected))| {
            (
                labels[index].as_str(),
                keys[index].as_str(),
                *selected,
                u8::try_from(index).unwrap_or(u8::MAX),
            )
        })
        .collect();
    settings_select_row(
        state,
        cols,
        if dark {
            "settings_a.appearance.dark_theme"
        } else {
            "settings_a.appearance.light_theme"
        },
        "settings_a.appearance.theme_slot_desc",
        &options,
        if dark {
            "theme-dark-slot"
        } else {
            "theme-light-slot"
        },
        kp,
        if dark {
            State::set_theme_dark_slot_index
        } else {
            State::set_theme_light_slot_index
        },
    )
}

/// Most preview lines shown before the rest is counted.
pub(super) const PREVIEW_LINES: usize = 12;

/// A preview list: one line per change, the tail counted.
pub(in super::super) fn preview_lines(lines: &[String], cols: SettingsCols) -> Vec<El> {
    let budget = cols.content_w - 32.0;
    let more = lines.len().saturating_sub(PREVIEW_LINES);
    let mut rows: Vec<El> = lines
        .iter()
        .take(PREVIEW_LINES)
        .map(|line| muted_line(line.clone(), budget))
        .collect();
    if more > 0 {
        let text = tr_args("platform_cli.transfer.more", &[("n", Arg::Usize(more))]);
        rows.push(muted_line(text, budget));
    }
    rows
}

pub(super) const ROTATE_CCW: &str = include_str!("../../../../../../assets/icons/rotate-ccw.svg");

/// An outline button holding a 12px icon (and optionally a label), 32px tall. Disabled, it is a
/// plain dimmed box: no press, no hover. The one stepper button of the settings pages.
pub(in super::super) fn zoom_button(
    state: &State,
    key: &str,
    name: String,
    icon: &'static str,
    label: Option<&str>,
    enabled: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let hovered = enabled && crate::view::widgets::is_hovered(state, key);
    // An icon-only stepper is the same control with no visible label.
    let text = label.unwrap_or_default();
    let width = label.map_or(32.0, |text| {
        20.0 + 12.0
            + 6.0
            + crate::view::text::text_width_px_weight(
                text,
                FS_EMPHASIS,
                lumen_framework::FontWeight::Medium,
            )
            + 1.0
    });
    let mut spec = ButtonSpec::new(key, text)
        .name(&name)
        .variant(ButtonVariant::Control)
        .svg(icon)
        .icon_size(ICON_SM)
        .enabled(enabled)
        .height(CONTROL_LARGE)
        .width(width)
        .font(FS_EMPHASIS);
    if hovered {
        spec = spec.ink(t().text);
    }
    Button::new(spec).on_press(on_press).build(state)
}

pub(super) fn zoom_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    let zoom = state.ui_zoom();
    let percent = (zoom * 100.0).round() as i32;
    let value = El::text(
        tr_args(
            "settings.percent",
            &[("percent", Arg::Usize(percent as usize))],
        ),
        FS_EMPHASIS,
        fg_text(),
    )
    .size(Size::Fixed(56.0), Size::Fixed(LINE_H_BODY))
    .center();
    let reset_label = tr("settings.reset");
    let controls = vec![
        zoom_button(
            state,
            &format!("{kp}settings.zoom.out"),
            tr("settings.zoom_out"),
            icons::svg(AppIcon::Minus),
            None,
            zoom > lumen_state::ZOOM_MIN + 0.001,
            |s| {
                s.step_ui_zoom(-0.1);
            },
        ),
        value,
        zoom_button(
            state,
            &format!("{kp}settings.zoom.in"),
            tr("settings.zoom_in"),
            icons::svg(AppIcon::Plus),
            None,
            zoom < lumen_state::ZOOM_MAX - 0.001,
            |s| {
                s.step_ui_zoom(0.1);
            },
        ),
        zoom_button(
            state,
            &format!("{kp}settings.zoom.reset"),
            reset_label.clone(),
            ROTATE_CCW,
            Some(&reset_label),
            (zoom - 1.0).abs() > 0.001,
            |s| s.reset_ui_zoom(),
        ),
    ];
    let chords = tr_args(
        "settings_a.appearance.zoom_desc",
        &[
            ("zoom_in", Arg::Str(&state.shortcut_label("zoom.in"))),
            ("zoom_out", Arg::Str(&state.shortcut_label("zoom.out"))),
        ],
    );
    settings_action_row_text(cols, "settings.ui_zoom", &chords, controls)
}

pub(in crate::view) fn appearance_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = interface_rows(state, cols, kp);
    rows.extend(terminal_rows(state, cols, kp));
    rows.extend(window_rows(state, cols, kp));
    rows
}

/// Theme, language, fonts, zoom, motion and translucency.
fn interface_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let pane_prefs = state.pane_prefs();
    let system_label = tr("settings.system");
    let language_choices: Vec<(&str, &str, Lang)> = std::iter::once((
        system_label.as_str(),
        Lang::System.catalog_key(),
        Lang::System,
    ))
    .chain(
        Lang::ALL
            .iter()
            .filter(|lang| **lang != Lang::System)
            .map(|lang| (lang.native_name(), lang.catalog_key(), *lang)),
    )
    .collect();
    let mut rows = vec![
        settings_group_marker("settings.general.interface"),
        anchored(
            state,
            kp,
            "theme",
            settings_toggle_row(
                state,
                // The segmented size of every other setting on this page.
                small,
                "settings.theme",
                "settings.dark_or_light_workspace_palette",
                &choice_options(
                    theme_mode(state),
                    &[
                        (
                            "settings.system",
                            "settings.theme.system",
                            ThemeMode::System,
                        ),
                        ("settings.dark", "settings.theme.dark", ThemeMode::Dark),
                        ("settings.light", "settings.theme.light", ThemeMode::Light),
                    ],
                ),
                kp,
                set_theme_mode,
            ),
        ),
        anchored(
            state,
            kp,
            "language",
            settings_select_row(
                state,
                cols,
                "settings.language",
                "settings.language_of_the_app_system_follows_your_locale",
                &choice_options(state.settings_ui().prefs().lang, &language_choices),
                "language",
                kp,
                State::set_language,
            ),
        ),
        anchored(
            state,
            kp,
            "theme-light-slot",
            theme_slot_row(state, small, kp, false),
        ),
        anchored(
            state,
            kp,
            "theme-dark-slot",
            theme_slot_row(state, small, kp, true),
        ),
        anchored(
            state,
            kp,
            "interface-font",
            settings_select_row(
                state,
                small,
                "settings_a.appearance.interface_font",
                "settings_a.appearance.interface_font_desc",
                &choice_options(
                    u8::from(pane_prefs.app_font_family == "system"),
                    &[
                        ("settings_a.appearance.geist", "settings.font.geist", 0u8),
                        ("settings_a.appearance.system", "settings.font.system", 1u8),
                    ],
                ),
                "interface-font",
                kp,
                State::set_app_font_family_index,
            ),
        ),
    ];
    rows.extend(display_rows(state, cols, kp));
    rows
}

/// Status bar, zoom, motion and translucency.
fn display_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let pane_prefs = state.pane_prefs();
    let mut rows = vec![
        anchored(
            state,
            kp,
            "status-usage-display",
            settings_toggle_row(
                state,
                small,
                "settings_a.appearance.usage_display",
                "settings_a.appearance.usage_display_desc",
                &choice_options(
                    pane_prefs.status_usage_remaining,
                    &[
                        (
                            "settings_a.appearance.usage_used",
                            "settings.status.used",
                            false,
                        ),
                        (
                            "settings_a.appearance.usage_remaining",
                            "settings.status.remaining",
                            true,
                        ),
                    ],
                ),
                kp,
                State::set_status_usage_remaining,
            ),
        ),
        anchored(
            state,
            kp,
            "status-indicator-usage",
            settings_switch_row(
                state,
                cols,
                "settings_a.appearance.indicator_usage",
                "visual_fix.appearance.indicator_usage_desc",
                pane_prefs.status_show_usage,
                &format!("{kp}settings.status.indicator.usage"),
                State::set_status_show_usage,
            ),
        ),
        anchored(
            state,
            kp,
            "status-indicator-resources",
            settings_switch_row(
                state,
                cols,
                "settings_a.appearance.indicator_resources",
                "visual_fix.appearance.indicator_resources_desc",
                pane_prefs.status_show_resources,
                &format!("{kp}settings.status.indicator.resources"),
                State::set_status_show_resources,
            ),
        ),
        anchored(state, kp, "ui-zoom", zoom_row(state, cols, kp)),
        anchored(
            state,
            kp,
            "reduce-motion",
            settings_toggle_row(
                state,
                small,
                "settings.reduce_motion",
                "settings.stop_caret_blink_pet_animation_and_animated_transitions_system_f",
                &choice_options(
                    state.settings_ui().prefs().reduce_motion,
                    &[
                        (
                            "settings.system",
                            "settings.motion.system",
                            ReduceMotion::System,
                        ),
                        (
                            "settings.reduced",
                            "settings.motion.reduced",
                            ReduceMotion::Reduced,
                        ),
                        (
                            "settings.motion.full_label",
                            "settings.motion.full",
                            ReduceMotion::Full,
                        ),
                    ],
                ),
                kp,
                State::set_reduce_motion,
            ),
        ),
    ];
    // The row is not there where the system has no translucency (Linux).
    if crate::state::settings_row_shown("window-translucency") {
        rows.push(translucency_row(state, cols, kp));
    }
    rows.push(anchored(
        state,
        kp,
        "appearance-advanced",
        advanced_row(state, kp),
    ));
    rows
}

fn translucency_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    anchored(
        state,
        kp,
        "window-translucency",
        settings_switch_row(
            state,
            cols,
            "settings.window_translucency",
            // Honest status from the window host: how it blurs here, that it needs a restart,
            // or why it cannot (see `State::window_glass_status`).
            &state.window_translucency_description_id(),
            state.window_translucency(),
            &format!("{kp}settings.window-translucency"),
            State::set_window_translucency,
        ),
    )
}

/// The terminal palette and the configs it can be imported from.
fn terminal_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    vec![
        settings_group_marker("settings.terminal"),
        anchored(
            state,
            kp,
            "terminal-follows-theme",
            settings_switch_row(
                state,
                cols,
                "settings.match_terminal_palette_to_app_theme",
                "settings.use_paper_on_light_themes_and_midnight_on_dark_themes_whichever_palett",
                state.settings_ui().prefs().terminal_follows_app_theme,
                &format!("{kp}settings.terminal-follows-theme"),
                State::set_terminal_follows_app_theme,
            ),
        ),
        anchored(
            state,
            kp,
            "appearance-terminal-import",
            settings_action_row(
                cols,
                "settings_a.appearance.import_title",
                "settings_a.appearance.import_desc",
                vec![
                    crate::view::widgets::text_button_icon(
                        state,
                        &format!("{kp}settings.appearance.import.ghostty"),
                        &tr("settings_a.appearance.import_ghostty"),
                        AppIcon::Ghost,
                        crate::view::widgets::TextButtonTone::Outline,
                        FS_BODY,
                        32.0,
                        56.0,
                        |s| {
                            s.import_ghostty_config();
                        },
                    ),
                    crate::view::widgets::text_button_icon(
                        state,
                        &format!("{kp}settings.appearance.import.kitty"),
                        &tr("settings_a.appearance.import_kitty"),
                        AppIcon::Cat,
                        crate::view::widgets::TextButtonTone::Outline,
                        FS_BODY,
                        32.0,
                        56.0,
                        |s| {
                            s.import_kitty_config();
                        },
                    ),
                ],
            ),
        ),
    ]
}

/// Sidebar, inspector and title bar, with the advanced switches.
fn window_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let panels = state.panels();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let mut rows = vec![
        settings_group_marker("settings.window_sidebar"),
        anchored(
            state,
            kp,
            "sidebar",
            settings_switch_row(
                state,
                cols,
                "settings.sidebar",
                "settings.sessions_agents_and_activity_on_the_left",
                panels.sidebar_open,
                &format!("{kp}settings.layout.sidebar"),
                |s, on| {
                    if on != s.panels().sidebar_open {
                        s.toggle_sidebar();
                    }
                },
            ),
        ),
        anchored(
            state,
            kp,
            "inspector",
            settings_switch_row(
                state,
                cols,
                "settings.inspector",
                "settings.files_diffs_and_the_open_file_on_the_right",
                panels.inspector_open,
                &format!("{kp}settings.layout.inspector"),
                |s, on| {
                    if on != s.panels().inspector_open {
                        s.toggle_inspector();
                    }
                },
            ),
        ),
        anchored(
            state,
            kp,
            "inspector-wide",
            settings_switch_row(
                state,
                cols,
                "settings.wide_inspector",
                "settings.give_the_inspector_more_room_next_to_the_chat",
                panels.inspector_wide,
                &format!("{kp}settings.layout.wide"),
                |s, on| {
                    if on != s.panels().inspector_wide {
                        s.toggle_inspector_wide();
                    }
                },
            ),
        ),
        anchored(
            state,
            kp,
            "sidebar-width",
            sidebar_width_row(state, cols, kp),
        ),
    ];
    rows.extend(super::super::experimental::appearance_flag_rows(
        state, cols, kp,
    ));
    if state.appearance_advanced() {
        rows.push(anchored(
            state,
            kp,
            "titlebar-app-name",
            settings_switch_row(
                state,
                cols,
                "settings_a.appearance.titlebar_app_name",
                "settings_a.appearance.titlebar_app_name_desc",
                state.pane_prefs().show_titlebar_app_name,
                &format!("{kp}settings.layout.titlebar-app-name"),
                State::set_show_titlebar_app_name,
            ),
        ));
        rows.push(anchored(
            state,
            kp,
            "reduce-visual-effects",
            settings_switch_row(
                state,
                cols,
                "settings_a.appearance.reduce_effects",
                "settings_a.appearance.reduce_effects_desc",
                state.pane_prefs().appearance_reduce_effects,
                &format!("{kp}settings.layout.reduce-effects"),
                State::set_appearance_reduce_effects,
            ),
        ));
        rows.push(anchored(
            state,
            kp,
            "menu-bar",
            settings_toggle_row(
                state,
                small,
                "settings.menu_bar",
                "settings.menu_bar_mode_description",
                &choice_options(
                    shown_menu_bar_mode(state.menu_bar_mode()),
                    &menu_bar_choices(),
                ),
                kp,
                State::set_menu_bar_mode,
            ),
        ));
        rows.push(anchored(
            state,
            kp,
            "status-bar",
            settings_switch_row(
                state,
                cols,
                "settings_a.appearance.status_bar",
                "settings_a.appearance.status_bar_desc",
                state.pane_prefs().status_bar_visible,
                &format!("{kp}settings.layout.status-bar"),
                State::set_status_bar_visible,
            ),
        ));
    }
    rows
}

/// Appearance's Advanced disclosure row: a full-row button with a 16px chevron.
pub(super) fn advanced_row(state: &State, kp: &str) -> El {
    let open = state.appearance_advanced();
    let key = format!("{kp}settings.appearance.advanced");
    let hovered = crate::view::widgets::is_hovered(state, &key);
    let label = tr("newws.advanced");
    crate::view::widgets::press::Pressable::new(key, label.clone())
        .access(lumen_framework::AccessInfo::default().with_expanded(open))
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
                .padding(Edges::xy(0.0, 0.0))
                .align(Align::Center)
                .gap(SPACE_MD)
                .then_if(hovered, |el| {
                    el.fill(crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER))
                })
                .child(
                    El::text(label, FS_EMPHASIS, fg_text())
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_BODY)),
                )
                .child(disclosure_chevron(
                    "appearance.advanced.chevron",
                    open,
                    ICON_LG,
                    muted(),
                )),
            |s: &mut State| s.toggle_appearance_advanced(),
        )
}

/// Sidebar width as a stepper/// Sidebar width as a stepper: narrower, pixel value, wider and reset.
pub(super) fn sidebar_width_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    let width = state.panels().sidebar_width;
    let value = El::text(
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format!("{width:.0}")))],
        ),
        FS_BODY,
        fg_text(),
    )
    .medium()
    .size(Size::Fixed(56.0), Size::Fixed(LINE_H_BODY))
    .center();
    let controls = vec![
        named_button(
            state,
            kp,
            "sidebar-width.out",
            "−",
            tr("settings.narrow_sidebar"),
            |s| s.step_sidebar_width(-24.0),
        ),
        value,
        named_button(
            state,
            kp,
            "sidebar-width.in",
            "+",
            tr("settings.widen_sidebar"),
            |s| s.step_sidebar_width(24.0),
        ),
        action_button(state, kp, "sidebar-width.reset", "settings.reset", |s| {
            s.reset_sidebar_width()
        }),
    ];
    settings_action_row(
        cols,
        "settings.sidebar_width",
        "settings.width_of_the_left_sidebar_in_pixels_drag_its_edge_or_focus_it_for_arro",
        controls,
    )
}
