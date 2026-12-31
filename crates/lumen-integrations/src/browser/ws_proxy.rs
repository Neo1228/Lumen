//! The connection under a websocket: direct, or through the proxy in force (HTTP `CONNECT`,
//! also over TLS to an `https://` proxy, and SOCKS5). Loopback is never proxied.

use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;

use lumen_common::net_proxy::{self, Route};
use lumen_common::net_tls;
use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};
use ureq::{Proxy, ProxyProtocol};

use super::ws::{
    CONNECT_TIMEOUT, MAX_HANDSHAKE_BYTES, READ_TIMEOUT, WRITE_TIMEOUT, read_http_head,
};
use crate::codec::base64_encode;
use crate::error::{IntegrationsError, ResultExt};

/// A stream to the websocket's host, before the websocket's own TLS.
#[derive(Debug)]
pub(super) enum Socket {
    Tcp(TcpStream),
    /// Tunnelled inside TLS to an `https://` proxy.
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Socket {
    pub(super) fn tcp(&self) -> &TcpStream {
        match self {
            Self::Tcp(stream) => stream,
            Self::Tls(stream) => &stream.sock,
        }
    }
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(stream) => stream.read(buf),
            Self::Tls(stream) => stream.read(buf),
        }
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(stream) => stream.write(buf),
            Self::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

/// Reach `host:port`.
pub(super) fn open(host: &str, port: u16) -> Result<Socket, IntegrationsError> {
    match net_proxy::route(host, port) {
        Route::Direct => connect_tcp(host, port).map(Socket::Tcp),
        Route::Unusable => Err("the configured proxy URL cannot be used".into()),
        Route::Via(proxy) => tunnel(&proxy, host, port),
    }
}

/// Run the TLS handshake with `host` now, so that a refused certificate is reported as one.
pub(super) fn tls<S: Read + Write>(
    host: &str,
    mut stream: S,
) -> Result<StreamOwned<ClientConnection, S>, IntegrationsError> {
    let config = net_tls::client_config().ctx("failed to initialise TLS for websocket")?;
    let name = ServerName::try_from(host.to_owned())
        .ctx(format_args!("invalid websocket host name {host}"))?;
    let mut connection = ClientConnection::new(Arc::new(config), name)
        .ctx("failed to initialise TLS for websocket")?;
    connection
        .complete_io(&mut stream)
        .map_err(|err| match net_tls::certificate_error(&err) {
            Some(cause) => net_tls::Refused::new(host, cause).to_string(),
            None => format!("TLS handshake with {host} failed: {err}"),
        })?;
    Ok(StreamOwned::new(connection, stream))
}

fn connect_tcp(host: &str, port: u16) -> Result<TcpStream, IntegrationsError> {
    let addr = if host == "localhost" {
        SocketAddr::from(([127, 0, 0, 1], port))
    } else if let Ok(ip) = host.parse::<IpAddr>() {
        SocketAddr::new(ip, port)
    } else {
        (host, port)
            .to_socket_addrs()
            .ctx(format_args!("failed to resolve CDP websocket host {host}"))?
            .next()
            .ok_or_else(|| format!("CDP websocket host {host} resolved to no address"))?
    };
    let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
        .ctx(format_args!("failed to connect to CDP websocket at {addr}"))?;
    let _ = stream.set_nodelay(true);
    stream
        .set_read_timeout(Some(READ_TIMEOUT))
        .ctx("failed to set websocket read timeout")?;
    stream
        .set_write_timeout(Some(WRITE_TIMEOUT))
        .ctx("failed to set websocket write timeout")?;
    Ok(stream)
}

fn tunnel(proxy: &Proxy, host: &str, port: u16) -> Result<Socket, IntegrationsError> {
    let proxy_host = proxy.host().trim_matches(['[', ']']);
    let tcp = connect_tcp(proxy_host, proxy.port())?;
    match proxy.protocol() {
        ProxyProtocol::Http => connect_request(proxy, Socket::Tcp(tcp), host, port),
        ProxyProtocol::Https => {
            let secured = Socket::Tls(Box::new(tls(proxy_host, tcp)?));
            connect_request(proxy, secured, host, port)
        }
        ProxyProtocol::Socks5 | ProxyProtocol::Socks5h => {
            let mut socket = Socket::Tcp(tcp);
            socks5(proxy, &mut socket, host, port)?;
            Ok(socket)
        }
        other => {
            let kind = format!("{other:?}").to_ascii_lowercase();
            Err(format!("websockets cannot use a {kind} proxy").into())
        }
    }
}

fn connect_request(
    proxy: &Proxy,
    mut socket: Socket,
    host: &str,
    port: u16,
) -> Result<Socket, IntegrationsError> {
    let target = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let authorization = proxy.username().map_or_else(String::new, |user| {
        let pair = format!("{user}:{}", proxy.password().unwrap_or_default());
        format!(
            "Proxy-Authorization: Basic {}\r\n",
            base64_encode(pair.as_bytes())
        )
    });
    let request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n{authorization}\r\n");
    socket
        .write_all(request.as_bytes())
        .and_then(|()| socket.flush())
        .map_err(|err| format!("failed to ask the proxy for a tunnel: {err}"))?;
    let head = read_http_head(&mut socket, MAX_HANDSHAKE_BYTES)?;
    let status = head.lines().next().unwrap_or_default();
    let accepted = status
        .split_whitespace()
        .nth(1)
        .is_some_and(|code| code.starts_with('2'));
    if !accepted {
        return Err(format!("the proxy refused the tunnel: {status}").into());
    }
    Ok(socket)
}

/// RFC 1928 with the username and password method of RFC 1929. The proxy resolves names.
fn socks5(
    proxy: &Proxy,
    socket: &mut Socket,
    host: &str,
    port: u16,
) -> Result<(), IntegrationsError> {
    let failed = |err: &dyn std::fmt::Display| format!("SOCKS5 proxy handshake failed: {err}");
    let user = proxy.username();
    let methods: &[u8] = if user.is_some() {
        &[5, 2, 0, 2]
    } else {
        &[5, 1, 0]
    };
    socket.write_all(methods).map_err(|err| failed(&err))?;
    let mut chosen = [0u8; 2];
    socket.read_exact(&mut chosen).map_err(|err| failed(&err))?;
    match (chosen[1], user) {
        (0, _) => {}
        (2, Some(user)) => {
            let password = proxy.password().unwrap_or_default();
            let mut request = vec![1];
            for field in [user, password] {
                request.push(u8::try_from(field.len()).map_err(|err| failed(&err))?);
                request.extend_from_slice(field.as_bytes());
            }
            socket.write_all(&request).map_err(|err| failed(&err))?;
            let mut answer = [0u8; 2];
            socket.read_exact(&mut answer).map_err(|err| failed(&err))?;
            if answer[1] != 0 {
                return Err("the SOCKS5 proxy refused the username or password".into());
            }
        }
        _ => return Err("the SOCKS5 proxy accepts no offered sign-in method".into()),
    }
    let mut request = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            request.push(1);
            request.extend_from_slice(&ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            request.push(4);
            request.extend_from_slice(&ip.octets());
        }
        Err(_) => {
            request.push(3);
            request.push(u8::try_from(host.len()).map_err(|err| failed(&err))?);
            request.extend_from_slice(host.as_bytes());
        }
    }
    request.extend_from_slice(&port.to_be_bytes());
    socket.write_all(&request).map_err(|err| failed(&err))?;
    let mut reply = [0u8; 4];
    socket.read_exact(&mut reply).map_err(|err| failed(&err))?;
    if reply[1] != 0 {
        return Err(format!(
            "the SOCKS5 proxy refused the connection (code {})",
            reply[1]
        )
        .into());
    }
    let address = match reply[3] {
        1 => 4,
        4 => 16,
        _ => {
            let mut length = [0u8; 1];
            socket.read_exact(&mut length).map_err(|err| failed(&err))?;
            usize::from(length[0])
        }
    };
    // The bound address and port are of no use here; they must be read all the same.
    socket
        .read_exact(&mut vec![0u8; address + 2])
        .map_err(|err| failed(&err))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    use lumen_common::testutil::CEILING;
    use lumen_common::testutil::proxy::{open_connect, open_socks5};
    use lumen_common::testutil::tls_hello::{TLS13, read_client_hello};

