//! The listener: accept loop, per-connection threads, connection limits and shutdown.

use std::io::{Read, Write};
use std::net::{
    IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket,
};
use std::sync::atomic::{Ordering, fence};

#[cfg(test)]
static ACTIVE_CONNECTION_THREADS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
struct ConnectionThreadGuard;

#[cfg(test)]
impl Drop for ConnectionThreadGuard {
    fn drop(&mut self) {
        ACTIVE_CONNECTION_THREADS.fetch_sub(1, Ordering::SeqCst);
    }
}

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use super::auth::token::pairing_code;
use super::http::{HttpIo, Method, Response, read_request};
use super::inner::Inner;
use super::routes::route;
use super::store::lock;
use super::tls::TlsMode;
use super::types::CompanionConfig;

const MAX_CONNECTIONS: usize = 32;
/// Per-call socket timeout; the whole request additionally has a total deadline.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const ALLOWED_METHODS: &str = "GET, HEAD, POST, DELETE, OPTIONS";
const WAKE_TIMEOUT: Duration = Duration::from_millis(500);
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(10);
#[cfg(unix)]
const RELEASE_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub struct CompanionServer {
    addr: SocketAddr,
    pairing_code: String,
    inner: Arc<Inner>,
}

impl Clone for CompanionServer {
    fn clone(&self) -> Self {
        // Like `Arc::clone`: a new handle only needs the increment itself to be atomic.
        self.inner.handles.fetch_add(1, Ordering::Relaxed);
        Self {
            addr: self.addr,
            pairing_code: self.pairing_code.clone(),
            inner: Arc::clone(&self.inner),
        }
    }
}

impl Drop for CompanionServer {
    fn drop(&mut self) {
        // Count handles, not `Arc`s: the accept thread and connection threads
        // also hold `Inner` references and must not keep the server alive.
        // Like `Arc::drop`: Release publishes this handle's uses; the last drop acquires them all.
        if self.inner.handles.fetch_sub(1, Ordering::Release) == 1 {
            fence(Ordering::Acquire);
            self.shut_down();
        }
    }
}

impl CompanionServer {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn pairing_code(&self) -> &str {
        self.pairing_code.as_str()
    }

