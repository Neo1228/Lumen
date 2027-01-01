//! Privacy and Advanced panes.

use crate::state::Confirm;
use crate::state::data_removal::Category;
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{
    action_button, destructive_action, muted_line, status_word, text_field,
};
use crate::view::settings::general::preview_lines;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_switch_row,
};
use crate::view::text::{fit_text, format_bytes, text_width_px};
use crate::view::theme::{
    CONTROL_LARGE, FS_BODY, FS_SMALL, RADIUS_MD, ROW_DETAIL_H, SPACE_2XL, SPACE_MD, dim, fg_body,
    green, yellow,
};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use lumen_i18n::Arg;

mod data;
use data::{clear_rows, data_rows};

/// The quiet "Open ›" at the end of a permission row: nine rows share one look, so none of them
/// competes with the row's own title, and its name says which permission it opens.
fn permission_link(
    state: &State,
    kp: &str,
    id: &str,
    name: &str,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let label = format!("{} \u{203a}", tr("ui_polish.privacy.open"));
    let width = (text_width_px(&label, FS_BODY, true) + 24.0).ceil();
    let key = format!("{kp}settings.{id}");
    let spec = ButtonSpec::new(&key, &label)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Md32)
        .height(CONTROL_LARGE)
        .width(width)
        .font(FS_BODY)
        .radius(RADIUS_MD);
    Button::new(spec)
        .on_press(press)
        .build(state)
        .label(tr_args(
            "ui_polish.privacy.open_aria",
            &[("name", Arg::Str(name))],
        ))
}

pub(in crate::view) fn privacy_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let opted_in = state.telemetry_pane().enabled;
    let mut rows = vec![
        settings_group_marker_desc("settings_a.privacy.data_sharing_title", ""),
        anchored(
            state,
            kp,
            "telemetry",
            settings_switch_row(
                state,
                cols,
                "settings.share_anonymous_usage_data",
                "platform.settings.telemetry_promise",
                opted_in,
                &format!("{kp}settings.telemetry.opt_in"),
                State::set_telemetry_opt_in,
            ),
        ),
        anchored(
            state,
            kp,
            "privacy-diagnostics",
            settings_action_row(
                cols,
                "settings_b.privacy.diagnostics",
                &tr("settings_b.privacy.diagnostics_desc"),
                vec![
                    action_button(
                        state,
                        kp,
                        "privacy.diagnostics",
                        "settings_b.privacy.diagnostics_create",
                        |s: &mut State| s.settings_create_diagnostics(),
                    ),
                    action_button(
                        state,
                        kp,
                        "privacy.view-diagnostics",
                        "settings_a.privacy.view_diagnostics",
                        |s: &mut State| s.settings_view_diagnostics(),
                    ),
                ],
            ),
        ),
    ];
    rows.extend(permission_rows(state, cols, kp));
    rows.push(settings_group_marker("settings.telemetry"));
    rows.push(settings_info_row(
        "settings.network_use",
        tr("settings.only_the_model_provider_you_choose_and_the_tools_you_run_are_con"),
    ));
    rows.push(settings_info_row(
        "settings_b.privacy.telemetry_env",
        tr("settings_b.privacy.telemetry_env_desc"),
    ));
    rows.extend(crate::view::settings::platform_rows::privacy_extra_rows(
        state, cols, kp,
    ));

    rows.extend(network_rows(state, kp));
    rows.extend(secret_rows(state, cols, kp));
    rows.extend(data_rows(state, cols, kp));
    rows.extend(clear_rows(state, cols, kp));
    rows.extend(removal_rows(state, cols, kp));
    rows
}

