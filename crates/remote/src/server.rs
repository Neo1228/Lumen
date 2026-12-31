//! SSH server: handler state machine and the blocking entry point.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use russh::keys::PrivateKey;
use russh::server::{Auth, ChannelOpenHandle, Handler, Msg, Session};
use russh::{Channel, ChannelId, Pty};
use tokio::net::TcpListener;
use tokio::sync::mpsc as tokio_mpsc;

use crate::auth::AuthData;
use crate::files::{ensure_host_key, load_authorized_keys};
use crate::{OUTPUT_QUEUE_CHUNKS, PtySize, RemoteChannel, RemoteConfig, RemoteError};

/// Longest SSH user name accepted (OpenSSH caps login names well below this).
const MAX_USERNAME_BYTES: usize = 128;

/// Reject empty/control names: they are echoed into logs and the app UI.
fn valid_username(user: &str) -> bool {
    !user.is_empty() && user.len() <= MAX_USERNAME_BYTES && !user.chars().any(char::is_control)
}

/// Input typed before the shell request arrives is kept up to this many bytes.
const MAX_PENDING_INPUT: usize = 4096;

/// Append as much of `data` as fits under `limit` (earlier bytes win).
pub(crate) fn push_bounded(buf: &mut Vec<u8>, data: &[u8], limit: usize) {
    let room = limit.saturating_sub(buf.len());
    buf.extend_from_slice(&data[..data.len().min(room)]);
}

/// Input chunks queued for the application before a flooding client is disconnected.
const INPUT_QUEUE_CHUNKS: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InputFate {
    Delivered,
    /// The application hung up; the bytes are dropped.
    Closed,
    /// The queue is full: the application is not keeping up.
    Overflow,
}

/// Queue `data` for the application without ever blocking the async handler.
pub(crate) fn forward_input(tx: &std_mpsc::SyncSender<Vec<u8>>, data: &[u8]) -> InputFate {
    match tx.try_send(data.to_vec()) {
        Ok(()) => InputFate::Delivered,
        Err(std_mpsc::TrySendError::Disconnected(_)) => InputFate::Closed,
        Err(std_mpsc::TrySendError::Full(_)) => InputFate::Overflow,
    }
}

pub(crate) type SessionFactory = Arc<dyn Fn(RemoteChannel) + Send + Sync + 'static>;

/// Simultaneous connections the server accepts, and from one address. A flood beyond this is closed at
/// accept, before any handshake work or memory is spent on it.
pub(crate) const MAX_CONNECTIONS: usize = 32;
pub(crate) const MAX_CONNECTIONS_PER_IP: usize = 6;
/// A client must finish the handshake and authenticate within this long, or it is dropped. (A connected
/// but silent socket would otherwise live until the 24 h inactivity limit.)
pub(crate) const PRE_AUTH_TIMEOUT: Duration = Duration::from_secs(30);
/// Delay before rejecting a failed SSH authentication attempt.
const AUTH_REJECTION_DELAY: Duration = Duration::from_secs(1);
/// Idle connection lifetime before SSH inactivity disconnects.
const INACTIVITY_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);
/// SSH keepalive probe interval.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(30);
/// Failed authentication attempts allowed per connection.
const MAX_AUTH_ATTEMPTS: usize = 6;
/// Missed keepalive replies before disconnecting.
const KEEPALIVE_MAX: usize = 4;
/// Back-off after an accept failure (such as out of file descriptors).
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(100);
/// Channels one connection may hold open. A client uses one; each extra one costs server memory.
pub(crate) const MAX_CHANNELS: usize = 4;

/// The SSH protocol settings of the server.
pub(crate) fn server_config(host_key: PrivateKey) -> russh::server::Config {
    // `Config` is non-exhaustive: set fields on the default.
    let mut config = russh::server::Config::default();
    config.keys = vec![host_key];
    config.auth_rejection_time = AUTH_REJECTION_DELAY;
    config.auth_rejection_time_initial = Some(Duration::ZERO);
    config.max_auth_attempts = MAX_AUTH_ATTEMPTS;
    config.inactivity_timeout = Some(INACTIVITY_TIMEOUT);
    config.keepalive_interval = Some(KEEPALIVE_INTERVAL);
    config.keepalive_max = KEEPALIVE_MAX;
    config.max_channels = MAX_CHANNELS;
    config.nodelay = true;
    config
}

/// Connection limits of [`accept_loop`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub(crate) total: usize,
    pub(crate) per_ip: usize,
    pub(crate) pre_auth: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            total: MAX_CONNECTIONS,
            per_ip: MAX_CONNECTIONS_PER_IP,
            pre_auth: PRE_AUTH_TIMEOUT,
        }
    }
}

