//! Loopback HTTP server that receives managed agent hook events.
//!
//! Binds `127.0.0.1` only (port 0 or the previous port when free), requires the per-launch token
//! in `X-Lumen-Agent-Hook-Token` (constant-time compare), caps the request body at 1 MiB and
//! answers `{}` so a command hook never blocks or fails because of Lumen. A thread blocked in
//! `accept` feeds a shared queue drained on the UI thread; it wakes only for a connection, and
//! stopping the server makes one.

use lumen_common::secrets::constant_time_eq;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rand::Rng;

use super::model::STATUS_HOOK_PROTOCOL_VERSION;
use super::scripts::{HookIngress, write_endpoint_file};

/// Largest hook body accepted (bytes).
pub const MAX_HOOK_BODY_BYTES: usize = 1 << 20;
/// Largest request head (request line + headers) accepted.
pub const MAX_HOOK_HEAD_BYTES: usize = 16 * 1024;
/// Longest a single read or write may stall.
const IO_TIMEOUT: Duration = Duration::from_millis(800);
/// How long a connection may take to send its whole head and body, however slowly it trickles.
const REQUEST_DEADLINE: Duration = Duration::from_secs(3);
/// Connections handled at once; further ones are closed at accept.
const MAX_CONNECTIONS: usize = 16;
/// Pause after a failed `accept` (out of file descriptors, say), so the loop does not spin.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(200);

/// Persistent endpoint details, also written to `<data>/agent-hooks/endpoint.env`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookEndpoint {
    pub port: u16,
    pub token: String,
    pub env_label: String,
    pub endpoint_path: PathBuf,
}

impl HookEndpoint {
    /// Environment variables a PTY needs so hook scripts in it reach this server.
    pub fn pty_env(&self, pane_key: &str) -> Vec<(String, String)> {
        vec![
            ("LUMEN_AGENT_HOOK_PORT".to_owned(), self.port.to_string()),
            ("LUMEN_AGENT_HOOK_TOKEN".to_owned(), self.token.clone()),
            ("LUMEN_AGENT_HOOK_ENV".to_owned(), self.env_label.clone()),
            (
                "LUMEN_AGENT_HOOK_VERSION".to_owned(),
                STATUS_HOOK_PROTOCOL_VERSION.to_string(),
            ),
            (
                "LUMEN_AGENT_HOOK_TRANSPORT".to_owned(),
                "raw-json".to_owned(),
            ),
            (
                "LUMEN_AGENT_HOOK_ENDPOINT".to_owned(),
                self.endpoint_path.to_string_lossy().into_owned(),
            ),
            ("LUMEN_PANE_KEY".to_owned(), pane_key.to_owned()),
        ]
    }
}

/// Running server handle. Dropping it stops the accept thread.
pub struct HookServer {
    endpoint: HookEndpoint,
    stop: Arc<AtomicBool>,
    queue: Arc<Mutex<Vec<HookIngress>>>,
    join: Option<JoinHandle<()>>,
    local_addr: SocketAddr,
}

impl std::fmt::Debug for HookServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HookServer")
            .field("port", &self.endpoint.port)
            .field("local_addr", &self.local_addr)
            .finish_non_exhaustive()
    }
}

impl HookServer {
    /// Start the server for `data_dir`, preferring `preferred_port` when it is free.
    pub fn start(
        data_dir: &Path,
        env_label: &str,
        preferred_port: Option<u16>,
    ) -> Result<Self, String> {
        let listener = bind_listener(preferred_port)?;
        let local_addr = listener.local_addr().map_err(|err| err.to_string())?;
        let port = local_addr.port();
        let token = generate_token();
        let endpoint_path = write_endpoint_file(data_dir, port, &token, env_label)?;
        let stop = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(Mutex::new(Vec::new()));
        let thread_stop = Arc::clone(&stop);
        let thread_queue = Arc::clone(&queue);
        let thread_token = token.clone();
        let join = thread::Builder::new()
            .name("lumen-agent-hooks".into())
            .spawn(move || accept_loop(listener, &thread_stop, &thread_queue, &thread_token))
            .map_err(|err| err.to_string())?;
        Ok(Self {
            endpoint: HookEndpoint {
                port,
                token,
                env_label: env_label.to_owned(),
                endpoint_path,
            },
            stop,
            queue,
            join: Some(join),
            local_addr,
        })
    }