/// Links into the system permission pages that exist on this platform.
fn permission_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = Vec::new();
    // System permissions follow the telemetry card. Buttons exist only where the system has a
    // settings page to open.
    let os = crate::state::DesktopOs::current();
    let has_page = |pane: &str| crate::state::settings_page(os, pane).is_some();
    let (title_id, subtitle_id, _) = crate::state::privacy_card_ids(os);
    rows.push(settings_group_marker_desc(title_id, subtitle_id));
    let notify = state.notification_status();
    if has_page("notifications") {
        rows.push(anchored(
            state,
            kp,
            "permissions",
            settings_action_row(
                cols,
                "settings.notification_permission",
                &tr("settings_b.privacy.notifications_desc"),
                vec![permission_link(
                    state,
                    kp,
                    "permission.notifications.open",
                    &tr("settings.notification_permission"),
                    |s: &mut State| s.open_os_privacy(false),
                )],
            ),
        ));
    }
    if !notify.permission_note.is_empty() {
        rows.push(settings_info_row(
            "settings.notification_backend",
            lumen_i18n::tr_source(notify.permission_note),
        ));
    }
    if has_page("microphone") {
        rows.push(settings_action_row(
            cols,
            "settings_a.privacy.microphone",
            &tr("settings_a.privacy.microphone_desc"),
            vec![permission_link(
                state,
                kp,
                "permission.mic.open",
                &tr("settings_a.privacy.microphone"),
                |s: &mut State| s.open_os_privacy(true),
            )],
        ));
    }
    if has_page("camera") {
        rows.push(settings_action_row(
            cols,
            "settings_a.privacy.camera",
            &tr("settings_a.privacy.camera_desc"),
            vec![permission_link(
                state,
                kp,
                "permission.camera.open",
                &tr("settings_a.privacy.camera"),
                |s: &mut State| s.open_os_privacy_pane("camera"),
            )],
        ));
    }
    for (anchor, title, desc, pane) in [
        (
            "permission-screen",
            "settings_a.privacy.screen_recording",
            "settings_a.privacy.screen_recording_desc",
            "screen",
        ),
        (
            "permission-fulldisk",
            "settings_b.privacy.full_disk",
            "settings_b.privacy.full_disk_desc",
            "fulldisk",
        ),
        (
            "permission-localnetwork",
            "settings_b.privacy.local_network",
            "settings_b.privacy.local_network_desc",
            "localnetwork",
        ),
    ] {
        if !has_page(pane) {
            continue;
        }
        rows.push(anchored(
            state,
            kp,
            anchor,
            settings_action_row(
                cols,
                title,
                &tr(desc),
                vec![permission_link(
                    state,
                    kp,
                    &format!("permission.{pane}.open"),
                    &tr(title),
                    move |s: &mut State| s.open_os_privacy_pane(pane),
                )],
            ),
        ));
    }
    for (anchor, title, desc, pane, id) in [
        (
            "permission-accessibility",
            "settings_a.privacy.accessibility",
            "settings_a.privacy.accessibility_desc",
            "accessibility",
            "permission.accessibility.open",
        ),
        (
            "permission-automation",
            "settings_a.privacy.automation",
            "settings_a.privacy.automation_desc",
            "automation",
            "permission.automation.open",
        ),
        (
            "permission-bluetooth",
            "settings_a.privacy.bluetooth",
            "settings_a.privacy.bluetooth_desc",
            "bluetooth",
            "permission.bluetooth.open",
        ),
    ] {
        if !has_page(pane) {
            continue;
        }
        rows.push(anchored(
            state,
            kp,
            anchor,
            settings_action_row(
                cols,
                title,
                &tr(desc),
                vec![permission_link(
                    state,
                    kp,
                    id,
                    &tr(title),
                    move |s: &mut State| s.open_os_privacy_pane(pane),
                )],
            ),
        ));
    }
    rows
}

/// Every configured provider endpoint that can leave the machine.
fn network_rows(state: &State, kp: &str) -> Vec<El> {
    let mut rows = Vec::new();
    // SetPanesC43: every configured provider endpoint that can leave the machine.
    rows.push(settings_group_marker_desc(
        "settings.network",
        "settings.provider_endpoints_that_can_leave_this_computer",
    ));
    let endpoints = state.provider_endpoints();
    if endpoints.is_empty() {
        rows.push(anchored(
            state,
            kp,
            "network",
            settings_info_row(
                "settings.provider_endpoints",
                tr("settings.no_provider_endpoints_configured"),
            ),
        ));
    }
    for (index, (label, url, active)) in endpoints.into_iter().enumerate() {
        let detail = if active {
            url
        } else {
            format!("{} ({})", url, tr("settings.no_key_configured"))
        };
        let row = settings_info_row(label, detail);
        if index == 0 {
            rows.push(anchored(state, kp, "network", row));
        } else {
            rows.push(row);
        }
    }

    rows
}

