//! Fake Discord: REST (`/gateway/bot`, `/users/@me`, create message) and a Gateway websocket
//! speaking Hello, heartbeats with ACK, Identify, Resume, READY, MESSAGE_CREATE and close codes.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::http::{FakeHttp, HttpRequest, HttpResponse};
use super::ws::FakeWs;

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
    Close(u16),
    InvalidSession(bool),
    Reconnect,
}

#[derive(Default)]
struct State {
    commands: VecDeque<Command>,
    /// Frames the client sent: (connection index, parsed frame).
    received: Vec<(usize, Value)>,
    created: Vec<Created>,
    create_failures: VecDeque<(u16, Value)>,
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

    /// Dispatch a `MESSAGE_CREATE` in a guild channel; `mention` adds the bot to `mentions`.
    pub fn push_message(
        &self,
        channel: &str,
        user: &str,
        content: &str,
        mention: bool,
        guild: bool,
    ) {
        let mut d = json!({"id": format!("msg-{}", self.received_count() + 1), "channel_id": channel, "content": content,
            "author": {"id": user, "username": "tester", "bot": false}, "mentions": []});
        if guild {
            d["guild_id"] = json!("G1");
        }
        if mention {
            d["mentions"] = json!([{"id": "BOT1", "username": "fakebot"}]);
            d["content"] = json!(format!("<@BOT1> {content}"));
        }
        self.queue(Command::Dispatch(json!({"t": "MESSAGE_CREATE", "d": d})));
    }

    fn received_count(&self) -> usize {
        self.state
            .lock()
            .map(|s| s.received.len())
            .unwrap_or_default()
    }

    /// Close the live socket with `code`.
    pub fn close_with(&self, code: u16) {
        self.queue(Command::Close(code));
    }

    /// Send an Invalid Session (op 9) with the `resumable` flag.
    pub fn invalid_session(&self, resumable: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.session_valid = resumable;
        }
        self.queue(Command::InvalidSession(resumable));
    }

    /// Send a Reconnect (op 7).
    pub fn reconnect(&self) {
        self.queue(Command::Reconnect);
    }

    /// Stop answering heartbeats with an ACK (a zombie connection).
    pub fn stop_acking(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.ack_heartbeats = false;
        }
    }

    /// Make the next create-message call answer with this status and body (once).
    pub fn fail_next_create(&self, status: u16, body: &Value) {
        if let Ok(mut state) = self.state.lock() {
            state.create_failures.push_back((status, body.clone()));
        }
    }

    /// Opcodes of the frames the client sent, as `(connection, op)`.
    #[must_use]
    pub fn client_ops(&self) -> Vec<(usize, u64)> {
        self.state
            .lock()
            .map(|s| {
                s.received
                    .iter()
                    .map(|(i, f)| (*i, f.get("op").and_then(Value::as_u64).unwrap_or_default()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The first client frame with opcode `op`.
    #[must_use]
    pub fn client_frame(&self, op: u64) -> Option<Value> {
        self.state
            .lock()
            .ok()?
            .received
            .iter()
            .find(|(_, f)| f.get("op").and_then(Value::as_u64) == Some(op))
            .map(|(_, f)| f.clone())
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
        _ => HttpResponse::status_json(404, &json!({"message": "404: Not Found", "code": 0})),
    }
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
    while Instant::now() < deadline {
        let command = shared.lock().ok().and_then(|mut s| s.commands.pop_front());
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
                Command::Close(code) => {
                    let _ = conn.send_close(code);
                    return;
                }
                Command::InvalidSession(resumable) => {
                    send(&mut conn, &json!({"op": 9, "d": resumable}))
                }
                Command::Reconnect => send(&mut conn, &json!({"op": 7, "d": null})),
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
