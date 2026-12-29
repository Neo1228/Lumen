//! Fake Discord: REST (`/gateway/bot`, `/users/@me`, create and list messages) and a Gateway
//! websocket speaking Hello, heartbeats with ACK, Identify, Resume, READY, MESSAGE_CREATE and
//! close codes.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::http::{FakeHttp, HttpRequest, HttpResponse};
use super::ws::FakeWs;

/// Snowflake timestamps count from 2015-01-01
/// (<https://discord.com/developers/docs/reference#snowflakes>, accessed 2026-12-29).
const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;

/// A message the bot created through REST.
#[derive(Clone, Debug, PartialEq)]
pub struct Created {
    pub channel: String,
    pub content: String,
    pub reply_to: Option<String>,
}

/// What the gateway should do next on the live connection.
#[derive(Clone, Debug)]
enum Command {
    Dispatch(Value),
    Reconnect,
    Close,
}

#[derive(Default)]
struct State {
    commands: VecDeque<Command>,
    /// Frames the client sent: (connection index, parsed frame).
    received: Vec<(usize, Value)>,
    created: Vec<Created>,
    create_failures: VecDeque<(u16, Value)>,
    /// Every message of every channel, as REST lists them (no `guild_id`).
    history: Vec<Value>,
    posted: u64,
    history_failures: usize,
    seq: u64,
    session_valid: bool,
    ack_heartbeats: bool,
}

/// The fake service.
pub struct FakeDiscord {
    http: FakeHttp,
    ws: FakeWs,
    state: Arc<Mutex<State>>,
    interval_ms: u64,
}

impl std::fmt::Debug for FakeDiscord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeDiscord").finish_non_exhaustive()
    }
}

impl FakeDiscord {
    /// Start a fake that accepts bot token `token`, with a heartbeat interval of `interval_ms`.
    /// The bot user is `BOT1` named `fakebot`.
    #[must_use]
    pub fn start(token: &str, interval_ms: u64) -> Self {
        let state = Arc::new(Mutex::new(State {
            ack_heartbeats: true,
            ..State::default()
        }));
        let (shared, expected) = (state.clone(), token.to_owned());
        let resume_url = Arc::new(Mutex::new(String::new()));
        let cell = resume_url.clone();
        let ws = FakeWs::start(move |conn, index| {
            gateway(conn, index, &shared, &expected, interval_ms, &cell)
        });
        if let Ok(mut url) = resume_url.lock() {
            url.clone_from(&ws.url());
        }
        let (shared, ws_url, expected) = (state.clone(), ws.url(), token.to_owned());
        let http = FakeHttp::start(move |request| rest(request, &shared, &ws_url, &expected));
        Self {
            http,
            ws,
            state,
            interval_ms,
        }
    }

    /// The REST base to put in the connector's endpoint.
    #[must_use]
    pub fn url(&self) -> String {
        self.http.url()
    }

    /// The heartbeat interval announced in Hello.
    #[must_use]
    pub const fn interval_ms(&self) -> u64 {
        self.interval_ms
    }

    fn queue(&self, command: Command) {
        if let Ok(mut state) = self.state.lock() {
            state.commands.push_back(command);
        }
    }

    /// Dispatch a `MESSAGE_CREATE` (in a guild channel when `guild`); `mention` adds the bot to
    /// `mentions`. The message is also listed in the channel's history.
    pub fn push_message(
        &self,
        channel: &str,
        user: &str,
        content: &str,
        mention: bool,
        guild: bool,
    ) {
        let mut d = self.store(channel, user, content, mention, Duration::ZERO);
        if guild {
            d["guild_id"] = json!("G1");
        }
        self.queue(Command::Dispatch(json!({"t": "MESSAGE_CREATE", "d": d})));
    }

    /// A message posted `age` ago that the gateway never dispatched: only the channel history
    /// has it. The user `BOT1` posts as the bot itself.
    pub fn miss_message(&self, channel: &str, user: &str, content: &str, age: Duration) {
        self.store(channel, user, content, false, age);
    }