/// Where API keys are stored and who can read the files.
fn secret_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = Vec::new();
    // SetPanesC43: where API keys are stored and whether the files are owner-only.
    rows.push(settings_group_marker_desc(
        "settings.secrets",
        "settings.where_api_keys_and_account_files_are_stored_and_who_can_read_them",
    ));
    let show_details = state.settings_ui().workflow().show_privacy_details;
    rows.push(anchored(
        state,
        kp,
        "privacy-details",
        settings_switch_row(
            state,
            cols,
            "settings_b.privacy.show_details",
            "settings_b.privacy.show_details_desc",
            show_details,
            &format!("{kp}settings.privacy.show_details"),
            State::settings_set_privacy_details,
        ),
    ));
    let secrets = state.privacy_secrets();
    if show_details {
        let config_note = if secrets.keychain {
            tr("settings.api_keys_keychain")
        } else {
            tr("settings.api_keys_files")
        };
        rows.push(anchored(
            state,
            kp,
            "secrets",
            settings_info_row("settings.key_storage", config_note),
        ));
        rows.push(settings_info_row(
            "settings.secret_storage",
            secret_storage_note(&secrets),
        ));
        if secrets.plaintext_keys > 0 {
            rows.push(settings_action_row(
                cols,
                "settings.plaintext_provider_keys",
                &tr_args(
                    "a11y_i18n.plural.settings.plaintext_provider_keys_found",
                    &[("count", Arg::Usize(secrets.plaintext_keys))],
                ),
                vec![destructive_action(
                    state,
                    kp,
                    "privacy.migrate_keys",
                    "settings.move_to_secure_storage",
                    state.settings_ui().confirm_armed(&Confirm::MigrateSecrets),
                    |s: &mut State| s.privacy_migrate_keys(),
                )],
            ));
        }
        let mode = if secrets.owner_only {
            tr("settings.owner_only")
        } else {
            tr("settings.readable_by_others")
        };
        let profile_note = if secrets.exists {
            tr_args(
                "settings.provider_file_state",
                &[
                    ("path", Arg::Str(&secrets.path)),
                    ("keys", Arg::Usize(secrets.key_count)),
                    ("mode", Arg::Str(&mode)),
                ],
            )
        } else {
            tr_args(
                "settings.provider_file_missing",
                &[("path", Arg::Str(&secrets.path))],
            )
        };
        rows.push(settings_info_row(
            "settings.provider_accounts_file",
            profile_note,
        ));
        let dotenv_state = if secrets.dotenv_exists {
            tr("settings.present")
        } else {
            tr("settings.missing")
        };
        let dotenv_note = tr_args(
            "settings.dotenv_state",
            &[
                ("path", Arg::Str(&secrets.dotenv_path)),
                ("state", Arg::Str(&dotenv_state)),
            ],
        );
        rows.push(settings_info_row("settings.dotenv_file", dotenv_note));
        let env_note = if secrets.env_configured.is_empty() {
            tr("settings.no_provider_env_vars_set")
        } else {
            secrets.env_configured.join(", ")
        };
        rows.push(settings_info_row(
            "settings.environment_variables",
            env_note,
        ));
    } else {
        rows.push(anchored(
            state,
            kp,
            "secrets",
            settings_info_row(
                "settings.key_storage",
                tr("settings_b.privacy.key_storage_desc"),
            ),
        ));
    }
    rows
}

/// "Remove Lumen data": the list `lumen uninstall` prints, and the command that removes it. The app
/// cannot empty its own data folder while it is using it.
fn removal_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let found = state.removal_inventory();
    let mut rows = vec![anchored(
        state,
        kp,
        "remove-data",
        settings_action_row(
            cols,
            "platform_cli.uninstall.title",
            "platform_cli.uninstall.desc",
            vec![action_button(
                state,
                kp,
                "privacy.removal",
                if found.is_some() {
                    "platform_cli.uninstall.hide"
                } else {
                    "platform_cli.uninstall.show"
                },
                State::toggle_removal_inventory,
            )],
        ),
    )];
    let Some(found) = found else {
        if state.removal_listing() {
            rows.push(settings_info_row(
                "platform_cli.uninstall.title",
                tr("settings.checking"),
            ));
        }
        return rows;
    };
    let lines: Vec<String> = found
        .entries
        .iter()
        .map(|entry| {
            let kind = tr(match entry.category {
                Category::Hook => "platform_cli.uninstall.hook",
                Category::Secret => "platform_cli.uninstall.secret",
                Category::LinkHandler => "platform_cli.uninstall.link",
                Category::Data => "platform_cli.uninstall.data",
                Category::Kept => "platform_cli.uninstall.kept",
            });
            format!("{kind}: {}", state.tilde_path(&entry.name)) // i18n-ignore
        })
        .collect();
    if found.unrecognised_data_dir {
        rows.push(muted_line(
            tr("platform_cli.uninstall.unrecognised"),
            cols.content_w - 32.0,
        ));
    }
    rows.extend(preview_lines(&lines, cols));
    rows.push(settings_action_row(
        cols,
        "platform_cli.uninstall.run",
        "platform_cli.uninstall.run_desc",
        vec![action_button(
            state,
            kp,
            "privacy.removal_copy",
            "settings.copy",
            State::copy_uninstall_command,
        )],
    ));
    rows
}

