//! Mobile pairing in Settings: start the companion server from the app, show its pairing code and
//! address (no QR code: the code is typed on the phone), list the paired devices and revoke them.

use std::path::PathBuf;
use std::time::Instant;

use lumen_companion::mdns::{self, Advertiser, MdnsTool, ServiceRecord};
use lumen_companion::pwa::{
    CompanionConfig, CompanionServer, DEFAULT_PORT, PAIRING_TTL_MINUTES, PairedDevice, TlsMode,
    list_paired_devices, revoke_paired_device, start,
};
use lumen_companion::tailscale::{self, TailscaleStatus};

use crate::State;
use crate::status::StatusMessage;

#[derive(Debug)]
pub struct MobileUi {
    server: Option<CompanionServer>,
    started: Option<Instant>,
    /// Listening on the local network over HTTPS (local CA) instead of this machine only.
    network: bool,
    /// Loopback listener behind `tailscale serve` (cookie marked Secure).
    tls_proxy: bool,
    devices: Vec<PairedDevice>,
    error: Option<String>,
    pub(crate) port: u16,
    /// Last pairing state the view was told about, so a change repaints.
    shown: (bool, u64),
    /// Tailscale CLI status, `None` until probed.
    tailscale: Option<TailscaleStatus>,
    /// Override for the tailscale executable (tests and custom installs).
    tailscale_bin: Option<PathBuf>,
    /// `tailscale serve --bg <port>` is active for this companion.
    tailscale_serving: bool,
    /// A certificate fetched with `tailscale cert` is served by the listener.
    tailscale_cert: bool,
    /// mDNS advertiser while the companion runs; dropping it ends the publisher.
    mdns: Option<Advertiser>,
    /// Override for the mDNS publisher (tests).
    mdns_tool: Option<(MdnsTool, PathBuf)>,
    mdns_error: Option<String>,
}

impl Default for MobileUi {
    fn default() -> Self {
        Self {
            server: None,
            started: None,
            network: false,
            tls_proxy: false,
            devices: Vec::new(),
            error: None,
            port: DEFAULT_PORT,
            shown: (false, 0),
            tailscale: None,
            tailscale_bin: None,
            tailscale_serving: false,
            tailscale_cert: false,
            mdns: None,
            mdns_tool: None,
            mdns_error: None,
        }
    }
}

impl MobileUi {
    /// Base URL of the running companion server, without the `/pair` path (for share links).
    pub(crate) fn share_base_url(&self) -> Option<String> {
        self.server
            .as_ref()
            .map(|server| server.pair_url().trim_end_matches("/pair").to_owned())
    }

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

    /// Last Tailscale probe result; `None` before the first check.
    pub const fn tailscale(&self) -> Option<&TailscaleStatus> {
        self.tailscale.as_ref()
    }

    /// The companion port (also used in tailnet URLs).
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// True while `tailscale serve` fronts the companion.
    pub const fn tailscale_serving(&self) -> bool {
        self.tailscale_serving
    }

    /// True while the listener serves a certificate fetched with `tailscale cert`.
    pub const fn tailscale_cert(&self) -> bool {
        self.tailscale_cert
    }

    /// True when the running listener sits behind `tailscale serve` (Secure cookies).
    pub const fn tls_proxy(&self) -> bool {
        self.tls_proxy
    }

    /// Tailscale pairing URL while the companion runs behind `tailscale serve` or serves a
    /// `tailscale cert` certificate.
    pub fn tailscale_url(&self) -> Option<String> {
        self.server.as_ref()?;
        let status = self.tailscale.as_ref()?;
        if self.tailscale_serving {
            status.pair_url(None, "/pair")
        } else if self.tailscale_cert && self.network {
            status.pair_url(Some(self.port), "/pair")
        } else {
            None
        }
    }

    /// True while `_lumen._tcp` is advertised.
    pub fn mdns_running(&self) -> bool {
        self.mdns.is_some()
    }

    /// Banner of the running mDNS advertiser.
    pub fn mdns_banner(&self) -> Option<String> {
        self.mdns.as_ref().map(Advertiser::banner)
    }