    fn store(
        &self,
        channel: &str,
        user: &str,
        content: &str,
        mention: bool,
        age: Duration,
    ) -> Value {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let millis = u64::try_from(now.saturating_sub(age).as_millis()).unwrap_or_default();
        let Ok(mut state) = self.state.lock() else {
            return Value::Null;
        };
        state.posted += 1;
        let id = (millis.saturating_sub(DISCORD_EPOCH_MS) << 22) | state.posted;
        let mut d = json!({"id": id.to_string(), "channel_id": channel, "content": content,
            "author": {"id": user, "username": "tester", "bot": user == "BOT1"}, "mentions": []});
        if mention {
            d["mentions"] = json!([{"id": "BOT1", "username": "fakebot"}]);
            d["content"] = json!(format!("<@BOT1> {content}"));
        }
        state.history.push(d.clone());
        d
    }

    /// Answer the next `times` history listings with a server error.
    pub fn fail_history(&self, times: usize) {
        if let Ok(mut state) = self.state.lock() {
            state.history_failures = times;
        }
    }

    /// Cut the live gateway connection; the session stays resumable.
    pub fn disconnect(&self) {
        self.queue(Command::Close);
    }

    /// Let the session expire: the next Resume is refused and the client identifies again.
    pub fn expire_session(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.session_valid = false;
        }
    }

    /// Send a Reconnect (op 7).
    pub fn reconnect(&self) {
        self.queue(Command::Reconnect);
    }

    /// Messages the bot created.
    #[must_use]
    pub fn created(&self) -> Vec<Created> {
        self.state
            .lock()
            .map(|s| s.created.clone())
            .unwrap_or_default()
    }

    /// Websocket connections accepted so far.
    #[must_use]
    pub fn connections(&self) -> usize {
        self.ws.connections()
    }

    /// All raw HTTP requests.
    #[must_use]
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.http.requests()
    }
}

fn rest(request: &HttpRequest, shared: &Mutex<State>, ws_url: &str, token: &str) -> HttpResponse {
    if request.header("authorization") != Some(&format!("Bot {token}")) {
        return HttpResponse::status_json(401, &json!({"message": "401: Unauthorized", "code": 0}));
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/gateway/bot") => HttpResponse::json(&json!({"url": ws_url, "shards": 1,
            "session_start_limit": {"total": 1000, "remaining": 999, "reset_after": 1000, "max_concurrency": 1}})),
        ("GET", "/users/@me") => {
            HttpResponse::json(&json!({"id": "BOT1", "username": "fakebot", "bot": true}))
        }
        ("POST", path) if path.starts_with("/channels/") && path.ends_with("/messages") => {
            let channel = path
                .trim_start_matches("/channels/")
                .trim_end_matches("/messages")
                .to_owned();
            let body = request.json();
            let Ok(mut state) = shared.lock() else {
                return HttpResponse::status_json(500, &json!({"message": "lock"}));
            };
            if let Some((status, payload)) = state.create_failures.pop_front() {
                return HttpResponse::status_json(status, &payload);
            }
            state.created.push(Created {
                channel,
                content: body
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                reply_to: body
                    .pointer("/message_reference/message_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            });
            HttpResponse::json(&json!({"id": "created-1"}))
        }
        ("GET", path) if path.starts_with("/channels/") && path.ends_with("/messages") => {
            let channel = path
                .trim_start_matches("/channels/")
                .trim_end_matches("/messages");
            list_messages(shared, channel, &request.query)
        }
        _ => HttpResponse::status_json(404, &json!({"message": "404: Not Found", "code": 0})),
    }
}

/// Listed newest first: with `after`, the oldest `limit` messages newer than it; otherwise the
/// newest `limit` ones, older than `before` when given.
fn list_messages(shared: &Mutex<State>, channel: &str, query: &str) -> HttpResponse {
    let param = |name: &str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == name)
            .and_then(|(_, value)| value.parse::<u64>().ok())
    };
    let after = param("after");
    let before = param("before").unwrap_or(u64::MAX);
    let limit = usize::try_from(param("limit").unwrap_or(50).min(100)).unwrap_or(100);
    let id = |m: &Value| {
        m.get("id")
            .and_then(Value::as_str)
            .and_then(|id| id.parse::<u64>().ok())
            .unwrap_or_default()
    };
    let Ok(mut state) = shared.lock() else {
        return HttpResponse::status_json(500, &json!({"message": "lock"}));
    };
    if state.history_failures > 0 {
        state.history_failures -= 1;
        return HttpResponse::status_json(500, &json!({"message": "Internal Server Error"}));
    }
    let mut found: Vec<Value> = state
        .history
        .iter()
        .filter(|m| {
            m.get("channel_id").and_then(Value::as_str) == Some(channel)
                && id(m) > after.unwrap_or(0)
                && id(m) < before
        })
        .cloned()
        .collect();
    found.sort_by_key(&id);
    if after.is_none() {
        found.drain(..found.len().saturating_sub(limit));
    }
    found.truncate(limit);
    found.reverse();
    HttpResponse::json(&Value::Array(found))
}

