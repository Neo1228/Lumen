//! Where the requests of a sign-in may go. The metadata of an MCP server names further addresses,
//! so a hostile server could point Lumen at this computer or the network around it (RFC 9728
//! section 7.7). Every address is resolved, checked and then connected to as resolved.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

use serde_json::Value;
use ureq::http::Uri;

use crate::connector::net::{Http, Reply, is_proxied};
use crate::connector::validate_endpoint;

/// Request timeout for discovery and token calls.
const TIMEOUT: Duration = Duration::from_secs(20);
/// Redirects followed for one metadata document.
const MAX_REDIRECTS: usize = 5;
/// Starts the refusal of an address that is closer to this computer than the server's own.
pub(super) const TOO_NEAR: &str = "the server may not send Lumen to a private or local address: ";

/// How close an address is to this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Nearness {
    Public,
    /// The network around this computer.
    Private,
    /// This computer, and the link-local services only it can reach.
    Machine,
}

fn nearness(ip: IpAddr) -> Nearness {
    let ip = match ip {
        IpAddr::V6(v6) => match (v6.to_ipv4_mapped(), v6.segments()) {
            (Some(v4), _) => IpAddr::V4(v4),
            // NAT64 (RFC 6052): how a network without IPv4 writes an IPv4 address.
            (None, [0x64, 0xff9b, 0, 0, 0, 0, high, low]) => {
                let [a, b] = high.to_be_bytes();
                let [c, d] = low.to_be_bytes();
                IpAddr::V4(Ipv4Addr::new(a, b, c, d))
            }
            _ => ip,
        },
        IpAddr::V4(_) => ip,
    };
    let link_local = match ip {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unicast_link_local(),
    };
    if ip.is_loopback() || ip.is_unspecified() || link_local {
        Nearness::Machine
    } else if lumen_common::web_policy::is_blocked_ip(ip) {
        Nearness::Private
    } else {
        Nearness::Public
    }
}

/// The parts of a URL that say whose it is, as the HTTP client reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    scheme: String,
    host: String,
    port: u16,
    /// Without its trailing slashes.
    pub(super) path: String,
    pub(super) query: Option<String>,
}

impl Place {
    /// `None` for anything but an absolute http(s) URL, and for one with a fragment.
    pub(super) fn of(url: &str) -> Option<Self> {
        if url.contains('#') {
            return None;
        }
        let uri: Uri = url.parse().ok()?;
        let scheme = uri.scheme_str()?.to_ascii_lowercase();
        let default = match scheme.as_str() {
            "https" => 443,
            "http" => 80,
            _ => return None,
        };
        Some(Self {
            port: uri.port_u16().unwrap_or(default),
            host: uri.host()?.to_ascii_lowercase(),
            path: uri.path().trim_end_matches('/').to_owned(),
            query: uri.query().map(str::to_owned),
            scheme,
        })
    }

    /// The place of a server URL as a person typed it: a fragment is never sent, so it does not
    /// matter.
    pub(super) fn of_server(url: &str) -> Option<Self> {
        Self::of(url.trim().split('#').next()?)
    }

    /// The host, with its port when that is not the usual one.
    pub(super) fn shown_host(&self) -> String {
        match (self.scheme.as_str(), self.port) {
            ("https", 443) | ("http", 80) => self.host.clone(),
            (_, port) => format!("{}:{port}", self.host),
        }
    }

    pub(super) fn origin(&self) -> String {
        format!("{}://{}:{}", self.scheme, self.host, self.port)
    }

    pub(super) fn same_origin(&self, other: &Self) -> bool {
        (&self.scheme, &self.host, self.port) == (&other.scheme, &other.host, other.port)
    }
}

/// Whether two URLs have one origin; `false` when either is no URL.
pub(super) fn same_origin(one: &str, other: &str) -> bool {
    Place::of(one)
        .zip(Place::of(other))
        .is_some_and(|(one, other)| one.same_origin(&other))
}

/// Who turns a host name into addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Names {
    System,
    #[cfg(test)]
    Fixed(Vec<(String, IpAddr)>),
}

impl Names {
    fn lookup(&self, host: &str, port: u16) -> Vec<SocketAddr> {
        let literal = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = literal.parse::<IpAddr>() {
            return vec![SocketAddr::new(ip, port)];
        }
        match self {
            Self::System => (host, port)
                .to_socket_addrs()
                .map(Iterator::collect)
                .unwrap_or_default(),
            #[cfg(test)]
            Self::Fixed(names) => names
                .iter()
                .filter(|(name, _)| name == host)
                .map(|(_, ip)| SocketAddr::new(*ip, port))
                .collect(),
        }
    }
}

