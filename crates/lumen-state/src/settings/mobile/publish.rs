//! Publishing the companion over Tailscale.

use super::*;

/// What a Tailscale button asks for after the status probe.
#[derive(Clone, Copy)]
pub(super) enum TailscaleTask {
    Probe,
    Serve,
    FetchCert,
}

pub(super) type TailscaleDone = (TailscaleTask, TailscaleStatus, Result<(), String>);

/// The missing step and what to do about it, in the user's language; `None` when nothing is wrong.
#[must_use]
pub fn tailnet_diagnosis_text(found: &Diagnosis) -> Option<String> {
    let id = match found {
        Diagnosis::NotInstalled => "not_installed",
        Diagnosis::Unreachable => "unreachable",
        Diagnosis::SignedOut => "signed_out",
        Diagnosis::NeedsApproval => "needs_approval",
        Diagnosis::Stopped => "stopped",
        Diagnosis::Starting => "starting",
        Diagnosis::KeyExpired => "key_expired",
        Diagnosis::NoMagicDns => "no_magic_dns",
        Diagnosis::HttpsDisabled => "https_off",
        Diagnosis::Funneled => "public",
        Diagnosis::PortTaken { target } => {
            return Some(lumen_i18n::tr_with(
                "platform_cli.tailscale.diag.port_taken",
                &[("target", target)],
            ));
        }
        Diagnosis::Ready | Diagnosis::Serving => return None,
    };
    Some(lumen_i18n::tr(&format!("platform_cli.tailscale.diag.{id}")))
}

impl State {
    /// Override the tailscale executable (tests and custom installs); `None` searches PATH.
    pub fn mobile_set_tailscale_bin(&mut self, bin: Option<PathBuf>) {
        self.app.settings_ui.mobile.tailscale_bin = bin;
        self.app.settings_ui.mobile.tailscale = None;
    }

    /// Open the page that fixes what the last probe found.
    pub fn mobile_tailscale_open_help(&mut self) {
        if let Some(url) = self.app.settings_ui.mobile.tailnet_help_url() {
            self.open_local_url(&url);
        }
    }

    /// Let every tailnet account through `tailscale serve`, or only this computer's.
    pub fn mobile_set_tailnet_any_user(&mut self, any_user: bool) {
        if self.app.settings_ui.mobile.tailnet_any_user == any_user {
            return;
        }
        self.app.settings_ui.mobile.tailnet_any_user = any_user;
        if self.app.settings_ui.mobile.server.is_some() {
            let network = self.app.settings_ui.mobile.network;
            self.mobile_start(network);
        }
    }

    pub(crate) fn tailscale_bin(&self) -> Option<PathBuf> {
        self.app
            .settings_ui
            .mobile
            .tailscale_bin
            .clone()
            .or_else(tailscale::find_bin)
    }

    /// Turn off `tailscale serve`, unless another process's companion is behind it.
    pub(super) fn stop_tailscale_serve(&mut self) {
        let theirs = self.app.settings_ui.mobile.owner.is_none()
            && companion_owned_elsewhere(&self.host.data_dir);
        if !theirs && let Some(bin) = self.tailscale_bin() {
            let _ = tailscale::serve_off(&bin, self.app.settings_ui.mobile.port);
        }
        self.app.settings_ui.mobile.tailscale_serving = false;
    }

    /// Probe the Tailscale CLI (`tailscale status --json`) and remember the result.
    pub fn mobile_tailscale_probe(&mut self) {
        self.mobile_tailscale_run(TailscaleTask::Probe);
    }

    /// Probe and then run `task` on a worker: the CLI may take as long as a certificate
    /// authority does. [`State::poll_settings_mobile`] applies the result.
    pub(super) fn mobile_tailscale_run(&mut self, task: TailscaleTask) {
        if self.app.settings_ui.mobile.tailscale_job.is_some() {
            return;
        }
        let bin = self.app.settings_ui.mobile.tailscale_bin.clone();
        let port = self.app.settings_ui.mobile.port;
        let data_dir = self.host.data_dir.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(lumen_i18n::inherit(move || {
            let bin = bin.or_else(tailscale::find_bin);
            let status = bin
                .as_deref()
                .map_or_else(TailscaleStatus::missing, tailscale::probe_with);
            // Nothing is run while a step is missing: the CLI would sit waiting for it.
            let name = status
                .magic_dns_name()
                .filter(|_| !diagnose(&status, port).blocks_tailnet());
            let outcome = match (bin.as_deref(), name, task) {
                (Some(bin), Some(_), TailscaleTask::Serve) => tailscale::start_serve(bin, port),
                (Some(bin), Some(name), TailscaleTask::FetchCert) => {
                    tailscale::fetch_cert(bin, &data_dir, name)
                }
                _ => Ok(()),
            };
            let served = matches!(task, TailscaleTask::Serve) && name.is_some() && outcome.is_ok();
            // Nobody waits any more (the companion was stopped): take the serve down again.
            if tx.send((task, status, outcome)).is_err()
                && served
                && !companion_owned_elsewhere(&data_dir)
                && let Some(bin) = bin
            {
                let _ = tailscale::serve_off(&bin, port);
            }
        }));
        self.app.settings_ui.mobile.tailscale_job = Some(rx);
    }

