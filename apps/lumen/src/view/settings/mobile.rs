//! Mobile pane: start the companion, read the pairing code or scan its QR code, copy the address,
//! and list or revoke paired devices.

use std::cell::RefCell;
use std::rc::Rc;

use crate::state::i18n::Arg;
use crate::state::{SettingsField, TailnetDiagnosis, tailnet_diagnosis_text};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, action_button_width, named_button, text_field};
use crate::view::settings::general::choice_options;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{
    DESC_LINE_H_PX, LABEL_H_COMFORTABLE_PX, TITLE_FS_PX, TITLE_LINE_H_PX,
};
use crate::view::settings::rows::settings_label_col;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_select_row, settings_switch_row, settings_toggle_row,
    settings_toggle_row_locked,
};
use crate::view::text::{fit_text, short_time_ago};
use crate::view::theme::{FS_LABEL, RADIUS_MD, dim, fg_body, fg_text};
use lumen_core::qr;

const QR_SIZE: f32 = 192.0;
const QR_QUIET: usize = 4;

thread_local! {
    /// Last pairing address encoded: the pane rebuilds every frame, encoding does not.
    static QR_CACHE: RefCell<Option<(String, Rc<qr::QrCode>)>> = const { RefCell::new(None) };
}

fn cached_qr(url: &str) -> Option<Rc<qr::QrCode>> {
    let hit = QR_CACHE.with(|cache| {
        let cache = cache.borrow();
        cache
            .as_ref()
            .and_then(|(cached, code)| (cached == url).then(|| Rc::clone(code)))
    });
    if let Some(code) = hit {
        return Some(code);
    }
    let code = Rc::new(qr::encode(url)?);
    QR_CACHE.with(|cache| {
        *cache.borrow_mut() = Some((url.to_owned(), Rc::clone(&code)));
    });
    Some(code)
}