    fn scheme(&self) -> &'static str {
        if self.inner.tls.mode == TlsMode::Https {
            "https"
        } else {
            "http"
        }
    }

    fn pair_host(&self) -> String {
        if self.addr.ip().is_unspecified() {
            match lan_ipv4() {
                Some(ip) => format!("{ip}:{}", self.addr.port()),
                None => format!("<this-computer-ip>:{}", self.addr.port()),
            }
        } else {
            self.addr.to_string()
        }
    }

    pub fn pair_url(&self) -> String {
        format!("{}://{}/pair", self.scheme(), self.pair_host())
    }

    /// Pairing URL encoded in the QR code; carries the pinned leaf fingerprint over HTTPS.
    pub fn pair_qr_url(&self) -> String {
        match self.inner.tls.fingerprint() {
            Some(fingerprint) if self.inner.tls.mode == TlsMode::Https => {
                format!("{}?fp={fingerprint}", self.pair_url())
            }
            _ => self.pair_url(),
        }
    }

    /// `url` for a QR code: while the start-up code is usable, the one-time secret rides in the
    /// fragment, which a browser never sends to a server or in a `Referer`. Never log the result.
    pub fn with_pairing_secret(&self, url: &str) -> String {
        if self.pairing_available() {
            format!("{url}#k={}", self.inner.pairing_secret)
        } else {
            url.to_owned()
        }
    }

    /// How this listener is reached: plain HTTP, built-in HTTPS or behind a TLS proxy.
    pub fn tls_mode(&self) -> TlsMode {
        self.inner.tls.mode
    }

    /// Lowercase SHA-256 hex of the leaf certificate in built-in HTTPS mode.
    pub fn tls_fingerprint(&self) -> Option<&str> {
        self.inner.tls.fingerprint()
    }

    /// URL of the local CA certificate (`/tls/ca.pem`) when built-in HTTPS runs.
    pub fn ca_url(&self) -> Option<String> {
        self.inner
            .tls
            .ca_pem
            .as_ref()
            .map(|_| format!("{}://{}/tls/ca.pem", self.scheme(), self.pair_host()))
    }

    /// Devices signed in to this server, newest state (Settings lists them).
    pub fn paired_devices(&self) -> Vec<super::types::PairedDevice> {
        self.inner.devices.live(lumen_core::timeutil::now_secs())
    }

    /// Revoke device `id`; `Ok(false)` when it is not paired.
    pub fn revoke_device(&self, id: &str) -> Result<bool, String> {
        self.inner.devices.remove(id)
    }

    /// True while the pairing code can still be used: unused and not past its lifetime.
    pub fn pairing_available(&self) -> bool {
        lock(&self.inner.pairing).is_some()
            && !super::auth::pairing::code_expired(
                *lock(&self.inner.pairing_issued),
                *lock(&self.inner.pairing_issued_wall),
            )
    }

    /// Stop serving and, on Unix, wait until the port is free. It blocks for up to a second:
    /// not for the interface thread.
    pub fn stop(&self) {
        self.shut_down();
        #[cfg(unix)]
        wait_for_release(self.addr);
    }

    /// Stop serving without waiting for the port, as a dropped server does.
    fn shut_down(&self) {
        self.inner.stop.store(true, Ordering::Release);
        lock(&self.inner.running).take();
        // Ends the certificate renewal thread.
        lock(&self.inner.renewal).take();
        let handle = lock(&self.inner.join).take();
        if let Some(handle) = handle {
            // The accept thread blocks in `accept`; a loopback connect wakes it
            // so it observes `stop` (no 10 ms polling).
            wake_listener(self.addr);
            let _ = handle.join();
        }
    }

    /// Pair a device without the HTTP flow; returns its token.
    #[cfg(test)]
    pub(crate) fn pair_device_for_tests(&self, name: &str) -> Result<String, String> {
        use super::store::AddError;
        let (token, device) = super::auth::token::issue_device(name);
        self.inner
            .devices
            .add(device)
            .map_err(|AddError::Persist(message)| message)?;
        Ok(token)
    }

    /// Connection threads currently holding a slot.
    #[cfg(test)]
    pub fn open_connections(&self) -> usize {
        self.inner.connections.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub fn recent_actions(&self) -> Vec<super::types::CompanionAction> {
        self.inner.actions.snapshot()
    }
}

/// Start the companion server on `config.bind` (`127.0.0.1:0` picks an
/// ephemeral port). The accept loop runs on a background thread until
/// [`CompanionServer::stop`] is called or the last handle is dropped.
pub fn start(config: CompanionConfig) -> Result<CompanionServer, String> {
    start_for_tailnet(config, Vec::new())
}

/// [`start_for_tailnet`], trying again for `wait` while the port is still taken. `Err(None)`: it
/// stayed taken. It blocks: not for the interface thread.
///
/// # Errors
/// Any other failure of the start, as text.
pub fn start_when_free(
    config: &CompanionConfig,
    logins: &[String],
    wait: Duration,
) -> Result<CompanionServer, Option<String>> {
    let deadline = Instant::now() + wait;
    loop {
        match start_for_tailnet(config.clone(), logins.to_vec()) {
            Ok(server) => return Ok(server),
            Err(err) if TcpListener::bind(&config.bind).is_ok() => return Err(Some(err)),
            Err(_taken) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_taken) => return Err(None),
        }
    }
}

