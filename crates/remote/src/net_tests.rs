#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a failed unwrap is a failed test"
)]
//! The SSH server over real sockets: a real `russh` client logs in, and floods and silent sockets are shed.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::PublicKeyOrCertificate;
use russh::{ChannelMsg, client};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::auth::AuthData;
use crate::server::{Limits, MAX_CHANNELS, accept_loop, server_config};
use crate::{PtySize, RemoteChannel};

fn block_on(future: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(future);
}

struct AcceptAll;

impl client::Handler for AcceptAll {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

#[derive(Clone, Debug, Default)]
struct SeenSession {
    username: String,
    pty_size: Option<PtySize>,
    resizes: Vec<PtySize>,
}

/// Start the server on a loopback port; every session echoes input back upper-cased.
async fn start(limits: Limits, password: &str) -> SocketAddr {
    start_with_seen(limits, password).await.0
}

/// Start the server on a loopback port with `on_session` as the application.
async fn serve(
    limits: Limits,
    password: &str,
    on_session: crate::server::SessionFactory,
) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let host_key =
        russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519).unwrap();
    let mut config = server_config(host_key);
    config.auth_rejection_time = Duration::from_millis(10);
    let config = Arc::new(config);
    let auth = AuthData::new(Vec::new(), Some(password.to_string()));
    tokio::spawn(accept_loop(listener, config, auth, on_session, limits));
    addr
}

async fn start_with_seen(limits: Limits, password: &str) -> (SocketAddr, Arc<Mutex<SeenSession>>) {
    let seen = Arc::new(Mutex::new(SeenSession::default()));
    let seen_by_session = Arc::clone(&seen);
    let on_session: crate::server::SessionFactory = Arc::new(move |channel: RemoteChannel| {
        {
            let mut seen = seen_by_session.lock().unwrap();
            seen.username = channel.username.clone();
            seen.pty_size = channel.pty_size;
        }
        let seen_by_resize = Arc::clone(&seen_by_session);
        std::thread::spawn(move || {
            while let Ok(bytes) = channel.input.recv() {
                while let Ok(size) = channel.resize.try_recv() {
                    seen_by_resize.lock().unwrap().resizes.push(size);
                }
                let shout = String::from_utf8_lossy(&bytes).to_uppercase().into_bytes();
                if channel.output.blocking_send(shout).is_err() {
                    break;
                }
            }
        });
    });
    (serve(limits, password, on_session).await, seen)
}

async fn connect(addr: SocketAddr) -> client::Handle<AcceptAll> {
    client::connect(Arc::new(client::Config::default()), addr, AcceptAll)
        .await
        .unwrap()
}

#[test]
fn a_real_ssh_client_logs_in_with_the_password_and_talks_to_the_application() {
    block_on(a_real_ssh_client_logs_in_with_the_password_and_talks_to_the_application_body());
}

async fn a_real_ssh_client_logs_in_with_the_password_and_talks_to_the_application_body() {
    let addr = start(Limits::default(), "correct horse").await;
    // Wrong password: refused.
    let mut wrong = connect(addr).await;
    assert!(
        !wrong
            .authenticate_password("me", "wrong")
            .await
            .unwrap()
            .success()
    );
    // Right password: shell, echo.
    let mut session = connect(addr).await;
    assert!(
        session
            .authenticate_password("me", "correct horse")
            .await
            .unwrap()
            .success()
    );
    let mut channel = session.channel_open_session().await.unwrap();
    channel.request_shell(true).await.unwrap();
    channel.data(&b"hello lumen"[..]).await.unwrap();
    let mut got = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(message) = channel.wait().await {
            if let ChannelMsg::Data { data } = message {
                got.extend_from_slice(&data);
                if got.len() >= 11 {
                    break;
                }
            }
        }
    })
    .await;
    assert!(read.is_ok(), "no reply from the application");
    assert_eq!(String::from_utf8_lossy(&got), "HELLO LUMEN");
}

async fn closed_by_peer(stream: &mut TcpStream, within: Duration) -> bool {
    let mut buf = [0u8; 256];
    tokio::time::timeout(within, async {
        loop {
            match stream.read(&mut buf).await {
                Ok(0) | Err(_) => return true,
                Ok(_) => {}
            }
        }
    })
    .await
    .unwrap_or(false)
}

#[test]
fn connections_beyond_the_per_address_cap_are_closed_at_accept() {
    block_on(connections_beyond_the_per_address_cap_are_closed_at_accept_body());
}

