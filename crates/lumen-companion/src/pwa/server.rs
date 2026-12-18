//! The listener: accept loop, per-connection threads, connection limits and shutdown.

use std::io::Read;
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

/// Connection threads still inside `serve_connection`; tests use it to assert teardown.
#[cfg(test)]
pub(crate) fn active_connection_threads() -> usize {
    ACTIVE_CONNECTION_THREADS.load(Ordering::SeqCst)
}
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use super::auth::token::pairing_code;
use super::http::{Method, Response, read_request};
use super::inner::Inner;
use super::routes::route;
use super::store::lock;
use super::types::CompanionConfig;

const MAX_CONNECTIONS: usize = 32;
/// Per-call socket timeout; the whole request additionally has a total deadline.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const ALLOWED_METHODS: &str = "GET, HEAD, POST, DELETE, OPTIONS";
const WAKE_TIMEOUT: Duration = Duration::from_millis(500);
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(10);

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
            self.stop();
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

    pub fn pair_url(&self) -> String {
        let host = if self.addr.ip().is_unspecified() {
            match lan_ipv4() {
                Some(ip) => format!("{ip}:{}", self.addr.port()),
                None => format!("<this-computer-ip>:{}", self.addr.port()),
            }
        } else {
            self.addr.to_string()
        };
        format!("http://{host}/pair")
    }

    /// Devices paired with this server, newest state (Settings lists them).
    pub fn paired_devices(&self) -> Vec<super::types::PairedDevice> {
        self.inner.devices.snapshot()
    }

    /// Revoke device `id`; `Ok(false)` when it is not paired.
    pub fn revoke_device(&self, id: &str) -> Result<bool, String> {
        self.inner.devices.remove(id)
    }

    /// True while the pairing code can still be used: unused and not past its lifetime.
    pub fn pairing_available(&self) -> bool {
        lock(&self.inner.pairing).is_some()
            && lock(&self.inner.pairing_issued).elapsed() < super::auth::pairing::PAIRING_TTL
    }

    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::Release);
        let handle = lock(&self.inner.join).take();
        if let Some(handle) = handle {
            // The accept thread blocks in `accept`; a loopback connect wakes it
            // so it observes `stop` (audit R16: no 10 ms polling).
            wake_listener(self.addr);
            let _ = handle.join();
        }
    }

    /// Pair a device without the HTTP flow; returns its token.
    #[cfg(test)]
    pub fn pair_device_for_tests(&self, name: &str) -> Result<String, String> {
        use super::store::AddError;
        let (token, device) = super::auth::token::issue_device(name);
        self.inner.devices.add(device).map_err(|err| match err {
            AddError::Full => "device limit reached".to_owned(),
            AddError::Persist(message) => message,
        })?;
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
    let listener =
        TcpListener::bind(&config.bind).map_err(|err| format!("bind {}: {err}", config.bind))?;
    let addr = listener
        .local_addr()
        .map_err(|err| format!("local_addr: {err}"))?;
    let pairing_code = pairing_code();
    let inner = Arc::new(Inner::new(config, pairing_code.clone()));

    let weak = Arc::downgrade(&inner);
    let handle = std::thread::Builder::new()
        .name("lumen-companion".to_string())
        .spawn(move || accept_loop(listener, weak))
        .map_err(|err| format!("spawn companion thread: {err}"))?;
    *lock(&inner.join) = Some(handle);

    Ok(CompanionServer {
        addr,
        pairing_code,
        inner,
    })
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
fn wake_listener(addr: SocketAddr) {
    let mut target = addr;
    if target.ip().is_unspecified() {
        target.set_ip(match target.ip() {
            IpAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
            IpAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
        });
    }
    let _ = TcpStream::connect_timeout(&target, WAKE_TIMEOUT);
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

fn serve_connection(slot: ConnectionSlot, mut stream: TcpStream) {
    #[cfg(test)]
    ACTIVE_CONNECTION_THREADS.fetch_add(1, Ordering::SeqCst);
    #[cfg(test)]
    let _thread_guard = ConnectionThreadGuard;
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let _ = handle_connection(&slot.0, &mut stream);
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
fn close_after_rejected_request(stream: &mut TcpStream) {
    let _ = stream.shutdown(Shutdown::Write);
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

fn handle_connection(inner: &Inner, stream: &mut TcpStream) -> std::io::Result<()> {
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
