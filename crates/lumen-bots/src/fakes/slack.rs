//! Fake Slack: Web API (`auth.test`, `apps.connections.open`, `chat.postMessage`) and a Socket
//! Mode websocket speaking `hello`, `events_api`, `slash_commands`, acks and `disconnect`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::http::{FakeHttp, HttpRequest, HttpResponse};
use super::ws::FakeWs;

/// A `chat.postMessage` the bot made.
#[derive(Clone, Debug, PartialEq)]
pub struct Posted {
    pub channel: String,
    pub text: String,
    pub thread_ts: Option<String>,
}

#[derive(Default)]
struct State {
    outbound: VecDeque<Value>,
    acks: Vec<Value>,
    posted: Vec<Posted>,
    open_calls: usize,
    hellos: usize,
    open_failures: VecDeque<(u16, Value)>,
    post_failures: VecDeque<(u16, Value, Option<String>)>,
    envelope_counter: u64,
}

/// The fake service.
pub struct FakeSlack {
    http: FakeHttp,
    ws: FakeWs,
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for FakeSlack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeSlack").finish_non_exhaustive()
    }
}

impl FakeSlack {
    /// Start a fake that accepts app token `app_token` and bot token `bot_token`; the bot user is `UBOT`.
    #[must_use]
    pub fn start(app_token: &str, bot_token: &str) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        let ws = FakeWs::start(move |mut conn, _index| {
            let hello = json!({"type": "hello", "num_connections": 1, "connection_info": {"app_id": "A1"},
                "debug_info": {"host": "fake", "approximate_connection_time": 3600}});
            if conn.send_text(&hello.to_string()).is_err() {
                return;
            }
            if let Ok(mut state) = shared.lock() {
                state.hellos += 1;
            }
            loop {
                let next = shared.lock().ok().and_then(|mut s| s.outbound.pop_front());
                if let Some(frame) = next {
                    let closing = frame.get("type").and_then(Value::as_str) == Some("disconnect");
                    if conn.send_text(&frame.to_string()).is_err() || closing {
                        if closing {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        return;
                    }
                }
                match conn.recv_timeout(Duration::from_millis(15)) {
                    Ok(Some(text)) => {
                        if let (Ok(value), Ok(mut s)) =
                            (serde_json::from_str::<Value>(&text), shared.lock())
                        {
                            s.acks.push(value);
                        }
                    }
                    Ok(None) => {}
                    Err(_) => return,
                }
            }
        });
        let (shared, ws_url) = (state.clone(), ws.url());
        let (app, bot) = (app_token.to_owned(), bot_token.to_owned());
        let http = FakeHttp::start(move |request| handle(request, &shared, &ws_url, &app, &bot));
        Self { http, ws, state }
    }

    /// The API base to put in the connector's endpoint.
    #[must_use]
    pub fn url(&self) -> String {
        self.http.url()
    }

    fn envelope(&self, kind: &str, payload: &Value, event_id: Option<&str>) {
        if let Ok(mut state) = self.state.lock() {
            state.envelope_counter += 1;
            let mut payload = payload.clone();
            if let Some(id) = event_id {
                payload["event_id"] = Value::String(id.to_owned());
            }
            let frame = json!({"type": kind, "envelope_id": format!("env-{}", state.envelope_counter), "accepts_response_payload": false, "payload": payload});
            state.outbound.push_back(frame);
        }
    }

    /// Queue an `app_mention` in `channel` from `user`.
    pub fn push_mention(&self, channel: &str, user: &str, text: &str, event_id: &str) {
        let payload = json!({"type": "event_callback", "team_id": "T1", "event": {"type": "app_mention", "user": user,
            "text": format!("<@UBOT> {text}"), "ts": "1700000000.000100", "channel": channel}});
        self.envelope("events_api", &payload, Some(event_id));
    }

    /// Queue a direct message.
    pub fn push_dm(&self, channel: &str, user: &str, text: &str, event_id: &str) {
        let payload = json!({"type": "event_callback", "team_id": "T1", "event": {"type": "message", "channel_type": "im", "user": user,
            "text": text, "ts": "1700000001.000200", "channel": channel}});
        self.envelope("events_api", &payload, Some(event_id));
    }

