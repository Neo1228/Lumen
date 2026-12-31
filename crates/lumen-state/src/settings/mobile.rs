//! Mobile pairing in Settings: start the companion server from the app (and again after a
//! restart), show its pairing code, address and QR code, list the paired devices and revoke
//! them. A QR code or share link is only offered for an address a phone can reach.

use std::cell::OnceCell;
use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Instant;

use lumen_companion::mdns::{self, Advertiser, MdnsTool, ServiceRecord};
use lumen_companion::pwa::{
    CompanionConfig, CompanionServer, DEFAULT_PORT, PAIRING_TTL_MINUTES, PairedDevice, TlsMode,
    list_paired_devices, revoke_paired_device, start_for_tailnet,
};
use lumen_companion::tailnet::{Diagnosis, diagnose};
use lumen_companion::tailscale::{self, TailscaleStatus};

use crate::State;
use crate::remote_prompt::RemoteResult;
use crate::settings::Confirm;
use crate::status::StatusMessage;

mod devices;
mod publish;
mod server;
use devices::WATCH_EVERY;
use publish::TailscaleDone;
pub use publish::tailnet_diagnosis_text;
use server::{CERT_FAILED_FILE, companion_owned_elsewhere};

/// Whether `url` names this computer only, so no other device can open it.
pub(crate) fn is_loopback_url(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    };
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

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
    /// The account this computer is signed in to Tailscale with, once known.
    tailnet_login: Option<String>,
    /// The user let the whole tailnet through `tailscale serve`.
    tailnet_any_user: bool,
    /// `tailscale serve --bg <port>` is active for this companion.
    tailscale_serving: bool,
    /// A certificate fetched with `tailscale cert` is served by the listener.
    tailscale_cert: bool,
    /// mDNS advertiser while the companion runs; dropping it ends the publisher.
    mdns: Option<Advertiser>,
    /// Override for the mDNS publisher (tests).
    mdns_tool: Option<(MdnsTool, PathBuf)>,
    mdns_error: Option<String>,
    /// App-level Mobile page flow: 0 intro, 1 pair.
    page_step: u8,
    /// Held while this process's server is up: only it may turn Tailscale Serve off.
    owner: Option<File>,
    /// When the device list and the certificate were last looked at.
    watched: Option<Instant>,
    /// The failed certificate renewal the user was already told about.
    cert_failure: Option<Vec<u8>>,
    /// Set for the running desktop app: turn the companion back on at the first tick.
    restore_pending: bool,
    /// A Tailscale probe on a worker thread.
    tailscale_rx: Option<mpsc::Receiver<TailscaleStatus>>,
    /// The Tailscale button press whose CLI calls are still running on a worker.
    tailscale_job: Option<mpsc::Receiver<TailscaleDone>>,
    /// Folder each session last ran in (session id to path), loaded from the phone mirror.
    pub(crate) session_homes: OnceCell<BTreeMap<String, String>>,
    /// What became of the latest phone requests, published to phones.
    pub(crate) remote_results: VecDeque<RemoteResult>,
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
            tailnet_login: None,
            tailnet_any_user: false,
            tailscale_serving: false,
            tailscale_cert: false,
            mdns: None,
            mdns_tool: None,
            mdns_error: None,
            page_step: 0,
            owner: None,
            watched: None,
            cert_failure: None,
            restore_pending: false,
            tailscale_rx: None,
            tailscale_job: None,
            session_homes: OnceCell::new(),
            remote_results: VecDeque::new(),
        }
    }
}

impl MobileUi {
    /// Base URL another device can reach the running companion at, without the `/pair` path
    /// (for share and webhook links). `None` while only this computer can.
    pub(crate) fn share_base_url(&self) -> Option<String> {
        let url = self.tailscale_url().or_else(|| {
            self.server
                .as_ref()
                .filter(|_| self.network)
                .map(CompanionServer::pair_url)
                .filter(|url| !is_loopback_url(url))
        })?;
        Some(url.trim_end_matches("/pair").to_owned())
    }