    /// Why no mDNS service is advertised, when spawning the publisher failed.
    pub fn mdns_error(&self) -> Option<&str> {
        self.mdns_error.as_deref()
    }
}

impl State {
    /// Override the tailscale executable (tests and custom installs); `None` searches PATH.
    pub fn mobile_set_tailscale_bin(&mut self, bin: Option<PathBuf>) {
        self.settings_ui.mobile.tailscale_bin = bin;
        self.settings_ui.mobile.tailscale = None;
    }

    /// Override the mDNS publisher (tests); `None` uses the platform tool on PATH.
    pub fn mobile_set_mdns_tool(&mut self, tool: Option<(MdnsTool, PathBuf)>) {
        self.settings_ui.mobile.mdns_tool = tool;
    }

    fn tailscale_bin(&self) -> Option<PathBuf> {
        self.settings_ui
            .mobile
            .tailscale_bin
            .clone()
            .or_else(tailscale::find_bin)
    }

    /// Advertise `_lumen._tcp` for the running companion when a publisher is available.
    fn mobile_spawn_mdns(&mut self) {
        self.settings_ui.mobile.mdns = None;
        self.settings_ui.mobile.mdns_error = None;
        let (port, tls_mode, fingerprint, tls_proxy, override_tool) = {
            let mobile = &self.settings_ui.mobile;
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
        let record = ServiceRecord::companion(port, scheme, fingerprint.as_deref());
        match Advertiser::spawn_with(&program, kind, record) {
            Ok(advertiser) => self.settings_ui.mobile.mdns = Some(advertiser),
            Err(err) => self.settings_ui.mobile.mdns_error = Some(err),
        }
    }

    /// Start (or restart, for a fresh code) the companion server.
    pub fn mobile_start(&mut self, network: bool) {
        if let Some(server) = self.settings_ui.mobile.server.take() {
            server.stop();
        }
        self.settings_ui.mobile.mdns = None;
        let serving = self.settings_ui.mobile.tailscale_serving;
        let host = if serving || !network {
            "127.0.0.1"
        } else {
            "0.0.0.0"
        };
        let config = CompanionConfig {
            bind: format!("{host}:{}", self.settings_ui.mobile.port),
            data_dir: self.data_dir.clone(),
            workspace: self.cwd.clone(),
            insecure_http: false,
            tls_proxy: serving,
        };
        match start(config) {
            Ok(server) => {
                let mobile = &mut self.settings_ui.mobile;
                mobile.server = Some(server);
                mobile.started = Some(self.store.clock.now());
                mobile.network = network && !serving;
                mobile.tls_proxy = serving;
                mobile.error = None;
                self.mobile_refresh_devices();
                self.mobile_spawn_mdns();
                self.settings_note(crate::i18n::tr(
                    "state.msg.companion_started_enter_the_code_on_your_phone",
                ));
            }
            Err(err) => {
                self.settings_ui.mobile.error = Some(err.clone());
                if serving {
                    self.stop_tailscale_serve();
                }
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
        self.settings_ui.mobile.mdns = None;
        if let Some(server) = self.settings_ui.mobile.server.take() {
            server.stop();
            self.settings_note(crate::i18n::tr("state.msg.companion_stopped"));
        }
        self.settings_ui.mobile.started = None;
        if self.settings_ui.mobile.tailscale_serving {
            self.stop_tailscale_serve();
        }
    }

    /// Turn off `tailscale serve` if this app turned it on.
    fn stop_tailscale_serve(&mut self) {
        if let Some(bin) = self.tailscale_bin() {
            let _ = tailscale::run(&bin, &tailscale::serve_off_args());
        }
        self.settings_ui.mobile.tailscale_serving = false;
    }

    /// Probe the Tailscale CLI (`tailscale status --json`) and remember the result.
    pub fn mobile_tailscale_probe(&mut self) {
        let status = match self.tailscale_bin() {
            Some(bin) => tailscale::probe_with(&bin),
            None => TailscaleStatus::missing(),
        };
        self.settings_ui.mobile.tailscale = Some(status);
    }

    /// Why the tailnet flows cannot run right now, if they cannot.
    fn tailscale_blocker(&self) -> Option<String> {
        let status = self.settings_ui.mobile.tailscale.as_ref()?;
        if !status.installed {
            return Some(
                status
                    .error
                    .clone()
                    .unwrap_or_else(|| "tailscale CLI not found".to_owned()),
            );
        }
        if !status.running {
            return Some(format!(
                "Tailscale is not running ({})",
                if status.backend_state.is_empty() {
                    "unknown"
                } else {
                    status.backend_state.as_str()
                }
            ));
        }
        if status.magic_dns_name().is_none() {
            return Some(
                "Tailscale has no MagicDNS name for this machine; enable MagicDNS and HTTPS certificates in the tailnet admin console"
                    .to_owned(),
            );
        }
        None
    }

    /// Front the companion with `tailscale serve --bg <port>`: the MagicDNS name gets a
    /// publicly trusted certificate, so phones need no CA profile. The listener moves to
    /// loopback behind tailscaled.
    pub fn mobile_tailscale_serve(&mut self) {
        self.mobile_tailscale_probe();
        if let Some(reason) = self.tailscale_blocker() {
            self.status = StatusMessage::error(reason);
            return;
        }
        let Some(bin) = self.tailscale_bin() else {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.tailscale_missing"));
            return;
        };
        let port = self.settings_ui.mobile.port;
        if let Err(err) = tailscale::run(&bin, &tailscale::serve_args(port)) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.tailscale_serve_failed",
                &[("err", crate::i18n::Arg::Str(&err.to_string()))],
            ));
            return;
        }
        self.settings_ui.mobile.tailscale_serving = true;
        self.settings_ui.mobile.tailscale_cert = false;
        self.mobile_start(false);
        self.settings_note("Serving the companion on the tailnet");
    }