    pub fn endpoint(&self) -> &HookEndpoint {
        &self.endpoint
    }

    pub fn port(&self) -> u16 {
        self.endpoint.port
    }

    /// Environment to inject into a terminal pane.
    pub fn pty_env(&self, pane_key: &str) -> Vec<(String, String)> {
        self.endpoint.pty_env(pane_key)
    }

    /// Events received since the last call.
    pub fn drain(&self) -> Vec<HookIngress> {
        let mut guard = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::mem::take(&mut *guard)
    }

    /// Stop the accept thread and remove the endpoint file if it still names this server.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            // `accept` returns for this connection and the thread sees the flag. Should it fail,
            // the thread is left to end at the next connection instead of hanging the caller.
            if TcpStream::connect_timeout(&self.local_addr, IO_TIMEOUT).is_ok() {
                let _ = join.join();
            }
        }
        if let Ok(text) = std::fs::read_to_string(&self.endpoint.endpoint_path)
            && names_port(&text, self.endpoint.port)
        {
            let _ = std::fs::remove_file(&self.endpoint.endpoint_path);
        }
    }
}

impl Drop for HookServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn bind_listener(preferred_port: Option<u16>) -> Result<TcpListener, String> {
    let addr = |port: u16| SocketAddr::new(IpAddr::from([127, 0, 0, 1]), port);
    if let Some(port) = preferred_port
        && port != 0
        && let Ok(listener) = TcpListener::bind(addr(port))
    {
        return Ok(listener);
    }
    TcpListener::bind(addr(0))
        .map_err(|err| lumen_i18n::tr_with("korean.msg.hook_server_bind_failed", &[("err", &err)]))
}

fn generate_token() -> String {
    let mut bytes = [0u8; 24];
    rand::rng().fill_bytes(&mut bytes);
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Constant-time byte comparison for the token.
pub fn tokens_match(expected: &str, provided: &str) -> bool {
    constant_time_eq(expected.as_bytes(), provided.as_bytes())
}

fn accept_loop(
    listener: TcpListener,
    stop: &AtomicBool,
    queue: &Arc<Mutex<Vec<HookIngress>>>,
    token: &str,
) {
    let active = Arc::new(AtomicUsize::new(0));
    loop {
        let accepted = listener.accept();
        if stop.load(Ordering::Acquire) {
            break;
        }
        match accepted {
            Ok((stream, peer)) => {
                if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    active.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                // One thread per connection: a trickling client cannot delay other hook events.
                let slot = ConnectionSlot(Arc::clone(&active));
                let (queue, token) = (Arc::clone(queue), token.to_owned());
                let _ = thread::Builder::new()
                    .name("lumen-agent-hook-conn".into())
                    .spawn(move || {
                        let _slot = slot;
                        handle_connection(stream, peer, &token, &queue);
                    });
            }
            Err(_) => thread::sleep(ACCEPT_BACKOFF),
        }
    }
}

struct ConnectionSlot(Arc<AtomicUsize>);

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Read once, bounded by the time left before `deadline` rather than per read.
fn read_before(stream: &mut TcpStream, buf: &mut [u8], deadline: Instant) -> Option<usize> {
    let left = deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())?;
    let _ = stream.set_read_timeout(Some(left.min(IO_TIMEOUT)));
    stream.read(buf).ok()
}