async fn connections_beyond_the_per_address_cap_are_closed_at_accept_body() {
    let limits = Limits {
        total: 32,
        per_ip: 2,
        pre_auth: Duration::from_secs(30),
    };
    let addr = start(limits, "pw").await;
    let (mut first, mut second) = (
        TcpStream::connect(addr).await.unwrap(),
        TcpStream::connect(addr).await.unwrap(),
    );
    let mut third = TcpStream::connect(addr).await.unwrap();
    assert!(
        closed_by_peer(&mut third, Duration::from_secs(3)).await,
        "the third connection from one address was served"
    );
    // The admitted ones get the SSH banner.
    let mut banner = [0u8; 4];
    first.read_exact(&mut banner).await.unwrap();
    assert_eq!(&banner, b"SSH-");
    second.read_exact(&mut banner).await.unwrap();
    // Freeing a slot lets a new client in.
    drop(first);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut again = TcpStream::connect(addr).await.unwrap();
    again.read_exact(&mut banner).await.unwrap();
    assert_eq!(&banner, b"SSH-");
}

#[test]
fn a_client_that_never_authenticates_is_dropped_after_the_pre_auth_timeout() {
    block_on(a_client_that_never_authenticates_is_dropped_after_the_pre_auth_timeout_body());
}

async fn a_client_that_never_authenticates_is_dropped_after_the_pre_auth_timeout_body() {
    let limits = Limits {
        total: 32,
        per_ip: 6,
        pre_auth: Duration::from_millis(400),
    };
    let addr = start(limits, "pw").await;
    let mut silent = TcpStream::connect(addr).await.unwrap();
    let started = std::time::Instant::now();
    assert!(
        closed_by_peer(&mut silent, Duration::from_secs(5)).await,
        "an unauthenticated socket was kept open"
    );
    assert!(started.elapsed() < Duration::from_secs(4));
    // An authenticated client is not cut off by the same timer.
    let mut session = connect(addr).await;
    assert!(
        session
            .authenticate_password("me", "pw")
            .await
            .unwrap()
            .success()
    );
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert!(
        session.channel_open_session().await.is_ok(),
        "the pre-auth timer killed an authenticated session"
    );
}

#[test]
fn input_past_the_receive_window_keeps_flowing() {
    block_on(input_past_the_receive_window_keeps_flowing_body());
}

/// The SSH receive window is 2 MiB: more than 4 MiB arrives only if the server keeps refilling it.
///
/// The application answers each mebibyte with one byte and the client waits for it. An echo of
/// everything would have both ends writing in bulk at once, and neither a `russh` client nor the
/// server reads while its own socket write is blocked: with both blocked, nothing moves. The `ssh`
/// program never blocks that way, which [`a_paste_during_heavy_output_finishes`] stands in for.
async fn input_past_the_receive_window_keeps_flowing_body() {
    const STEP: usize = 1024 * 1024;
    const STEPS: usize = 5;
    let on_session: crate::server::SessionFactory = Arc::new(|channel: RemoteChannel| {
        std::thread::spawn(move || {
            let (mut received, mut answered) = (0, 0);
            while let Ok(bytes) = channel.input.recv() {
                received += bytes.len();
                while received >= (answered + 1) * STEP {
                    answered += 1;
                    if channel.output.blocking_send(b".".to_vec()).is_err() {
                        return;
                    }
                }
            }
        });
    });
    let addr = serve(Limits::default(), "pw", on_session).await;
    let mut session = connect(addr).await;
    assert!(
        session
            .authenticate_password("me", "pw")
            .await
            .unwrap()
            .success()
    );
    let mut channel = session.channel_open_session().await.unwrap();
    channel.request_shell(true).await.unwrap();
    let chunk = vec![b'a'; 32 * 1024];
    let mut answered = 0;
    let _ = tokio::time::timeout(Duration::from_secs(60), async {
        for step in 1..=STEPS {
            for _ in 0..STEP / chunk.len() {
                channel.data(&chunk[..]).await.unwrap();
            }
            while answered < step {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => answered += data.len(),
                    Some(_) => {}
                    None => return,
                }
            }
        }
    })
    .await;
    assert_eq!(answered, STEPS, "input stalled");
}

/// A peer that reads whatever the server sends, also while its own writes wait, as `ssh` does.
/// The `russh` client cannot, so what the server sends is taken off its hands here.
async fn always_reading_relay(server: SocketAddr) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (client, _) = listener.accept().await.unwrap();
        let (mut from_client, mut to_client) = client.into_split();
        let (mut from_server, mut to_server) =
            TcpStream::connect(server).await.unwrap().into_split();
        tokio::spawn(async move {
            let _ = tokio::io::copy(&mut from_client, &mut to_server).await;
        });
        let (held, mut waiting) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        tokio::spawn(async move {
            while let Some(bytes) = waiting.recv().await {
                if to_client.write_all(&bytes).await.is_err() {
                    break;
                }
            }
        });
        let mut buffer = vec![0; 32 * 1024];
        while let Ok(count @ 1..) = from_server.read(&mut buffer).await {
            if held.send(buffer[..count].to_vec()).is_err() {
                break;
            }
        }
    });
    address
}