/// [`start`] for a loopback listener behind `tailscale serve`: a request that came through the
/// proxy is answered only when its `Tailscale-User-Login` header is one of `logins`. An empty
/// list checks nothing. The header only ever narrows access; pairing is still required.
///
/// # Errors
///
/// As [`start`], or `logins` is given for a listener other machines can reach directly, where
/// anyone could write the header.
pub fn start_for_tailnet(
    config: CompanionConfig,
    logins: Vec<String>,
) -> Result<CompanionServer, String> {
    lumen_common::admin_policy::current().check_companion()?;
    if !logins.is_empty() && !crate::companion::is_loopback(&config.bind) {
        return Err(format!(
            "the Tailscale account check needs a loopback listener, not {}",
            config.bind
        ));
    }
    let listener =
        TcpListener::bind(&config.bind).map_err(|err| format!("bind {}: {err}", config.bind))?;
    let addr = listener
        .local_addr()
        .map_err(|err| format!("local_addr: {err}"))?;
    let pairing_code = pairing_code();
    let mut inner = Inner::new(config, pairing_code.clone())?;
    inner.tailnet_logins = logins;
    let inner = Arc::new(inner);

    let weak = Arc::downgrade(&inner);
    let handle = std::thread::Builder::new()
        .name("lumen-companion".to_string())
        .spawn(move || accept_loop(listener, weak))
        .map_err(|err| format!("spawn companion thread: {err}"))?;
    *lock(&inner.join) = Some(handle);

    let server = CompanionServer {
        addr,
        pairing_code,
        inner,
    };
    *lock(&server.inner.running) =
        super::store::invite::mark_running(&server.inner.config.data_dir, &server.pair_url());
    if let Some(files) = &server.inner.tls.files {
        *lock(&server.inner.renewal) =
            super::tailscale_cert::watch(files, crate::tailscale::find_bin);
    }
    Ok(server)
}

/// Best-effort LAN IPv4 for pair URLs when bound to `0.0.0.0`. A UDP connect
/// does not send packets; it only asks the OS which source address would route.
fn lan_ipv4() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        None
    } else {
        Some(ip)
    }
}

/// Connect once to `addr` (loopback when bound to a wildcard address) so a
/// thread blocked in `accept` returns.
fn wake_listener(addr: SocketAddr) -> bool {
    let mut target = addr;
    if target.ip().is_unspecified() {
        target.set_ip(match target.ip() {
            IpAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
            IpAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
        });
    }
    TcpStream::connect_timeout(&target, WAKE_TIMEOUT).is_ok()
}

/// Wait, at most [`RELEASE_TIMEOUT`], until nothing listens on the closed listener's address.
/// A program another thread is starting holds a copy of every socket until it runs, so a
/// restart right after a stop found its own port taken. Asked by connecting: a bind here would
/// be one more listening socket to copy.
#[cfg(unix)]
fn wait_for_release(addr: SocketAddr) {
    let deadline = Instant::now() + RELEASE_TIMEOUT;
    while wake_listener(addr) && Instant::now() < deadline {
        std::thread::sleep(ACCEPT_ERROR_BACKOFF);
    }
}

/// Holds one of the [`MAX_CONNECTIONS`] slots; released when the connection thread ends.
struct ConnectionSlot(Arc<Inner>);

impl ConnectionSlot {
    /// Claim a slot, or `None` when the server is full.
    fn acquire(inner: &Arc<Inner>) -> Option<Self> {
        // A bare counter against a limit: the read-modify-write is atomic, nothing else rides on it.
        if inner.connections.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
            inner.connections.fetch_sub(1, Ordering::Relaxed);
            return None;
        }
        Some(Self(Arc::clone(inner)))
    }
}

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        self.0.connections.fetch_sub(1, Ordering::Relaxed);
    }
}

fn accept_loop(listener: TcpListener, weak: Weak<Inner>) {
    loop {
        let Some(inner) = weak.upgrade() else {
            break;
        };
        if inner.stop.load(Ordering::Acquire) {
            break;
        }
        match listener.accept() {
            Ok((stream, _peer)) => {
                if inner.stop.load(Ordering::Acquire) {
                    break;
                }
                // Over the limit the connection is dropped (closed) right away.
                let Some(slot) = ConnectionSlot::acquire(&inner) else {
                    continue;
                };
                // If spawning fails the closure, and with it the slot, is dropped.
                let _ = std::thread::Builder::new()
                    .name("lumen-companion-conn".to_string())
                    .spawn(move || serve_connection(slot, stream));
            }
            Err(_) => {
                drop(inner);
                std::thread::sleep(ACCEPT_ERROR_BACKOFF);
            }
        }
    }
}