    /// The pairing address to show as a QR code: the tailnet one while Tailscale fronts the
    /// companion, else the network one. `None` while a phone could not open it. Carries the
    /// one-time secret while there is one, so it is for the QR drawing only.
    pub fn phone_url(&self) -> Option<String> {
        let url = self.tailscale_url().or_else(|| {
            self.qr_url()
                .filter(|url| self.network && !is_loopback_url(url))
        })?;
        Some(self.server.as_ref()?.with_pairing_secret(&url))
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

    /// What the last probe says about serving this companion; `None` before the first one.
    #[must_use]
    pub fn tailnet_diagnosis(&self) -> Option<Diagnosis> {
        self.tailscale
            .as_ref()
            .map(|status| diagnose(status, self.port))
    }

    /// The account Serve answers, when the account check is on and it is known.
    #[must_use]
    pub fn tailnet_login(&self) -> Option<&str> {
        self.tailnet_login.as_deref()
    }

    /// True when every tailnet account may open the served pages.
    #[must_use]
    pub const fn tailnet_any_user(&self) -> bool {
        self.tailnet_any_user
    }

    /// The page that fixes what the last probe found, if there is one.
    #[must_use]
    pub fn tailnet_help_url(&self) -> Option<String> {
        const ADMIN: &str = "https://login.tailscale.com/admin/";
        match self.tailnet_diagnosis()? {
            Diagnosis::NotInstalled => Some("https://tailscale.com/download".to_owned()),
            Diagnosis::SignedOut => self.tailscale.as_ref()?.auth_url.clone(),
            Diagnosis::NeedsApproval => Some(format!("{ADMIN}machines")),
            Diagnosis::NoMagicDns | Diagnosis::HttpsDisabled => Some(format!("{ADMIN}dns")),
            _ => None,
        }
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
    /// Follow the account of this computer: a companion restored behind Serve learns it here,
    /// and a sign-in with another account moves the check to that one.
    fn mobile_adopt_owner(&mut self) {
        let mobile = &mut self.app.settings_ui.mobile;
        let Some(status) = mobile.tailscale.as_ref().filter(|status| status.running) else {
            return;
        };
        let owner = status.self_login.clone();
        if !mobile.tailscale_serving
            || owner == mobile.tailnet_login
            || (owner.is_none() && !status.self_tagged)
        {
            return;
        }
        mobile.tailnet_login = owner;
        if !mobile.tailnet_any_user && mobile.server.is_some() {
            self.mobile_start(false);
        }
    }

    /// A Tailscale probe is still running on its worker.
    pub(crate) fn mobile_probe_pending(&self) -> bool {
        self.app.settings_ui.mobile.tailscale_rx.is_some()
            || self.app.settings_ui.mobile.tailscale_job.is_some()
    }

    /// Keep the pairing countdown and the device list current while a server runs.
    pub(crate) fn poll_settings_mobile(&mut self) -> bool {
        if self.app.settings_ui.mobile.restore_pending {
            self.mobile_restore();
            return true;
        }
        if let Some(rx) = &self.app.settings_ui.mobile.tailscale_rx {
            match rx.try_recv() {
                Ok(status) => {
                    self.app.settings_ui.mobile.tailscale = Some(status);
                    self.app.settings_ui.mobile.tailscale_rx = None;
                    self.mobile_adopt_owner();
                    return true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.app.settings_ui.mobile.tailscale_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.app.settings_ui.mobile.tailscale_job {
            match rx.try_recv() {
                Ok(done) => {
                    self.app.settings_ui.mobile.tailscale_job = None;
                    self.mobile_tailscale_finish(done);
                    return true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.app.settings_ui.mobile.tailscale_job = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let now = self.store.clock.now();
        if self.app.settings_ui.mobile.server.is_none() {
            return false;
        }
        let watched = self.mobile_watch(now);
        let mobile = &self.app.settings_ui.mobile;
        let state = (
            mobile.code().is_some(),
            mobile.minutes_left(now).unwrap_or(0),
        );
        if state == mobile.shown {
            return watched;
        }
        let was_open = mobile.shown.0;
        self.app.settings_ui.mobile.shown = state;
        if was_open && !state.0 {
            // The code was used or ran out: a paired device may have appeared.
            self.mobile_refresh_devices();
        }
        true
    }

    /// While this process serves phones: tell the user about a phone signed out to make room
    /// and about a certificate that could not be renewed. True when something was said.
    fn mobile_watch(&mut self, now: Instant) -> bool {
        let due = self
            .app
            .settings_ui
            .mobile
            .watched
            .is_none_or(|at| now.saturating_duration_since(at) >= WATCH_EVERY);
        if !due || self.host.scene_fixed {
            return false;
        }
        self.app.settings_ui.mobile.watched = Some(now);
        let status = self.status.clone();
        self.mobile_refresh_devices();
        // The companion writes this file while a renewal keeps failing (`renewal-failed`).
        let failure =
            std::fs::read(tailscale::cert_dir(&self.host.data_dir).join(CERT_FAILED_FILE))
                .ok()
                .filter(|_| self.app.settings_ui.mobile.tailscale_cert);
        if failure != self.app.settings_ui.mobile.cert_failure {
            let failed = failure.is_some();
            self.app.settings_ui.mobile.cert_failure = failure;
            if failed {
                let body = lumen_i18n::tr("state_fix.cert.renewal_failed");
                self.mobile_notice(StatusMessage::error(body.clone()), &body);
            }
        }
        self.status != status
    }

    /// Say `body` in the window and, unless notifications are off or quiet, on the desktop.
    fn mobile_notice(&mut self, status: StatusMessage, body: &str) {
        if self.attention.notifications
            && !self.app.settings_ui.prefs.dnd
            && !self.quiet_hours_active()
        {
            crate::os::notify_desktop(&lumen_i18n::tr("state_fix.phone.title"), body);
        }
        self.status = status;
    }
}

#[cfg(test)]
#[cfg_attr(
    not(unix),
    allow(unused_imports, dead_code, reason = "not used on this platform")
)]
mod tests {
    use super::devices::signed_out;
    use super::*;
    use lumen_common::testutil::TestDir;

    /// A free port these tests can bind, release and bind again. It lies below the ranges
    /// systems hand out for port 0 and for outgoing connections, so nothing else running
    /// beside the test takes it while the companion restarts (a restart that loses the port
    /// leaves nothing listening).
    #[cfg(unix)]
    fn free_port() -> u16 {
        const FIRST: u32 = 20_000;
        const SPAN: u32 = 12_000;
        // Tests run one per process: spread the processes apart.
        let start = std::process::id().wrapping_mul(17) % SPAN;
        (0..SPAN)
            .filter_map(|step| u16::try_from(FIRST + (start + step) % SPAN).ok())
            .find(|port| std::net::TcpListener::bind(("127.0.0.1", *port)).is_ok())
            .unwrap_or(0)
    }

    #[cfg(unix)]
    fn script(path: &std::path::Path, body: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("script dir");
        }
        lumen_common::testutil::write_script(path, &format!("#!/bin/sh\n{body}\n"));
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
            "printf '%s\\n' \"$@\" > \"{}/mdns.args.tmp\"\nmv \"{}/mdns.args.tmp\" \"{}/mdns.args\"\nexec sleep 30",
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
    fn settle(state: &mut State) {
        while state.mobile_probe_pending() {
            state.poll_settings_mobile();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn loopback_addresses_are_recognised() {
        for local in [
            "http://127.0.0.1:7341/pair",
            "https://localhost/pair",
            "http://[::1]:7341/x",
            "http://0.0.0.0:7341",
            "127.0.0.1:7341",
        ] {
            assert!(is_loopback_url(local), "{local}");
        }
        for reachable in [
            "https://192.168.0.12:7341/pair",
            "https://box.tailnet.test/pair",
            "https://[fd00::1]:7341/pair",
        ] {
            assert!(!is_loopback_url(reachable), "{reachable}");
        }
    }

    /// A state that never runs this machine's Tailscale or mDNS tools, on a free port.
    fn hermetic(dir: &std::path::Path) -> State {
        let mut state = State::headless_with_data_dir(dir.join("data"));
        state.mobile_set_tailscale_bin(Some(dir.join("no-tailscale")));
        state.mobile_set_mdns_tool(Some((MdnsTool::DnsSd, dir.join("no-dns-sd"))));
        state.app.settings_ui.mobile.port = 0;
        state
    }

    #[test]
    fn a_loopback_server_is_not_offered_to_a_phone() {
        let dir = TestDir::with_prefix("lumen-mobile", "loopback");
        let mut state = hermetic(&dir);
        state.mobile_start(false);
        let mobile = state.settings_ui().mobile();
        assert!(mobile.running(), "{:?}", mobile.error());
        assert_eq!(mobile.phone_url(), None);
        assert_eq!(mobile.share_base_url(), None);
        state.mobile_stop();
    }

    #[test]
    fn the_companion_is_on_again_after_a_restart_until_it_is_stopped() {
        let dir = TestDir::with_prefix("lumen-mobile", "restore");
        let mut state = hermetic(&dir);
        state.mobile_start(false);
        assert!(state.settings_ui().mobile().running());
        // Quitting drops the server without `mobile_stop`.
        drop(state);

        let mut next = hermetic(&dir);
        next.mobile_restore();
        assert!(next.settings_ui().mobile().running());
        assert!(!next.settings_ui().mobile().network());
        next.mobile_stop();
        drop(next);

        let mut stopped = hermetic(&dir);
        stopped.mobile_restore();
        assert!(!stopped.settings_ui().mobile().running());
    }

    #[cfg(unix)]
    #[test]
    fn tailscale_serve_fronts_the_companion_and_mdns_advertises() {
        let dir = TestDir::with_prefix("lumen-mobile-ts", "serve");
        let mut state = state_in(&dir);
        state.app.settings_ui.mobile.port = free_port();
        let port = state.app.settings_ui.mobile.port;
        // On a loaded machine the stand-in can miss the probe's own limit: ask again.
        lumen_common::testutil::wait_for("a probe that answers", || {
            state.mobile_tailscale_probe();
            settle(&mut state);
            let status = state.settings_ui().mobile().tailscale();
            status.is_some_and(|status| status.https_ready())
        });
        let status = state.settings_ui().mobile().tailscale().expect("probed");
        assert_eq!(status.magic_dns_name(), Some("box.tailnet.test"));

        state.mobile_tailscale_serve();
        settle(&mut state);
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
        let mut args = String::new();
        lumen_common::testutil::wait_for("the advertiser's arguments", || {
            args = std::fs::read_to_string(dir.join("mdns.args")).unwrap_or_default();
            !args.is_empty()
        });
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

    /// The fake CLI of [`fake_tailscale`] with a signed-in owner and port 443 doing `serve`.
    #[cfg(unix)]
    fn owned_tailscale(dir: &std::path::Path, serve: &str) -> PathBuf {
        let path = dir.join("tailscale");
        let body = format!(
            r#"echo "$*" >> "{dir}/tailscale.calls"
case "$1 $2" in
"status --json") printf '%s' '{{"BackendState":"Running","CertDomains":["box.tailnet.test"],"Self":{{"DNSName":"box.tailnet.test.","UserID":7}},"User":{{"7":{{"LoginName":"owner@mail.test"}}}},"CurrentTailnet":{{"MagicDNSSuffix":"tailnet.test","MagicDNSEnabled":true}}}}' ;;
"serve status") printf '%s' '{serve}' ;;
*) exit 0 ;;
esac"#,
            dir = dir.display()
        );
        script(&path, &body);
        path
    }

    /// The status line answering a `/pair` request that came through the Serve proxy.
    #[cfg(unix)]
    fn pair_as(port: u16, login: &str) -> String {
        use std::io::{Read as _, Write as _};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connects");
        write!(
            stream,
            "GET /pair HTTP/1.1\r\nHost: box.tailnet.test\r\nX-Forwarded-For: 100.64.0.9\r\n\
             Tailscale-User-Login: {login}\r\nConnection: close\r\n\r\n"
        )
        .expect("sends");
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer.lines().next().unwrap_or_default().to_owned()
    }

    #[cfg(unix)]
    #[test]
    fn serve_answers_only_the_owner_until_the_tailnet_is_let_in() {
        let dir = TestDir::with_prefix("lumen-mobile-ts", "owner");
        let mut state = hermetic(&dir);
        state.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, "{}")));
        state.app.settings_ui.mobile.port = free_port();
        let port = state.app.settings_ui.mobile.port;
        state.mobile_tailscale_serve();
        settle(&mut state);
        let mobile = state.settings_ui().mobile();
        assert!(mobile.tailscale_serving(), "{:?}", mobile.error());
        assert_eq!(mobile.tailnet_login(), Some("owner@mail.test"));
        assert!(pair_as(port, "owner@mail.test").contains("200"));
        assert!(pair_as(port, "guest@mail.test").contains("403"));

        // The check comes back with the companion after a restart.
        drop(state);
        let mut state = hermetic(&dir);
        state.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, "{}")));
        state.app.settings_ui.mobile.port = port;
        state.mobile_restore();
        settle(&mut state);
        let mobile = state.settings_ui().mobile();
        assert!(mobile.running(), "{:?}", mobile.error());
        assert!(pair_as(port, "guest@mail.test").contains("403"));

        state.mobile_set_tailnet_any_user(true);
        assert!(pair_as(port, "guest@mail.test").contains("200"));

        // A companion remembered without an owner (or with another one) catches up.
        state.mobile_set_tailnet_any_user(false);
        state.app.settings_ui.mobile.tailnet_login = Some("former@mail.test".to_owned());
        state.mobile_tailscale_probe();
        settle(&mut state);
        assert!(pair_as(port, "owner@mail.test").contains("200"));
        assert!(pair_as(port, "guest@mail.test").contains("403"));
        state.mobile_stop();
    }

