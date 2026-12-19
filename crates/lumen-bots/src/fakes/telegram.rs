//! Fake Telegram Bot API: `getMe`, `getUpdates` (long poll with offset), `sendMessage`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::http::{FakeHttp, HttpRequest, HttpResponse};

/// A message the bot sent.
#[derive(Clone, Debug, PartialEq)]
pub struct SentMessage {
    pub chat_id: i64,
    pub text: String,
    pub reply_to: Option<i64>,
}

#[derive(Default)]
struct State {
    updates: Vec<Value>,
    next_update_id: i64,
    failures: VecDeque<(u16, Value)>,
    sent: Vec<SentMessage>,
    update_requests: Vec<Value>,
    send_failures: VecDeque<(u16, Value)>,
}

/// The fake service.
#[derive(Debug)]
pub struct FakeTelegram {
    http: FakeHttp,
    state: Arc<Mutex<State>>,
    token: String,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State").finish_non_exhaustive()
    }
}

impl FakeTelegram {
    /// Start a fake that accepts only `token`; the bot is `@fake_bot` with id 777.
    #[must_use]
    pub fn start(token: &str) -> Self {
        let state = Arc::new(Mutex::new(State {
            next_update_id: 100,
            ..State::default()
        }));
        let (shared, expected) = (state.clone(), token.to_owned());
        let http = FakeHttp::start(move |request| handle(request, &shared, &expected));
        Self {
            http,
            state,
            token: token.to_owned(),
        }
    }

    /// The API base to put in the connector's endpoint.
    #[must_use]
    pub fn url(&self) -> String {
        self.http.url()
    }

    /// The accepted token.
    #[must_use]
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Queue a text message from `user` in `chat` (`chat_type` is `private` or `supergroup`).
    pub fn push_message(&self, chat: i64, user: i64, chat_type: &str, text: &str) {
        self.push_raw(|id| {
            json!({"update_id": id, "message": {"message_id": id + 1000, "from": {"id": user, "is_bot": false, "first_name": "Tester", "username": "tester"},
                "chat": {"id": chat, "type": chat_type}, "date": 1_700_000_000, "text": text}})
        });
    }

    /// Queue an update built from the next update id.
    pub fn push_raw(&self, build: impl FnOnce(i64) -> Value) {
        if let Ok(mut state) = self.state.lock() {
            let id = state.next_update_id;
            state.next_update_id += 1;
            state.updates.push(build(id));
        }
    }

    /// Make the next `getUpdates` answer with this status and body (once).
    pub fn fail_next_poll(&self, status: u16, body: &Value) {
        if let Ok(mut state) = self.state.lock() {
            state.failures.push_back((status, body.clone()));
        }
    }

    /// Make the next `sendMessage` answer with this status and body (once).
    pub fn fail_next_send(&self, status: u16, body: &Value) {
        if let Ok(mut state) = self.state.lock() {
            state.send_failures.push_back((status, body.clone()));
        }
    }

    /// Messages the bot sent, in order.
    #[must_use]
    pub fn sent(&self) -> Vec<SentMessage> {
        self.state
            .lock()
            .map(|s| s.sent.clone())
            .unwrap_or_default()
    }

    /// The bodies of every `getUpdates` call.
    #[must_use]
    pub fn poll_bodies(&self) -> Vec<Value> {
        self.state
            .lock()
            .map(|s| s.update_requests.clone())
            .unwrap_or_default()
    }

    /// All raw HTTP requests.
    #[must_use]
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.http.requests()
    }
}

fn error(status: u16, description: &str) -> HttpResponse {
    HttpResponse::status_json(
        status,
        &json!({"ok": false, "error_code": status, "description": description}),
    )
}

fn handle(request: &HttpRequest, shared: &Mutex<State>, token: &str) -> HttpResponse {
    let Some(rest) = request.path.strip_prefix("/bot") else {
        return error(404, "Not Found");
    };
    let Some((given, method)) = rest.split_once('/') else {
        return error(404, "Not Found");
    };
    if given != token {
        return error(401, "Unauthorized");
    }
    let body = request.json();
    match method {
        "getMe" => HttpResponse::json(
            &json!({"ok": true, "result": {"id": 777, "is_bot": true, "first_name": "Fake", "username": "fake_bot"}}),
        ),
        "getUpdates" => {
            if let Ok(mut state) = shared.lock() {
                state.update_requests.push(body.clone());
                if let Some((status, payload)) = state.failures.pop_front() {
                    return HttpResponse::status_json(status, &payload);
                }
            }
            let offset = body.get("offset").and_then(Value::as_i64).unwrap_or(0);
            let wait = Duration::from_secs(
                body.get("timeout")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(2),
            );
            let end = Instant::now() + wait;
            loop {
                let ready: Vec<Value> = shared
                    .lock()
                    .map(|mut state| {
                        state.updates.retain(|u| {
                            u.get("update_id").and_then(Value::as_i64).unwrap_or(0) >= offset
                        });
                        state.updates.clone()
                    })
                    .unwrap_or_default();
                if !ready.is_empty() || Instant::now() >= end {
                    return HttpResponse::json(&json!({"ok": true, "result": ready}));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        "sendMessage" => {
            if let Ok(mut state) = shared.lock() {
                if let Some((status, payload)) = state.send_failures.pop_front() {
                    return HttpResponse::status_json(status, &payload);
                }
                state.sent.push(SentMessage {
                    chat_id: body
                        .get("chat_id")
                        .and_then(Value::as_i64)
                        .unwrap_or_default(),
                    text: body
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    reply_to: body
                        .pointer("/reply_parameters/message_id")
                        .and_then(Value::as_i64),
                });
            }
            HttpResponse::json(&json!({"ok": true, "result": {"message_id": 1}}))
        }
        _ => error(404, "Not Found: method not found"),
    }
}