fn send(conn: &mut lumen_integrations::browser::WsServerConn, value: &Value) -> bool {
    conn.send_text(&value.to_string()).is_ok()
}

fn gateway(
    mut conn: lumen_integrations::browser::WsServerConn,
    index: usize,
    shared: &Mutex<State>,
    token: &str,
    interval_ms: u64,
    resume_url: &Mutex<String>,
) {
    if !send(
        &mut conn,
        &json!({"op": 10, "d": {"heartbeat_interval": interval_ms}}),
    ) {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    // Dispatches wait for a session, as the real gateway's do.
    let mut identified = false;
    while Instant::now() < deadline {
        let command = identified
            .then(|| shared.lock().ok().and_then(|mut s| s.commands.pop_front()))
            .flatten();
        if let Some(command) = command {
            let alive = match command {
                Command::Dispatch(mut frame) => {
                    let seq = shared.lock().map(|mut s| {
                        s.seq += 1;
                        s.seq
                    });
                    frame["op"] = json!(0);
                    frame["s"] = json!(seq.unwrap_or_default());
                    send(&mut conn, &frame)
                }
                Command::Reconnect => send(&mut conn, &json!({"op": 7, "d": null})),
                Command::Close => {
                    let _ = conn.send_close(4000);
                    false
                }
            };
            if !alive {
                return;
            }
        }
        match conn.recv_timeout(Duration::from_millis(10)) {
            Ok(Some(text)) => {
                let Ok(frame) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let op = frame.get("op").and_then(Value::as_u64).unwrap_or_default();
                if let Ok(mut state) = shared.lock() {
                    state.received.push((index, frame.clone()));
                }
                match op {
                    1 => {
                        let ack = shared.lock().map(|s| s.ack_heartbeats).unwrap_or(true);
                        if ack && !send(&mut conn, &json!({"op": 11})) {
                            return;
                        }
                    }
                    2 | 6 => {
                        if frame.pointer("/d/token").and_then(Value::as_str) != Some(token) {
                            let _ = conn.send_close(4004);
                            return;
                        }
                        let (seq, resumable) = shared
                            .lock()
                            .map(|s| (s.seq, s.session_valid))
                            .unwrap_or_default();
                        identified = op == 2 || resumable;
                        if op == 2 {
                            if let Ok(mut state) = shared.lock() {
                                state.session_valid = true;
                            }
                            let ready = json!({"op": 0, "s": seq + 1, "t": "READY", "d": {"v": 10, "session_id": "sess-1",
                                "resume_gateway_url": resume_url.lock().map(|u| u.clone()).unwrap_or_default(), "user": {"id": "BOT1", "username": "fakebot", "bot": true}}});
                            if let Ok(mut state) = shared.lock() {
                                state.seq += 1;
                            }
                            if !send(&mut conn, &ready) {
                                return;
                            }
                        } else if resumable {
                            let resumed = json!({"op": 0, "s": seq + 1, "t": "RESUMED", "d": {}});
                            if let Ok(mut state) = shared.lock() {
                                state.seq += 1;
                            }
                            if !send(&mut conn, &resumed) {
                                return;
                            }
                        } else if !send(&mut conn, &json!({"op": 9, "d": false})) {
                            return;
                        }
                    }
                    _ => {}
                }
            }
            Ok(None) => {}
            Err(_) => return,
        }
    }
}