    #[cfg(unix)]
    #[test]
    fn a_serve_that_is_not_lumens_is_never_replaced() {
        let dir = TestDir::with_prefix("lumen-mobile-ts", "taken");
        let mut state = hermetic(&dir);
        let taken = r#"{"Web":{"box.tailnet.test:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"}}}}}"#;
        state.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, taken)));
        state.mobile_tailscale_serve();
        settle(&mut state);
        assert!(!state.settings_ui().mobile().tailscale_serving());
        assert!(!state.settings_ui().mobile().running());
        assert!(state.status().to_string().contains("127.0.0.1:3000"));
        let calls = std::fs::read_to_string(dir.join("tailscale.calls")).unwrap_or_default();
        assert!(!calls.contains("serve --bg"), "{calls}");
    }

    #[cfg(unix)]
    #[test]
    fn a_second_mobile_window_leaves_serve_alone() {
        let dir = TestDir::with_prefix("lumen-mobile-ts", "second");
        let mut first = hermetic(&dir);
        first.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, "{}")));
        first.app.settings_ui.mobile.port = free_port();
        let port = first.app.settings_ui.mobile.port;
        first.mobile_tailscale_serve();
        settle(&mut first);
        assert!(first.settings_ui().mobile().tailscale_serving());

        // A second window restores, and then tries to serve the same port itself.
        let mut second = hermetic(&dir);
        second.mobile_set_tailscale_bin(Some(owned_tailscale(&dir, "{}")));
        second.app.settings_ui.mobile.port = port;
        second.mobile_restore();
        settle(&mut second);
        assert!(!second.settings_ui().mobile().running());
        second.mobile_tailscale_serve();
        settle(&mut second);
        assert!(!second.settings_ui().mobile().running());
        assert!(!second.settings_ui().mobile().tailscale_serving());
        second.mobile_stop();
        drop(second);

        let calls = std::fs::read_to_string(dir.join("tailscale.calls")).unwrap_or_default();
        assert!(!calls.contains("off"), "{calls}");
        assert!(pair_as(port, "owner@mail.test").contains("200"));
        first.mobile_stop();
        let calls = std::fs::read_to_string(dir.join("tailscale.calls")).unwrap_or_default();
        assert!(calls.contains("serve --https=443 off"), "{calls}");
    }

    #[test]
    fn a_mobile_sign_out_to_make_room_is_told_apart_from_a_revoke() {
        let device = |id: &str, created_unix| PairedDevice {
            id: id.to_owned(),
            name: format!("Phone {id}"),
            token_hash: String::new(),
            created_unix,
            last_seen_unix: created_unix,
        };
        let now = 100 * 86_400;
        let before = [device("a", now - 60), device("old", 1)];
        let paired = [device("b", now)];
        assert_eq!(signed_out(&before, &paired, now), ["Phone a"]);
        // A revoke removes without adding.
        assert!(signed_out(&before, &before[1..], now).is_empty());
    }

    #[test]
    fn a_serving_mobile_companion_reports_a_failed_renewal_once() {
        let dir = TestDir::with_prefix("lumen-mobile", "renewal");
        let mut state = hermetic(&dir);
        state.mobile_start(false);
        assert!(state.settings_ui().mobile().running());
        // A certificate pair fetched with `tailscale cert`, and the companion's failure mark.
        let certs = tailscale::cert_dir(&state.host.data_dir);
        std::fs::create_dir_all(&certs).expect("certs");
        for name in ["cert.pem", "key.pem", CERT_FAILED_FILE] {
            std::fs::write(certs.join(name), "7").expect("file");
        }
        state.app.settings_ui.mobile.tailscale_cert = true;
        state.app.settings_ui.mobile.watched = None;
        let now = Instant::now();
        assert!(state.mobile_watch(now));
        assert_eq!(
            state.status().to_string(),
            lumen_i18n::tr("state_fix.cert.renewal_failed")
        );
        state.status = StatusMessage::ready();
        assert!(!state.mobile_watch(now + WATCH_EVERY), "said once");
        state.mobile_stop();
    }
}
