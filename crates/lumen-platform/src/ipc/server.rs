//! The endpoint server. Connection threads authenticate and capability-check each request, answer
//! the endpoint-local methods themselves and hand everything else to the app as a [`Call`]; the
//! app's UI thread drains calls from [`Server::poll`] and answers them, so app state is only ever
//! touched on its own thread.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

#[cfg(unix)]
use super::endpoint::MAX_SOCKET_PATH;
use super::endpoint::{self, Endpoint, Stream, Transport};
use super::protocol::{self, Cap, MAX_LINE, PROTOCOL, Request, Response, RpcError};
use super::token::{Principal, TokenStore};
use crate::error::{PlatformError, Result};

/// How long a connection waits for the app to answer a forwarded call.
const REPLY_TIMEOUT: Duration = Duration::from_secs(15);
/// An idle connection is closed after this long.
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
/// Failed authentications tolerated on one connection.
const MAX_AUTH_FAILURES: u32 = 3;
/// Calls queued for the app before new ones are refused as busy.
const QUEUE_LIMIT: usize = 64;

/// The answer to a forwarded call.
pub type Reply = std::result::Result<Value, RpcError>;

/// A request the app must answer.
#[derive(Debug)]
pub struct Call {
    pub method: String,
    pub params: Value,
    pub principal: Principal,
    reply: Sender<Reply>,
}

impl Call {
    /// Answer the caller. A caller that gave up is ignored.
    pub fn reply(self, result: Reply) {
        let _ = self.reply.send(result);
    }
}

/// A running endpoint. Dropping it stops the listener and removes the metadata.
#[derive(Debug)]
pub struct Server {
    data_dir: PathBuf,
    endpoint: Endpoint,
    calls: Mutex<Receiver<Call>>,
    stop: Arc<AtomicBool>,
    tokens: TokenStore,
}

#[derive(Clone)]
struct Shared {
    tokens: TokenStore,
    tx: Sender<Call>,
    queued: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    app_version: String,
    failures: Arc<Mutex<(Instant, u32)>>,
}

fn now() -> u64 {
    lumen_core::timeutil::now_secs()
}

impl Server {
    /// Start listening for the app using `data_dir`. Fails when another live endpoint already
    /// serves this data directory.
    pub fn start(data_dir: &Path, app_version: &str) -> Result<Self> {
        let runtime = endpoint::runtime_dir(data_dir);
        lumen_core::fsutil::ensure_private_dir(&runtime)?;
        if let Some(existing) = Endpoint::read(data_dir)
            && existing.connect(Duration::from_millis(300)).is_ok()
        {
            return Err(PlatformError::Config(
                "another Lumen already serves this data directory".to_owned(),
            ));
        }
        let tokens = TokenStore::new(&runtime);
        tokens.master()?;
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let shared = Shared {
            tokens: tokens.clone(),
            tx,
            queued: Arc::new(AtomicU32::new(0)),
            stop: stop.clone(),
            app_version: app_version.to_owned(),
            failures: Arc::new(Mutex::new((Instant::now(), 0))),
        };
        let transport = Self::listen(&runtime, &shared)?;
        let endpoint = Endpoint {
            transport,
            pid: std::process::id(),
            version: app_version.to_owned(),
        };
        endpoint.write(data_dir)?;
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            endpoint,
            calls: Mutex::new(rx),
            stop,
            tokens,
        })
    }

    fn listen(runtime: &Path, shared: &Shared) -> Result<Transport> {
        #[cfg(unix)]
        {
            let path = runtime.join("ipc.sock");
            if path.as_os_str().len() <= MAX_SOCKET_PATH {
                let _ = std::fs::remove_file(&path);
                let listener = std::os::unix::net::UnixListener::bind(&path)?;
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
                }
                let shared = shared.clone();
                std::thread::Builder::new()
                    .name("ipc-accept".to_owned())
                    .spawn(move || {
                        for stream in listener.incoming() {
                            if shared.stop.load(Ordering::Relaxed) {
                                break;
                            }
                            if let Ok(stream) = stream {
                                spawn_connection(Stream::Unix(stream), shared.clone());
                            }
                        }
                    })?;
                return Ok(Transport::Unix(path));
            }
        }
        let _ = runtime;
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("ipc-accept".to_owned())
            .spawn(move || {
                for stream in listener.incoming() {
                    if shared.stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(stream) = stream
                        && stream.peer_addr().is_ok_and(|peer| peer.ip().is_loopback())
                    {
                        spawn_connection(Stream::Tcp(stream), shared.clone());
                    }
                }
            })?;
        Ok(Transport::Tcp(addr))
    }

    /// Where the server listens.
    #[must_use]
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// The token files of this endpoint.
    #[must_use]
    pub fn tokens(&self) -> &TokenStore {
        &self.tokens
    }

    /// Up to `max` calls waiting for the app, without blocking.
    pub fn poll(&self, max: usize) -> Vec<Call> {
        let calls = self
            .calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        calls.try_iter().take(max).collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.endpoint.connect(Duration::from_millis(200));
        self.endpoint.remove(&self.data_dir);
    }
}

