//! Starting, stopping and restoring the companion server.

use super::*;

/// Whether the companion was on, so the next run turns it on again.
pub(super) const SERVER_FILE: &str = "companion-server.json";

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct ServerChoice {
    pub(super) running: bool,
    pub(super) network: bool,
    pub(super) tailscale_serve: bool,
    /// The account answered through `tailscale serve`, kept for the next start.
    pub(super) tailnet_login: Option<String>,
    pub(super) tailnet_any_user: bool,
}

impl State {
    /// Override the mDNS publisher (tests); `None` uses the platform tool on PATH.
    pub fn mobile_set_mdns_tool(&mut self, tool: Option<(MdnsTool, PathBuf)>) {
        self.app.settings_ui.mobile.mdns_tool = tool;
    }

    /// Advertise `_lumen._tcp` for the running companion when a publisher is available.
    pub(super) fn mobile_spawn_mdns(&mut self) {
        self.app.settings_ui.mobile.mdns = None;
        self.app.settings_ui.mobile.mdns_error = None;
        let (port, tls_mode, fingerprint, tls_proxy, override_tool) = {
            let mobile = &self.app.settings_ui.mobile;
            let Some(server) = mobile.server.as_ref() else {
                return;
            };
            (
                server.addr().port(),
                server.tls_mode(),
                server.tls_fingerprint().map(str::to_owned),
                mobile.tls_proxy,
                mobile.mdns_tool.clone(),
            )
        };
        let Some((kind, program)) = override_tool.or_else(mdns::find_tool) else {
            return;
        };
        let scheme = if tls_mode == TlsMode::Https || tls_proxy {
            "https"
        } else {
            "http"
        };
        let mut record = ServiceRecord::companion(port, scheme, fingerprint.as_deref());
        let machine = self.pane_prefs().mobile_machine_name.trim();
        if !machine.is_empty() {
            record.name = machine.to_owned();
        }
        match Advertiser::spawn_with(&program, kind, record) {
            Ok(advertiser) => self.app.settings_ui.mobile.mdns = Some(advertiser),
            Err(err) => {
                self.app.settings_ui.mobile.mdns_error =
                    Some(lumen_i18n::error_text::localize(&err))
            }
        }
    }

    /// Name this computer is shown under on phones and in network discovery.
    pub fn mobile_rename_machine(&mut self, name: String) {
        self.set_mobile_machine_name(name);
        if self.app.settings_ui.mobile.server.is_some() {
            self.mobile_spawn_mdns();
        }
        self.save();
    }

    /// Ask for the companion to be turned on again, if the last run left it on. The desktop
    /// app only: tools, snapshots and tests never start a server by themselves.
    pub(crate) fn mobile_arm_restore(&mut self) {
        self.app.settings_ui.mobile.restore_pending = true;
    }

