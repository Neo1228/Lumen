//! General, Appearance and Notifications panes.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    DiffDefaultView, Lang, MenuBarMode, NotifyEvent, NotifySound, ReduceMotion, SettingsField,
    SettingsSub, TabOrder,
};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, muted_line, named_button, text_field};
use crate::view::settings::glyphs;
use crate::view::settings::i18n::tr;
use crate::view::settings::link_row::{Subtitle, link_row};
use crate::view::settings::metrics::{TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_select_row, settings_switch_row, settings_toggle_row,
};
use crate::view::theme::{ALPHA_ROW_HOVER, FS_BODY, FS_MD, ICON_SM};
use crate::view::theme::{fg_text, muted};
use crate::view::widgets::disclosure_chevron;

/// The Theme row's three modes: follow the OS, or force dark or light.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ThemeMode {
    System,
    Dark,
    Light,
}

fn theme_mode(state: &State) -> ThemeMode {
    if state.settings_ui().prefs().follow_system_theme {
        ThemeMode::System
    } else if state.settings().theme_dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

fn set_theme_mode(state: &mut State, mode: ThemeMode) {
    match mode {
        ThemeMode::System => state.set_theme_follow_system(true),
        ThemeMode::Dark => state.set_theme(true),
        ThemeMode::Light => state.set_theme(false),
    }
}

/// Segment options for a toggle row: `current` marks the selected entry.
pub(super) fn choice_options<'a, T: Copy + PartialEq>(
    current: T,
    choices: &[(&'a str, &'a str, T)],
) -> Vec<(&'a str, &'a str, bool, T)> {
    choices
        .iter()
        .map(|&(label, key, value)| (label, key, current == value, value))
        .collect()
}