fn spawn_connection(stream: Stream, shared: Shared) {
    let _ = std::thread::Builder::new()
        .name("ipc-conn".to_owned())
        .spawn(move || serve_connection(stream, &shared));
}

fn read_line(reader: &mut BufReader<Stream>) -> Option<std::io::Result<String>> {
    let mut line = Vec::new();
    let read = reader
        .by_ref()
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', &mut line);
    match read {
        Ok(0) => None,
        Ok(_) if line.len() > MAX_LINE => Some(Err(std::io::Error::other("request too large"))),
        Ok(_) => Some(Ok(String::from_utf8_lossy(&line).trim().to_owned())),
        Err(err) => Some(Err(err)),
    }
}

fn write_response(stream: &mut Stream, response: &Response) -> bool {
    let Ok(mut text) = serde_json::to_string(response) else {
        return false;
    };
    text.push('\n');
    stream
        .write_all(text.as_bytes())
        .and_then(|()| stream.flush())
        .is_ok()
}

fn serve_connection(stream: Stream, shared: &Shared) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let _ = stream.set_timeouts(Some(IDLE_TIMEOUT));
    let mut reader = BufReader::new(stream);
    let mut auth_failures = 0;
    while !shared.stop.load(Ordering::Relaxed) {
        let line = match read_line(&mut reader) {
            None | Some(Err(_)) => return,
            Some(Ok(line)) => line,
        };
        if line.is_empty() {
            continue;
        }
        let request: Request = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(err) => {
                let response =
                    Response::err(Value::Null, RpcError::new("parse_error", err.to_string()));
                if !write_response(&mut writer, &response) {
                    return;
                }
                continue;
            }
        };
        let id = request.id.clone();
        let response = match handle(shared, &request) {
            Ok(value) => Response::ok(id, value),
            Err(error) => {
                if error.code == "unauthorized" {
                    auth_failures += 1;
                    throttle(shared);
                }
                Response::err(id, error)
            }
        };
        if !write_response(&mut writer, &response) || auth_failures >= MAX_AUTH_FAILURES {
            return;
        }
    }
}

/// Slow down after many failed authentications across all connections.
fn throttle(shared: &Shared) {
    let delay = {
        let mut guard = shared
            .failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.0.elapsed() > Duration::from_secs(60) {
            *guard = (Instant::now(), 0);
        }
        guard.1 += 1;
        guard.1 > 20
    };
    if delay {
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn handle(shared: &Shared, request: &Request) -> Reply {
    let principal = shared
        .tokens
        .authenticate(&request.token, now())
        .ok_or_else(|| RpcError::new("unauthorized", "missing, wrong or expired token"))?;
    let method = protocol::method(&request.method).ok_or_else(|| {
        RpcError::new(
            "unknown_method",
            format!("unknown method {:?}", request.method),
        )
    })?;
    if let Some(cap) = method.cap
        && !principal.allows(cap)
    {
        return Err(RpcError::new(
            "forbidden",
            format!("this token lacks the {} capability", cap.as_str()),
        ));
    }
    match method.name {
        "hello" => Ok(json!({
            "protocol": PROTOCOL,
            "app_version": shared.app_version,
            "token": { "id": principal.id, "label": principal.label, "caps": principal.caps },
            "methods": protocol::METHODS
                .iter()
                .filter(|m| m.cap.is_none_or(|cap| principal.allows(cap)))
                .map(|m| m.name)
                .collect::<Vec<_>>(),
        })),
        "ping" => Ok(json!({ "pong": true })),
        "tokens.issue" => {
            let label = request
                .params
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("token");
            let caps = request
                .params
                .get("caps")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(Cap::parse)
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| RpcError::invalid("caps must be a list of capability names"))?
                .ok_or_else(|| RpcError::invalid("unknown capability name"))?;
            let ttl = request.params.get("ttl_secs").and_then(Value::as_u64);
            let (scoped, secret) = shared
                .tokens
                .issue(label, &caps, ttl, now())
                .map_err(|err| RpcError::invalid(err.to_string()))?;
            Ok(
                json!({ "id": scoped.id, "token": secret, "caps": scoped.caps, "expires": scoped.expires }),
            )
        }
        "tokens.list" => Ok(json!({ "tokens": shared.tokens.list() })),
        "tokens.revoke" => {
            let id = request
                .params
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| RpcError::invalid("id is required"))?;
            let removed = shared
                .tokens
                .revoke(id)
                .map_err(|err| RpcError::new("internal", err.to_string()))?;
            Ok(json!({ "revoked": removed }))
        }
        _ => forward(shared, request, principal),
    }
}

