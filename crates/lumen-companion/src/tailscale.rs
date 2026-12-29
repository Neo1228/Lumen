//! Tailscale detection and the `serve` / `cert` flows for the companion.
//!
//! The CLI is an external tool, never bundled: a machine without it runs the built-in local CA
//! path. When Tailscale is installed and running, the companion can be reached on the MagicDNS
//! name with a publicly trusted certificate, so a phone needs no CA profile:
//!
//! - `tailscale serve --bg <port>` terminates TLS with an automatically renewed certificate and
//!   proxies to the loopback companion (`--tls-proxy` cookies);
//! - `tailscale cert --cert-file ... --key-file ... <name>` writes a Let's Encrypt certificate
//!   that the companion serves directly from `<data dir>/companion-tailscale/`.
//!
//! Every function that runs the binary takes its path explicitly, so tests use a fake executable
//! and nothing depends on the machine's PATH.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use lumen_common::proc::{CaptureLimits, WaitOutcome, capture, spawn_group};
use serde::{Deserialize, Serialize};

use crate::tailnet::{Diagnosis, Port443, TailnetPeer, login_url, parse_peers, port_443};

/// Environment variable overriding where the `tailscale` CLI is looked up (tests and custom installs).
pub const BIN_ENV: &str = "LUMEN_TAILSCALE";
/// Directory under the data dir holding a certificate fetched with `tailscale cert`.
pub const CERT_DIR_NAME: &str = "companion-tailscale";
/// Leaf certificate written by `tailscale cert`.
pub const CERT_FILE_NAME: &str = "cert.pem";
/// Private key written by `tailscale cert`.
pub const KEY_FILE_NAME: &str = "key.pem";
/// Longest accepted MagicDNS name.
const MAX_NAME_LEN: usize = 253;
/// The error text of [`TailscaleStatus::missing`], for logs and the CLI.
const CLI_MISSING: &str = "tailscale CLI not found";
/// Deadlines for the CLI: a wedged daemon or a slow certificate authority must not hang the app.
const STATUS_TIMEOUT: Duration = Duration::from_secs(5);
const RUN_TIMEOUT: Duration = Duration::from_secs(15);
const CERT_TIMEOUT: Duration = Duration::from_secs(120);

/// What `tailscale status --json` says about this machine, reduced to what the companion uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TailscaleStatus {
    /// The CLI was found and answered.
    pub installed: bool,
    /// Raw `BackendState` (`Running`, `Stopped`, `NeedsLogin`, `Starting`, ...).
    pub backend_state: String,
    /// The tailnet connection is up (`BackendState == "Running"`).
    pub running: bool,
    /// This machine's MagicDNS name without the trailing dot (`host.tailnet.ts.net`).
    pub dns_name: Option<String>,
    /// Short host name (`Self.HostName`).
    pub host_name: Option<String>,
    /// Tailnet MagicDNS suffix (`CurrentTailnet.MagicDNSSuffix`).
    pub magic_dns_suffix: Option<String>,
    /// MagicDNS is enabled for the tailnet (`CurrentTailnet.MagicDNSEnabled`).
    pub magic_dns_enabled: bool,
    /// This node's Tailscale addresses (`Self.TailscaleIPs`).
    pub tailscale_ips: Vec<String>,
    /// FQDNs the control plane can issue certificates for (`CertDomains`).
    pub cert_domains: Vec<String>,
    /// Why detection failed, when it did (`stderr` of the CLI or a parse error).
    pub error: Option<String>,
    /// Login of the person this computer is signed in as; `None` for a tagged computer.
    pub self_login: Option<String>,
    /// The computer carries tags, so no person owns it.
    pub self_tagged: bool,
    /// The sign-in of this computer expired (`Self.Expired`).
    pub key_expired: bool,
    /// Sign-in link the service offers while signed out (`AuthURL`).
    pub auth_url: Option<String>,
    /// Other computers of the tailnet (`Peer`).
    pub peers: Vec<TailnetPeer>,
    /// `tailscale serve status --json`, when the probe asked for it.
    pub serve_config: Option<String>,
}

impl TailscaleStatus {
    /// A status for a machine without the CLI.
    #[must_use]
    pub fn missing() -> Self {
        Self {
            installed: false,
            error: Some(CLI_MISSING.to_owned()),
            ..Self::default()
        }
    }