    use super::super::ws::{accept_key, connect};
    use super::*;

    type Open = fn(&mut TcpStream) -> io::Result<String>;
    /// The port of a stub proxy, and the target and far-end result it will report.
    type Stub<T> = (u16, JoinHandle<Result<(String, T), String>>);

    /// A proxy that records the requested target, then lets `behind` play the far end.
    fn stub<T: Send + 'static>(
        open: Open,
        behind: fn(&mut TcpStream) -> Result<T, String>,
    ) -> Result<Stub<T>, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
        let port = listener.local_addr().map_err(|err| err.to_string())?.port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().map_err(|err| err.to_string())?;
            stream
                .set_read_timeout(Some(CEILING))
                .map_err(|err| err.to_string())?;
            let target = open(&mut stream).map_err(|err| err.to_string())?;
            behind(&mut stream).map(|seen| (target, seen))
        });
        Ok((port, server))
    }

    fn upgrade(stream: &mut TcpStream) -> Result<(), String> {
        let head = read_http_head(stream, MAX_HANDSHAKE_BYTES).map_err(String::from)?;
        let key = head
            .lines()
            .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
            .ok_or("no websocket key")?;
        let reply = format!(
            "HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            accept_key(key)
        );
        stream
            .write_all(reply.as_bytes())
            .map_err(|err| err.to_string())
    }

    fn hello(stream: &mut TcpStream) -> Result<bool, String> {
        read_client_hello(stream).map(|hello| hello.offers(TLS13))
    }

    fn join<T>(server: JoinHandle<Result<T, String>>) -> Result<T, String> {
        server
            .join()
            .unwrap_or_else(|_| Err("proxy thread died".into()))
    }

    #[test]
    fn websockets_go_through_the_configured_proxy_but_loopback_does_not() -> Result<(), String> {
        let proxies: [(&str, Open); 2] = [("http", open_connect), ("socks5", open_socks5)];
        for (scheme, open) in proxies {
            let (port, server) = stub(open, upgrade)?;
            net_proxy::configure(&format!("{scheme}://127.0.0.1:{port}"), "")
                .map_err(|err| err.to_string())?;
            connect("ws://upstream.invalid:8080/socket", 80).map_err(String::from)?;
            assert_eq!(join(server)?.0, "upstream.invalid:8080", "{scheme}");

            let (port, server) = stub(open, hello)?;
            net_proxy::configure(&format!("{scheme}://127.0.0.1:{port}"), "")
                .map_err(|err| err.to_string())?;
            let refused = connect("wss://upstream.invalid/socket", 80);
            assert!(refused.is_err());
            assert_eq!(join(server)?, ("upstream.invalid:443".to_owned(), true));
        }
        // The proxy port is closed now: only a direct connection can reach this listener.
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
        let port = listener.local_addr().map_err(|err| err.to_string())?.port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().map_err(|err| err.to_string())?;
            upgrade(&mut stream)
        });
        let direct = connect(&format!("ws://127.0.0.1:{port}/"), 80);
        net_proxy::configure("", "").map_err(|err| err.to_string())?;
        direct.map_err(String::from)?;
        join(server)
    }
}