fn serve_connection(slot: ConnectionSlot, stream: TcpStream) {
    #[cfg(test)]
    ACTIVE_CONNECTION_THREADS.fetch_add(1, Ordering::SeqCst);
    #[cfg(test)]
    let _thread_guard = ConnectionThreadGuard;
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let acceptor = slot.0.tls.acceptor.clone();
    let mut conn = match acceptor {
        Some(config) => match tls_handshake(config, stream) {
            Ok(tls) => Conn::Tls(Box::new(tls)),
            Err(_) => return,
        },
        None => Conn::Plain(stream),
    };
    let _ = handle_connection(&slot.0, &mut conn);
    conn.finish();
}

/// Complete the TLS handshake on a blocking socket with the configured timeouts.
fn tls_handshake(
    config: Arc<rustls::ServerConfig>,
    mut stream: TcpStream,
) -> std::io::Result<rustls::StreamOwned<rustls::ServerConnection, TcpStream>> {
    let mut connection = rustls::ServerConnection::new(config).map_err(std::io::Error::other)?;
    while connection.is_handshaking() {
        connection.complete_io(&mut stream)?;
    }
    Ok(rustls::StreamOwned::new(connection, stream))
}

/// One accepted connection: plain TCP or a blocking rustls stream.
enum Conn {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ServerConnection, TcpStream>>),
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buf),
            Self::Tls(stream) => stream.read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buf),
            Self::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

impl HttpIo for Conn {
    fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.set_read_timeout(timeout),
            Self::Tls(stream) => stream.sock.set_read_timeout(timeout),
        }
    }
}

impl Conn {
    fn shutdown_write(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.shutdown(Shutdown::Write),
            Self::Tls(stream) => {
                stream.conn.send_close_notify();
                let flushed = stream.flush();
                let _ = stream.sock.shutdown(Shutdown::Write);
                flushed
            }
        }
    }

    /// Send the TLS close-notify when a response finished normally.
    fn finish(&mut self) {
        if let Self::Tls(stream) = self {
            stream.conn.send_close_notify();
            let _ = stream.flush();
            let _ = stream.sock.shutdown(Shutdown::Write);
        }
    }
}

/// Most unread request bytes swallowed after answering an unreadable request.
const DRAIN_MAX_BYTES: usize = 64 * 1024;
/// Longest a closing connection waits for the client to finish sending.
const DRAIN_TIMEOUT: Duration = Duration::from_millis(250);
/// Read buffer size while draining an unread request body.
const DRAIN_CHUNK_BYTES: usize = 4096;

/// Close a connection whose request was rejected before it was fully read. Closing a socket with
/// unread data makes the OS send a reset, which can discard the response the client has not read
/// yet. So: send FIN after the response, then read (a bounded amount) until the client stops.
fn close_after_rejected_request(stream: &mut Conn) {
    let _ = stream.shutdown_write();
    let deadline = Instant::now() + DRAIN_TIMEOUT;
    let mut sink = [0u8; DRAIN_CHUNK_BYTES];
    let mut drained = 0;
    while drained < DRAIN_MAX_BYTES {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || stream.set_read_timeout(Some(remaining)).is_err() {
            break;
        }
        match stream.read(&mut sink) {
            Ok(0) | Err(_) => break,
            Ok(read) => drained += read,
        }
    }
}

fn handle_connection(inner: &Inner, stream: &mut Conn) -> std::io::Result<()> {
    let mut head_only = false;
    let mut rejected = false;
    let response = match read_request(stream) {
        Ok(mut request) => match request.method {
            Method::Options => Response::no_content(ALLOWED_METHODS),
            method => {
                // HEAD answers like GET, headers only.
                if method == Method::Head {
                    head_only = true;
                    request.method = Method::Get;
                }
                route(inner, &request)
            }
        },
        Err(err) => {
            rejected = true;
            Response::from(err)
        }
    };
    response.write_to(stream, head_only)?;
    if rejected {
        close_after_rejected_request(stream);
    }
    Ok(())
}
