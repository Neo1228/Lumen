//! The rows of a running companion: pairing and paired devices.

use super::*;
use crate::view::theme::{FS_TITLE};
use crate::view::theme::{CONTROL_COMPACT};

/// The pairing code, the QR code and the certificate of a running companion.
pub(super) fn pairing_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mobile = state.settings_ui().mobile();
    let mut rows = Vec::new();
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
        El::mono(code_text, FS_TITLE, fg_text())
            .semibold()
            .size(Size::Fixed(code_w), Size::Fixed(CONTROL_COMPACT)),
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
    rows
}

pub(super) fn push_paired_device_rows(
    rows: &mut Vec<El>,
    state: &State,
    cols: SettingsCols,
    kp: &str,
) {
    let mobile = state.settings_ui().mobile();
    rows.push(settings_group_marker(""));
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
}