fn theme_slot_row(state: &State, cols: SettingsCols, kp: &str, dark: bool) -> El {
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

pub(super) fn general_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let tab_keys = ["settings.tab_order.recent", "settings.tab_order.position"];
    let tab_options: Vec<(&str, &str, bool, TabOrder)> = TabOrder::ALL
        .iter()
        .zip(tab_keys)
        .map(|(order, key)| {
            (
                order.label(),
                key,
                state.settings_ui().prefs().tab_order == *order,
                *order,
            )
        })
        .collect();
    let editor_value = if state.settings().vim_mode {
        tr("settings.vim")
    } else if state.settings_ui().prefs().diff_default_view == DiffDefaultView::SideBySide {
        tr("settings_a.general.diffs_side_by_side")
    } else {
        tr("settings_a.general.diffs_inline")
    };
    let (folder_path, folder_value) = state.workspace_folder_summary();
    let open_in_value = {
        let labels: Vec<String> = state
            .open_in_apps()
            .into_iter()
            .map(|app| app.label)
            .collect();
        if labels.is_empty() {
            tr("settings.general.no_apps")
        } else {
            labels.join(", ")
        }
    };
    let mut rows = vec![
        settings_group_marker("settings.general.workspaces"),
        anchored(
            state,
            kp,
            "workdir",
            link_row(
                state,
                cols,
                &format!("{kp}settings.link.workspaces"),
                icons::svg(AppIcon::Folder),
                "settings.general.workspace_folder",
                &folder_path,
                Subtitle::Mono,
                &tr(&folder_value),
                SettingsSub::WorkspaceFolder,
            ),
        ),
        anchored(
            state,
            kp,
            "worktree-sources",
            link_row(
                state,
                cols,
                &format!("{kp}settings.link.worktrees"),
                icons::svg(AppIcon::GitFork),
                "settings.general.worktree_sources",
                "settings.general.worktree_sources_desc",
                Subtitle::Text,
                &tr(&state.worktree_sources_summary()),
                SettingsSub::Worktrees,
            ),
        ),
        anchored(
            state,
            kp,
            "open-in",
            link_row(
                state,
                cols,
                &format!("{kp}settings.link.open-in"),
                glyphs::APP_WINDOW,
                "settings.general.open_in",
                "settings.general.open_in_desc",
                Subtitle::Text,
                &open_in_value,
                SettingsSub::OpenIn,
            ),
        ),
        settings_group_marker("settings.general.tabs"),
        anchored(
            state,
            kp,
            "tab-order",
            settings_select_row(
                state,
                small,
                "settings.general.tab_order",
                "settings.general.tab_order_desc",
                &tab_options,
                "tab_order",
                kp,
                State::set_tab_order,
            ),
        ),
        anchored(
            state,
            kp,
            "preview-tabs",
            settings_switch_row(
                state,
                cols,
                "settings.general.preview_tabs",
                "settings.general.preview_tabs_desc",
                state.settings_ui().prefs().preview_tabs,
                &format!("{kp}settings.preview_tabs"),
                State::set_preview_tabs,
            ),
        ),
        settings_group_marker("settings.editor"),
        anchored(
            state,
            kp,
            "auto-save",
            settings_switch_row(
                state,
                cols,
                "settings.general.auto_save",
                "settings.general.auto_save_desc",
                state.settings_ui().prefs().auto_save,
                &format!("{kp}settings.auto_save"),
                State::set_auto_save,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-link",
            crate::view::settings_a_parts::plain_link_row::plain_link_row(
                state,
                cols,
                &format!("{kp}settings.link.editor"),
                "settings.general.editor_link",
                "settings.saving_editor_diff_and_markdown_options",
                &editor_value,
                SettingsSub::EditorDiffs,
            ),
        ),
        settings_group_marker("settings.general.confirmations"),
        anchored(
            state,
            kp,
            "confirm-close-pinned",
            settings_switch_row(
                state,
                cols,
                "settings.general.confirm_close_pinned",
                "",
                state.settings_ui().prefs().confirm_close_pinned,
                &format!("{kp}settings.confirm.close_pinned"),
                State::set_confirm_close_pinned,
            ),
        ),
        anchored(
            state,
            kp,
            "confirm-close-running",
            settings_switch_row(
                state,
                cols,
                "settings.general.confirm_close_running",
                "settings_a.general.confirm_close_running_desc",
                state.settings_ui().prefs().confirm_close_running,
                &format!("{kp}settings.confirm.close_running"),
                State::set_confirm_close_running,
            ),
        ),
        anchored(
            state,
            kp,
            "confirm-delete-workspace",
            settings_switch_row(
                state,
                cols,
                "settings.general.confirm_delete_workspace",
                "",
                state.confirm_delete_workspace(),
                &format!("{kp}settings.confirm.delete_workspace"),
                State::set_confirm_delete_workspace,
            ),
        ),
        anchored(
            state,
            kp,
            "confirm-delete-automation",
            settings_switch_row(
                state,
                cols,
                "settings.general.confirm_delete_automation",
                "settings.its_run_history_is_deleted_too",
                state.settings_ui().prefs().confirm_delete_automation,
                &format!("{kp}settings.confirm.delete_automation"),
                State::set_confirm_delete_automation,
            ),
        ),
        anchored(
            state,
            kp,
            "confirm-force-push",
            settings_switch_row(
                state,
                cols,
                "settings_a.general.confirm_force_push",
                "settings_a.general.confirm_force_push_desc",
                state.settings_ui().prefs().confirm_force_push,
                &format!("{kp}settings.confirm.force_push"),
                State::set_confirm_force_push,
            ),
        ),
    ];
    let cli_path = std::env::current_exe()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "lumen".to_owned());
    let status = crate::view::settings::about::status_text(state.update_status());
    let copy_cli_path = cli_path.clone();
    rows.extend(settings_file_rows(state, cols, kp));
    rows.extend([
        settings_group_marker_desc(
            "settings_a.general.command_line",
            "settings_a.general.command_line_desc",
        ),
        anchored(
            state,
            kp,
            "cli",
            settings_action_row(
                cols,
                "settings_a.general.command_line",
                &cli_path,
                vec![action_button(
                    state,
                    kp,
                    "cli.copy",
                    "settings.copy",
                    move |s| {
                        s.copy_text(&copy_cli_path, &tr("settings_a.general.command_line"));
                    },
                )],
            ),
        ),
        settings_group_marker_desc(
            "settings.updates",
            "settings.check_for_app_updates_and_install_a_newer_version",
        ),
        anchored(
            state,
            kp,
            "update-check",
            settings_action_row(
                cols,
                "settings.check_for_updates",
                &status,
                vec![action_button(
                    state,
                    kp,
                    "update-check",
                    "settings.check_now",
                    |s| {
                        s.check_for_updates();
                    },
                )],
            ),
        ),
    ]);
    rows
}

