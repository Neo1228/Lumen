//! General, Appearance and Notifications panes.

use crate::icons::{self, AppIcon};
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
use lumen_i18n::Arg;

mod appearance;
mod notifications;
pub(in crate::view) use appearance::appearance_rows;
pub(super) use appearance::{preview_lines, zoom_button};
pub(in crate::view) use notifications::notifications_rows;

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

pub(in crate::view) fn general_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
            crate::view::widgets::plain_link_row::plain_link_row(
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
            // File names, setting keys and their values, not prose. The value has its own
            // line; a new entry shows only what is added.
            let (file, setting, after) = (&change.file, &change.setting, &change.after);
            match &change.before {
                Some(before) => format!("{file} · {setting}\n{before} → {after}"), // i18n-ignore
                None => format!("{file} · {setting}\n{after}"),                    // i18n-ignore
            }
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