    /// Start the companion the way the last run left it. A second window finds the port taken
    /// and stays quiet.
    pub fn mobile_restore(&mut self) {
        self.app.settings_ui.mobile.restore_pending = false;
        let choice: ServerChoice = std::fs::read(self.host.data_dir.join(SERVER_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if !choice.running
            || self.app.settings_ui.mobile.server.is_some()
            || companion_owned_elsewhere(&self.host.data_dir)
        {
            return;
        }
        // The probe runs the Tailscale CLI; keep it off this thread.
        if self.app.settings_ui.mobile.tailscale.is_none() {
            // Unbounded: one status.
            let (tx, rx) = mpsc::channel();
            let bin = self.app.settings_ui.mobile.tailscale_bin.clone();
            std::thread::spawn(lumen_i18n::inherit(move || {
                let status = bin
                    .or_else(tailscale::find_bin)
                    .map_or_else(TailscaleStatus::missing, |bin| tailscale::probe_with(&bin));
                let _ = tx.send(status);
            }));
            self.app.settings_ui.mobile.tailscale_rx = Some(rx);
            self.app.settings_ui.mobile.tailscale = Some(TailscaleStatus::missing());
        }
        // `tailscale serve --bg` outlives the app, so the listener goes back behind it.
        self.app.settings_ui.mobile.tailscale_serving = choice.tailscale_serve;
        self.app.settings_ui.mobile.tailnet_login = choice.tailnet_login;
        self.app.settings_ui.mobile.tailnet_any_user = choice.tailnet_any_user;
        self.app.settings_ui.mobile.tailscale_cert =
            !choice.tailscale_serve && tailscale::has_cert(&self.host.data_dir);
        let status = self.status.clone();
        self.mobile_start(choice.network);
        self.status = status;
    }

    /// Remember whether the companion is on for [`State::mobile_restore`].
    pub(super) fn mobile_remember(&mut self, running: bool) {
        let choice = ServerChoice {
            running,
            network: self.app.settings_ui.mobile.network,
            tailscale_serve: self.app.settings_ui.mobile.tailscale_serving,
            tailnet_login: self.app.settings_ui.mobile.tailnet_login.clone(),
            tailnet_any_user: self.app.settings_ui.mobile.tailnet_any_user,
        };
        let written = serde_json::to_vec(&choice)
            .map_err(|err| err.to_string())
            .and_then(|bytes| {
                lumen_core::fsutil::write_private(&self.host.data_dir.join(SERVER_FILE), &bytes)
                    .map_err(|err| err.to_string())
            });
        if let Err(err) = written {
            self.host.note(err);
        }
    }

    /// Start (or restart, for a fresh code) the companion server.
    pub fn mobile_start(&mut self, network: bool) {
        if let Some(server) = self.app.settings_ui.mobile.server.take() {
            server.stop();
        }
        self.app.settings_ui.mobile.mdns = None;
        let serving = self.app.settings_ui.mobile.tailscale_serving;
        let host = if serving || !network {
            "127.0.0.1"
        } else {
            "0.0.0.0"
        };
        // Behind Serve, only this computer's Tailscale account is answered unless the user
        // opened it to the tailnet.
        let mobile = &self.app.settings_ui.mobile;
        let logins: Vec<String> = mobile
            .tailnet_login
            .iter()
            .filter(|_| serving && !mobile.tailnet_any_user)
            .cloned()
            .collect();
        let config = CompanionConfig {
            bind: format!("{host}:{}", self.app.settings_ui.mobile.port),
            data_dir: self.host.data_dir.clone(),
            workspace: self.ws.cwd.clone(),
            insecure_http: false,
            tls_proxy: serving,
        };
        match start_for_tailnet(config, logins) {
            Ok(server) => {
                if self.app.settings_ui.mobile.owner.is_none() {
                    self.app.settings_ui.mobile.owner = companion_lock(&self.host.data_dir).ok();
                }
                let mobile = &mut self.app.settings_ui.mobile;
                mobile.server = Some(server);
                mobile.started = Some(self.store.clock.now());
                mobile.network = network && !serving;
                mobile.tls_proxy = serving;
                mobile.error = None;
                self.mobile_remember(true);
                self.mobile_refresh_devices();
                self.mobile_spawn_mdns();
                // The phones' first state has the workspaces and this computer's name.
                self.save();
                self.settings_note(lumen_i18n::tr(
                    "state.msg.companion_started_enter_the_code_on_your_phone",
                ));
            }
            Err(err) => {
                self.app.settings_ui.mobile.error = Some(lumen_i18n::error_text::localize(&err));
                if serving {
                    // A port that is taken has a listener: Serve is someone's way to it.
                    let port = self.app.settings_ui.mobile.port;
                    if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
                        self.stop_tailscale_serve();
                    } else {
                        self.app.settings_ui.mobile.tailscale_serving = false;
                    }
                }
                self.app.settings_ui.mobile.owner = None;
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.companion_did_not_start_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
            }
        }
    }

    pub fn mobile_stop(&mut self) {
        self.app.settings_ui.mobile.tailscale_job = None;
        self.app.settings_ui.mobile.mdns = None;
        if let Some(server) = self.app.settings_ui.mobile.server.take() {
            server.stop();
            self.settings_note(lumen_i18n::tr("state.msg.companion_stopped"));
        }
        self.app.settings_ui.mobile.started = None;
        if self.app.settings_ui.mobile.tailscale_serving {
            self.stop_tailscale_serve();
        }
        self.app.settings_ui.mobile.owner = None;
        self.mobile_remember(false);
    }

    pub fn mobile_set_network(&mut self, network: bool) {
        if self.app.settings_ui.mobile.tailscale_serving {
            self.stop_tailscale_serve();
        }
        if !network {
            self.app.settings_ui.mobile.tailscale_cert = false;
        }
        if self.app.settings_ui.mobile.server.is_some() {
            self.mobile_start(network);
        } else {
            self.app.settings_ui.mobile.network = network;
        }
    }
}

/// The lock of the process whose companion server is up, in the data directory.
pub(super) const OWNER_LOCK: &str = "companion-owner.lock";

/// Written by the companion beside the certificate it could not renew.
pub(super) const CERT_FAILED_FILE: &str = "renewal-failed";

pub(super) fn companion_lock(data_dir: &std::path::Path) -> std::io::Result<File> {
    lumen_common::fslock::lock_file(&data_dir.join(OWNER_LOCK), std::time::Duration::ZERO)
}

/// Another holder has the companion lock. Only meaningful while this process does not.
pub(super) fn companion_owned_elsewhere(data_dir: &std::path::Path) -> bool {
    companion_lock(data_dir).is_err_and(|err| err.kind() == std::io::ErrorKind::WouldBlock)
}