/// Most preview lines shown before the rest is counted.
const PREVIEW_LINES: usize = 12;

/// A preview list: one line per change, the tail counted.
pub(super) fn preview_lines(lines: &[String], cols: SettingsCols) -> Vec<El> {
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

/// Export and import of the settings file, with the preview of a pending import.
fn settings_file_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let field_w = (cols.content_w * 0.34).clamp(120.0, 260.0);
    let mut rows = vec![
        settings_group_marker_desc("platform_cli.backup.title", "platform_cli.backup.desc"),
        anchored(
            state,
            kp,
            "settings-export",
            settings_action_row(
                cols,
                "platform_cli.backup.export",
                "platform_cli.backup.export_desc",
                vec![action_button(
                    state,
                    kp,
                    "profile.export",
                    "platform_cli.backup.export_button",
                    State::export_settings_profile,
                )],
            ),
        ),
        anchored(
            state,
            kp,
            "settings-import",
            settings_action_row(
                cols,
                "platform_cli.backup.import",
                "platform_cli.backup.import_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::ProfileImportPath,
                        "platform_cli.backup.path",
                        field_w,
                    ),
                    action_button(
                        state,
                        kp,
                        "profile.browse",
                        "a11y_i18n.settings.browse",
                        |s| {
                            s.pick_settings_file(SettingsField::ProfileImportPath);
                        },
                    ),
                    action_button(
                        state,
                        kp,
                        "profile.preview",
                        "platform_cli.transfer.preview",
                        State::preview_settings_import,
                    ),
                ],
            ),
        ),
    ];
    let Some(plan) = state.settings_import() else {
        return rows;
    };
    let mut lines: Vec<String> = plan
        .changes
        .iter()
        .map(|change| {
            let before = change.before.as_deref().unwrap_or("—");
            // File names, setting keys and their values, not prose.
            let (file, setting, after) = (&change.file, &change.setting, &change.after);
            format!("{file} · {setting}: {before} → {after}") // i18n-ignore
        })
        .collect();
    if plan.app.is_some() {
        lines.push(tr("platform_cli.backup.app_flags"));
    }
    lines.extend(plan.missing_plugins.iter().map(|plugin| {
        tr_args(
            "platform_cli.backup.plugin_missing",
            &[
                ("id", Arg::Str(&plugin.id)),
                ("source", Arg::Str(&plugin.source)),
            ],
        )
    }));
    rows.extend(preview_lines(&lines, cols));
    rows.push(settings_action_row(
        cols,
        "platform_cli.backup.confirm",
        "platform_cli.backup.confirm_desc",
        vec![
            action_button(
                state,
                kp,
                "profile.cancel",
                "platform_cli.transfer.cancel",
                State::cancel_settings_import,
            ),
            action_button(
                state,
                kp,
                "profile.apply",
                "platform_cli.transfer.apply",
                State::apply_settings_import,
            ),
        ],
    ));
    rows
}

/// The modes this platform offers, with their labels and element keys.
fn menu_bar_choices() -> Vec<(&'static str, &'static str, MenuBarMode)> {
    MenuBarMode::available()
        .into_iter()
        .map(|mode| match mode {
            MenuBarMode::Native => ("settings.menu_bar.native", "settings.menu_bar.native", mode),
            MenuBarMode::InWindow => (
                "settings.menu_bar.in_window",
                "settings.menu_bar.in_window",
                mode,
            ),
            MenuBarMode::Hidden => ("settings.menu_bar.hidden", "settings.menu_bar.hidden", mode),
        })
        .collect()
}

/// The mode to highlight: a stored `Native` choice on a platform without a system bar means the
/// in-window bar is what the user sees.
fn shown_menu_bar_mode(mode: MenuBarMode) -> MenuBarMode {
    if MenuBarMode::available().contains(&mode) {
        mode
    } else {
        MenuBarMode::InWindow
    }
}

const ROTATE_CCW: &str = include_str!("../../../../../assets/icons/rotate-ccw.svg");

/// An outline button holding a 12px icon (and optionally a label), 32px tall. Disabled, it is a
/// plain dimmed box: no press, no hover. The one stepper button of the settings pages.
pub(super) fn zoom_button(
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
                14.0,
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
        .height(32.0)
        .width(width)
        .font(FS_MD);
    if hovered {
        spec = spec.ink(t().accent_foreground);
    }
    Button::new(spec).on_press(on_press).build(state)
}