/// The network group of the Advanced pane: the proxy, and a replaced certificate store.
fn proxy_rows(state: &State, cols: SettingsCols, kp: &str, field_w: f32) -> Vec<El> {
    let trust_notice = state.certificate_override_notice();
    let proxy_url = state.pane_prefs().http_proxy_url.clone();
    let proxy_bypass = state.pane_prefs().http_proxy_bypass.clone();
    let proxy_bypass_placeholder = tr("settings_a.advanced.proxy_bypass_placeholder");
    // Lumen's network code speaks HTTP/1.1 only (no HTTP/2 stack is linked), so there is no
    // protocol switch to offer here.
    let mut rows = vec![
        settings_group_marker_desc(
            "settings_a.advanced.network",
            "settings_a.advanced.network_row_desc",
        ),
        anchored(
            state,
            kp,
            "advanced-proxy-url",
            settings_action_row(
                cols,
                "settings_a.advanced.http_proxy",
                "settings_a.advanced.http_proxy_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        crate::state::SettingsField::HttpProxyUrl,
                        if proxy_url.is_empty() {
                            "http://127.0.0.1:7890"
                        } else {
                            proxy_url.as_str()
                        },
                        field_w,
                    ),
                    action_button(state, kp, "advanced.proxy.save", "settings.save", |s| {
                        let value = s
                            .settings_ui()
                            .text(crate::state::SettingsField::HttpProxyUrl)
                            .to_owned();
                        if s.set_http_proxy_url(&value) {
                            s.settings_show_note(&tr("settings_a.advanced.proxy_saved"));
                        }
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "advanced-proxy-bypass",
            settings_action_row(
                cols,
                "settings_a.advanced.proxy_bypass",
                "settings_a.advanced.proxy_bypass_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        crate::state::SettingsField::HttpProxyBypass,
                        if proxy_bypass.is_empty() {
                            proxy_bypass_placeholder.as_str()
                        } else {
                            proxy_bypass.as_str()
                        },
                        field_w,
                    ),
                    action_button(state, kp, "advanced.bypass.save", "settings.save", |s| {
                        let value = s
                            .settings_ui()
                            .text(crate::state::SettingsField::HttpProxyBypass)
                            .to_owned();
                        s.set_http_proxy_bypass(&value);
                        s.settings_show_note(&tr("settings_a.advanced.proxy_saved"));
                    }),
                ],
            ),
        ),
    ];
    rows.extend(trust_notice.map(|notice| {
        let title = "settings_a.advanced.cert_override_title";
        settings_action_row(cols, title, &notice, Vec::new())
    }));
    rows
}