/// `123456` as `123 456`.
fn grouped(code: &str) -> String {
    let mut out = String::new();
    for (index, c) in code.chars().enumerate() {
        if index > 0 && index % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// `ab12cd34...` as uppercase four-character groups for the Settings fingerprint row.
fn fingerprint_groups(fingerprint: &str) -> String {
    let upper = fingerprint.to_ascii_uppercase();
    upper
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

fn tls_mode_label(mode: crate::state::TlsMode) -> String {
    match mode {
        crate::state::TlsMode::Https => tr("settings.tls_https_local_ca").to_string(),
        crate::state::TlsMode::Proxy => tr("settings.tls_https_proxy").to_string(),
        crate::state::TlsMode::Http => tr("settings.tls_http_this_machine").to_string(),
    }
}

/// Pairing QR code drawing: dark modules as rectangles on a white quiet-zone card.
fn pairing_qr_row(matrix: &qr::QrCode, url: &str, cols: SettingsCols, kp: &str, key: &str) -> El {
    let total = matrix.size + 2 * QR_QUIET;
    let cell = (QR_SIZE / total as f32).floor().max(1.0);
    let drawn = cell * total as f32;
    let offset = (QR_SIZE - drawn) / 2.0;
    let mut card = row()
        .key(format!("{kp}settings.mobile.{key}"))
        .role("img")
        .label(tr("settings.pairing_qr_code"))
        .access(
            // The address only: the fragment is the one-time pairing secret.
            lumen_framework::AccessInfo::default()
                .with_description(url.split('#').next().unwrap_or_default()),
        )
        .size(Size::Fixed(QR_SIZE), Size::Fixed(QR_SIZE))
        .fill(crate::view::brand::WHITE)
        .radius(RADIUS_MD)
        .clip();
    for row_index in 0..matrix.size {
        for col_index in 0..matrix.size {
            if !matrix.module(row_index, col_index) {
                continue;
            }
            let x = offset + (col_index + QR_QUIET) as f32 * cell;
            let y = offset + (row_index + QR_QUIET) as f32 * cell;
            card = card.child(
                row()
                    .size(Size::Fixed(cell), Size::Fixed(cell))
                    .fill(crate::view::brand::BLACK)
                    .absolute(x, y),
            );
        }
    }
    let description = tr("settings.scan_with_the_phone_to_open_the_pairing_address");
    let desc_w = if cols.stacked {
        (cols.content_w - 16.0).max(80.0)
    } else {
        (cols.content_w - QR_SIZE - 56.0).max(120.0)
    };
    let label = settings_label_col(
        "settings.pairing_qr_code",
        fit_text(&description, FS_LABEL, desc_w, false),
        LABEL_H_COMFORTABLE_PX,
        4.0,
    );
    let height = QR_SIZE + 24.0;
    if cols.stacked {
        col()
            .size(Size::Grow(1.0), Size::Fixed(height + 54.0))
            .align(Align::Start)
            .gap(8.0)
            .padding(Edges::xy(0.0, 12.0))
            .child(label)
            .child(card)
    } else {
        row()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .align(Align::Center)
            .gap(16.0)
            .padding(Edges::xy(0.0, 12.0))
            .child(label)
            .child(card)
    }
}

fn device_row(
    state: &State,
    kp: &str,
    cols: SettingsCols,
    (id, name, last_seen): (&str, &str, u64),
    now: u64,
) -> El {
    let id = id.to_owned();
    let ago = short_time_ago(last_seen, now);
    let seen = if last_seen == 0 || ago == "now" {
        tr("settings.active_just_now")
    } else {
        tr_args("settings.last_seen_ago_ago", &[("ago", Arg::Str(&ago))])
    };
    row()
        .size(Size::Grow(1.0), Size::Fixed(44.0))
        .align(Align::Center)
        .gap(6.0)
        .padding(Edges::xy(20.0, 0.0))
        .child(
            El::text(
                fit_text(name, TITLE_FS_PX, (cols.content_w - 220.0).max(40.0), false),
                TITLE_FS_PX,
                fg_body(),
            )
            .size(Size::Grow(1.0), Size::Fixed(TITLE_LINE_H_PX)),
        )
        .child(
            El::text(fit_text(&seen, FS_LABEL, 140.0, false), FS_LABEL, dim())
                .size(Size::Fixed(140.0), Size::Fixed(DESC_LINE_H_PX)),
        )
        .child(named_button(
            state,
            kp,
            &format!("mobile.revoke.{id}"),
            if state
                .settings_ui()
                .confirm_armed(&crate::state::Confirm::DeviceRevoke(id.clone()))
            {
                "session.undo.confirm_again"
            } else {
                "settings.revoke"
            },
            tr_args("settings.revoke_name", &[("name", Arg::Str(name))]),
            move |s| {
                if s.settings_confirm(crate::state::Confirm::DeviceRevoke(id.clone())) {
                    s.mobile_revoke(&id);
                }
            },
        ))
}

fn mobile_reference_top(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let name_w = if cols.stacked {
        (cols.content_w - 8.0 - action_button_width("git.stash.apply") - 6.0).max(120.0)
    } else {
        320.0
    };
    let mut rows = vec![
        settings_group_marker(""),
        anchored(
            state,
            kp,
            "mobile-install",
            settings_action_row(
                cols,
                "settings_a.mobile_web.install_title",
                "settings_a.mobile_web.install_desc",
                vec![action_button(
                    state,
                    kp,
                    "mobile.open-page",
                    "settings_a.mobile_page.open",
                    |s| {
                        s.open_mobile_page();
                    },
                )],
            ),
        ),
        settings_switch_row(
            state,
            cols,
            "settings.show_lumen_mobile_button",
            "settings.show_the_lumen_mobile_shortcut_in_the_sidebar",
            prefs.show_mobile_button,
            &format!("{kp}settings.mobile.show_button"),
            State::set_show_mobile_button,
        ),
    ];
    rows.push(settings_group_marker(""));
    rows.extend([
        anchored(
            state,
            kp,
            "mobile-machine-name",
            settings_action_row(
                cols,
                "settings.machine_name",
                "settings.other_devices_and_hosts_see_this_name_in_the_pairing",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::MobileMachineName,
                        crate::state::machine_name_hint_id(crate::state::DesktopOs::current()),
                        name_w,
                    ),
                    action_button(state, kp, "mobile.machine.apply", "git.stash.apply", |s| {
                        let name = s
                            .settings_ui()
                            .text(SettingsField::MobileMachineName)
                            .trim()
                            .to_owned();
                        s.mobile_rename_machine(name);
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "mobile-pair",
            settings_action_row(
                cols,
                "settings.pair_a_phone",
                "phone.pair_desc",
                vec![if state.companion_locked() {
                    // Managed off: the button says so instead of refusing on press.
                    let label = tr("settings.generate_qr_code");
                    crate::view::widgets::controls::footer_button(
                        state,
                        &format!("{kp}settings.mobile.generate_qr"),
                        &label,
                        crate::view::widgets::controls::ButtonVariant::Outline,
                        false,
                        |_| {},
                    )
                } else {
                    action_button(
                        state,
                        kp,
                        "mobile.generate_qr",
                        if state
                            .settings_ui()
                            .confirm_armed(&crate::state::Confirm::MobileNetwork)
                        {
                            "phone.allow_network"
                        } else {
                            "settings.generate_qr_code"
                        },
                        State::mobile_pair_phone,
                    )
                }],
            ),
        ),
    ]);
    rows
}

fn mobile_emulator_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let open_options: [(&'static str, &'static str, bool, u8); 3] = [
        (
            "settings_b.emulator.opening_last",
            "settings.mobile.open.0",
            prefs.mobile_emulator_open == 0,
            0,
        ),
        (
            "settings_b.emulator.opening_ask",
            "settings.mobile.open.1",
            prefs.mobile_emulator_open == 1,
            1,
        ),
        (
            "settings_b.emulator.opening_specific",
            "settings.mobile.open.2",
            prefs.mobile_emulator_open == 2,
            2,
        ),
    ];
    let mut rows = vec![
        settings_group_marker_desc(
            "settings.mobile_emulator",
            "settings.configure_mobile_emulator_support_for_lumen_and_coding_agents",
        ),
        settings_switch_row(
            state,
            cols,
            "settings.enable_mobile_emulator",
            "settings.show_new_mobile_emulator_and_let_agents_drive_it",
            prefs.mobile_emulator_enabled,
            &format!("{kp}settings.mobile.emulator_enabled"),
            State::set_mobile_emulator_enabled,
        ),
    ];
    if prefs.mobile_emulator_enabled {
        rows.push(anchored(
            state,
            kp,
            "mobile-emulator-availability",
            settings_action_row(
                cols,
                "settings_b.emulator.availability",
                &state.emulator_status_text(),
                vec![action_button(
                    state,
                    kp,
                    "mobile.emulator.refresh",
                    "settings.refresh",
                    State::emulator_refresh,
                )],
            ),
        ));
        rows.push(settings_select_row(
            state,
            small,
            "settings.when_opening",
            "settings_b.emulator.opening_desc",
            &open_options,
            "mobile_emulator_open",
            kp,
            State::set_mobile_emulator_open,
        ));
        rows.push(anchored(
            state,
            kp,
            "mobile-emulator-default",
            emulator_device_row(state, small, kp),
        ));
    }
    rows.push(anchored(
        state,
        kp,
        "mobile-emulator-agent",
        settings_info_row(
            "Agent CLI control", // i18n-ignore
            "Use Lumen CLI commands to list, attach, tap, and type into a mobile emulator." // i18n-ignore
                .to_owned(),
        ),
    ));
    rows
}

/// The "Default device" select: the devices the last probe found, by position. A stored device
/// the probe did not find stays visible as the current choice.
fn emulator_device_row(state: &State, cols: SettingsCols, kp: &str) -> El {
    let stored = state.pane_prefs().mobile_emulator_device.as_str();
    let mut owned: Vec<(String, String, bool, u8)> = state
        .emulator_device_choices()
        .into_iter()
        .enumerate()
        .map(|(index, (label, selected))| {
            (
                label,
                format!("settings.mobile.device.{index}"),
                selected,
                u8::try_from(index).unwrap_or(u8::MAX),
            )
        })
        .collect();
    if !owned.iter().any(|(_, _, selected, _)| *selected) {
        let label = if stored.is_empty() {
            tr("settings_b.emulator.choose").to_string()
        } else {
            stored.to_owned()
        };
        // Index 255 maps to no device: pressing it changes nothing.
        owned.insert(
            0,
            (
                label,
                "settings.mobile.device.none".to_owned(),
                true,
                u8::MAX,
            ),
        );
    }
    let options: Vec<(&str, &str, bool, u8)> = owned
        .iter()
        .map(|(label, key, selected, value)| (label.as_str(), key.as_str(), *selected, *value))
        .collect();
    settings_select_row(
        state,
        cols,
        "settings_b.emulator.default_device",
        "settings_b.emulator.default_device_desc",
        &options,
        "mobile_emulator_device",
        kp,
        State::set_mobile_emulator_device,
    )
}

pub(super) fn mobile_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = mobile_reference_top(state, cols, kp);
    rows.extend(mobile_existing_rows(state, cols, kp));
    rows.extend(mobile_emulator_rows(state, cols, kp));
    rows
}

fn mobile_existing_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mobile = state.settings_ui().mobile();
    let running = mobile.running();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let status = if running {
        match mobile.tailscale_url().or_else(|| mobile.pair_url()) {
            Some(url) => tr_args("settings.listening_url", &[("url", Arg::Str(url.as_str()))]),
            None => tr("settings.not_found").to_string(),
        }
    } else if let Some(error) = mobile.error() {
        error.to_owned()
    } else {
        tr("settings.pair_a_phone_to_read_sessions_and_answer_approvals_nothing_leave").to_string()
    };
    let network = mobile.network();
    let mut rows = vec![
        anchored(
            state,
            kp,
            "companion",
            settings_action_row(
                cols,
                "settings.mobile_companion",
                &status,
                // Starting is "Pair a phone" above; here the running server can be stopped.
                if running {
                    vec![action_button(
                        state,
                        kp,
                        "mobile.stop",
                        "settings.stop",
                        State::mobile_stop,
                    )]
                } else {
                    Vec::new()
                },
            ),
        ),
        settings_toggle_row_locked(
            state,
            small,
            "settings.network_access",
            "phone.network_desc",
            &choice_options(
                network,
                &[
                    ("settings.this_machine_only", "settings.mobile.local", false),
                    ("settings.local_network", "settings.mobile.lan", true),
                ],
            ),
            kp,
            State::mobile_set_network,
            &[state.companion_locked(); 2],
        ),
    ];
    if running {
        let now_instant = std::time::Instant::now();
        let (code_text, hint) = match mobile.code() {
            Some(code) => {
                let minutes = mobile.minutes_left(now_instant).unwrap_or(0);
                (
                    grouped(code),
                    tr_args(
                        "settings.type_this_code_on_the_phone_it_works_once_for_minutes_more_min",
                        &[("minutes", Arg::Usize(minutes as usize))],
                    ),
                )
            }
            None => (
                "— — —".to_owned(),
                tr("settings.used_or_expired_press_new_code_for_another"),
            ),
        };
        let code_w = 112.0;
        let mut controls = vec![
            El::mono(code_text, 18.0, fg_text())
                .semibold()
                .size(Size::Fixed(code_w), Size::Fixed(26.0)),
        ];
        if mobile.code().is_some() {
            controls.push(action_button(
                state,
                kp,
                "mobile.copy.code",
                "settings.copy",
                |s| {
                    s.mobile_copy_code();
                },
            ));
        }
        controls.push(action_button(
            state,
            kp,
            "mobile.newcode",
            "settings.new_code",
            |s| {
                s.mobile_new_code();
            },
        ));
        rows.push(anchored(
            state,
            kp,
            "pairing",
            settings_action_row(cols, "settings.pairing_code", &hint, controls),
        ));
        // A QR code a phone cannot open would only look ready.
        if let Some(target) = mobile.phone_url() {
            if let Some(matrix) = cached_qr(&target) {
                rows.push(anchored(
                    state,
                    kp,
                    "pairing-qr",
                    pairing_qr_row(&matrix, &target, cols, kp, "qr"),
                ));
            }
        } else {
            rows.push(anchored(
                state,
                kp,
                "pairing-qr",
                settings_action_row(
                    cols,
                    "settings.pairing_qr_code",
                    "phone.only_this_computer",
                    vec![action_button(
                        state,
                        kp,
                        "mobile.allow-network",
                        "phone.allow_network",
                        |s| s.mobile_set_network(true),
                    )],
                ),
            ));
        }
        if let Some(url) = mobile.tailscale_url().or_else(|| mobile.pair_url()) {
            rows.push(settings_action_row(
                cols,
                "settings.pairing_address",
                &url,
                vec![action_button(
                    state,
                    kp,
                    "mobile.copy.url",
                    "settings.copy",
                    State::mobile_copy_pair_url,
                )],
            ));
        }
    }
    if let Some(mode) = mobile.tls_mode() {
        let mode_text = if mobile.tailscale_cert() && mobile.network() {
            tr("settings.tailscale_cert").to_string()
        } else {
            tls_mode_label(mode)
        };
        rows.push(anchored(
            state,
            kp,
            "tls-mode",
            settings_info_row("settings.tls_mode", mode_text),
        ));
        if let Some(fingerprint) = mobile.tls_fingerprint() {
            rows.push(anchored(
                state,
                kp,
                "tls-fingerprint",
                settings_info_row(
                    "settings.certificate_fingerprint",
                    fingerprint_groups(fingerprint),
                ),
            ));
        }
        if let Some(ca_url) = mobile.ca_url() {
            rows.push(anchored(
                state,
                kp,
                "tls-ca",
                settings_info_row("settings.certificate_authority", ca_url.clone()),
            ));
        }
    }
    if !running {
        rows.push(anchored(
            state,
            kp,
            "pairing",
            settings_info_row("settings.pairing_code", tr("phone.pair_first").to_string()),
        ));
    }
    rows.extend(tailscale_rows(state, cols, kp));
    rows.extend(discovery_rows(state, kp));
    rows.push(settings_group_marker_desc(
        "settings_b.mobile.connected_devices",
        "settings_b.mobile.connected_devices_desc",
    ));
    let device_count = mobile.devices().len();
    if device_count == 0 {
        rows.push(anchored(
            state,
            kp,
            "devices",
            settings_info_row(
                "settings_b.mobile.connected_devices",
                tr("settings_b.mobile.no_devices"),
            ),
        ));
    } else {
        rows.push(anchored(
            state,
            kp,
            "devices",
            settings_info_row(
                "settings_b.mobile.connected_devices",
                tr_args("settings.paired", &[("n", Arg::Usize(device_count))]),
            ),
        ));
        let now = lumen_core::timeutil::now_secs();
        for device in mobile.devices() {
            rows.push(device_row(
                state,
                kp,
                cols,
                (&device.id, &device.name, device.last_seen_unix),
                now,
            ));
        }
    }
    let auto_restore = state.settings_ui().workflow().mobile_auto_restore.as_str();
    let size_options: [(&'static str, &'static str, bool, &'static str); 4] = [
        (
            "settings_b.mobile.keep_phone",
            "settings.mobile.restore.indefinite",
            auto_restore == "indefinite",
            "indefinite",
        ),
        (
            "settings_b.mobile.after_1m",
            "settings.mobile.restore.60s",
            auto_restore == "60s",
            "60s",
        ),
        (
            "settings_b.mobile.after_5m",
            "settings.mobile.restore.5m",
            auto_restore == "5m",
            "5m",
        ),
        (
            "settings_b.mobile.after_30m",
            "settings.mobile.restore.30m",
            auto_restore == "30m",
            "30m",
        ),
    ];
    rows.push(settings_select_row(
        state,
        small,
        "settings_b.mobile.terminal_size",
        "settings_b.mobile.terminal_size_desc",
        &size_options,
        "mobile_auto_restore",
        kp,
        State::settings_set_mobile_auto_restore,
    ));
    rows
}

/// Tailscale section: detection status, the `serve` / `cert` flows and the copied or scanned
/// MagicDNS pairing address when one is active.
fn tailscale_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mobile = state.settings_ui().mobile();
    let mut rows = vec![settings_group_marker_desc(
        "settings.tailscale",
        "settings.serve_the_companion_over_tailscale_with_a_trusted_certificate",
    )];
    let found = mobile.tailnet_diagnosis();
    let ready = found.as_ref().is_some_and(|found| !found.blocks_tailnet());
    let taken = matches!(found, Some(TailnetDiagnosis::PortTaken { .. }));
    let problem = found.as_ref().and_then(tailnet_diagnosis_text);
    let mut status_text = match mobile.tailscale() {
        None => tr("settings.tailscale_not_checked"),
        Some(status) => problem.unwrap_or_else(|| {
            let name = status.magic_dns_name().unwrap_or("");
            // The probe read port 443 and found nothing although Lumen set Serve up.
            let gone =
                status.serve_config.is_some() && matches!(found, Some(TailnetDiagnosis::Ready));
            if mobile.tailscale_serving() && gone {
                tr("platform_cli.tailscale.diag.serve_gone")
            } else if mobile.tailscale_serving() {
                tr_args(
                    "settings.tailscale_serving_serve",
                    &[("url", Arg::Str(&format!("https://{name}/pair")))],
                )
            } else if mobile.tailscale_cert() && mobile.network() {
                let url = format!("https://{name}:{}/pair", mobile_port(state));
                tr_args(
                    "settings.tailscale_serving_cert",
                    &[("url", Arg::Str(&url))],
                )
            } else {
                tr_args(
                    "settings.tailscale_connected_as",
                    &[("name", Arg::Str(name))],
                )
            }
        }),
    };
    if !status_text.ends_with('.') {
        status_text.push('.');
    }
    // A missing step is all the row has to say; otherwise it also says what Serve is for.
    let description = if found.as_ref().and_then(tailnet_diagnosis_text).is_some() {
        status_text
    } else {
        tr_args(
            "settings.tailscale_desc_line",
            &[
                ("status", Arg::Str(&status_text)),
                ("desc", Arg::Str(&tr("settings.tailscale_desc"))),
            ],
        )
    };
    let mut check_controls = vec![action_button(
        state,
        kp,
        "mobile.tailscale.check",
        "settings.tailscale_check",
        |s| s.mobile_tailscale_probe(),
    )];
    if mobile.tailnet_help_url().is_some() {
        check_controls.push(action_button(
            state,
            kp,
            "mobile.tailscale.help",
            "platform_cli.tailscale.open_page",
            State::mobile_tailscale_open_help,
        ));
    }
    rows.push(anchored(
        state,
        kp,
        "tailscale",
        settings_action_row(cols, "settings.tailscale", &description, check_controls),
    ));
    if ready {
        let mut flow_controls = Vec::new();
        if mobile.tailscale_serving() {
            flow_controls.push(action_button(
                state,
                kp,
                "mobile.tailscale.stop",
                "settings.tailscale_stop",
                |s| s.mobile_tailscale_stop_serve(),
            ));
        } else {
            if !taken {
                flow_controls.push(action_button(
                    state,
                    kp,
                    "mobile.tailscale.serve",
                    "settings.tailscale_serve",
                    |s| s.mobile_tailscale_serve(),
                ));
            }
            if mobile.tailscale_cert() {
                flow_controls.push(action_button(
                    state,
                    kp,
                    "mobile.tailscale.cert.clear",
                    "settings.tailscale_remove_cert",
                    |s| s.mobile_tailscale_clear_cert(),
                ));
            } else {
                flow_controls.push(action_button(
                    state,
                    kp,
                    "mobile.tailscale.cert",
                    "settings.tailscale_fetch_cert",
                    |s| s.mobile_tailscale_fetch_cert(),
                ));
            }
        }
        rows.push(settings_action_row(
            cols,
            "settings.tailscale_access",
            "settings.tailscale_help",
            flow_controls,
        ));
        rows.extend(tailnet_account_row(state, cols, kp));
    }
    // What the buttons above run, so the user can also do (and undo) it by hand.
    let port = mobile_port(state);
    rows.push(settings_info_row(
        "platform_cli.tailscale_commands",
        tr_args(
            "platform_cli.tailscale_commands_run",
            &[("port", Arg::Str(&port.to_string()))],
        ),
    ));
    rows
}

/// Who Serve answers: this computer's account or the whole tailnet.
fn tailnet_account_row(state: &State, cols: SettingsCols, kp: &str) -> Option<El> {
    let mobile = state.settings_ui().mobile();
    let status = mobile.tailscale()?;
    let title = "platform_cli.tailscale.access.title";
    if status.self_tagged {
        return Some(settings_info_row(
            title,
            tr("platform_cli.tailscale.access.tagged"),
        ));
    }
    let login = status.self_login.as_deref()?;
    let description = if mobile.tailnet_any_user() {
        tr("platform_cli.tailscale.access.anyone_desc")
    } else {
        tr_args(
            "platform_cli.tailscale.access.owner_desc",
            &[("login", Arg::Str(login))],
        )
    };
    Some(settings_toggle_row(
        state,
        SettingsCols {
            small: true,
            ..cols
        },
        title,
        &description,
        &choice_options(
            mobile.tailnet_any_user(),
            &[
                (
                    "platform_cli.tailscale.access.owner",
                    "settings.mobile.tailnet.owner",
                    false,
                ),
                (
                    "platform_cli.tailscale.access.anyone",
                    "settings.mobile.tailnet.anyone",
                    true,
                ),
            ],
        ),
        kp,
        State::mobile_set_tailnet_any_user,
    ))
}

fn mobile_port(state: &State) -> u16 {
    state.settings_ui().mobile().port()
}

/// Local discovery section: the mDNS advertisement of `_lumen._tcp`.
fn discovery_rows(state: &State, kp: &str) -> Vec<El> {
    let mobile = state.settings_ui().mobile();
    let text = if let Some(banner) = mobile.mdns_banner() {
        banner
    } else if let Some(error) = mobile.mdns_error() {
        tr_args(
            "settings.local_discovery_not_advertised",
            &[("error", Arg::Str(error))],
        )
    } else if mobile.running() {
        tr("settings.local_discovery_missing")
    } else {
        tr("settings.local_discovery_info")
    };
    vec![
        settings_group_marker_desc(
            "settings.local_discovery",
            "settings.advertise_this_computer_on_the_local_network_so_the_app_and_cli_can_fi",
        ),
        anchored(
            state,
            kp,
            "local-discovery",
            settings_info_row("settings.mdns_service", text),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_groups_are_uppercase_four_character_blocks() {
        let grouped = fingerprint_groups("ab12cd34ef56");
        assert_eq!(grouped, "AB12 CD34 EF56");
        assert!(fingerprint_groups("").is_empty());
    }

    #[test]
    fn pairing_qr_is_encoded_once_per_address() {
        let first = cached_qr("https://pair.test/a").expect("encodes");
        let again = cached_qr("https://pair.test/a").expect("encodes");
        assert!(Rc::ptr_eq(&first, &again));
        let other = cached_qr("https://pair.test/b").expect("encodes");
        assert!(!Rc::ptr_eq(&first, &other));
    }

    #[test]
    fn pairing_qr_draws_dark_modules_as_rects() {
        let matrix = qr::encode("hello").expect("encodes");
        let cols = SettingsCols {
            stacked: false,
            content_w: 678.0,
            label_w: 400.0,
            small: false,
        };
        let row = pairing_qr_row(&matrix, "hello", cols, "", "qr");
        fn count_modules(el: &El) -> usize {
            let own = usize::from(matches!(
                el.style.position,
                lumen_framework::Position::Absolute { .. }
            ));
            own + el.children.iter().map(count_modules).sum::<usize>()
        }
        let dark = matrix.dark.iter().filter(|&&on| on).count();
        assert_eq!(count_modules(&row), dark);
        assert!(
            row.children
                .iter()
                .any(|child| child.key.as_deref() == Some("settings.mobile.qr"))
        );
    }
}
