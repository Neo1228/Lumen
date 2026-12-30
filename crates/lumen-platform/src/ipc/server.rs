//! The endpoint server. Connection threads authenticate and capability-check each request, answer
//! the endpoint-local methods themselves and hand everything else to the app as a [`Call`]; the
//! app's UI thread drains calls from [`Server::poll`] and answers them, so app state is only ever
//! touched on its own thread.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

#[cfg(unix)]
use super::endpoint::MAX_SOCKET_PATH;
use super::endpoint::{self, Endpoint, Stream, Transport};
use super::protocol::{self, Cap, EVENT_TOPICS, MAX_LINE, PROTOCOL, Request, Response, RpcError};
use super::token::{Principal, TokenStore};
use crate::error::{PlatformError, Result};

/// How long a connection waits for the app to answer a forwarded call.
pub(super) const REPLY_TIMEOUT: Duration = Duration::from_secs(60);
/// An idle connection is closed after this long.
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
/// Failed authentications tolerated on one connection.
const MAX_AUTH_FAILURES: u32 = 3;
/// Calls queued for the app before new ones are refused as busy.
const QUEUE_LIMIT: usize = 64;
/// Events queued per subscriber; a subscriber that falls this far behind is dropped.
const EVENT_QUEUE: usize = 64;
/// Connections served at once; further ones are closed at accept.
const MAX_CONNECTIONS: u32 = 64;
/// A connection must send its first request within this time.
const PREAUTH_TIMEOUT: Duration = Duration::from_secs(10);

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
    shared: Shared,
}

/// One connection subscribed to push events.
struct Subscriber {
    id: u64,
    /// Lines for the subscriber's writer thread; the UI thread never touches the socket.
    queue: SyncSender<Arc<str>>,
    /// Empty means every topic.
    topics: Vec<String>,
}

/// A thread that writes queued event lines to one connection, so a client that stops reading
/// stalls only its own thread.
fn spawn_event_writer(writer: Arc<Mutex<Stream>>) -> Option<SyncSender<Arc<str>>> {
    let (queue, lines) = mpsc::sync_channel::<Arc<str>>(EVENT_QUEUE);
    std::thread::Builder::new()
        .name("ipc-events".to_owned())
        .spawn(move || {
            for line in lines {
                if !write_text(&writer, &line) {
                    break;
                }
            }
        })
        .ok()?;
    Some(queue)
}

#[derive(Clone)]
struct Shared {
    tokens: TokenStore,
    tx: Sender<Call>,
    queued: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    app_version: String,
    failures: Arc<Mutex<(Instant, u32)>>,
    subscribers: Arc<Mutex<Vec<Subscriber>>>,
    connections: Arc<AtomicU32>,
    next_subscriber: Arc<AtomicU32>,
    last_events: Arc<Mutex<std::collections::HashMap<String, Value>>>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared")
            .field("app_version", &self.app_version)
            .finish_non_exhaustive()
    }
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
            subscribers: Arc::new(Mutex::new(Vec::new())),
            connections: Arc::new(AtomicU32::new(0)),
            next_subscriber: Arc::new(AtomicU32::new(1)),
            last_events: Arc::new(Mutex::new(std::collections::HashMap::new())),
        };
        let transport = Self::listen(&runtime, &shared)?;
        let endpoint = Endpoint {
            transport,
            pid: std::process::id(),
            version: app_version.to_owned(),
            channel: option_env!("LUMEN_CHANNEL").unwrap_or("dev").to_owned(),
            commit: option_env!("LUMEN_COMMIT").unwrap_or("").to_owned(),
        };
        endpoint.write(data_dir)?;
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            endpoint,
            calls: Mutex::new(rx),
            stop,
            tokens,
            shared,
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

    /// Push an event to every subscribed connection (and remember it as the latest snapshot for
    /// that topic so a new subscriber gets current state). The event is queued for each
    /// subscriber's writer thread and never written here, so this returns at once; a subscriber
    /// whose queue is full or whose connection failed is dropped. Returns how many subscribers
    /// had the event queued.
    pub fn publish(&self, topic: &str, data: Value) -> usize {
        if let Ok(mut last) = self.shared.last_events.lock() {
            last.insert(topic.to_owned(), data.clone());
        }
        let line: Arc<str> = Arc::from(
            format!(
                "{}\n",
                json!({
                    "event": topic,
                    "data": data,
                    "time": now(),
                })
            )
            .as_str(),
        );
        let mut delivered = 0;
        let mut subscribers = match self.shared.subscribers.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        subscribers.retain(|subscriber| {
            if !subscriber.topics.is_empty() && !subscriber.topics.iter().any(|t| t == topic) {
                return true;
            }
            match subscriber.queue.try_send(Arc::clone(&line)) {
                Ok(()) => {
                    delivered += 1;
                    true
                }
                Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
            }
        });
        delivered
    }

    /* publish-end */

    /// Up to `max` calls waiting for the app, without blocking.
    pub fn poll(&self, max: usize) -> Vec<Call> {
        let calls = self
            .calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let taken: Vec<Call> = calls.try_iter().take(max).collect();
        // Several calls may have shared one wake: ask for another tick while the batch is full.
        if !taken.is_empty() && taken.len() == max {
            lumen_core::jobs::notify_completion();
        }
        taken
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.endpoint.connect(Duration::from_millis(200));
        self.endpoint.remove(&self.data_dir);
    }
}