    /// What the CLI itself reported, if it ran and failed. `None` when there is nothing to quote,
    /// including a machine without the CLI, which the caller words in the user's language.
    #[must_use]
    pub fn reported_error(&self) -> Option<&str> {
        self.error
            .as_deref()
            .filter(|error| !error.trim().is_empty() && *error != CLI_MISSING)
    }

    /// The MagicDNS name to reach this machine on: `Self.DNSName`, else the first cert domain.
    #[must_use]
    pub fn magic_dns_name(&self) -> Option<&str> {
        self.dns_name
            .as_deref()
            .or_else(|| self.cert_domains.first().map(String::as_str))
    }

    /// True when the running CLI can serve a certificate for the MagicDNS name.
    #[must_use]
    pub fn https_ready(&self) -> bool {
        self.installed && self.running && self.magic_dns_name().is_some()
    }

    /// `https://<magic-dns-name>[:<port>]/<path>` for this machine, when a name is known.
    #[must_use]
    pub fn pair_url(&self, port: Option<u16>, path: &str) -> Option<String> {
        let name = self.magic_dns_name()?;
        if !valid_dns_name(name) {
            return None;
        }
        let path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Some(match port {
            Some(port) => format!("https://{name}:{port}{path}"),
            None => format!("https://{name}{path}"),
        })
    }
}

/// A MagicDNS name: letters, digits, `.` and `-`; labels 1-63 chars; not a leading `-`.
#[must_use]
pub fn valid_dns_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        })
}

