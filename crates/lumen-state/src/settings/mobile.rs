//! Mobile pairing in Settings: start the companion server from the app, show its pairing code and
//! address (no QR code: the code is typed on the phone), list the paired devices and revoke them.

use std::time::Instant;

use lumen_companion::pwa::{
    CompanionConfig, CompanionServer, DEFAULT_PORT, PAIRING_TTL_MINUTES, PairedDevice, TlsMode,
    list_paired_devices, revoke_paired_device, start,
};

use crate::State;
use crate::status::StatusMessage;

#[derive(Debug)]
pub struct MobileUi {
    server: Option<CompanionServer>,
    started: Option<Instant>,
    /// Listening on the local network over HTTPS (local CA) instead of this machine only.
    network: bool,
    devices: Vec<PairedDevice>,
    error: Option<String>,
    pub(crate) port: u16,
    /// Last pairing state the view was told about, so a change repaints.
    shown: (bool, u64),
}

impl Default for MobileUi {
    fn default() -> Self {
        Self {
            server: None,
            started: None,
            network: false,
            devices: Vec::new(),
            error: None,
            port: DEFAULT_PORT,
            shown: (false, 0),
        }
    }
}

impl MobileUi {
    pub const fn running(&self) -> bool {
        self.server.is_some()
    }

    pub const fn network(&self) -> bool {
        self.network
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn devices(&self) -> &[PairedDevice] {
        &self.devices
    }

    pub fn pair_url(&self) -> Option<String> {
        self.server.as_ref().map(CompanionServer::pair_url)
    }

    /// Pairing URL for the QR code: carries the pinned leaf fingerprint over HTTPS.
    pub fn qr_url(&self) -> Option<String> {
        self.server.as_ref().map(CompanionServer::pair_qr_url)
    }

    /// How the running server is reached; `None` while stopped.
    pub fn tls_mode(&self) -> Option<TlsMode> {
        self.server.as_ref().map(CompanionServer::tls_mode)
    }

    /// Lowercase SHA-256 hex of the leaf certificate in built-in HTTPS mode.
    pub fn tls_fingerprint(&self) -> Option<&str> {
        self.server
            .as_ref()
            .and_then(CompanionServer::tls_fingerprint)
    }

    /// Download address of the local CA certificate while HTTPS runs.
    pub fn ca_url(&self) -> Option<String> {
        self.server.as_ref().and_then(CompanionServer::ca_url)
    }

    /// The pairing code while it can still be used.
    pub fn code(&self) -> Option<&str> {
        self.server
            .as_ref()
            .filter(|server| server.pairing_available())
            .map(CompanionServer::pairing_code)
    }

    /// True when the running server has no usable code left (used, or older than its lifetime).
    pub fn code_spent(&self) -> bool {
        self.server
            .as_ref()
            .is_some_and(|server| !server.pairing_available())
    }

    /// Whole minutes the code still works (rounded up), `None` when there is no usable code.
    pub fn minutes_left(&self, now: Instant) -> Option<u64> {
        self.code()?;
        let elapsed = now.saturating_duration_since(self.started?).as_secs();
        let left = (PAIRING_TTL_MINUTES * 60).saturating_sub(elapsed);
        Some(left.div_ceil(60).max(1))
    }
}

impl State {
    /// Start (or restart, for a fresh code) the companion server.
    pub fn mobile_start(&mut self, network: bool) {
        if let Some(server) = self.settings_ui.mobile.server.take() {
            server.stop();
        }
        let host = if network { "0.0.0.0" } else { "127.0.0.1" };
        let config = CompanionConfig {
            bind: format!("{host}:{}", self.settings_ui.mobile.port),
            data_dir: self.data_dir.clone(),
            workspace: self.cwd.clone(),
            insecure_http: false,
            tls_proxy: false,
        };
        match start(config) {
            Ok(server) => {
                let mobile = &mut self.settings_ui.mobile;
                mobile.server = Some(server);
                mobile.started = Some(self.store.clock.now());
                mobile.network = network;
                mobile.error = None;
                self.mobile_refresh_devices();
                self.settings_note(crate::i18n::tr(
                    "state.msg.companion_started_enter_the_code_on_your_phone",
                ));
            }
            Err(err) => {
                self.settings_ui.mobile.error = Some(err.clone());
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.companion_did_not_start_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
        }
    }

    pub fn mobile_stop(&mut self) {
        if let Some(server) = self.settings_ui.mobile.server.take() {
            server.stop();
            self.settings_note(crate::i18n::tr("state.msg.companion_stopped"));
        }
        self.settings_ui.mobile.started = None;
    }

    /// Same address, a new one-time code.
    pub fn mobile_new_code(&mut self) {
        let network = self.settings_ui.mobile.network;
        self.mobile_start(network);
    }

    pub fn mobile_set_network(&mut self, network: bool) {
        if self.settings_ui.mobile.server.is_some() {
            self.mobile_start(network);
        } else {
            self.settings_ui.mobile.network = network;
        }
    }

    pub(crate) fn mobile_refresh_devices(&mut self) {
        let devices = match self.settings_ui.mobile.server.as_ref() {
            Some(server) => server.paired_devices(),
            None => list_paired_devices(&self.data_dir),
        };
        self.settings_ui.mobile.devices = devices;
    }

    pub fn mobile_revoke(&mut self, id: &str) {
        let result = match self.settings_ui.mobile.server.as_ref() {
            Some(server) => server.revoke_device(id),
            None => revoke_paired_device(&self.data_dir, id),
        };
        match result {
            Ok(true) => self.settings_note(crate::i18n::tr("state.msg.device_revoked")),
            Ok(false) => {
                self.settings_note(crate::i18n::tr("state.msg.that_device_is_no_longer_paired"))
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_revoke_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ))
            }
        }
        self.mobile_refresh_devices();
    }

    pub fn mobile_copy_pair_url(&mut self) {
        if let Some(url) = self.settings_ui.mobile.pair_url() {
            self.copy_text(&url, "pairing address");
        }
    }

    pub fn mobile_copy_code(&mut self) {
        if let Some(code) = self.settings_ui.mobile.code().map(str::to_owned) {
            self.copy_text(&code, "pairing code");
        }
    }

    /// Keep the pairing countdown and the device list current while a server runs.
    pub(crate) fn poll_settings_mobile(&mut self) -> bool {
        let now = self.store.clock.now();
        let mobile = &self.settings_ui.mobile;
        if mobile.server.is_none() {
            return false;
        }
        let state = (
            mobile.code().is_some(),
            mobile.minutes_left(now).unwrap_or(0),
        );
        if state == mobile.shown {
            return false;
        }
        let was_open = mobile.shown.0;
        self.settings_ui.mobile.shown = state;
        if was_open && !state.0 {
            // The code was used or ran out: a paired device may have appeared.
            self.mobile_refresh_devices();
        }
        true
    }
}