#[allow(
    clippy::too_many_lines,
    reason = "one linear HTTP request path; splitting hides the rejection order"
)]
fn handle_connection(
    mut stream: TcpStream,
    peer: SocketAddr,
    token: &str,
    queue: &Mutex<Vec<HookIngress>>,
) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    if !peer.ip().is_loopback() {
        respond(&mut stream, 403, "{}");
        return;
    }
    let deadline = Instant::now() + REQUEST_DEADLINE;
    let mut head = Vec::new();
    let mut chunk = [0u8; 1024];
    let head_end = loop {
        if head.len() > MAX_HOOK_HEAD_BYTES {
            respond(&mut stream, 431, "{}");
            return;
        }
        match read_before(&mut stream, &mut chunk, deadline) {
            Some(0) | None => return,
            Some(n) => {
                head.extend_from_slice(&chunk[..n]);
                if let Some(index) = find_bytes(&head, b"\r\n\r\n") {
                    break index;
                }
            }
        }
    };
    let head_text = String::from_utf8_lossy(&head[..head_end]).into_owned();
    let mut lines = head_text.split("\r\n");
    let Some(request_line) = lines.next() else {
        respond(&mut stream, 400, "{}");
        return;
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method != "POST" {
        respond(&mut stream, 405, "{}");
        return;
    }
    let path = target.split('?').next().unwrap_or("");
    let Some(source) = path.strip_prefix("/hook/") else {
        respond(&mut stream, 404, "{}");
        return;
    };
    if !is_valid_source(source) {
        respond(&mut stream, 400, "{}");
        return;
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let header = |name: &str| {
        headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    let provided = header("x-lumen-agent-hook-token").unwrap_or("");
    if !tokens_match(token, provided) {
        respond(&mut stream, 401, "{}");
        return;
    }
    let content_length = header("content-length").and_then(|value| value.parse::<usize>().ok());
    let Some(content_length) = content_length else {
        respond(&mut stream, 411, "{}");
        return;
    };
    if content_length > MAX_HOOK_BODY_BYTES {
        respond(&mut stream, 413, "{}");
        return;
    }
    if header("transfer-encoding").is_some() {
        respond(&mut stream, 400, "{}");
        return;
    }
    let body_start = head_end + 4;
    let mut body = head
        .get(body_start..)
        .map(<[u8]>::to_vec)
        .unwrap_or_default();
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let want = remaining.min(chunk.len());
        match read_before(&mut stream, &mut chunk[..want], deadline) {
            Some(0) | None => break,
            Some(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    if body.len() != content_length {
        respond(&mut stream, 400, "{}");
        return;
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&body) else {
        respond(&mut stream, 400, "{}");
        return;
    };
    let pane_key = header("x-lumen-pane-key")
        .map(str::to_owned)
        .or_else(|| {
            value
                .get("pane_key")
                .or_else(|| value.get("paneKey"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    if pane_key.is_empty() {
        respond(&mut stream, 422, "{}");
        return;
    }
    {
        let mut guard = queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.len() >= 4096 {
            guard.remove(0);
        }
        guard.push(HookIngress {
            source: source.to_owned(),
            pane_key,
            body: value,
        });
    }
    lumen_core::jobs::notify_completion();
    respond(&mut stream, 200, "{}");
}

fn is_valid_source(source: &str) -> bool {
    !source.is_empty()
        && source.len() <= 32
        && source
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn respond(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Whether the endpoint file `text` names exactly `port`, not a longer one that starts with it.
fn names_port(text: &str, port: u16) -> bool {
    let line = format!("LUMEN_AGENT_HOOK_PORT={port}");
    text.lines().any(|known| known.trim_end() == line)
}

#[cfg(test)]
mod tests {
    use super::super::scripts::endpoint_path;
    use super::*;
    use std::net::TcpStream as ClientStream;

    fn tempdir(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-hook-server", tag)
    }

    fn post(port: u16, path: &str, token: Option<&str>, pane: &str, body: &str) -> (u16, String) {
        let mut stream = ClientStream::connect(("127.0.0.1", port)).expect("connect");
        let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
        let auth = token.unwrap_or("");
        let request = format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-Lumen-Agent-Hook-Token: {auth}\r\nX-Lumen-Pane-Key: {pane}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).expect("write");
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response);
        let status = response
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap_or(0);
        (status, response)
    }

    #[test]
    fn stopping_wakes_the_blocked_listener_and_frees_its_port() {
        let dir = tempdir("stop");
        let mut server = HookServer::start(&dir, "test", None).expect("start");
        let port = server.port();
        // Returns only if the thread blocked in `accept` was woken.
        server.stop();
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
        assert!(!endpoint_path(&dir).exists());
    }

    #[test]
    fn accepts_valid_hook_with_token_and_queues_it() {
        let dir = tempdir("ok");
        let server = HookServer::start(&dir, "test", None).expect("start");
        let body = r#"{"hook_event_name":"UserPromptSubmit","prompt":"hi"}"#;
        let (status, response) = post(
            server.port(),
            "/hook/claude",
            Some(&server.endpoint().token),
            "pane:1",
            body,
        );
        assert_eq!(status, 200);
        assert!(response.ends_with("{}"));
        let events = server.drain();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].source, "claude");
        assert_eq!(events[0].pane_key, "pane:1");
        assert_eq!(events[0].body["prompt"], "hi");
        let text = std::fs::read_to_string(endpoint_path(&dir)).expect("endpoint");
        assert!(text.contains(&format!("LUMEN_AGENT_HOOK_PORT={}", server.port())));
    }

    #[test]
    fn a_trickling_client_does_not_delay_other_hook_events() {
        let dir = tempdir("slow");
        let server = HookServer::start(&dir, "test", None).expect("start");
        let mut slow = ClientStream::connect(("127.0.0.1", server.port())).expect("connect");
        slow.write_all(b"POST /hook/claude HTTP/1.1\r\nHo")
            .expect("partial");
        let started = Instant::now();
        let (status, _) = post(
            server.port(),
            "/hook/claude",
            Some(&server.endpoint().token),
            "pane:2",
            "{}",
        );
        assert_eq!(status, 200);
        assert!(
            started.elapsed() < Duration::from_millis(700),
            "{:?}",
            started.elapsed()
        );
        drop(slow);
    }

    #[test]
    fn a_wrong_token_of_the_same_length_does_not_match() {
        let token = generate_token();
        let mut wrong = token.clone();
        let last = wrong.pop().expect("token is not empty");
        wrong.push(if last == '0' { '1' } else { '0' });
        assert_eq!(wrong.len(), token.len());
        assert!(tokens_match(&token, &token));
        assert!(!tokens_match(&token, &wrong));
    }

    #[test]
    fn rejects_wrong_token_missing_token_and_oversize() {
        let dir = tempdir("reject");
        let server = HookServer::start(&dir, "test", None).expect("start");
        let token = server.endpoint().token.clone();
        let (status, _) = post(server.port(), "/hook/claude", Some("wrong"), "pane:1", "{}");
        assert_eq!(status, 401);
        let (status, _) = post(server.port(), "/hook/claude", None, "pane:1", "{}");
        assert_eq!(status, 401);
        let (status, _) = post(
            server.port(),
            "/hook/claude",
            Some(&token),
            "pane:1",
            "not json",
        );
        assert_eq!(status, 400);
        let (status, _) = post(server.port(), "/hook/../x", Some(&token), "pane:1", "{}");
        assert_eq!(status, 400);
        let (status, _) = post(server.port(), "/other", Some(&token), "pane:1", "{}");
        assert_eq!(status, 404);
        assert!(server.drain().is_empty());
        // Oversize declared length is refused before reading the body.
        let mut stream = ClientStream::connect(("127.0.0.1", server.port())).expect("connect");
        let request = format!(
            "POST /hook/claude HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nX-Lumen-Agent-Hook-Token: {token}\r\nX-Lumen-Pane-Key: pane:1\r\n\r\n",
            MAX_HOOK_BODY_BYTES + 1
        );
        stream.write_all(request.as_bytes()).expect("write");
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response);
        assert!(response.starts_with("HTTP/1.1 413"));
    }

    #[test]
    fn a_longer_port_is_not_ours() {
        let text = "LUMEN_AGENT_HOOK_PORT=49152\r\nLUMEN_AGENT_HOOK_TOKEN=x\n";
        assert!(names_port(text, 49152));
        assert!(!names_port(text, 4915));
    }
}
