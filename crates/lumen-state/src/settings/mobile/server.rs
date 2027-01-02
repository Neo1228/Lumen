//! Starting, stopping and restoring the companion server.

use super::*;
use lumen_core::jobs::{Job, JobPoll};
use std::time::Duration;

/// A server on its way up on a worker, after the one before it.
#[derive(Debug)]
pub(super) struct Restart {
    /// `Err(None)`: the port stayed taken.
    job: Job<Result<CompanionServer, Option<String>>>,
    serving: bool,
    network: bool,
    /// Stopped again meanwhile: what comes up is dropped.
    cancelled: bool,
}

/// How long a restart waits for its port.
const PORT_WAIT: Duration = Duration::from_secs(2);

fn start_when_free(
    config: &CompanionConfig,
    logins: &[String],
) -> Result<CompanionServer, Option<String>> {
    let deadline = Instant::now() + PORT_WAIT;
    loop {
        match start_for_tailnet(config.clone(), logins.to_vec()) {
            Ok(server) => return Ok(server),
            Err(err) if std::net::TcpListener::bind(&config.bind).is_ok() => return Err(Some(err)),
            Err(_taken) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_taken) => return Err(None),
        }
    }
}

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
        let choice: ServerChoice =
            lumen_common::store_file::load_json(&self.host.data_dir.join(SERVER_FILE));
        if !choice.running || self.mobile_wanted() || companion_owned_elsewhere(&self.host.data_dir)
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

    /// A server runs or is about to.
    pub(super) fn mobile_wanted(&self) -> bool {
        let mobile = &self.app.settings_ui.mobile;
        mobile.server.is_some() || mobile.restart.as_ref().is_some_and(|r| !r.cancelled)
    }

    /// Start (or restart, for a fresh code) the companion server. Stopping the one before and
    /// waiting for its port happen on a worker.
    pub fn mobile_start(&mut self, network: bool) {
        let old = self.app.settings_ui.mobile.server.take();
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
        if old.is_none() && mobile.restart.is_none() && mobile.stopping.is_none() {
            // Nothing to wait for: one attempt, which ends at once.
            let result = start_for_tailnet(config, logins).map_err(Some);
            self.mobile_started(result, network, serving, true);
            return;
        }
        self.app.settings_ui.mobile.started = None;
        self.app.settings_ui.mobile.restart = Some(Restart {
            job: Job::spawn(move || {
                if let Some(old) = old {
                    old.stop();
                }
                start_when_free(&config, &logins)
            }),
            serving,
            network,
            cancelled: false,
        });
        self.settings_note(lumen_i18n::tr("state.msg.companion_restarting"));
    }

    /// Take in what a start answered. `announce`: nothing more telling has been said since.
    fn mobile_started(
        &mut self,
        result: Result<CompanionServer, Option<String>>,
        network: bool,
        serving: bool,
        announce: bool,
    ) {
        match result {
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
                if announce {
                    self.settings_note(lumen_i18n::tr(
                        "state.msg.companion_started_enter_the_code_on_your_phone",
                    ));
                }
            }
            Err(failed) => {
                let err = failed.unwrap_or_else(|| {
                    let port = self.app.settings_ui.mobile.port.to_string();
                    lumen_i18n::tr_args(
                        "state.msg.companion_port_taken",
                        &[("port", lumen_i18n::Arg::Str(&port))],
                    )
                });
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

    /// Poll the workers that stop and restart the server; true when something changed.
    pub(super) fn poll_mobile_server(&mut self) -> bool {
        let mobile = &mut self.app.settings_ui.mobile;
        let mut changed = false;
        if mobile
            .stopping
            .as_ref()
            .is_some_and(|job| !matches!(job.poll(), JobPoll::Pending))
        {
            mobile.stopping = None;
            changed = true;
        }
        let Some(restart) = &mobile.restart else {
            return changed;
        };
        let result = match restart.job.poll() {
            JobPoll::Pending => return changed,
            JobPoll::Done(result) => result,
            JobPoll::Lost => Err(Some(lumen_i18n::tr("state.msg.companion_stopped"))),
        };
        let (network, serving, cancelled) = (restart.network, restart.serving, restart.cancelled);
        mobile.restart = None;
        if !cancelled {
            let waiting = lumen_i18n::tr("state.msg.companion_restarting");
            let announce = self.status.to_string() == waiting;
            self.mobile_started(result, network, serving, announce);
        }
        true
    }

    pub fn mobile_stop(&mut self) {
        self.app.settings_ui.mobile.tailscale_job = None;
        self.app.settings_ui.mobile.mdns = None;
        let mobile = &mut self.app.settings_ui.mobile;
        let restarting = mobile
            .restart
            .as_mut()
            .is_some_and(|restart| !std::mem::replace(&mut restart.cancelled, true));
        let server = mobile.server.take();
        let was_on = restarting || server.is_some();
        if let Some(server) = server {
            mobile.stopping = Some(Job::spawn(move || server.stop()));
        }
        if was_on {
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
        if self.mobile_wanted() {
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
    lumen_common::fslock::lock_file(&data_dir.join(OWNER_LOCK), Duration::ZERO)
}

/// Another holder has the companion lock. Only meaningful while this process does not.
pub(super) fn companion_owned_elsewhere(data_dir: &std::path::Path) -> bool {
    companion_lock(data_dir).is_err_and(|err| err.kind() == std::io::ErrorKind::WouldBlock)
}
