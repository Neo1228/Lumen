//! What the answers of the `tailscale` CLI mean: which step is missing before the companion can be
//! served, what HTTPS port 443 already does, which devices share the tailnet and which identity
//! the local Serve proxy may vouch for.
//!
//! Everything here is pure text handling. [`crate::tailscale`] runs the CLI.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::tailscale::{TailscaleStatus, valid_dns_name};

/// Where a sign-in or approval link must point. Text from a remote machine can carry any URL.
const LOGIN_ORIGIN: &str = "https://login.tailscale.com/";
/// Longest link passed on.
const MAX_URL_LEN: usize = 512;
/// Most devices listed.
const MAX_PEERS: usize = 200;

/// The one thing that stands between this computer and a working Serve address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Diagnosis {
    /// No `tailscale` CLI on this computer.
    NotInstalled,
    /// The CLI is here but the Tailscale service does not answer.
    Unreachable,
    /// Nobody is signed in.
    SignedOut,
    /// A tailnet administrator has to approve this computer.
    NeedsApproval,
    /// Signed in, but Tailscale is switched off.
    Stopped,
    /// Still connecting.
    Starting,
    /// The sign-in of this computer expired.
    KeyExpired,
    /// The tailnet has `MagicDNS` off, so this computer has no name.
    NoMagicDns,
    /// The tailnet has HTTPS certificates off.
    HttpsDisabled,
    /// HTTPS port 443 already serves something else.
    PortTaken { target: String },
    /// Port 443 leads here and Funnel publishes it to the internet.
    Funneled,
    /// Everything is in place; Serve is not set up.
    Ready,
    /// Port 443 leads here, inside the tailnet only.
    Serving,
}

impl Diagnosis {
    /// True when neither `tailscale serve` nor `tailscale cert` can work yet.
    #[must_use]
    pub const fn blocks_tailnet(&self) -> bool {
        !matches!(
            self,
            Self::PortTaken { .. } | Self::Funneled | Self::Ready | Self::Serving
        )
    }

    /// What is wrong and what the user has to do, in English for the command line.
    #[must_use]
    pub fn advice(&self) -> String {
        match self {
            Self::NotInstalled => "Tailscale CLI not found. Install Tailscale from \
                 https://tailscale.com/download and sign in, or run without --tailscale."
                .to_owned(),
            Self::Unreachable => "The Tailscale service does not answer. Open the Tailscale app \
                 (on Linux: `sudo systemctl start tailscaled`), then try again."
                .to_owned(),
            Self::SignedOut => "Tailscale is signed out. Sign in from the Tailscale app, or run \
                 `tailscale up` and open the link it prints, then try again."
                .to_owned(),
            Self::NeedsApproval => "This computer waits for approval. A tailnet admin approves it \
                 at https://login.tailscale.com/admin/machines, then try again."
                .to_owned(),
            Self::Stopped => "Tailscale is switched off. Turn it on in the Tailscale app or run \
                 `tailscale up`, then try again."
                .to_owned(),
            Self::Starting => "Tailscale is still connecting. Try again in a moment.".to_owned(),
            Self::KeyExpired => "The Tailscale sign-in of this computer expired. Run \
                 `tailscale up --force-reauth` and sign in again."
                .to_owned(),
            Self::NoMagicDns => "MagicDNS is off. Turn it on at \
                 https://login.tailscale.com/admin/dns, then try again."
                .to_owned(),
            Self::HttpsDisabled => "HTTPS certificates are off. At \
                 https://login.tailscale.com/admin/dns select Enable HTTPS, then try again."
                .to_owned(),
            Self::PortTaken { target } => format!(
                "HTTPS port 443 already serves {target}, and Lumen does not replace it. See \
                 `tailscale serve status`; free the port with `tailscale serve --https=443 off`."
            ),
            Self::Funneled => "Funnel publishes port 443 of this computer to the internet. Serve \
                 again to keep it inside your tailnet."
                .to_owned(),
            Self::Ready => "Tailscale is ready.".to_owned(),
            Self::Serving => "Served on your tailnet.".to_owned(),
        }
    }
}