    /// Remove the `tailscale serve` configuration and return to the previous listener.
    pub fn mobile_tailscale_stop_serve(&mut self) {
        self.stop_tailscale_serve();
        if self.settings_ui.mobile.server.is_some() {
            let network = self.settings_ui.mobile.network;
            self.mobile_start(network);
        }
        self.settings_note("Tailscale serving stopped");
    }

    /// Fetch a certificate with `tailscale cert` into the data dir and serve it directly on a
    /// tailnet-reachable listener (no `tailscale serve` proxy).
    pub fn mobile_tailscale_fetch_cert(&mut self) {
        self.mobile_tailscale_probe();
        if let Some(reason) = self.tailscale_blocker() {
            self.status = StatusMessage::error(reason);
            return;
        }
        let Some(bin) = self.tailscale_bin() else {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.tailscale_missing"));
            return;
        };
        let Some(name) = self
            .settings_ui
            .mobile
            .tailscale
            .as_ref()
            .and_then(|status| status.magic_dns_name())
            .map(str::to_owned)
        else {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.tailscale_no_magicdns"));
            return;
        };
        if let Err(err) = tailscale::fetch_cert(&bin, &self.data_dir, &name) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.tailscale_cert_failed",
                &[("err", crate::i18n::Arg::Str(&err.to_string()))],
            ));
            return;
        }
        self.settings_ui.mobile.tailscale_cert = true;
        self.settings_ui.mobile.tailscale_serving = false;
        self.mobile_start(true);
        self.settings_note("Tailscale certificate fetched; serving HTTPS on the tailnet");
    }

    /// Remove the certificate fetched with `tailscale cert` (returns to the local CA / plain HTTP).
    pub fn mobile_tailscale_clear_cert(&mut self) {
        if let Err(err) = tailscale::clear_cert(&self.data_dir) {
            self.status = StatusMessage::error(err);
            return;
        }
        self.settings_ui.mobile.tailscale_cert = false;
        if self.settings_ui.mobile.server.is_some() {
            let network = self.settings_ui.mobile.network;
            self.mobile_start(network);
        }
        self.settings_note("Tailscale certificate removed");
    }

    /// Copy the tailnet pairing URL shown in the pane.
    pub fn mobile_tailscale_copy_url(&mut self) {
        if let Some(url) = self.settings_ui.mobile.tailscale_url() {
            self.copy_text(&url, "pairing address");
        }
    }

    /// Same address, a new one-time code.
    pub fn mobile_new_code(&mut self) {
        let network = self.settings_ui.mobile.network;
        self.mobile_start(network);
    }

    pub fn mobile_set_network(&mut self, network: bool) {
        if self.settings_ui.mobile.tailscale_serving {
            self.stop_tailscale_serve();
        }
        if !network {
            self.settings_ui.mobile.tailscale_cert = false;
        }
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
        if self.settings_ui.mobile.tailscale.is_none() {
            self.mobile_tailscale_probe();
        }
        if self.settings_ui.mobile.server.is_some() && self.settings_ui.mobile.tailscale_cert {
            self.settings_ui.mobile.tailscale_cert = tailscale::has_cert(&self.data_dir);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    #[cfg(unix)]
    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .map(|addr| addr.port())
            .unwrap_or(0)
    }

    #[cfg(unix)]
    fn script(path: &std::path::Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("script dir");
        }
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).expect("write script");
        let mut perms = std::fs::metadata(path).expect("metadata").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(path, perms).expect("chmod");
    }

    #[cfg(unix)]
    fn fake_tailscale(dir: &std::path::Path) -> PathBuf {
        let path = dir.join("tailscale");
        let body = format!(
            r#"echo "$*" >> "{dir}/tailscale.calls"
case "$1" in
  status)
    printf '%s' '{{"BackendState":"Running","CertDomains":["box.tailnet.test"],"Self":{{"DNSName":"box.tailnet.test.","HostName":"box"}},"CurrentTailnet":{{"MagicDNSSuffix":"tailnet.test","MagicDNSEnabled":true}}}}' ;;
  serve) exit 0 ;;
  cert)
    shift
    while [ $# -gt 0 ]; do
      case "$1" in
        --cert-file) cp "{dir}/fixture/cert.pem" "$2"; shift 2 ;;
        --key-file) cp "{dir}/fixture/key.pem" "$2"; shift 2 ;;
        *) shift ;;
      esac
    done ;;