fn zoom_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    let zoom = state.ui_zoom();
    let percent = (zoom * 100.0).round() as i32;
    let value = El::text(
        tr_args(
            "settings.percent",
            &[("percent", Arg::Usize(percent as usize))],
        ),
        FS_MD,
        fg_text(),
    )
    .size(Size::Fixed(56.0), Size::Fixed(20.0))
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
    settings_action_row(
        cols,
        "settings.ui_zoom",
        "settings_a.appearance.zoom_desc",
        controls,
    )
}

pub(super) fn appearance_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let panels = state.panels();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let pane_prefs = state.pane_prefs();
    let system_label = tr("settings.system").to_string();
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
        ),
        anchored(
            state,
            kp,
            "appearance-advanced",
            advanced_row(state, cols, kp),
        ),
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
                        14.0,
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
                        14.0,
                        32.0,
                        56.0,
                        |s| {
                            s.import_kitty_config();
                        },
                    ),
                ],
            ),
        ),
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
    rows.extend(super::experimental::appearance_flag_rows(state, cols, kp));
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
fn advanced_row(state: &State, _cols: SettingsCols, kp: &str) -> El {
    let open = state.appearance_advanced();
    let key = format!("{kp}settings.appearance.advanced");
    let hovered = crate::view::widgets::is_hovered(state, &key);
    let label = tr("newws.advanced");
    crate::view::widgets::press::Pressable::new(key, label.clone())
        .access(lumen_framework::AccessInfo::default().with_expanded(open))
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(44.0))
                .padding(Edges::xy(0.0, 0.0))
                .align(Align::Center)
                .gap(8.0)
                .then_if(hovered, |el| {
                    el.fill(crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER))
                })
                .child(
                    El::text(label, FS_MD, fg_text())
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(20.0)),
                )
                .child(disclosure_chevron(
                    "appearance.advanced.chevron",
                    open,
                    16.0,
                    muted(),
                )),
            |s: &mut State| s.toggle_appearance_advanced(),
        )
}