    pub(super) fn mobile_tailscale_finish(&mut self, (task, mut status, outcome): TailscaleDone) {
        if matches!(task, TailscaleTask::Serve) && outcome.is_ok() {
            // What the probe saw on port 443 is out of date now.
            status.serve_config = None;
        }
        self.app.settings_ui.mobile.tailscale = Some(status);
        if matches!(task, TailscaleTask::Probe) {
            self.mobile_adopt_owner();
            return;
        }
        if let Some(reason) = self.tailscale_blocker(task) {
            self.status = StatusMessage::error(reason);
            return;
        }
        if let Err(err) = outcome {
            let key = if matches!(task, TailscaleTask::Serve) {
                "state.msg.tailscale_serve_failed"
            } else {
                "state.msg.tailscale_cert_failed"
            };
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                key,
                &[("err", lumen_i18n::Arg::Str(&err))],
            ));
            return;
        }
        let serving = matches!(task, TailscaleTask::Serve);
        let mobile = &mut self.app.settings_ui.mobile;
        mobile.tailscale_serving = serving;
        mobile.tailscale_cert = !serving;
        mobile.tailnet_login = mobile
            .tailscale
            .as_ref()
            .and_then(|status| status.self_login.clone());
        self.mobile_start(!serving);
        self.settings_note(lumen_i18n::tr(if serving {
            "korean.msg.serving_the_companion_on_the_tailnet"
        } else {
            "korean.msg.tailscale_certificate_fetched_serving_ht"
        }));
    }

    /// Why `task` cannot run right now, if it cannot.
    pub(super) fn tailscale_blocker(&self, task: TailscaleTask) -> Option<String> {
        let found = self.app.settings_ui.mobile.tailnet_diagnosis()?;
        let taken =
            matches!(task, TailscaleTask::Serve) && matches!(found, Diagnosis::PortTaken { .. });
        (found.blocks_tailnet() || taken)
            .then(|| tailnet_diagnosis_text(&found))
            .flatten()
    }

    /// Front the companion with `tailscale serve --bg <port>`: the MagicDNS name gets a
    /// publicly trusted certificate, so phones need no CA profile. The listener moves to
    /// loopback behind tailscaled.
    pub fn mobile_tailscale_serve(&mut self) {
        self.mobile_tailscale_run(TailscaleTask::Serve);
    }

    /// Remove the `tailscale serve` configuration and return to the previous listener.
    pub fn mobile_tailscale_stop_serve(&mut self) {
        self.stop_tailscale_serve();
        if self.app.settings_ui.mobile.server.is_some() {
            let network = self.app.settings_ui.mobile.network;
            self.mobile_start(network);
        }
        self.settings_note(lumen_i18n::tr("korean.msg.tailscale_serving_stopped"));
    }

    /// Fetch a certificate with `tailscale cert` into the data dir and serve it directly on a
    /// tailnet-reachable listener (no `tailscale serve` proxy).
    pub fn mobile_tailscale_fetch_cert(&mut self) {
        self.mobile_tailscale_run(TailscaleTask::FetchCert);
    }

    /// Remove the certificate fetched with `tailscale cert` (returns to the local CA / plain HTTP).
    pub fn mobile_tailscale_clear_cert(&mut self) {
        if let Err(err) = tailscale::clear_cert(&self.host.data_dir) {
            self.status = StatusMessage::error(err);
            return;
        }
        self.app.settings_ui.mobile.tailscale_cert = false;
        if self.app.settings_ui.mobile.server.is_some() {
            let network = self.app.settings_ui.mobile.network;
            self.mobile_start(network);
        }
        self.settings_note(lumen_i18n::tr("korean.msg.tailscale_certificate_removed"));
    }

    /// Copy the tailnet pairing URL shown in the pane.
    pub fn mobile_tailscale_copy_url(&mut self) {
        if let Some(url) = self.app.settings_ui.mobile.tailscale_url() {
            self.copy_text(&url, "pairing address");
        }
    }
}