/// Releases a connection slot when the connection thread ends (or never starts).
struct ConnectionSlot(Arc<AtomicU32>);

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn spawn_connection(stream: Stream, shared: Shared) {
    if shared.connections.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
        shared.connections.fetch_sub(1, Ordering::SeqCst);
        return;
    }
    let slot = ConnectionSlot(Arc::clone(&shared.connections));
    let _ = std::thread::Builder::new()
        .name("ipc-conn".to_owned())
        .spawn(move || {
            let _slot = slot;
            serve_connection(stream, &shared);
        });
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

fn write_text(writer: &Mutex<Stream>, text: &str) -> bool {
    let mut stream = match writer.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    stream
        .write_all(text.as_bytes())
        .and_then(|()| stream.flush())
        .is_ok()
}

fn write_response(writer: &Mutex<Stream>, response: &Response) -> bool {
    let Ok(mut text) = serde_json::to_string(response) else {
        return false;
    };
    text.push('\n');
    write_text(writer, &text)
}

/// Validate `{topics?: [string]}`; empty means every topic.
fn event_topics(params: &Value) -> std::result::Result<Vec<String>, RpcError> {
    let Some(list) = params.get("topics") else {
        return Ok(Vec::new());
    };
    let list = list
        .as_array()
        .ok_or_else(|| RpcError::invalid("topics must be a list of event topic names"))?;
    let mut topics = Vec::new();
    for entry in list {
        let name = entry
            .as_str()
            .ok_or_else(|| RpcError::invalid("topics must be a list of event topic names"))?;
        if !EVENT_TOPICS.contains(&name) {
            return Err(RpcError::invalid(format!(
                "unknown event topic {name:?}; valid: {}",
                EVENT_TOPICS.join(", ")
            )));
        }
        if !topics.iter().any(|topic| topic == name) {
            topics.push(name.to_owned());
        }
    }
    Ok(topics)
}

