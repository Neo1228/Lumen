//! The one way out of a confined command that may reach named hosts only: a proxy on loopback
//! that opens tunnels (`CONNECT`) and forwards plain HTTP to the hosts on the list. It reads the
//! host a client names, not what travels inside the tunnel.

use std::io::{self, Read, Write};
#[cfg(any(test, not(target_os = "linux")))]
use std::net::Ipv4Addr;
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use super::settings::split_entry;
use crate::admin_policy::host_matches;
use crate::url_policy::is_loopback_host;
use crate::web_policy::{is_blocked_ip, split_authority};

/// Longest request head that is read.
const MAX_HEAD: usize = 16 * 1024;
/// Connections served at once.
const MAX_OPEN: usize = 64;
const HEAD_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// A running proxy. It accepts nothing more once dropped.
#[derive(Debug)]
pub struct Proxy {
    door: Door,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

/// Where the proxy is reached.
#[derive(Debug)]
enum Door {
    /// This loopback port, which the sandbox lets the command connect to. Any program of this
    /// computer can, while the command runs.
    #[cfg(not(target_os = "linux"))]
    Port(u16),
    /// A port inside the sandbox, which has a network of its own: nothing else can reach it.
    #[cfg(target_os = "linux")]
    Inside(super::handoff::Door),
}

impl Proxy {
    /// Serve connections to `hosts`, entries as [`parse_hosts`](super::parse_hosts) returns
    /// them, for one confined command.
    ///
    /// # Errors
    ///
    /// No port or thread can be had.
    pub fn start(hosts: Vec<String>) -> io::Result<Self> {
        #[cfg(target_os = "linux")]
        return Self::start_inside(hosts);
        #[cfg(not(target_os = "linux"))]
        Self::start_on_port(hosts)
    }

    /// Listen on a free loopback port.
    #[cfg(not(target_os = "linux"))]
    fn start_on_port(hosts: Vec<String>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let accept = std::thread::Builder::new()
            .name("sandbox-proxy".into())
            .spawn(move || serve(&listener, &Arc::from(hosts), &stopped))?;
        Ok(Self {
            door: Door::Port(port),
            stop,
            accept: Some(accept),
        })
    }

    /// Listen where the command will, once it hands over the socket it made there.
    #[cfg(target_os = "linux")]
    fn start_inside(hosts: Vec<String>) -> io::Result<Self> {
        let (door, other) = super::handoff::Door::new()?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let accept = std::thread::Builder::new()
            .name("sandbox-proxy".into())
            .spawn(move || {
                // Nothing comes when the command did not start.
                if let Some(listener) = other.wait_for_listener(&stopped) {
                    serve(&listener, &Arc::from(hosts), &stopped);
                }
            })?;
        Ok(Self {
            door: Door::Inside(door),
            stop,
            accept: Some(accept),
        })
    }

    /// The input the command must be started with, and the launcher that hands over the socket
    /// with its arguments, which the command and its own follow.
    #[cfg(target_os = "linux")]
    pub(super) fn inside(
        &self,
    ) -> Result<
        (
            std::process::Stdio,
            std::path::PathBuf,
            Vec<std::ffi::OsString>,
        ),
        String,
    > {
        let Door::Inside(door) = &self.door;
        door.launch()
    }

    /// The loopback port, where the proxy has one of this computer.
    #[cfg(not(target_os = "linux"))]
    #[must_use]
    pub fn port(&self) -> u16 {
        let Door::Port(port) = self.door;
        port
    }

    /// The variables that send a program's HTTP traffic here, as `NAME=value`.
    #[cfg(not(target_os = "linux"))]
    #[must_use]
    pub fn variables(&self) -> Vec<String> {
        variables(self.port())
            .map(|(name, value)| format!("{name}={value}"))
            .collect()
    }
}

/// The variables that send a program's HTTP traffic to a proxy on the loopback `port`.
pub(super) fn variables(port: u16) -> impl Iterator<Item = (&'static str, String)> {
    let url = format!("http://127.0.0.1:{port}");
    [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ]
    .into_iter()
    .map(move |name| (name, url.clone()))
    // An exception list would send a client past the only address it can reach.
    .chain(["NO_PROXY", "no_proxy"].map(|name| (name, String::new())))
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wakes the blocked accept.
        let woken = match &self.door {
            #[cfg(not(target_os = "linux"))]
            Door::Port(port) => TcpStream::connect((Ipv4Addr::LOCALHOST, *port)).is_ok(),
            #[cfg(target_os = "linux")]
            Door::Inside(door) => door.close(),
        };
        if let Some(thread) = self.accept.take()
            && woken
        {
            let _ = thread.join();
        }
    }
}