#[cfg(test)]
static ACTIVE_CONNECTION_TASKS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
struct ConnectionTaskGuard;

#[cfg(test)]
impl Drop for ConnectionTaskGuard {
    fn drop(&mut self) {
        ACTIVE_CONNECTION_TASKS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Counts live connections, in total and per peer address.
#[derive(Clone, Debug, Default)]
pub(crate) struct ConnectionLimits {
    live: Arc<Mutex<HashMap<IpAddr, usize>>>,
}

/// Held for the life of a connection; releases its slot on drop.
#[derive(Debug)]
pub(crate) struct ConnectionSlot {
    live: Arc<Mutex<HashMap<IpAddr, usize>>>,
    ip: IpAddr,
}

impl ConnectionLimits {
    pub(crate) fn admit(&self, ip: IpAddr, total: usize, per_ip: usize) -> Option<ConnectionSlot> {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if live.values().sum::<usize>() >= total || live.get(&ip).copied().unwrap_or(0) >= per_ip {
            return None;
        }
        *live.entry(ip).or_insert(0) += 1;
        Some(ConnectionSlot {
            live: Arc::clone(&self.live),
            ip,
        })
    }
}

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = live.get_mut(&self.ip) {
            *count -= 1;
            if *count == 0 {
                live.remove(&self.ip);
            }
        }
    }
}

struct SshSession {
    auth: AuthData,
    authenticated: Arc<AtomicBool>,
    on_session: SessionFactory,
    input: Option<std_mpsc::SyncSender<Vec<u8>>>,
    resize: Option<std_mpsc::SyncSender<PtySize>>,
    channel: Option<ChannelId>,
    pending: Vec<u8>,
    pty_size: Option<PtySize>,
    username: String,
    started: bool,
    stdio: bool,
}

impl SshSession {
    fn start_repl(&mut self, channel: ChannelId, session: &mut Session) {
        if self.started {
            return;
        }
        self.started = true;
        self.channel = Some(channel);
        let (input_tx, input_rx) = std_mpsc::sync_channel::<Vec<u8>>(INPUT_QUEUE_CHUNKS);
        let (resize_tx, resize_rx) = std_mpsc::sync_channel::<PtySize>(8);
        let (output_tx, mut output_rx) = tokio_mpsc::channel::<Vec<u8>>(OUTPUT_QUEUE_CHUNKS);
        self.input = Some(input_tx.clone());
        self.resize = Some(resize_tx);
        let pending = std::mem::take(&mut self.pending);
        if !pending.is_empty() {
            let _ = input_tx.try_send(pending);
        }
        (self.on_session)(RemoteChannel {
            input: input_rx,
            output: output_tx,
            stdio: self.stdio,
            username: self.username.clone(),
            pty_size: self.pty_size,
            resize: resize_rx,
        });
        let handle = session.handle();
        let stdio = self.stdio;
        tokio::spawn(async move {
            while let Some(bytes) = output_rx.recv().await {
                if handle.data(channel, bytes).await.is_err() {
                    break;
                }
            }
            let _ = handle.eof(channel).await;
            // A command has an exit status; without the close the client waits for one.
            if stdio {
                let _ = handle.exit_status_request(channel, 0).await;
                let _ = handle.close(channel).await;
            }
        });
        let _ = session.channel_success(channel);
    }
}

impl Handler for SshSession {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(
            if valid_username(user) && self.auth.check_password(password) {
                self.username = user.to_owned();
                self.authenticated.store(true, Ordering::SeqCst);
                Auth::Accept
            } else {
                Auth::reject()
            },
        )
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: russh::server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(
            if valid_username(user) && self.auth.check_public_key(key.public_key) {
                self.username = user.to_owned();
                self.authenticated.store(true, Ordering::SeqCst);
                Auth::Accept
            } else {
                Auth::reject()
            },
        )
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        col_width: u32,
        row_height: u32,
        pix_width: u32,
        pix_height: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.pty_size = Some(PtySize::new(col_width, row_height, pix_width, pix_height));
        let _ = session.channel_success(channel);
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.start_repl(channel, session);
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let command = String::from_utf8_lossy(data);
        let trimmed = command.trim();
        if trimmed == crate::STDIO_COMMAND {
            self.stdio = !self.started;
            self.start_repl(channel, session);
        } else if trimmed.is_empty() || matches!(trimmed, "lumen" | "chat" | "status" | "help") {
            self.start_repl(channel, session);
        } else {
            let _ = session.channel_failure(channel);
        }
        Ok(())
    }

    async fn channel_eof(
        &mut self,
        channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        // The line protocol ends with its input; a terminal session keeps running.
        if self.stdio && self.channel == Some(channel) {
            self.input = None;
        }
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        channel: ChannelId,
        col_width: u32,
        row_height: u32,
        pix_width: u32,
        pix_height: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let size = PtySize::new(col_width, row_height, pix_width, pix_height);
        self.pty_size = Some(size);
        if let Some(resize) = &self.resize {
            // A full queue means the app is not consuming resizes; the newest size is what matters.
            let _ = resize.try_send(size);
        }
        let _ = session.channel_success(channel);
        Ok(())
    }

    async fn data(
        &mut self,
        _channel: ChannelId,
        data: &[u8],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(tx) = &self.input {
            if forward_input(tx, data) == InputFate::Overflow {
                eprintln!("lumen-remote: client input outran the application; disconnecting");
                return Err(russh::Error::Disconnect);
            }
        } else {
            push_bounded(&mut self.pending, data, MAX_PENDING_INPUT);
        }
        Ok(())
    }
}