fn serve_connection(stream: Stream, shared: &Shared) {
    let Ok(writer) = stream.try_clone() else {
        return;
    };
    let writer = Arc::new(Mutex::new(writer));
    let _ = stream.set_timeouts(Some(PREAUTH_TIMEOUT));
    let mut reader = BufReader::new(stream);
    let mut settled = false;
    let mut auth_failures = 0;
    let mut subscription: Option<u64> = None;
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            break;
        }
        let line = match read_line(&mut reader) {
            None | Some(Err(_)) => break,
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
                if !write_response(&writer, &response) {
                    break;
                }
                continue;
            }
        };
        let id = request.id.clone();
        let method_name = request.method.clone();
        let params = request.params.clone();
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
        if response.ok && method_name == "events.subscribe" {
            let topics = event_topics(&params).unwrap_or_default();
            let sub_id = u64::from(shared.next_subscriber.fetch_add(1, Ordering::Relaxed));
            if let Some(previous) = subscription.take()
                && let Ok(mut subscribers) = shared.subscribers.lock()
            {
                subscribers.retain(|sub| sub.id != previous);
            }
            let mut subscribers = match shared.subscribers.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            // Replay the latest snapshot of each requested topic to the new subscriber.
            if let Ok(last) = shared.last_events.lock() {
                let mut replay: Vec<(&String, &Value)> = last
                    .iter()
                    .filter(|(topic, _)| {
                        topics.is_empty() || topics.iter().any(|wanted| wanted == *topic)
                    })
                    .collect();
                replay.sort_by_key(|(topic, _)| *topic);
                let mut lines = String::new();
                for (topic, data) in replay {
                    lines.push_str(
                        &json!({ "event": topic, "data": data, "time": now() }).to_string(),
                    );
                    lines.push('\n');
                }
                if !lines.is_empty() {
                    let mut stream = match writer.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    let _ = stream
                        .write_all(lines.as_bytes())
                        .and_then(|()| stream.flush());
                }
            }
            if let Some(queue) = spawn_event_writer(writer.clone()) {
                subscribers.push(Subscriber {
                    id: sub_id,
                    queue,
                    topics,
                });
                subscription = Some(sub_id);
            }
            drop(subscribers);
        } else if response.ok && method_name == "events.unsubscribe" {
            let topics = event_topics(&params).unwrap_or_default();
            if let Some(sub_id) = subscription
                && let Ok(mut subscribers) = shared.subscribers.lock()
                && let Some(sub) = subscribers.iter_mut().find(|sub| sub.id == sub_id)
            {
                if topics.is_empty() {
                    sub.topics = vec!["-".to_owned()];
                } else {
                    sub.topics.retain(|topic| !topics.contains(topic));
                }
            }
        }
        if response.ok && !settled {
            settled = true;
            let _ = reader.get_ref().set_timeouts(Some(IDLE_TIMEOUT));
        }
        if !write_response(&writer, &response) || auth_failures >= MAX_AUTH_FAILURES {
            break;
        }
    }
    if let Some(sub_id) = subscription
        && let Ok(mut subscribers) = shared.subscribers.lock()
    {
        subscribers.retain(|sub| sub.id != sub_id);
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
        "events.subscribe" => {
            let topics = event_topics(&request.params)?;
            Ok(json!({ "subscribed": topics, "available": EVENT_TOPICS }))
        }
        "events.unsubscribe" => {
            let topics = event_topics(&request.params)?;
            Ok(json!({ "unsubscribed": topics }))
        }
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
        "tokens.list" => Ok(json!({
            "tokens": shared.tokens.list(now()).iter().map(super::token::Scoped::public_json).collect::<Vec<_>>(),
        })),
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
    lumen_core::jobs::notify_completion();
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
        data: lumen_common::testutil::TestDir,
        server: Arc<Server>,
        stop: Arc<AtomicBool>,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl Fixture {
        fn new(label: &str) -> Self {
            let data = lumen_common::testutil::short_temp_dir();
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
        let long = lumen_common::testutil::temp_dir("ipc-long")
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

    #[test]
    fn publish_never_blocks_on_a_subscriber_that_stops_reading() {
        let fx = Fixture::new("slow-subscriber");
        let mut client =
            Client::connect_with(&fx.data, &fx.server.tokens().master().expect("master"))
                .expect("connect");
        client
            .call("events.subscribe", json!({"topics": ["sessions"]}))
            .expect("subscribe");
        // The client never reads again; fill far past any socket buffer.
        let payload = json!({ "blob": "x".repeat(4096) });
        let started = Instant::now();
        for _ in 0..10_000 {
            fx.server.publish("sessions", payload.clone());
        }
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "publish blocked for {:?}",
            started.elapsed()
        );
        assert_eq!(
            fx.server.publish("sessions", payload),
            0,
            "slow subscriber dropped"
        );
    }

    #[test]
    fn a_subscribed_client_receives_pushed_events_and_rejects_unknown_topics() {
        let fx = Fixture::new("events");
        let mut client =
            Client::connect_with(&fx.data, &fx.server.tokens().master().expect("master"))
                .expect("connect");
        let bad = client
            .call("events.subscribe", json!({"topics": ["nope"]}))
            .unwrap_err();
        assert!(bad.to_string().contains("unknown event topic"), "{bad}");
        let subscribed = client
            .call("events.subscribe", json!({"topics": ["sessions"]}))
            .expect("subscribe");
        assert_eq!(subscribed["subscribed"], json!(["sessions"]));
        // A published event is written by the subscriber's own thread; it reaches the client
        // buffered ahead of one of the next responses.
        assert_eq!(fx.server.publish("sessions", json!({"id": "s1"})), 1);
        assert_eq!(fx.server.publish("status", json!({"ok": true})), 0);
        let mut events = Vec::new();
        for _ in 0..200 {
            let pong = client.call("ping", json!({})).expect("ping");
            assert_eq!(pong["pong"], true);
            events.extend(client.take_events());
            if !events.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["event"], "sessions");
        assert_eq!(events[0]["data"]["id"], "s1");
    }
}