/// Name the missing step for serving the loopback port `port`.
#[must_use]
pub fn diagnose(status: &TailscaleStatus, port: u16) -> Diagnosis {
    if !status.installed {
        return Diagnosis::NotInstalled;
    }
    match status.backend_state.as_str() {
        "Running" => {}
        "NeedsLogin" => return Diagnosis::SignedOut,
        "NeedsMachineAuth" => return Diagnosis::NeedsApproval,
        "Stopped" => return Diagnosis::Stopped,
        "Starting" | "NoState" => return Diagnosis::Starting,
        _ => return Diagnosis::Unreachable,
    }
    if status.key_expired {
        return Diagnosis::KeyExpired;
    }
    if !status.magic_dns_enabled || status.magic_dns_name().is_none() {
        return Diagnosis::NoMagicDns;
    }
    if status.cert_domains.is_empty() {
        return Diagnosis::HttpsDisabled;
    }
    match status
        .serve_config
        .as_deref()
        .and_then(|config| port_443(config, port))
    {
        Some(Port443::Taken(target)) => Diagnosis::PortTaken { target },
        Some(Port443::Public) => Diagnosis::Funneled,
        Some(Port443::Ours) => Diagnosis::Serving,
        Some(Port443::Free) | None => Diagnosis::Ready,
    }
}

/// What HTTPS port 443 of this computer does, according to `tailscale serve status --json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Port443 {
    Free,
    /// Proxies only to the companion, inside the tailnet.
    Ours,
    /// Proxies only to the companion and Funnel publishes it.
    Public,
    /// Does something else, described.
    Taken(String),
}

/// Read `tailscale serve status --json`; `None` when the text is not that. Empty means no
/// configuration.
#[must_use]
pub fn port_443(text: &str, port: u16) -> Option<Port443> {
    if text.trim().is_empty() {
        return Some(Port443::Free);
    }
    let root: Value = serde_json::from_str(text).ok()?;
    let root = root.as_object()?;
    let ours = [
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
    ];
    // The stored configuration and every `tailscale serve` still running in a terminal.
    let foreground = root
        .get("Foreground")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|sessions| sessions.values().filter_map(Value::as_object));
    let mut served = false;
    let mut public = false;
    for config in std::iter::once(root).chain(foreground) {
        let sites: Vec<&Value> = config
            .get("Web")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(host, _)| host.ends_with(":443"))
            .map(|(_, site)| site)
            .collect();
        for site in &sites {
            let Some(handlers) = site.get("Handlers").and_then(Value::as_object) else {
                return Some(Port443::Taken("another configuration".to_owned()));
            };
            for handler in handlers.values() {
                let proxy = handler.get("Proxy").and_then(Value::as_str);
                if !proxy
                    .is_some_and(|proxy| ours.iter().any(|our| our == proxy.trim_end_matches('/')))
                {
                    return Some(Port443::Taken(proxy.map_or_else(
                        || "files or text".to_owned(),
                        |proxy| proxy.chars().take(120).collect(),
                    )));
                }
                served = true;
            }
        }
        if sites.is_empty()
            && let Some(tcp) = config.get("TCP").and_then(|tcp| tcp.get("443"))
        {
            let target = tcp.get("TCPForward").and_then(Value::as_str);
            return Some(Port443::Taken(target.map_or_else(
                || "another configuration".to_owned(),
                |target| format!("a TCP forward to {target}"),
            )));
        }
        public |= config
            .get("AllowFunnel")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .any(|(host, on)| host.ends_with(":443") && on.as_bool() == Some(true));
    }
    Some(match (served, public) {
        (false, _) => Port443::Free,
        (true, false) => Port443::Ours,
        (true, true) => Port443::Public,
    })
}

/// A device of the tailnet that `ssh` could reach.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TailnetPeer {
    /// Short host name.
    pub name: String,
    /// `MagicDNS` name without the trailing dot.
    pub dns_name: Option<String>,
    /// First IPv4 address in the tailnet.
    pub ip: Option<String>,
    /// Operating system as Tailscale names it (`linux`, `macOS`, `windows`, ...).
    pub os: String,
    pub online: bool,
    /// The device runs Tailscale SSH and the tailnet lets this computer use it.
    pub tailscale_ssh: bool,
}