/// Sidebar width as a stepper/// Sidebar width as a stepper: narrower, pixel value, wider and reset.
fn sidebar_width_row(state: &State, cols: SettingsCols, kp: &str) -> El {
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
    .size(Size::Fixed(56.0), Size::Fixed(18.0))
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

/// One edge of the quiet-hours window: earlier, time value, later (30 minute steps).
fn quiet_time_row(state: &State, cols: SettingsCols, kp: &str, start: bool) -> El {
    let prefs = state.settings_ui().prefs();
    let minutes = if start {
        prefs.quiet_start
    } else {
        prefs.quiet_end
    };
    let value = El::text(
        crate::state::format_minutes_of_day(minutes),
        FS_BODY,
        fg_text(),
    )
    .medium()
    .size(Size::Fixed(48.0), Size::Fixed(18.0))
    .center();
    let step = |id: &str, name: &str, icon: AppIcon, press: fn(&mut State)| {
        zoom_button(
            state,
            &format!("{kp}settings.{id}"),
            tr(name).to_string(),
            icons::svg(icon),
            None,
            true,
            press,
        )
    };
    let controls = if start {
        vec![
            step(
                "quiet-start.earlier",
                "settings.quiet_hours_start_30_minutes_earlier",
                AppIcon::Minus,
                |s| s.adjust_quiet_start(-30),
            ),
            value,
            step(
                "quiet-start.later",
                "settings.quiet_hours_start_30_minutes_later",
                AppIcon::Plus,
                |s| s.adjust_quiet_start(30),
            ),
        ]
    } else {
        vec![
            step(
                "quiet-end.earlier",
                "settings.quiet_hours_end_30_minutes_earlier",
                AppIcon::Minus,
                |s| s.adjust_quiet_end(-30),
            ),
            value,
            step(
                "quiet-end.later",
                "settings.quiet_hours_end_30_minutes_later",
                AppIcon::Plus,
                |s| s.adjust_quiet_end(30),
            ),
        ]
    };
    settings_action_row(
        cols,
        if start {
            "settings.quiet_hours_start"
        } else {
            "settings.quiet_hours_end"
        },
        if start {
            "settings.local_time_the_do_not_disturb_schedule_starts"
        } else {
            "settings.local_time_the_do_not_disturb_schedule_ends"
        },
        controls,
    )
}

/// Element keys of the sound choices of `kind`.
fn sound_keys(kind: &str) -> Vec<String> {
    NotifySound::ALL
        .iter()
        .map(|sound| format!("settings.sound.{kind}.{}", sound.label().to_lowercase()))
        .collect()
}

/// Select options for an event's notification sound.
fn sound_options(keys: &[String], current: NotifySound) -> Vec<(&str, &str, bool, NotifySound)> {
    NotifySound::ALL
        .iter()
        .zip(keys)
        .map(|(&sound, key)| (sound.label(), key.as_str(), sound == current, sound))
        .collect()
}

pub(super) fn notifications_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    use crate::view::settings::rows::settings_switch_row_ex;
    let prefs = state.settings_ui().prefs();
    let enabled = state.settings().notifications;
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let (turn_keys, agent_keys) = (sound_keys("turn"), sound_keys("agent"));
    let event_row = |icon: Option<AppIcon>,
                     title: &str,
                     desc: &str,
                     on: bool,
                     id: &str,
                     action: fn(&mut State, bool)| {
        anchored(
            state,
            kp,
            id,
            settings_switch_row_ex(
                state,
                cols,
                icon,
                title,
                desc,
                on,
                &format!("{kp}settings.notify.{id}"),
                !enabled,
                action,
            ),
        )
    };
    let mut rows = vec![
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "notifications",
            settings_switch_row(
                state,
                cols,
                "settings_a.notify.enable_title",
                "settings_a.notify.enable_desc",
                enabled,
                &format!("{kp}settings.notify"),
                State::set_notifications,
            ),
        ),
        settings_group_marker("ui_polish.notify.group_events"),
        event_row(
            Some(AppIcon::CircleCheck),
            "settings.turn_complete",
            "fixup.notify.turn_desc",
            prefs.notifies(NotifyEvent::TurnComplete),
            "notify-turn",
            |s, on| s.set_notify_event(NotifyEvent::TurnComplete, on),
        ),
        event_row(
            Some(AppIcon::Bot),
            "settings_a.notify.agent_task_title",
            "settings_a.notify.agent_task_desc",
            prefs.notifies(NotifyEvent::AgentComplete),
            "notify-agent",
            State::set_notify_agent,
        ),
        event_row(
            Some(AppIcon::MessageCircleQuestion),
            "settings_a.notify.agent_input_title",
            "settings_a.notify.agent_input_desc",
            prefs.notifies(NotifyEvent::ApprovalNeeded),
            "notify-approval",
            State::set_notify_approval,
        ),
        event_row(
            Some(AppIcon::CircleAlert),
            "settings.errors",
            "fixup.notify.error_desc",
            prefs.notifies(NotifyEvent::Error),
            "notify-error",
            |s, on| s.set_notify_event(NotifyEvent::Error, on),
        ),
        event_row(
            Some(AppIcon::ListChecks),
            "fixup.notify.job_title",
            "fixup.notify.job_desc",
            prefs.notifies(NotifyEvent::BackgroundJob),
            "notify-job",
            |s, on| s.set_notify_event(NotifyEvent::BackgroundJob, on),
        ),
        event_row(
            Some(AppIcon::Siren),
            "settings.terminal_bell",
            "settings_a.notify.bell_desc",
            prefs.notifies(NotifyEvent::TerminalBell),
            "notify-bell",
            State::set_notify_terminal_bell,
        ),
    ];
    rows.push(anchored(
        state,
        kp,
        "notify-perf-disk",
        settings_switch_row_ex(
            state,
            cols,
            Some(AppIcon::Folder),
            "settings_a.notify.perf_disk",
            "settings_a.notify.perf_disk_desc",
            prefs.perf_disk_notice,
            &format!("{kp}settings.notify.perf_disk"),
            false,
            State::set_perf_disk_notice,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "notify-perf-tabs",
        settings_switch_row_ex(
            state,
            cols,
            Some(AppIcon::Globe),
            "settings_a.notify.perf_tabs",
            "settings_a.notify.perf_tabs_desc",
            prefs.perf_tabs_notice,
            &format!("{kp}settings.notify.perf_tabs"),
            false,
            State::set_perf_tabs_notice,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "notify-perf-history",
        settings_switch_row_ex(
            state,
            cols,
            Some(AppIcon::History),
            "settings_a.notify.perf_history",
            "settings_a.notify.perf_history_desc",
            prefs.perf_history_notice,
            &format!("{kp}settings.notify.perf_history"),
            false,
            State::set_perf_history_notice,
        ),
    ));
    rows.push(settings_group_marker("ui_polish.notify.group_where"));
    rows.extend([
        // Text only: the other rows of this group have no glyph that fits.
        event_row(
            None,
            "settings_a.notify.hidden_workspaces",
            "settings_a.notify.hidden_workspaces_desc",
            prefs.notify_hidden_workspaces,
            "notify-hidden-workspaces",
            State::set_notify_hidden_workspaces,
        ),
        // Windows has no badge this app can set.
        #[cfg(not(windows))]
        event_row(
            None,
            crate::state::unread_badge_id(crate::state::DesktopOs::current()),
            "settings_a.notify.dock_unread_desc",
            prefs.dock_unread,
            "notify-dock-unread",
            State::set_dock_unread,
        ),
    ]);
    rows.push(event_row(
        None,
        "settings.mute_while_focused",
        "settings_a.notify.focused_desc",
        prefs.suppress_when_focused,
        "notify-focused",
        State::set_suppress_when_focused,
    ));
    rows.push(anchored(
        state,
        kp,
        "notify-dnd",
        settings_switch_row(
            state,
            cols,
            "settings.do_not_disturb",
            "settings.silence_desktop_banners_and_sounds_keep_the_inbox",
            prefs.dnd,
            &format!("{kp}settings.notify.dnd"),
            State::set_dnd,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "notify-quiet",
        settings_switch_row(
            state,
            cols,
            "settings.quiet_hours",
            "settings.scheduled_hours_that_silence_banners_and_sound",
            prefs.quiet_hours,
            &format!("{kp}settings.notify.quiet"),
            State::set_quiet_hours,
        ),
    ));
    if prefs.quiet_hours {
        rows.push(anchored(
            state,
            kp,
            "notify-quiet-start",
            quiet_time_row(state, cols, kp, true),
        ));
        rows.push(anchored(
            state,
            kp,
            "notify-quiet-end",
            quiet_time_row(state, cols, kp, false),
        ));
    }
    rows.push(settings_group_marker("ui_polish.notify.group_sound"));
    // Rows that would do nothing without a sound player are left out.
    let sound_ok = state.notification_status().sound_supported;
    if sound_ok {
        rows.push(event_row(
            Some(AppIcon::Play),
            "settings.notification_sounds",
            "fixup.notify.sounds_desc",
            prefs.notify_sound,
            "notify-sound",
            State::set_notify_sound,
        ));
        rows.push(anchored(
            state,
            kp,
            "notify-turn-sound",
            settings_select_row(
                state,
                small,
                "settings_a.notify.sound_title",
                "fixup.notify.turn_sound_desc",
                &sound_options(&turn_keys, prefs.sound_for_kind("turn")),
                "notify_default_sound",
                kp,
                |s, sound| s.set_turn_notify_sound(sound),
            ),
        ));
        rows.push(anchored(
            state,
            kp,
            "notify-agent-sound",
            settings_select_row(
                state,
                small,
                "fixup.notify.agent_sound_title",
                "fixup.notify.agent_sound_desc",
                &sound_options(&agent_keys, prefs.sound_for_kind("agent")),
                "notify_agent_sound",
                kp,
                |s, sound| s.set_agent_notify_sound(sound),
            ),
        ));
    }
    let custom_path = prefs.notification_custom_file.clone();
    let custom_w = if cols.stacked {
        (cols.content_w - 8.0 - 66.0).max(100.0)
    } else {
        232.0
    };
    if sound_ok {
        rows.push(anchored(
            state,
            kp,
            "notify-custom-file",
            settings_action_row(
                cols,
                "settings_a.notify.custom_file_path_title",
                "settings_a.notify.custom_file_path_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::NotifyCustomFile,
                        "settings_a.notify.custom_file_path_placeholder",
                        custom_w,
                    ),
                    action_button(state, kp, "notify.custom.file", "settings.save", |s| {
                        let path = s
                            .settings_ui()
                            .text(SettingsField::NotifyCustomFile)
                            .to_owned();
                        s.set_notification_custom_file(&path);
                    }),
                ],
            ),
        ));
    }
    if sound_ok && !custom_path.is_empty() {
        rows.push(settings_info_row(
            "settings_a.notify.custom_file_current",
            crate::view::inspector::fit_path::fit_middle(
                &custom_path,
                crate::view::theme::FS_LABEL,
                (cols.content_w - 32.0).max(80.0),
                false,
            ),
        ));
    }
    if sound_ok
        && !custom_path.is_empty()
        && crate::state::sound_volume_supported(crate::state::DesktopOs::current())
    {
        rows.push(anchored(
            state,
            kp,
            "notify-volume",
            settings_select_row(
                state,
                small,
                "settings_a.notify.volume",
                "settings_a.notify.volume_desc",
                &choice_options(
                    match prefs.notification_volume {
                        0..=37 => 25u8,
                        38..=62 => 50,
                        63..=87 => 75,
                        _ => 100,
                    },
                    &[
                        ("25%", "settings.volume.25", 25u8),
                        ("50%", "settings.volume.50", 50u8),
                        ("75%", "settings.volume.75", 75u8),
                        ("100%", "settings.volume.100", 100u8),
                    ],
                ),
                "notify_volume",
                kp,
                State::set_notification_volume,
            ),
        ));
    }
    rows.push(settings_group_marker("ui_polish.notify.group_system"));
    rows.push(anchored(
        state,
        kp,
        "notify-test",
        row()
            .size(Size::Grow(1.0), Size::Fixed(48.0))
            .align(Align::Center)
            .padding(Edges::xy(20.0, 8.0))
            .child(if enabled {
                action_button(
                    state,
                    kp,
                    "notify.test",
                    "settings_a.notify.send_test",
                    |s| {
                        s.send_test_notification();
                    },
                )
            } else {
                crate::view::settings::fields::outline_button(
                    state,
                    &tr("settings_a.notify.send_test"),
                    &format!("{kp}settings.notify.test"),
                    (crate::view::text::text_width_px(
                        &tr("settings_a.notify.send_test"),
                        14.0,
                        true,
                    ) + 32.0)
                        .ceil(),
                )
            }),
    ));
    if cfg!(target_os = "macos") {
        rows.push(anchored(
            state,
            kp,
            "notify-system",
            settings_action_row(
                cols,
                "settings_a.notify.system_title",
                "settings_a.notify.system_desc",
                vec![action_button(
                    state,
                    kp,
                    "notify.system",
                    "settings_a.notify.open_system",
                    State::open_notification_settings,
                )],
            ),
        ));
    }
    rows.extend([
        anchored(
            state,
            kp,
            "notify-permission",
            settings_info_row(
                "settings.notification_permission",
                tr("settings_a.general.notification_permission_desc"),
            ),
        ),
        settings_group_marker_desc(
            "settings.muted_workspaces",
            "settings.workspaces_whose_notifications_are_turned_off",
        ),
    ]);
    let muted = state.muted_workspace_paths();
    let summary = if muted.is_empty() {
        tr("settings.no_workspace_is_muted").to_string()
    } else {
        tr_args(
            "settings.n_plural_one_workspace_muted_other_workspaces_muted",
            &[("n", Arg::Usize(muted.len()))],
        )
    };
    rows.push(anchored(
        state,
        kp,
        "notify-muted",
        settings_info_row("settings.muted_workspaces", summary),
    ));
    for (index, path) in muted.iter().enumerate() {
        let target = path.clone();
        rows.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(44.0))
                .align(Align::Center)
                .gap(6.0)
                .padding(Edges::xy(20.0, 0.0))
                .child(
                    El::text(
                        crate::view::inspector::fit_path::fit_middle(
                            path,
                            TITLE_FS_PX,
                            (cols.content_w - 130.0).max(40.0),
                            false,
                        ),
                        TITLE_FS_PX,
                        crate::view::theme::fg_body(),
                    )
                    .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX)),
                )
                .child(named_button(
                    state,
                    kp,
                    &format!("notify.unmute.{index}"),
                    "settings.unmute",
                    tr_args("settings.unmute_path", &[("path", Arg::Str(path))]),
                    move |s| s.unmute_workspace_path(&target),
                )),
        );
    }
    if muted.is_empty() {
        rows.push(muted_line(
            tr("settings.mute_a_workspace_from_its_repository_settings").to_string(),
            cols.content_w - 32.0,
        ));
    }
    rows
}