/// The addresses one MCP server may send Lumen to: none closer to this computer than its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Reach {
    server: Place,
    /// The server's addresses, looked up once: a name that answers differently a moment later
    /// cannot pass for a local server.
    addrs: Vec<SocketAddr>,
    pub(super) limit: Nearness,
    pub(super) names: Names,
}

fn cannot_find(host: &str) -> String {
    format!("cannot find the address of {host}")
}

impl Reach {
    /// The reach of the MCP server at `server_url`, which the person typed: it is allowed itself.
    pub(super) fn of(server_url: &str) -> Result<Self, String> {
        let server_url = server_url.trim();
        validate_endpoint(server_url)?;
        let server = Place::of_server(server_url).ok_or_else(|| cannot_find(server_url))?;
        let names = Names::System;
        let addrs = names.lookup(&server.host, server.port);
        if addrs.is_empty() && !server_url.parse().is_ok_and(|uri| is_proxied(&uri)) {
            return Err(cannot_find(&server.host));
        }
        // The least of them: a hostile name may add a local address to its public one.
        let limit = addrs
            .iter()
            .map(|addr| nearness(addr.ip()))
            .min()
            .unwrap_or(Nearness::Public);
        Ok(Self {
            server,
            addrs,
            limit,
            names,
        })
    }

    /// The addresses to connect to for `url`, when the server may name it.
    pub(super) fn check(&self, url: &str) -> Result<(Uri, Vec<SocketAddr>), String> {
        validate_endpoint(url)?;
        let place = Place::of(url).ok_or("an endpoint must be a URL without a fragment")?;
        let uri: Uri = url.parse().map_err(|_| cannot_find(&place.host))?;
        if place.same_origin(&self.server) {
            return Ok((uri, self.addrs.clone()));
        }
        let addrs = self.names.lookup(&place.host, place.port);
        if addrs.iter().any(|addr| nearness(addr.ip()) > self.limit) {
            return Err(format!("{TOO_NEAR}{}", place.host));
        }
        // Behind a proxy this computer may be unable to resolve names; the proxy does it.
        if addrs.is_empty() && !is_proxied(&uri) {
            return Err(cannot_find(&place.host));
        }
        Ok((uri, addrs))
    }

    fn http(&self, url: &str) -> Result<Http, String> {
        let (uri, addrs) = self.check(url)?;
        Ok(Http::pinned(TIMEOUT, &uri, addrs))
    }

    /// GET a metadata document. Every redirect is checked like the first address.
    pub(super) fn get(&self, url: &str) -> Result<Reply, String> {
        let accept = [("Accept", "application/json".to_owned())];
        let mut url = url.to_owned();
        for _ in 0..=MAX_REDIRECTS {
            let reply = self
                .http(&url)?
                .get(&url, &accept, &[])
                .map_err(|err| err.message)?;
            if !is_redirect(reply.status) {
                return Ok(reply);
            }
            let location = reply.location.as_deref().unwrap_or_default();
            url = redirected(&url, location).ok_or_else(|| format!("HTTP {}", reply.status))?;
        }
        Err("too many redirects".to_owned())
    }

    /// POST JSON. A redirect comes back as it is.
    pub(super) fn post_json(&self, url: &str, accept: &str, body: &Value) -> Result<Reply, String> {
        self.http(url)?
            .post_json(url, &[("Accept", accept.to_owned())], body, &[])
            .map_err(|err| err.message)
    }

    /// POST a form. A redirect comes back as it is.
    pub(super) fn post_form(&self, url: &str, pairs: &[(&str, &str)]) -> Result<Reply, String> {
        let accept = [("Accept", "application/json".to_owned())];
        self.http(url)?
            .post_form(url, &accept, pairs, &[])
            .map_err(|err| err.message)
    }
}

pub(super) const fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// The address a `Location` header points to, seen from `current`.
fn redirected(current: &str, location: &str) -> Option<String> {
    let location = location.trim().split('#').next().unwrap_or_default();
    if location.is_empty() {
        return None;
    }
    let (scheme, rest) = current.split_once("://")?;
    let authority = rest.split(['/', '?']).next()?;
    if location.starts_with("//") {
        return Some(format!("{scheme}:{location}"));
    }
    if location.starts_with('/') {
        return Some(format!("{scheme}://{authority}{location}"));
    }
    if location.contains("://") {
        return Some(location.to_owned());
    }
    let path = rest[authority.len()..].split('?').next()?;
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    Some(format!("{scheme}://{authority}{folder}/{location}"))
}

#[cfg(test)]
#[path = "reach_tests.rs"]
mod tests;
