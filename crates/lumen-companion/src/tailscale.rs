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
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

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
}

impl TailscaleStatus {
    /// A status for a machine without the CLI.
    #[must_use]
    pub fn missing() -> Self {
        Self {
            installed: false,
            error: Some("tailscale CLI not found".to_owned()),
            ..Self::default()
        }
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
    Ok(TailscaleStatus {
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
    if let Some(override_path) = std::env::var_os(BIN_ENV).map(PathBuf::from) {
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
        .find(|path| path.is_file())
}

fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
}

/// Run `tailscale status --json` with `bin` and parse it. Never blocks on stdin.
#[must_use]
pub fn probe_with(bin: &Path) -> TailscaleStatus {
    let output = Command::new(bin)
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .output();
    let output = match output {
        Ok(output) => output,
        Err(err) => {
            return TailscaleStatus {
                error: Some(format!("could not run {}: {err}", bin.display())),
                ..TailscaleStatus::default()
            };
        }
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    match parse_status_json(&stdout) {
        Ok(mut status) => {
            if !output.status.success() {
                status.error = Some(trim_error(&stderr, output.status.code()));
            }
            status
        }
        Err(err) => TailscaleStatus {
            installed: true,
            error: Some(if stderr.trim().is_empty() {
                err
            } else {
                trim_error(&stderr, output.status.code())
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

/// Run `bin` with `args`, returning trimmed stdout on success and a one-line error otherwise.
pub fn run(bin: &Path, args: &[String]) -> Result<String, String> {
    let output = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("could not run {}: {err}", bin.display()))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(trim_error(&stderr, output.status.code()))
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
    if !valid_dns_name(dns_name) {
        return Err(format!("invalid MagicDNS name: {dns_name}"));
    }
    let dir = cert_dir(data_dir);
    lumen_core::fsutil::ensure_private_dir(&dir)
        .map_err(|err| format!("could not create {}: {err}", dir.display()))?;
    let (cert, key) = cert_files(data_dir);
    let args = cert_args(dns_name, &cert, &key);
    run(bin, &args)?;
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
    fn stopped_or_logged_out_status_is_not_ready_and_cert_domain_is_the_fallback_name() {
        let text = serde_json::json!({
            "BackendState": "NeedsLogin",
            "CertDomains": ["box.tailnet.ts.net."],
            "Self": {"DNSName": ""}
        })
        .to_string();
        let status = parse_status_json(&text).expect("parses");
        assert!(!status.running);
        assert_eq!(status.magic_dns_name(), Some("box.tailnet.ts.net"));
        assert!(!status.https_ready(), "not running");
        assert!(status.pair_url(None, "/pair").is_some());
        let empty = parse_status_json("{}").expect("parses");
        assert!(!empty.running);
        assert!(empty.magic_dns_name().is_none());
        assert!(!empty.https_ready());
        assert!(empty.pair_url(None, "/pair").is_none());
        let missing = TailscaleStatus::missing();
        assert!(!missing.installed);
        assert!(missing.error.is_some());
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

    #[test]
    fn command_lines_follow_the_tailscale_cli() {
        assert_eq!(serve_args(7341), vec!["serve", "--bg", "7341"]);
        assert_eq!(serve_off_args(), vec!["serve", "--https=443", "off"]);
        assert_eq!(
            cert_args(
                "build.tailnet.ts.net",
                Path::new("/data/cert.pem"),
                Path::new("/data/key.pem")
            ),
            vec![
                "cert",
                "--cert-file",
                "/data/cert.pem",
                "--key-file",
                "/data/key.pem",
                "build.tailnet.ts.net"
            ]
        );
    }

    #[cfg(unix)]
    fn fake_tailscale(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("tailscale");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write fake tailscale");
        let mut perms = std::fs::metadata(&path).expect("metadata").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod");
        path
    }

    #[cfg(unix)]
    #[test]
    fn probe_with_runs_the_binary_and_reports_its_errors() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-tailscale", "bin");
        let good = fake_tailscale(
            &dir,
            &format!("printf '%s' '{}'", status_text().replace('\'', "'\\''")),
        );
        let status = probe_with(&good);
        assert!(status.installed && status.running, "{status:?}");
        assert_eq!(status.magic_dns_name(), Some("build.tailnet.ts.net"));
        assert!(status.error.is_none());

        let broken_dir = dir.join("broken");
        std::fs::create_dir_all(&broken_dir).expect("broken subdir");
        let broken = fake_tailscale(
            &broken_dir,
            "echo 'failed to connect to local tailscaled' >&2; exit 1",
        );
        let failed = probe_with(&broken);
        assert!(failed.installed);
        assert!(!failed.running);
        assert!(
            failed
                .error
                .as_deref()
                .is_some_and(|err| err.contains("local tailscaled")),
            "{failed:?}"
        );

        let missing = probe_with(&dir.join("does-not-exist"));
        assert!(!missing.installed);
        assert!(missing.error.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn fetch_cert_writes_both_files_and_clear_removes_them() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-tailscale-cert", "data");
        let ok_dir = dir.join("ok");
        std::fs::create_dir_all(&ok_dir).expect("subdir");
        let cert_bin = fake_tailscale(
            &ok_dir,
            "while [ $# -gt 0 ]; do case \"$1\" in --cert-file) echo CERT > \"$2\"; shift 2;; --key-file) echo KEY > \"$2\"; shift 2;; *) shift;; esac; done",
        );
        let data = dir.join("data");
        std::fs::create_dir_all(&data).expect("data");
        assert!(!has_cert(&data));
        fetch_cert(&cert_bin, &data, "build.tailnet.ts.net").expect("fetch cert");
        assert!(has_cert(&data));
        let (cert, key) = cert_files(&data);
        assert_eq!(std::fs::read_to_string(&cert).expect("cert"), "CERT\n");
        assert_eq!(std::fs::read_to_string(&key).expect("key"), "KEY\n");
        assert!(fetch_cert(&cert_bin, &data, "../bad").is_err());
        clear_cert(&data).expect("clear");
        assert!(!has_cert(&data));
    }
}