    /// Queue a slash command.
    pub fn push_slash(&self, channel: &str, user: &str, command: &str, text: &str) {
        let payload = json!({"token": "x", "team_id": "T1", "channel_id": channel, "user_id": user, "user_name": "tester",
            "command": command, "text": text, "trigger_id": "trig-1"});
        self.envelope("slash_commands", &payload, None);
    }

    /// Ask the client to reconnect (`refresh_requested`) and drop the socket.
    pub fn refresh(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.outbound.push_back(json!({"type": "disconnect", "reason": "refresh_requested", "debug_info": {"host": "fake"}}));
        }
    }

    /// Make the next `apps.connections.open` answer with this status and body (once).
    pub fn fail_next_open(&self, status: u16, body: &Value) {
        if let Ok(mut state) = self.state.lock() {
            state.open_failures.push_back((status, body.clone()));
        }
    }

    /// Make the next `chat.postMessage` answer with this status, body and `Retry-After` (once).
    pub fn fail_next_post(&self, status: u16, body: &Value, retry_after: Option<&str>) {
        if let Ok(mut state) = self.state.lock() {
            state
                .post_failures
                .push_back((status, body.clone(), retry_after.map(str::to_owned)));
        }
    }

    /// Acknowledgements the client sent, in order.
    #[must_use]
    pub fn acks(&self) -> Vec<Value> {
        self.state
            .lock()
            .map(|s| s.acks.clone())
            .unwrap_or_default()
    }

    /// Messages the bot posted.
    #[must_use]
    pub fn posted(&self) -> Vec<Posted> {
        self.state
            .lock()
            .map(|s| s.posted.clone())
            .unwrap_or_default()
    }

    /// How many times a socket URL was requested.
    #[must_use]
    pub fn open_calls(&self) -> usize {
        self.state.lock().map(|s| s.open_calls).unwrap_or_default()
    }

    /// How many websocket connections were accepted.
    #[must_use]
    pub fn connections(&self) -> usize {
        self.ws.connections()
    }

    /// How many websocket sessions reached the `hello` handshake (safe point to push events).
    #[must_use]
    pub fn hellos(&self) -> usize {
        self.state.lock().map(|s| s.hellos).unwrap_or_default()
    }

    /// All raw HTTP requests.
    #[must_use]
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.http.requests()
    }
}

fn handle(
    request: &HttpRequest,
    shared: &Mutex<State>,
    ws_url: &str,
    app: &str,
    bot: &str,
) -> HttpResponse {
    let bearer = request
        .header("authorization")
        .unwrap_or_default()
        .trim_start_matches("Bearer ")
        .to_owned();
    let reject = || HttpResponse::json(&json!({"ok": false, "error": "invalid_auth"}));
    match request.path.as_str() {
        "/api/auth.test" if bearer == bot => HttpResponse::json(
            &json!({"ok": true, "user_id": "UBOT", "user": "fakebot", "team": "Fake Team", "team_id": "T1"}),
        ),
        "/api/apps.connections.open" if bearer == app => {
            let mut state = match shared.lock() {
                Ok(state) => state,
                Err(_) => return reject(),
            };
            state.open_calls += 1;
            if let Some((status, body)) = state.open_failures.pop_front() {
                return HttpResponse::status_json(status, &body);
            }
            HttpResponse::json(&json!({"ok": true, "url": ws_url}))
        }
        "/api/chat.postMessage" if bearer == bot => {
            let body = request.json();
            let mut state = match shared.lock() {
                Ok(state) => state,
                Err(_) => return reject(),
            };
            if let Some((status, payload, retry)) = state.post_failures.pop_front() {
                let response = HttpResponse::status_json(status, &payload);
                return match retry {
                    Some(value) => response.with_header("Retry-After", &value),
                    None => response,
                };
            }
            state.posted.push(Posted {
                channel: body
                    .get("channel")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                text: body
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                thread_ts: body
                    .get("thread_ts")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            });
            HttpResponse::json(&json!({"ok": true, "ts": "1700000002.000300"}))
        }
        "/api/auth.test" | "/api/apps.connections.open" | "/api/chat.postMessage" => reject(),
        _ => HttpResponse::status_json(404, &json!({"ok": false, "error": "unknown_method"})),
    }
}
