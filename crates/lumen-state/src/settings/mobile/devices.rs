//! Pairing codes and the paired devices.

use super::*;

impl State {
    /// The one "Pair a phone" action. A server only this computer can reach is useless to a
    /// phone, so it is opened to the local network, after a second press that says so.
    pub fn mobile_pair_phone(&mut self) {
        let mobile = &self.app.settings_ui.mobile;
        if mobile.tailscale_serving || (mobile.server.is_some() && mobile.network) {
            self.mobile_new_code();
        } else if mobile.network || self.settings_confirm(Confirm::MobileNetwork) {
            self.mobile_start(true);
        } else {
            self.settings_note(lumen_i18n::tr("phone.allow_network_again"));
        }
    }

    /// Same address, a new one-time code.
    pub fn mobile_new_code(&mut self) {
        let network = self.app.settings_ui.mobile.network;
        self.mobile_start(network);
    }

    pub(crate) fn mobile_refresh_devices(&mut self) {
        let devices = match self.app.settings_ui.mobile.server.as_ref() {
            Some(server) => server.paired_devices(),
            None => list_paired_devices(&self.host.data_dir),
        };
        let evicted = if self.app.settings_ui.mobile.server.is_some() {
            signed_out(
                &self.app.settings_ui.mobile.devices,
                &devices,
                lumen_core::timeutil::now_secs(),
            )
        } else {
            Vec::new()
        };
        self.app.settings_ui.mobile.devices = devices;
        for name in evicted {
            let body = lumen_i18n::tr_with("state_fix.phone.signed_out", &[("name", &name)]);
            self.mobile_notice(StatusMessage::info(body.clone()), &body);
        }
        if self.app.settings_ui.mobile.tailscale.is_none() {
            self.mobile_tailscale_probe();
        }
        if self.app.settings_ui.mobile.server.is_some()
            && self.app.settings_ui.mobile.tailscale_cert
        {
            self.app.settings_ui.mobile.tailscale_cert = tailscale::has_cert(&self.host.data_dir);
        }
    }

    pub fn mobile_revoke(&mut self, id: &str) {
        let result = match self.app.settings_ui.mobile.server.as_ref() {
            Some(server) => server.revoke_device(id),
            None => revoke_paired_device(&self.host.data_dir, id),
        };
        match result {
            Ok(true) => self.settings_note(lumen_i18n::tr("state.msg.device_revoked")),
            Ok(false) => {
                self.settings_note(lumen_i18n::tr("state.msg.that_device_is_no_longer_paired"))
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.could_not_revoke_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ))
            }
        }
        self.mobile_refresh_devices();
    }

    /// App-level Mobile page: current step (0 intro, 1 pair).
    #[must_use]
    pub const fn mobile_page_step(&self) -> u8 {
        self.app.settings_ui.mobile.page_step
    }

    /// Set the Mobile page step (0 or 1).
    pub fn mobile_page_set_step(&mut self, step: u8) {
        self.app.settings_ui.mobile.page_step = step.min(1);
    }

    pub fn mobile_copy_pair_url(&mut self) {
        let mobile = &self.app.settings_ui.mobile;
        if let Some(url) = mobile.tailscale_url().or_else(|| mobile.pair_url()) {
            self.copy_text(&url, &lumen_i18n::tr("korean.msg.pairing_address"));
        }
    }

    pub fn mobile_copy_code(&mut self) {
        if let Some(code) = self.app.settings_ui.mobile.code().map(str::to_owned) {
            self.copy_text(&code, &lumen_i18n::tr("korean.msg.pairing_code"));
        }
    }
}

/// How often a serving process looks for signed-out phones and a failed renewal.
pub(super) const WATCH_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// A phone sign-in ends this long after pairing (the companion's device lifetime).
pub(super) const DEVICE_LIFETIME_SECS: u64 = 30 * 86_400;

/// Phones signed out to make room for a new one: a device appeared and others, still within
/// their sign-in, disappeared. Revoking removes without adding, so it is not one of these.
pub(super) fn signed_out(before: &[PairedDevice], after: &[PairedDevice], now: u64) -> Vec<String> {
    let known = |list: &[PairedDevice], id: &str| list.iter().any(|device| device.id == id);
    if after.iter().all(|device| known(before, &device.id)) {
        return Vec::new();
    }
    before
        .iter()
        .filter(|device| !known(after, &device.id))
        .filter(|device| now.saturating_sub(device.created_unix) < DEVICE_LIFETIME_SECS)
        .map(|device| device.name.clone())
        .collect()
}