fn serve(listener: &TcpListener, hosts: &Arc<[String]>, stop: &AtomicBool) {
    let open = Arc::new(AtomicUsize::new(0));
    for client in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(client) = client else { continue };
        if open.fetch_add(1, Ordering::SeqCst) >= MAX_OPEN {
            open.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let (hosts, served) = (Arc::clone(hosts), Arc::clone(&open));
        let spawned = std::thread::Builder::new()
            .name("sandbox-proxy-client".into())
            .spawn(move || {
                // A broken connection is the client's to report.
                let _ = handle(client, &hosts);
                served.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Where a request head wants to go, and what to send there first.
struct Request {
    host: String,
    port: u16,
    /// `None` for a tunnel.
    forward: Option<String>,
}

fn handle(mut client: TcpStream, hosts: &[String]) -> io::Result<()> {
    client.set_read_timeout(Some(HEAD_TIMEOUT))?;
    let (head, early) = read_head(&mut client)?;
    let Some(request) = parse_request(&head) else {
        return answer(&mut client, "400 Bad Request", "unreadable request");
    };
    if !permitted(&request.host, request.port, hosts) {
        let why = format!(
            "{} with port {} is not on the sandbox's list of allowed hosts",
            request.host, request.port
        );
        return answer(&mut client, "403 Forbidden", &why);
    }
    let mut upstream = match dial(&request.host, request.port) {
        Ok(upstream) => upstream,
        Err(NoWay::Own) => {
            let why = format!(
                "{} resolves to an address of this computer; list the address itself and \
                 connect to it by that address to allow it",
                request.host
            );
            return answer(&mut client, "403 Forbidden", &why);
        }
        Err(NoWay::Failed) => {
            let why = format!("cannot connect to {}", request.host);
            return answer(&mut client, "502 Bad Gateway", &why);
        }
    };
    match &request.forward {
        Some(head) => upstream.write_all(head.as_bytes())?,
        None => client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?,
    }
    upstream.write_all(&early)?;
    client.set_read_timeout(None)?;
    relay(client, upstream)
}

fn read_head(client: &mut TcpStream) -> io::Result<(String, Vec<u8>)> {
    let mut read = Vec::new();
    let mut chunk = [0; 2048];
    loop {
        if let Some(end) = read.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
            let rest = read.split_off(end + 4);
            let head = String::from_utf8(read).map_err(|_utf8| io::ErrorKind::InvalidData)?;
            return Ok((head, rest));
        }
        let count = client.read(&mut chunk)?;
        if count == 0 || read.len() + count > MAX_HEAD {
            return Err(io::ErrorKind::InvalidData.into());
        }
        read.extend_from_slice(&chunk[..count]);
    }
}

fn parse_request(head: &str) -> Option<Request> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target, version) = (first.next()?, first.next()?, first.next()?);
    if method == "CONNECT" {
        let (host, port) = authority(target, None)?;
        return Some(Request {
            host,
            port,
            forward: None,
        });
    }
    let rest = target.strip_prefix("http://")?;
    let (named, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let (host, port) = authority(named, Some(80))?;
    let slash = if path.starts_with('/') { "" } else { "/" };
    // One request for each connection, so a second one cannot ride to another host unchecked,
    // and the `Host` the server sees is the one that was checked.
    let mut forward =
        format!("{method} {slash}{path} {version}\r\nHost: {named}\r\nConnection: close\r\n");
    for line in lines.filter(|line| !line.is_empty()) {
        let name = line.split(':').next()?.to_ascii_lowercase();
        if !matches!(name.as_str(), "host" | "connection" | "keep-alive")
            && !name.starts_with("proxy-")
        {
            forward.push_str(line);
            forward.push_str("\r\n");
        }
    }
    forward.push_str("\r\n");
    Some(Request {
        host,
        port,
        forward: Some(forward),
    })
}

/// The host and port of `host[:port]`, read by the rules every URL of Lumen is read by.
fn authority(text: &str, default_port: Option<u16>) -> Option<(String, u16)> {
    let (host, port) = split_authority(text, text).ok()?;
    Some((host, port.or(default_port)?))
}

/// The ports of an entry that names none: those of HTTP and HTTPS. Behind another port of a
/// listed host can be anything, a mail or login service as well.
const WEB_PORTS: [u16; 2] = [80, 443];

fn permitted(host: &str, port: u16, hosts: &[String]) -> bool {
    hosts.iter().any(|entry| {
        split_entry(entry).is_some_and(|(name, named)| {
            host_matches(name, host)
                && named.map_or(WEB_PORTS.contains(&port), |named| named == port)
        })
    })
}

/// Why no connection was made.
#[derive(Debug, PartialEq, Eq)]
enum NoWay {
    /// The listed name leads to this computer.
    Own,
    Failed,
}

fn dial(host: &str, port: u16) -> Result<TcpStream, NoWay> {
    dial_by(
        host,
        port,
        |host, port| Ok((host, port).to_socket_addrs()?.collect()),
        is_own_address,
        |address| TcpStream::connect_timeout(&address, CONNECT_TIMEOUT),
    )
}

fn dial_by<T>(
    host: &str,
    port: u16,
    resolve: impl Fn(&str, u16) -> io::Result<Vec<SocketAddr>>,
    is_own: impl Fn(SocketAddr) -> io::Result<bool>,
    connect: impl Fn(SocketAddr) -> io::Result<T>,
) -> Result<T, NoWay> {
    // A name must not lead to this machine or its network; an address or `localhost` on the
    // list is asked for by the user.
    let named = !is_loopback_host(host) && host.parse::<IpAddr>().is_err();
    let (mut own, mut tried) = (false, false);
    for address in resolve(host, port).map_err(|_unresolved| NoWay::Failed)? {
        if named {
            // An address that cannot be judged is not followed.
            match is_own(address) {
                Ok(false) if !is_blocked_ip(address.ip()) => {}
                Ok(true) => {
                    own = true;
                    continue;
                }
                Ok(false) | Err(_) => continue,
            }
        }
        tried = true;
        if let Ok(stream) = connect(address) {
            return Ok(stream);
        }
    }
    Err(if own && !tried {
        NoWay::Own
    } else {
        NoWay::Failed
    })
}

/// Whether `address` is one of this machine's, also a public one that no range gives away (an
/// IPv6 address of an interface usually is): the system binds only its own.
fn is_own_address(address: SocketAddr) -> io::Result<bool> {
    own_address_by(
        address,
        |address| UdpSocket::bind(address).map(drop),
        source_for,
    )
}

/// Only "address not available" says that an address is not this machine's; any other failure
/// (no descriptor left, say) is an error.
fn own_address_by(
    mut address: SocketAddr,
    bind: impl Fn(SocketAddr) -> io::Result<()>,
    source: impl Fn(SocketAddr) -> io::Result<IpAddr>,
) -> io::Result<bool> {
    let bound = |address| match bind(address) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::AddrNotAvailable => Ok(false),
        Err(err) => Err(err),
    };
    address.set_port(0);
    // Linux can be told to bind any address (`ip_nonlocal_bind`), one reserved for examples in
    // documents too. A bind says nothing then; the source the system picks for the address does.
    let nowhere = match address {
        SocketAddr::V4(_) => IpAddr::from([192, 0, 2, 1]),
        SocketAddr::V6(_) => IpAddr::from([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]),
    };
    if bound(SocketAddr::new(nowhere, 0))? {
        return Ok(source(address)? == address.ip());
    }
    bound(address)
}

/// The address the system would send from to reach `target`; nothing is sent.
fn source_for(mut target: SocketAddr) -> io::Result<IpAddr> {
    let any = match target {
        SocketAddr::V4(_) => IpAddr::from([0; 4]),
        SocketAddr::V6(_) => IpAddr::from([0; 16]),
    };
    let socket = UdpSocket::bind((any, 0))?;
    target.set_port(9);
    socket.connect(target)?;
    Ok(socket.local_addr()?.ip())
}

fn answer(client: &mut TcpStream, status: &str, why: &str) -> io::Result<()> {
    write!(
        client,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{why}\n",
        why.len() + 1
    )
}

/// Copy both ways until each side has finished sending.
fn relay(mut client: TcpStream, mut upstream: TcpStream) -> io::Result<()> {
    let mut to_upstream = (client.try_clone()?, upstream.try_clone()?);
    let sending = std::thread::Builder::new()
        .name("sandbox-proxy-send".into())
        .spawn(move || {
            let _ = io::copy(&mut to_upstream.0, &mut to_upstream.1);
            let _ = to_upstream.1.shutdown(Shutdown::Write);
        })?;
    let copied = io::copy(&mut upstream, &mut client);
    // The reply is over, so nothing more the client sends can matter.
    let _ = client.shutdown(Shutdown::Both);
    let _ = sending.join();
    copied.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_of_this_machine_is_known_by_more_than_its_range() {
        let own = |address| is_own_address(SocketAddr::from((address, 80))).ok();
        assert_eq!(own([127, 0, 0, 1]), Some(true));
        assert_eq!(
            source_for(SocketAddr::from(([127, 0, 0, 1], 0))).ok(),
            Some(IpAddr::from([127, 0, 0, 1]))
        );
        // Reserved for documentation: no machine has it.
        assert_eq!(own([192, 0, 2, 1]), Some(false));
    }

    #[test]
    fn an_address_that_cannot_be_judged_is_not_taken_for_a_foreign_one() {
        let address = SocketAddr::from(([8, 8, 8, 8], 80));
        let judged = |kind: io::ErrorKind| {
            own_address_by(
                address,
                |_| Err(kind.into()),
                |_| Ok(IpAddr::from([127, 0, 0, 1])),
            )
        };
        assert_eq!(judged(io::ErrorKind::AddrNotAvailable).ok(), Some(false));
        // No descriptor left, for one.
        assert!(judged(io::ErrorKind::Other).is_err());
        assert!(judged(io::ErrorKind::PermissionDenied).is_err());
    }

    #[test]
    fn a_listed_name_that_leads_to_this_computer_is_not_connected() {
        let public = SocketAddr::from(([8, 8, 8, 8], 443));
        let connected = std::cell::Cell::new(0);
        let dialled = |host: &str, own: io::Result<bool>| {
            let own = std::cell::RefCell::new(Some(own));
            dial_by(
                host,
                443,
                |_, _| Ok(vec![public]),
                |_| own.borrow_mut().take().unwrap_or(Ok(false)),
                |_| {
                    connected.set(connected.get() + 1);
                    Ok(())
                },
            )
        };
        assert_eq!(dialled("own.test", Ok(true)), Err(NoWay::Own));
        let unjudged = Err(io::ErrorKind::Other.into());
        assert_eq!(dialled("own.test", unjudged), Err(NoWay::Failed));
        assert_eq!(connected.get(), 0);
        assert_eq!(dialled("other.test", Ok(false)), Ok(()));
        // An address on the list is asked for by the user.
        assert_eq!(dialled("8.8.8.8", Ok(true)), Ok(()));
        assert_eq!(connected.get(), 2);
    }

    #[test]
    fn a_request_is_matched_by_the_host_it_names() {
        let request = |head: &str| parse_request(head).map(|r| (r.host, r.port));
        let at = |host: &str, port| Some((host.to_owned(), port));
        assert_eq!(
            request("CONNECT Crates.IO.:443 HTTP/1.1"),
            at("crates.io", 443)
        );
        assert_eq!(request("CONNECT [::1]:80 HTTP/1.1"), at("::1", 80));
        assert_eq!(request("GET http://a.test/x?y HTTP/1.1"), at("a.test", 80));
        assert_eq!(request("CONNECT crates.io HTTP/1.1"), None);
        assert_eq!(request("GET http://a.test@b.test/ HTTP/1.1"), None);
        assert_eq!(request("GET /x HTTP/1.1"), None);
        let forwarded = parse_request(
            "GET http://a.test:81 HTTP/1.1\r\nHost: b.test\r\nProxy-Authorization: x\r\nAccept: */*",
        )
        .and_then(|r| r.forward);
        assert_eq!(
            forwarded.as_deref(),
            Some("GET / HTTP/1.1\r\nHost: a.test:81\r\nConnection: close\r\nAccept: */*\r\n\r\n")
        );
        let hosts = ["a.test".to_owned(), "*.b.test".to_owned()];
        for (host, allowed) in [
            ("a.test", true),
            ("x.a.test", false),
            ("x.b.test", true),
            ("b.test", false),
            ("evilb.test", false),
        ] {
            for port in [80, 443] {
                assert_eq!(permitted(host, port, &hosts), allowed, "{host}");
            }
            for port in [22, 25, 8080] {
                assert!(!permitted(host, port, &hosts), "{host}:{port}");
            }
        }
        let hosts = ["a.test:8443".to_owned(), "[::1]:81".to_owned()];
        for (host, port, allowed) in [
            ("a.test", 8443, true),
            ("a.test", 443, false),
            ("::1", 81, true),
            ("::1", 80, false),
        ] {
            assert_eq!(permitted(host, port, &hosts), allowed, "{host}:{port}");
        }
    }

    #[test]
    fn this_machine_is_dialled_only_by_its_address_or_name() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("listen");
        let port = listener.local_addr().expect("address").port();
        assert!(dial("127.0.0.1", port).is_ok());
        // Any other name that resolves here is filtered by the address check.
        assert!(dial("localhost", port).is_ok());
    }
}