/// Run the SSH server on the configured bind address. Blocks until shutdown or error.
///
/// `on_session` runs on an async worker thread when a client starts its shell: it must return
/// quickly (hand the [`RemoteChannel`] to a thread of its own) because the runtime has two workers.
///
/// # Errors
/// [`RemoteError::Key`] when the host key or authorized keys cannot be used or no credential is
/// configured, [`RemoteError::Bind`] when the address cannot be bound, [`RemoteError::Ssh`] when
/// the runtime cannot start, [`RemoteError::Io`] for file errors.
pub fn serve_blocking(
    config: RemoteConfig,
    on_session: impl Fn(RemoteChannel) + Send + Sync + 'static,
) -> Result<(), RemoteError> {
    let host_key = ensure_host_key(&config.host_key_path)?;
    let auth = AuthData::new(
        load_authorized_keys(&config.authorized_keys_path)?,
        config.password,
    );
    if !auth.has_credentials() {
        return Err(RemoteError::Key(format!(
            "no authorized keys at {} and no password configured",
            config.authorized_keys_path.display()
        )));
    }
    let on_session: SessionFactory = Arc::new(on_session);
    let bind = config.bind;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|err| RemoteError::Ssh(format!("tokio runtime: {err}")))?;
    runtime.block_on(async move {
        let listener = TcpListener::bind(&bind)
            .await
            .map_err(|source| RemoteError::Bind {
                addr: bind.clone(),
                source,
            })?;
        let server_config = Arc::new(server_config(host_key));
        accept_loop(listener, server_config, auth, on_session, Limits::default()).await
    })
}

/// Accept connections until the listener fails. Each connection runs in its own task under the limits
/// above; one that never authenticates is disconnected after [`PRE_AUTH_TIMEOUT`].
pub(crate) async fn accept_loop(
    listener: TcpListener,
    config: Arc<russh::server::Config>,
    auth: AuthData,
    on_session: SessionFactory,
    limits_config: Limits,
) -> Result<(), RemoteError> {
    let limits = ConnectionLimits::default();
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            // Out of file descriptors and the like: back off instead of spinning.
            tokio::time::sleep(ACCEPT_ERROR_BACKOFF).await;
            continue;
        };
        let Some(slot) = limits.admit(peer.ip(), limits_config.total, limits_config.per_ip) else {
            drop(stream);
            continue;
        };
        let authenticated = Arc::new(AtomicBool::new(false));
        let handler = SshSession {
            auth: auth.clone(),
            authenticated: Arc::clone(&authenticated),
            on_session: Arc::clone(&on_session),
            input: None,
            resize: None,
            channel: None,
            pending: Vec::new(),
            pty_size: None,
            username: String::new(),
            started: false,
            stdio: false,
        };
        let config = Arc::clone(&config);
        tokio::spawn(async move {
            let _slot = slot;
            #[cfg(test)]
            ACTIVE_CONNECTION_TASKS.fetch_add(1, Ordering::SeqCst);
            #[cfg(test)]
            let _task_guard = ConnectionTaskGuard;
            let started = russh::server::run_stream(config, stream, handler);
            let Ok(Ok(running)) = tokio::time::timeout(limits_config.pre_auth, started).await
            else {
                return;
            };
            let handle = running.handle();
            let deadline = tokio::spawn(async move {
                tokio::time::sleep(limits_config.pre_auth).await;
                if !authenticated.load(Ordering::SeqCst) {
                    let _ = handle
                        .disconnect(
                            russh::Disconnect::ByApplication,
                            "authentication timed out".into(),
                            "en".into(),
                        )
                        .await;
                }
            });
            if let Err(err) = running.await {
                eprintln!("lumen-remote: session error: {err}");
            }
            deadline.abort();
        });
    }
}