#[test]
fn a_paste_during_heavy_output_finishes() {
    block_on(a_paste_during_heavy_output_finishes_body());
}

/// Both directions past the 2 MiB window at once, from one application thread that prints and
/// reads in turn as the remote prompt does.
async fn a_paste_during_heavy_output_finishes_body() {
    const PASTE: usize = 8 * 1024 * 1024;
    const PRINTED: usize = 8 * 1024 * 1024;
    const CHUNK: usize = 32 * 1024;
    let on_session: crate::server::SessionFactory = Arc::new(|channel: RemoteChannel| {
        std::thread::spawn(move || {
            let mut received = 0;
            for _ in 0..PRINTED / CHUNK {
                if channel.output.blocking_send(vec![b'o'; CHUNK]).is_err() {
                    return;
                }
                while let Ok(bytes) = channel.input.try_recv() {
                    received += bytes.len();
                }
            }
            while received < PASTE {
                let Ok(bytes) = channel.input.recv() else {
                    return;
                };
                received += bytes.len();
            }
            let _ = channel.output.blocking_send(b"!".to_vec());
        });
    });
    let addr = always_reading_relay(serve(Limits::default(), "pw", on_session).await).await;
    let mut session = connect(addr).await;
    assert!(
        session
            .authenticate_password("me", "pw")
            .await
            .unwrap()
            .success()
    );
    let channel = session.channel_open_session().await.unwrap();
    channel.request_shell(true).await.unwrap();
    let (mut read, write) = channel.split();
    let paste = tokio::spawn(async move {
        for _ in 0..PASTE / CHUNK {
            write.data(&vec![b'a'; CHUNK][..]).await.unwrap();
        }
        write
    });
    let mut printed = 0;
    let _ = tokio::time::timeout(Duration::from_secs(60), async {
        while printed <= PRINTED {
            match read.wait().await {
                Some(ChannelMsg::Data { data }) => printed += data.len(),
                Some(_) => {}
                None => break,
            }
        }
    })
    .await;
    assert_eq!(printed, PRINTED + 1, "output or the paste stalled");
    paste.await.unwrap();
}

#[test]
fn one_connection_cannot_open_channels_without_limit() {
    block_on(one_connection_cannot_open_channels_without_limit_body());
}

async fn one_connection_cannot_open_channels_without_limit_body() {
    let addr = start(Limits::default(), "pw").await;
    let mut session = connect(addr).await;
    assert!(
        session
            .authenticate_password("me", "pw")
            .await
            .unwrap()
            .success()
    );
    let mut open = Vec::new();
    for _ in 0..MAX_CHANNELS {
        open.push(session.channel_open_session().await.unwrap());
    }
    assert!(session.channel_open_session().await.is_err());
}

#[test]
fn pty_size_and_authenticated_username_reach_the_session() {
    block_on(pty_size_and_authenticated_username_reach_the_session_body());
}

async fn pty_size_and_authenticated_username_reach_the_session_body() {
    let (addr, seen) = start_with_seen(Limits::default(), "pw").await;
    let mut session = connect(addr).await;
    assert!(
        session
            .authenticate_password("lumen-phone", "pw")
            .await
            .unwrap()
            .success()
    );
    let mut channel = session.channel_open_session().await.unwrap();
    channel
        .request_pty(true, "xterm-256color", 132, 43, 1280, 860, &[])
        .await
        .unwrap();
    channel.request_shell(true).await.unwrap();
    channel.data(&b"hello"[..]).await.unwrap();
    let mut got = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(message) = channel.wait().await {
            if let ChannelMsg::Data { data } = message {
                got.extend_from_slice(&data);
                if got.len() >= 5 {
                    break;
                }
            }
        }
    })
    .await;
    assert_eq!(String::from_utf8_lossy(&got), "HELLO");
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.username, "lumen-phone");
        assert_eq!(
            seen.pty_size,
            Some(PtySize {
                cols: 132,
                rows: 43,
                pixel_width: 1280,
                pixel_height: 860,
            })
        );
    }
    channel.window_change(80, 24, 0, 0).await.unwrap();
    // The test app drains resize notifications when it handles input; wake it.
    channel.data(&b"x"[..]).await.unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if seen
            .lock()
            .unwrap()
            .resizes
            .contains(&PtySize::new(80, 24, 0, 0))
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "no resize delivered");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