esac"#,
            dir = dir.display()
        );
        script(&path, &body);
        path
    }

    #[cfg(unix)]
    fn fake_mdns(dir: &std::path::Path) -> PathBuf {
        let path = dir.join("dns-sd");
        let body = format!(
            "printf '%s\\n' \"$@\" > \"{}/mdns.args.tmp\"\nmv \"{}/mdns.args.tmp\" \"{}/mdns.args\"\nsleep 30",
            dir.display(),
            dir.display(),
            dir.display()
        );
        script(&path, &body);
        path
    }

    #[cfg(unix)]
    fn state_in(dir: &std::path::Path) -> State {
        let data = dir.join("data");
        std::fs::create_dir_all(&data).expect("data dir");
        let mut state = State::headless_with_data_dir(data);
        state.mobile_set_tailscale_bin(Some(fake_tailscale(dir)));
        state.mobile_set_mdns_tool(Some((MdnsTool::DnsSd, fake_mdns(dir))));
        state
    }

    #[cfg(unix)]
    #[test]
    fn tailscale_serve_fronts_the_companion_and_mdns_advertises() {
        let dir = TestDir::with_prefix("lumen-mobile-ts", "serve");
        let mut state = state_in(&dir);
        state.settings_ui.mobile.port = free_port();
        let port = state.settings_ui.mobile.port;
        state.mobile_tailscale_probe();
        let status = state.settings_ui().mobile().tailscale().expect("probed");
        assert!(status.https_ready(), "{status:?}");
        assert_eq!(status.magic_dns_name(), Some("box.tailnet.test"));

        state.mobile_tailscale_serve();
        let mobile = state.settings_ui().mobile();
        assert!(mobile.running(), "{:?}", mobile.error());
        assert!(mobile.tailscale_serving());
        assert!(mobile.tls_proxy());
        assert_eq!(mobile.tls_mode(), Some(TlsMode::Proxy));
        assert_eq!(
            mobile.tailscale_url().as_deref(),
            Some("https://box.tailnet.test/pair")
        );
        assert!(mobile.mdns_running());
        assert!(
            mobile
                .mdns_banner()
                .is_some_and(|banner| banner.contains("_lumen._tcp")),
            "{:?}",
            mobile.mdns_banner()
        );
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        let mut args = String::new();
        while Instant::now() < deadline {
            args = std::fs::read_to_string(dir.join("mdns.args")).unwrap_or_default();
            if !args.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let lines: Vec<&str> = args.lines().collect();
        assert!(
            lines.starts_with(&["-R", "Lumen", "_lumen._tcp", "local"]),
            "{args}"
        );
        assert!(lines.contains(&"path=/pair"), "{args}");
        assert!(lines.contains(&"proto=https"), "{args}");
        assert!(lines.contains(&port.to_string().as_str()), "{args}");

        state.mobile_stop();
        assert!(!state.settings_ui().mobile().running());
        assert!(!state.settings_ui().mobile().mdns_running());
        assert!(!state.settings_ui().mobile().tailscale_serving());
        let calls = std::fs::read_to_string(dir.join("tailscale.calls")).unwrap_or_default();
        assert!(calls.contains(&format!("serve --bg {port}")), "{calls}");
        assert!(calls.contains("serve --https=443 off"), "{calls}");
    }

    #[cfg(unix)]
    #[test]
    fn tailscale_cert_fetch_serves_the_certificate_and_clear_restores_the_local_ca() {
        let dir = TestDir::with_prefix("lumen-mobile-ts", "cert");
        let fixture = dir.join("fixture");
        std::fs::create_dir_all(&fixture).expect("fixture dir");
        let workspace = dir.join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        let ca_server = start(CompanionConfig {
            bind: "0.0.0.0:0".to_owned(),
            data_dir: fixture.clone(),
            workspace,
            insecure_http: false,
            tls_proxy: false,
        })
        .expect("fixture CA server");
        drop(ca_server);
        std::fs::copy(
            fixture.join("companion-tls/cert.pem"),
            fixture.join("cert.pem"),
        )
        .expect("cert fixture");
        std::fs::copy(
            fixture.join("companion-tls/key.pem"),
            fixture.join("key.pem"),
        )
        .expect("key fixture");

        let mut state = state_in(&dir);
        state.settings_ui.mobile.port = free_port();
        let port = state.settings_ui.mobile.port;
        state.mobile_tailscale_probe();
        state.mobile_tailscale_fetch_cert();
        let mobile = state.settings_ui().mobile();
        assert!(mobile.running(), "{:?}", mobile.error());
        assert!(mobile.tailscale_cert());
        assert!(mobile.network());
        assert!(!mobile.tailscale_serving());
        assert_eq!(mobile.tls_mode(), Some(TlsMode::Https));
        assert!(
            mobile.ca_url().is_none(),
            "no local CA in tailscale cert mode"
        );
        assert!(mobile.tls_fingerprint().is_some());
        assert_eq!(
            mobile.tailscale_url().as_deref(),
            Some(format!("https://box.tailnet.test:{port}/pair").as_str())
        );
        assert!(tailscale::has_cert(&state.data_dir));

        state.mobile_tailscale_clear_cert();
        let mobile = state.settings_ui().mobile();
        assert!(!mobile.tailscale_cert());
        assert!(!tailscale::has_cert(&state.data_dir));
        assert!(mobile.running(), "{:?}", mobile.error());
        assert!(mobile.tailscale_url().is_none());
        assert!(
            mobile.ca_url().is_some(),
            "local CA returns for network bind"
        );
    }

    #[test]
    fn missing_tailscale_reports_a_reason() {
        let dir = TestDir::with_prefix("lumen-mobile-ts", "missing");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).expect("data dir");
        let mut state = State::headless_with_data_dir(data);
        state.mobile_set_tailscale_bin(Some(dir.join("no-such-tailscale")));
        state.mobile_tailscale_probe();
        let status = state.settings_ui().mobile().tailscale().expect("probed");
        assert!(!status.installed);
        assert!(status.error.is_some());
        state.mobile_tailscale_serve();
        assert!(
            state.status().contains("could not run"),
            "{}",
            state.status()
        );
        assert!(!state.settings_ui().mobile().tailscale_serving());
    }
}