pub(in crate::view) fn advanced_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let doctor = state.settings_ui().doctor();
    let diagnostics = if let Some(why) = state.diagnostics_failure() {
        tr_args("editor_files.check.failed", &[("why", Arg::Str(why))])
    } else if state.diagnostics_has_run() {
        tr_args(
            "settings.n_plural_one_finding_other_findings_cargo_check",
            &[("n", Arg::Usize(state.inspector().diagnostics.len()))],
        )
    } else {
        tr_args(
            "settings.status_cargo_check",
            &[("status", Arg::Str(&tr("settings.not_run")))],
        )
    };
    let found = doctor
        .results()
        .iter()
        .filter(|probe| probe.found())
        .count();
    let summary = if doctor.running() {
        tr("settings.checking")
    } else if doctor.ran() {
        tr_args(
            "settings.found_total",
            &[
                ("found", Arg::Usize(found)),
                ("total", Arg::Usize(doctor.results().len())),
            ],
        )
    } else {
        tr("settings.not_run")
    };
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 76.0).max(120.0)
    } else {
        240.0
    };
    let mut rows: Vec<El> = Vec::new();
    rows.extend(proxy_rows(state, cols, kp, field_w));
    rows.extend([
        settings_group_marker_desc(
            "settings_a.advanced.uninstall",
            "settings_a.advanced.uninstall_desc",
        ),
        anchored(
            state,
            kp,
            "advanced-uninstall",
            settings_info_row(
                "settings_a.advanced.uninstall_title",
                tr("settings_a.advanced.uninstall_note"),
            ),
        ),
        anchored(
            state,
            kp,
            "advanced-data-dir",
            settings_info_row(
                "settings_a.advanced.data_dir",
                state.tilde_path(state.data_dir().to_string_lossy().as_ref()),
            ),
        ),
        settings_group_marker_desc(
            "settings.diagnostics",
            "settings.run_checks_on_the_files_lumen_reads",
        ),
        anchored(
            state,
            kp,
            "diagnostics",
            settings_action_row(
                cols,
                "visual_fix.advanced.workspace_check",
                &diagnostics,
                vec![action_button(state, kp, "diag", "settings.run", |s| {
                    s.run_diagnostics(true)
                })],
            ),
        ),
        settings_group_marker_desc(
            "settings.environment_doctor",
            "settings.check_which_tools_lumen_relies_on_are_installed",
        ),
        anchored(
            state,
            kp,
            "doctor",
            settings_action_row(
                cols,
                "visual_fix.advanced.required_tools",
                &summary,
                vec![action_button(
                    state,
                    kp,
                    "doctor.run",
                    "settings.check",
                    |s| s.run_doctor(),
                )],
            ),
        ),
    ]);
    for probe in doctor.results() {
        let detail = match (&probe.path, probe.version.is_empty()) {
            (Some(_), false) => probe.version.clone(),
            (Some(path), true) => path.clone(),
            (None, _) => probe.purpose.to_owned(),
        };
        rows.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
                .align(Align::Center)
                .gap(SPACE_MD)
                .padding(Edges::xy(SPACE_2XL, 0.0))
                .child(
                    El::text(probe.name, TITLE_FS_PX, fg_body())
                        .size(Size::Fixed(110.0), Size::Fixed(TITLE_LINE_H_PX)),
                )
                .child(
                    El::text(
                        fit_text(
                            &detail,
                            FS_SMALL,
                            (cols.content_w - 110.0 - 90.0 - 56.0).max(40.0),
                            false,
                        ),
                        FS_SMALL,
                        dim(),
                    )
                    .size(Size::Grow(1.0), Size::Fixed(DESC_LINE_H_PX)),
                )
                .child(if probe.found() {
                    status_word("settings.found", green(), 72.0)
                } else {
                    status_word("settings.not_found", yellow(), 72.0)
                }),
        );
    }
    rows
}

/// One line on where secrets live: the OS credential store, or the unencrypted owner-only file.
fn secret_storage_note(secrets: &crate::state::PrivacySecrets) -> String {
    let Some(status) = &secrets.store else {
        return if secrets.store_loading {
            tr("settings.secret_storage_checking")
        } else {
            tr("settings.secret_storage_unloaded")
        };
    };
    let mut parts = Vec::new();
    match status.native {
        Some(name) => parts.push(tr_args(
            "settings.secret_storage_native",
            &[
                ("name", Arg::Str(name)),
                ("count", Arg::Usize(status.native_count())),
            ],
        )),
        None => parts.push(tr("settings.secret_storage_no_native")),
    }
    let mode = if status.file_owner_only {
        tr("settings.owner_only")
    } else {
        tr("settings.readable_by_others")
    };
    parts.push(tr_args(
        "settings.secret_storage_file",
        &[
            ("count", Arg::Usize(status.file_count())),
            ("mode", Arg::Str(&mode)),
        ],
    ));
    if let Some(error) = &status.last_native_error {
        parts.push(tr_args(
            "settings.secret_storage_last_error",
            &[("error", Arg::Str(error))],
        ));
    }
    parts.join(" · ")
}