fn forward(shared: &Shared, request: &Request, principal: Principal) -> Reply {
    if shared.queued.load(Ordering::Relaxed) as usize >= QUEUE_LIMIT {
        return Err(RpcError::new(
            "busy",
            "the app has too many pending requests",
        ));
    }
    let (reply_tx, reply_rx) = mpsc::channel();
    let call = Call {
        method: request.method.clone(),
        params: request.params.clone(),
        principal,
        reply: reply_tx,
    };
    shared.queued.fetch_add(1, Ordering::Relaxed);
    let sent = shared.tx.send(call);
    let result = if sent.is_err() {
        Err(RpcError::new("unavailable", "the app is shutting down"))
    } else {
        reply_rx
            .recv_timeout(REPLY_TIMEOUT)
            .unwrap_or_else(|_| Err(RpcError::new("busy", "the app did not answer in time")))
    };
    shared.queued.fetch_sub(1, Ordering::Relaxed);
    result
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;
    use crate::ipc::Client;

    /// Serve forwarded calls on a thread, like the app's UI tick does: `echo` returns the params.
    fn app_loop(server: Arc<Server>, stop: Arc<AtomicBool>) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                for call in server.poll(8) {
                    let result = match call.method.as_str() {
                        "status" => Ok(json!({ "version": "test", "who": call.principal.label })),
                        "prompt.send" => Ok(json!({ "queued": call.params["text"] })),
                        _ => Err(RpcError::new("not_implemented", "test app")),
                    };
                    call.reply(result);
                }
                thread::sleep(Duration::from_millis(2));
            }
        })
    }

    struct Fixture {
        data: lumen_core::testutil::TestDir,
        server: Arc<Server>,
        stop: Arc<AtomicBool>,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl Fixture {
        fn new(label: &str) -> Self {
            let data = lumen_core::testutil::short_temp_dir();
            let _ = label;
            let server = Arc::new(Server::start(&data, "9.9.9").expect("start"));
            let stop = Arc::new(AtomicBool::new(false));
            let worker = Some(app_loop(server.clone(), stop.clone()));
            Self {
                data,
                server,
                stop,
                worker,
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    #[test]
    fn master_token_calls_reach_the_app_and_hello_lists_methods() {
        let fx = Fixture::new("master");
        let mut client =
            Client::connect_with(&fx.data, &fx.server.tokens().master().expect("master"))
                .expect("connect");
        let hello = client.call("hello", json!({})).expect("hello");
        assert_eq!(hello["app_version"], "9.9.9");
        assert!(
            hello["methods"]
                .as_array()
                .expect("methods")
                .iter()
                .any(|m| m == "prompt.send")
        );
        assert_eq!(
            client.call("status", json!({})).expect("status")["version"],
            "test"
        );
        assert_eq!(
            client
                .call("prompt.send", json!({"text": "hi"}))
                .expect("send")["queued"],
            "hi"
        );
        assert!(Client::is_running(&fx.data));
    }

    #[test]
    fn wrong_tokens_are_refused_and_the_connection_closes_after_repeats() {
        let fx = Fixture::new("auth");
        let mut client = Client::connect_with(&fx.data, &"f".repeat(64)).expect("connect");
        for _ in 0..3 {
            let err = client.call("ping", json!({})).expect_err("denied");
            assert!(matches!(err, PlatformError::Denied(_)), "{err}");
        }
        assert!(
            client.call("ping", json!({})).is_err(),
            "connection closed after three failures"
        );
        let mut none = Client::connect_with(&fx.data, "").expect("connect");
        assert!(none.call("status", json!({})).is_err());
    }

    #[test]
    fn scoped_tokens_only_reach_their_capabilities() {
        let fx = Fixture::new("scoped");
        let (_, secret) = fx
            .server
            .tokens()
            .issue("reader", &[Cap::Read], None, now())
            .expect("issue");
        let mut client = Client::connect_with(&fx.data, &secret).expect("connect");
        assert!(client.call("status", json!({})).is_ok());
        let err = client
            .call("prompt.send", json!({"text": "x"}))
            .expect_err("forbidden");
        assert!(
            matches!(&err, PlatformError::Denied(text) if text.starts_with("forbidden")),
            "{err}"
        );
        let err = client
            .call("tokens.issue", json!({"caps": ["admin"]}))
            .expect_err("no escalation");
        assert!(matches!(err, PlatformError::Denied(_)));
        let err = client.call("nope", json!({})).expect_err("unknown");
        assert!(err.to_string().contains("unknown_method"));
        assert_eq!(
            client.call("hello", json!({})).expect("hello")["token"]["label"],
            "reader"
        );
    }

    #[test]
    fn admin_can_issue_list_and_revoke_tokens_over_the_wire() {
        let fx = Fixture::new("admin");
        let mut admin =
            Client::connect_with(&fx.data, &fx.server.tokens().master().expect("master"))
                .expect("connect");
        let issued = admin
            .call(
                "tokens.issue",
                json!({"label": "mcp", "caps": ["read", "notes"], "ttl_secs": 600}),
            )
            .expect("issue");
        let secret = issued["token"].as_str().expect("secret").to_owned();
        let id = issued["id"].as_str().expect("id").to_owned();
        assert!(
            admin
                .call("tokens.issue", json!({"caps": ["wizard"]}))
                .is_err()
        );
        let listed = admin.call("tokens.list", json!({})).expect("list");
        assert!(
            !listed.to_string().contains(&secret),
            "secrets never listed"
        );
        let mut scoped = Client::connect_with(&fx.data, &secret).expect("connect");
        assert!(scoped.call("status", json!({})).is_ok());
        assert_eq!(
            admin
                .call("tokens.revoke", json!({"id": id}))
                .expect("revoke")["revoked"],
            true
        );
        assert!(scoped.call("status", json!({})).is_err());
    }

    #[test]
    fn oversized_and_malformed_lines_get_errors_not_crashes() {
        let fx = Fixture::new("bad");
        let endpoint = Endpoint::read(&fx.data).expect("endpoint");
        let mut stream = endpoint.connect(Duration::from_secs(2)).expect("connect");
        stream.write_all(b"this is not json\n").expect("write");
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        let mut line = String::new();
        reader.read_line(&mut line).expect("read");
        assert!(line.contains("parse_error"), "{line}");
        let mut big = vec![b'a'; MAX_LINE + 10];
        big.push(b'\n');
        let _ = stream.write_all(&big);
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        assert!(!line.contains("\"ok\":true"));
    }

    #[test]
    fn a_second_server_for_the_same_data_dir_is_refused_and_drop_cleans_up() {
        let fx = Fixture::new("single");
        assert!(Server::start(&fx.data, "1.0.0").is_err());
        let data = fx.data.to_path_buf();
        let runtime = endpoint::runtime_dir(&data);
        drop(fx);
        assert!(Endpoint::read(&data).is_none());
        assert!(!runtime.join("ipc.sock").exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_socket_is_owner_only_and_long_paths_fall_back_to_loopback_tcp() {
        use std::os::unix::fs::PermissionsExt;
        let fx = Fixture::new("perm");
        let Transport::Unix(path) = &fx.server.endpoint().transport else {
            panic!("short data dir should use a unix socket");
        };
        assert_eq!(
            std::fs::metadata(path).expect("meta").permissions().mode() & 0o077,
            0
        );
        let long = lumen_core::testutil::temp_dir("ipc-long")
            .join("a".repeat(90))
            .join("b".repeat(30));
        std::fs::create_dir_all(&long).expect("dirs");
        let server = Server::start(&long, "1.0.0").expect("start");
        assert!(
            matches!(server.endpoint().transport, Transport::Tcp(addr) if addr.ip().is_loopback())
        );
        let mut client = Client::connect_with(&long, &server.tokens().master().expect("master"))
            .expect("connect");
        assert_eq!(client.call("ping", json!({})).expect("ping")["pong"], true);
    }
}