/// Parse `tailscale status --json` output.
pub fn parse_status_json(text: &str) -> Result<TailscaleStatus, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|err| format!("tailscale status json: {err}"))?;
    let backend_state = value
        .get("BackendState")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let self_node = value.get("Self");
    let dns_name = self_node
        .and_then(|node| node.get("DNSName"))
        .and_then(serde_json::Value::as_str)
        .map(|raw| raw.trim_end_matches('.').to_ascii_lowercase())
        .filter(|name| valid_dns_name(name));
    let host_name = self_node
        .and_then(|node| node.get("HostName"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let tailscale_ips = string_array(self_node.and_then(|node| node.get("TailscaleIPs")));
    let current_tailnet = value.get("CurrentTailnet");
    let magic_dns_suffix = current_tailnet
        .and_then(|tailnet| tailnet.get("MagicDNSSuffix"))
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            value
                .get("MagicDNSSuffix")
                .and_then(serde_json::Value::as_str)
        })
        .filter(|suffix| !suffix.is_empty())
        .map(|suffix| suffix.trim_matches('.').to_ascii_lowercase());
    let magic_dns_enabled = current_tailnet
        .and_then(|tailnet| tailnet.get("MagicDNSEnabled"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(magic_dns_suffix.is_some());
    let cert_domains: Vec<String> = string_array(value.get("CertDomains"))
        .into_iter()
        .map(|name| name.trim_end_matches('.').to_ascii_lowercase())
        .filter(|name| valid_dns_name(name))
        .collect();
    let self_tagged = !string_array(self_node.and_then(|node| node.get("Tags"))).is_empty();
    let self_login = self_node
        .and_then(|node| node.get("UserID"))
        .and_then(serde_json::Value::as_u64)
        .filter(|_| !self_tagged)
        .and_then(|id| value.get("User")?.get(id.to_string())?.get("LoginName"))
        .and_then(serde_json::Value::as_str)
        .filter(|login| !login.is_empty() && !login.chars().any(char::is_control))
        .map(str::to_owned);
    let key_expired = self_node
        .and_then(|node| node.get("Expired"))
        .and_then(serde_json::Value::as_bool)
        == Some(true);
    let auth_url = value
        .get("AuthURL")
        .and_then(serde_json::Value::as_str)
        .filter(|url| url.starts_with("https://"))
        .map(str::to_owned);
    Ok(TailscaleStatus {
        self_login,
        self_tagged,
        key_expired,
        auth_url,
        peers: parse_peers(&value),
        serve_config: None,
        installed: true,
        running: backend_state == "Running",
        backend_state,
        dns_name,
        host_name,
        magic_dns_suffix,
        magic_dns_enabled,
        tailscale_ips,
        cert_domains,
        error: None,
    })
}

fn string_array(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Locate the `tailscale` CLI: `$LUMEN_TAILSCALE`, then PATH, then the usual install paths.
#[must_use]
pub fn find_bin() -> Option<PathBuf> {
    if let Some(override_path) = lumen_common::proc::login_env::var_os(BIN_ENV).map(PathBuf::from) {
        return override_path.is_file().then_some(override_path);
    }
    if let Some(found) = which("tailscale") {
        return Some(found);
    }
    let candidates = [
        "/usr/local/bin/tailscale",
        "/opt/homebrew/bin/tailscale",
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        "/usr/bin/tailscale",
    ];
    candidates
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file() && lumen_common::host::allows(path))
}

fn which(program: &str) -> Option<PathBuf> {
    lumen_common::proc::find_on_path(program, &lumen_common::proc::login_env::var_os("PATH")?)
        .filter(|path| lumen_common::host::allows(path))
}

/// Run `tailscale status --json` with `bin` and parse it, then `serve status --json` when the
/// tailnet is up. Never blocks on stdin.
#[must_use]
pub fn probe_with(bin: &Path) -> TailscaleStatus {
    let mut status = probe_status(bin);
    if status.running {
        status.serve_config = serve_config(bin).ok();
    }
    status
}

fn serve_config(bin: &Path) -> Result<String, String> {
    let query = ["serve", "status", "--json"].map(str::to_owned);
    run_within(bin, &query, STATUS_TIMEOUT)
}

fn probe_status(bin: &Path) -> TailscaleStatus {
    let output = invoke(
        bin,
        &["status".to_owned(), "--json".to_owned()],
        STATUS_TIMEOUT,
    );
    let output = match output {
        Ok(output) => output,
        Err(err) => {
            return TailscaleStatus {
                error: Some(err),
                ..TailscaleStatus::default()
            };
        }
    };
    if output.timed_out {
        return TailscaleStatus {
            installed: true,
            error: Some("tailscale status did not answer".to_owned()),
            ..TailscaleStatus::default()
        };
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    match parse_status_json(&stdout) {
        Ok(mut status) => {
            if !output.success {
                status.error = Some(trim_error(&stderr, output.code));
            }
            status
        }
        Err(err) => TailscaleStatus {
            installed: true,
            error: Some(if stderr.trim().is_empty() {
                err
            } else {
                trim_error(&stderr, output.code)
            }),
            ..TailscaleStatus::default()
        },
    }
}

/// Detect and probe using [`find_bin`].
#[must_use]
pub fn probe() -> TailscaleStatus {
    match find_bin() {
        Some(bin) => probe_with(&bin),
        None => TailscaleStatus::missing(),
    }
}

fn trim_error(stderr: &str, code: Option<i32>) -> String {
    let text = stderr.trim();
    if text.is_empty() {
        match code {
            Some(code) => format!("tailscale exited with status {code}"),
            None => "tailscale failed".to_owned(),
        }
    } else {
        text.lines()
            .next()
            .unwrap_or(text)
            .chars()
            .take(240)
            .collect()
    }
}

/// Arguments for `tailscale serve --bg <port>`: publish the loopback companion at HTTPS 443.
#[must_use]
pub fn serve_args(port: u16) -> Vec<String> {
    vec!["serve".to_owned(), "--bg".to_owned(), port.to_string()]
}

/// Arguments that remove the HTTPS 443 serve configuration again.
#[must_use]
pub fn serve_off_args() -> Vec<String> {
    vec![
        "serve".to_owned(),
        "--https=443".to_owned(),
        "off".to_owned(),
    ]
}

/// Arguments for `tailscale cert`: write a publicly trusted certificate and key for `dns_name`.
#[must_use]
pub fn cert_args(dns_name: &str, cert_path: &Path, key_path: &Path) -> Vec<String> {
    vec![
        "cert".to_owned(),
        "--cert-file".to_owned(),
        cert_path.display().to_string(),
        "--key-file".to_owned(),
        key_path.display().to_string(),
        dns_name.to_owned(),
    ]
}

struct Finished {
    success: bool,
    timed_out: bool,
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Run `bin` with `args`, killing it after `limit`.
fn invoke(bin: &Path, args: &[String], limit: Duration) -> Result<Finished, String> {
    let mut command = lumen_common::proc::command(lumen_common::host::program(bin));
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_group(&mut command)
        .map_err(|err| format!("could not run {}: {err}", bin.display()))?;
    let captured = capture(
        &mut child,
        CaptureLimits {
            timeout: limit,
            max_bytes: 1024 * 1024,
            grace: Duration::from_secs(1),
            timeout_grace: Duration::from_millis(100),
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) => Ok(Finished {
            success: status.success(),
            timed_out: false,
            code: status.code(),
            stdout: captured.stdout,
            stderr: captured.stderr,
        }),
        WaitOutcome::TimedOut => Ok(Finished {
            success: false,
            timed_out: true,
            code: None,
            stdout: captured.stdout,
            stderr: captured.stderr,
        }),
        WaitOutcome::Failed(err) => Err(format!("could not run {}: {err}", bin.display())),
    }
}

/// Run `bin` with `args`, returning trimmed stdout on success and a one-line error otherwise.
pub fn run(bin: &Path, args: &[String]) -> Result<String, String> {
    let limit = if args.first().is_some_and(|arg| arg == "cert") {
        CERT_TIMEOUT
    } else {
        RUN_TIMEOUT
    };
    run_within(bin, args, limit)
}

fn run_within(bin: &Path, args: &[String], limit: Duration) -> Result<String, String> {
    let output = invoke(bin, args, limit)?;
    if output.timed_out {
        // `serve` and `cert` wait for the user to enable a feature and print where.
        let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
        said.push_str(&String::from_utf8_lossy(&output.stderr));
        return Err(match login_url(&said) {
            Some(url) => format!("Tailscale waits for your approval: open {url}, then try again"),
            None => format!(
                "tailscale did not answer within {} seconds",
                limit.as_secs()
            ),
        });
    }
    if output.success {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(trim_error(&stderr, output.code))
    }
}

/// Whether HTTPS 443, as `tailscale serve status --json` describes it, holds nothing but the
/// proxy to `port`. Output that cannot be read counts as ours.
fn serve_is_ours(status: &str, port: u16) -> bool {
    !matches!(port_443(status, port), Some(Port443::Taken(_)))
}

/// Turn off the HTTPS 443 serve that publishes `port`; a serve the user set up is left alone.
pub fn serve_off(bin: &Path, port: u16) -> Result<(), String> {
    if serve_config(bin).is_ok_and(|status| !serve_is_ours(&status, port)) {
        return Ok(());
    }
    run(bin, &serve_off_args()).map(drop)
}

/// Publish the loopback `port` on HTTPS 443 of the tailnet. A 443 that serves something else is
/// never replaced; one that Funnel published becomes private again.
pub fn start_serve(bin: &Path, port: u16) -> Result<(), String> {
    match port_443(&serve_config(bin)?, port) {
        Some(Port443::Taken(target)) => Err(Diagnosis::PortTaken { target }.advice()),
        Some(Port443::Free | Port443::Ours | Port443::Public) => {
            run(bin, &serve_args(port)).map(drop)
        }
        None => Err("could not read `tailscale serve status --json`; nothing changed".to_owned()),
    }
}

/// Directory holding the certificate fetched with `tailscale cert`.
#[must_use]
pub fn cert_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(CERT_DIR_NAME)
}

/// `(cert.pem, key.pem)` paths under `data_dir`.
#[must_use]
pub fn cert_files(data_dir: &Path) -> (PathBuf, PathBuf) {
    let dir = cert_dir(data_dir);
    (dir.join(CERT_FILE_NAME), dir.join(KEY_FILE_NAME))
}

/// True when both files of a `tailscale cert` pair exist and are non-empty.
#[must_use]
pub fn has_cert(data_dir: &Path) -> bool {
    let (cert, key) = cert_files(data_dir);
    non_empty(&cert) && non_empty(&key)
}

fn non_empty(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

/// Fetch a certificate for `dns_name` into `<data dir>/companion-tailscale/` with `tailscale cert`.
pub fn fetch_cert(bin: &Path, data_dir: &Path, dns_name: &str) -> Result<(), String> {
    fetch_cert_valid_for(bin, data_dir, dns_name, None)
}

/// [`fetch_cert`] asking for a certificate with at least `secs` left (`--min-validity`).
pub(crate) fn fetch_cert_valid_for(
    bin: &Path,
    data_dir: &Path,
    dns_name: &str,
    secs: Option<u64>,
) -> Result<(), String> {
    if !valid_dns_name(dns_name) {
        return Err(format!("invalid MagicDNS name: {dns_name}"));
    }
    let dir = cert_dir(data_dir);
    lumen_core::fsutil::ensure_private_dir(&dir)
        .map_err(|err| format!("could not create {}: {err}", dir.display()))?;
    let (cert, key) = cert_files(data_dir);
    let args = cert_args(dns_name, &cert, &key);
    let mut asked = args.clone();
    if let Some(secs) = secs {
        asked.insert(1, format!("--min-validity={}h", secs / 3600));
    }
    match run(bin, &asked) {
        // An older CLI has no such flag, and a certificate authority may not reach that far.
        Err(err) if secs.is_some() && err.contains("validity") => run(bin, &args)?,
        other => other?,
    };
    if !has_cert(data_dir) {
        return Err("tailscale cert did not write the certificate files".to_owned());
    }
    Ok(())
}

/// Remove a previously fetched certificate pair so the companion returns to its own CA.
pub fn clear_cert(data_dir: &Path) -> Result<(), String> {
    let (cert, key) = cert_files(data_dir);
    for path in [cert, key] {
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|err| format!("could not remove {}: {err}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status_text() -> String {
        serde_json::json!({
            "BackendState": "Running",
            "MagicDNSSuffix": "old.test",
            "CurrentTailnet": {
                "Name": "test.com",
                "MagicDNSSuffix": "tailnet.ts.net",
                "MagicDNSEnabled": true
            },
            "CertDomains": ["build.tailnet.ts.net"],
            "Self": {
                "HostName": "build",
                "DNSName": "build.tailnet.ts.net.",
                "TailscaleIPs": ["100.101.102.103", "fd7a:115c:a1e0::1"]
            }
        })
        .to_string()
    }

    #[test]
    fn status_json_yields_the_magic_dns_name_and_https_readiness() {
        let status = parse_status_json(&status_text()).expect("parses");
        assert!(status.installed);
        assert!(status.running);
        assert_eq!(status.backend_state, "Running");
        assert_eq!(status.magic_dns_name(), Some("build.tailnet.ts.net"));
        assert_eq!(status.host_name.as_deref(), Some("build"));
        assert_eq!(status.magic_dns_suffix.as_deref(), Some("tailnet.ts.net"));
        assert!(status.magic_dns_enabled);
        assert_eq!(status.cert_domains, vec!["build.tailnet.ts.net"]);
        assert_eq!(status.tailscale_ips.len(), 2);
        assert!(status.https_ready());
        assert_eq!(
            status.pair_url(None, "/pair").as_deref(),
            Some("https://build.tailnet.ts.net/pair")
        );
        assert_eq!(
            status.pair_url(Some(7341), "pair").as_deref(),
            Some("https://build.tailnet.ts.net:7341/pair")
        );
    }

    #[test]
    fn unsafe_names_are_rejected() {
        for bad in [
            "",
            "-leading",
            "trailing-",
            ".dot",
            "dot.",
            "a..b",
            "space name",
            "slash/name",
            "host:port",
            &"a".repeat(254),
        ] {
            assert!(!valid_dns_name(bad), "{bad:?}");
            if bad.is_empty() || bad.ends_with('.') {
                continue;
            }
            assert!(
                parse_status_json(
                    &serde_json::json!({"Self": {"DNSName": format!("{bad}.")}}).to_string()
                )
                .expect("parses")
                .magic_dns_name()
                .is_none()
            );
        }
        assert!(!valid_dns_name("UPPER"));
        assert_eq!(
            parse_status_json(&serde_json::json!({"Self": {"DNSName": "UPPER.Test."}}).to_string())
                .expect("parses")
                .magic_dns_name(),
            Some("upper.test")
        );
        for good in ["build.tailnet.ts.net", "a.b", "node-1.tail1.ts.net"] {
            assert!(valid_dns_name(good), "{good}");
        }
        assert!(parse_status_json("not json").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_hung_cli_is_killed_at_the_deadline() {
        let started = std::time::Instant::now();
        let args = ["-c".to_owned(), "sleep 600".to_owned()];
        let err = run_within(Path::new("/bin/sh"), &args, Duration::from_millis(100))
            .expect_err("timed out");
        assert!(err.contains("did not answer"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(300));
    }

    #[test]
    fn a_serve_the_user_set_up_is_not_ours_to_remove() {
        let web = |proxy: &str| {
            serde_json::json!({
                "TCP": {"443": {"HTTPS": true}},
                "Web": {"box.tailnet.test:443": {"Handlers": {"/": {"Proxy": proxy}}}}
            })
            .to_string()
        };
        assert!(serve_is_ours(&web("http://127.0.0.1:7341"), 7341));
        assert!(!serve_is_ours(&web("http://127.0.0.1:3000"), 7341));
        assert!(!serve_is_ours(
            r#"{"TCP":{"443":{"TCPForward":"127.0.0.1:22"}}}"#,
            7341
        ));
        assert!(serve_is_ours("{}", 7341));
        assert!(serve_is_ours("", 7341));
    }
}