impl TailnetPeer {
    /// What to hand `ssh`: the name when `MagicDNS` resolves it, else the address.
    #[must_use]
    pub fn address(&self, magic_dns: bool) -> Option<&str> {
        self.dns_name
            .as_deref()
            .filter(|_| magic_dns)
            .or(self.ip.as_deref())
    }
}

/// The `Peer` map of `tailscale status --json`: computers only, online first. Phones, public exit
/// nodes, expired devices and devices that only see this one because it was shared are left out.
#[must_use]
pub(crate) fn parse_peers(status: &Value) -> Vec<TailnetPeer> {
    let mut peers: Vec<TailnetPeer> = status
        .get("Peer")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(_, peer)| parse_peer(peer))
        .collect();
    peers.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));
    peers.truncate(MAX_PEERS);
    peers
}

fn parse_peer(peer: &Value) -> Option<TailnetPeer> {
    let flag = |key: &str| peer.get(key).and_then(Value::as_bool) == Some(true);
    let text = |key: &str| peer.get(key).and_then(Value::as_str).unwrap_or_default();
    let os = text("OS");
    let mullvad = peer
        .get("Tags")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|tag| tag.as_str() == Some("tag:mullvad-exit-node"));
    if flag("ShareeNode")
        || flag("Expired")
        || mullvad
        || !matches!(os, "linux" | "macOS" | "windows" | "freebsd" | "openbsd")
    {
        return None;
    }
    let dns_name = Some(text("DNSName").trim_end_matches('.').to_ascii_lowercase())
        .filter(|name| valid_dns_name(name));
    let ip = peer
        .get("TailscaleIPs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .find(|ip| ip.parse::<std::net::Ipv4Addr>().is_ok())
        .map(str::to_owned);
    if dns_name.is_none() && ip.is_none() {
        return None;
    }
    // `HostName` is free text from the other machine; the DNS label is not.
    let name = dns_name
        .as_deref()
        .and_then(|name| name.split('.').next())
        .or(ip.as_deref())
        .unwrap_or_default()
        .to_owned();
    Some(TailnetPeer {
        name,
        dns_name,
        ip,
        os: os.to_owned(),
        online: flag("Online"),
        tailscale_ssh: peer
            .get("sshHostKeys")
            .and_then(Value::as_array)
            .is_some_and(|keys| !keys.is_empty()),
    })
}

/// The first Tailscale sign-in or approval link in `text`.
#[must_use]
pub fn login_url(text: &str) -> Option<String> {
    let start = text.find(LOGIN_ORIGIN)?;
    let url: String = text[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || "-._~:/?=&%".contains(*ch))
        .collect();
    let url = url.trim_end_matches(['.', ':']);
    (url.len() > LOGIN_ORIGIN.len() && url.len() <= MAX_URL_LEN).then(|| url.to_owned())
}

/// Whether the value of a `Tailscale-User-Login` header names one of `allowed`. Serve encodes a
/// login with non-ASCII letters as RFC 2047 words.
#[must_use]
pub(crate) fn login_allowed(header: &str, allowed: &[String]) -> bool {
    decode_header(header).is_some_and(|login| {
        let login = login.to_lowercase();
        allowed.iter().any(|item| item.to_lowercase() == login)
    })
}

/// Plain text, or `=?utf-8?q?...?=` words; `None` when a word is malformed.
fn decode_header(value: &str) -> Option<String> {
    let value = value.trim();
    if !value.starts_with("=?") {
        return Some(value.to_owned());
    }
    let mut bytes = Vec::new();
    for word in value.split_whitespace() {
        let body = word.strip_prefix("=?")?.strip_suffix("?=")?;
        let (charset, rest) = body.split_once('?')?;
        let encoded = rest
            .strip_prefix("q?")
            .or_else(|| rest.strip_prefix("Q?"))?;
        if !charset.eq_ignore_ascii_case("utf-8") {
            return None;
        }
        let mut chars = encoded.bytes();
        while let Some(byte) = chars.next() {
            bytes.push(match byte {
                b'_' => b' ',
                b'=' => {
                    let hex = [chars.next()?, chars.next()?];
                    u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?
                }
                other => other,
            });
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests;
