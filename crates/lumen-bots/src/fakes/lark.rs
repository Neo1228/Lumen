//! Fake Lark/Feishu: the token and bot-info REST calls, `/callback/ws/endpoint`, the IM send and
//! reply calls, and a long-connection websocket speaking protobuf frames with pings, pongs,
//! event fragments and acknowledgements.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::http::{FakeHttp, HttpRequest, HttpResponse};
use super::ws::FakeWs;
use crate::connector::lark_pb::{self, Frame, METHOD_CONTROL, METHOD_DATA};

/// A message the bot sent or replied with.
#[derive(Clone, Debug, PartialEq)]
pub struct LarkSent {
    /// `chat_id` of a plain send, or the message id of a reply.
    pub target: String,
    pub reply: bool,
    pub text: String,
    pub in_thread: bool,
}

#[derive(Default)]
struct State {
    outbound: VecDeque<Vec<u8>>,
    frames: Vec<Frame>,
    sent: Vec<LarkSent>,
    tokens_issued: usize,
    endpoint_calls: usize,
    endpoint_failures: VecDeque<Value>,
    /// Tenant tokens answered with an "expired" code once.
    expire_next_send: bool,
    send_failures: VecDeque<(u16, Value)>,
}

/// The fake service.
pub struct FakeLark {
    http: FakeHttp,
    ws: FakeWs,
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for FakeLark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeLark").finish_non_exhaustive()
    }
}

const SERVICE: i32 = 33;

impl FakeLark {
    /// A fake that accepts `app_id` / `app_secret`; the bot's open id is `ou_bot`.
    #[must_use]
    pub fn start(app_id: &str, app_secret: &str) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        let ws = FakeWs::start(move |mut conn, _| {
            loop {
                let next = shared.lock().ok().and_then(|mut s| s.outbound.pop_front());
                if let Some(bytes) = next
                    && conn.send_binary(&bytes).is_err()
                {
                    return;
                }
                match conn.recv_bytes_timeout(Duration::from_millis(15)) {
                    Ok(Some(bytes)) => {
                        let Ok(frame) = lark_pb::decode(&bytes) else {
                            continue;
                        };
                        let ping =
                            frame.method == METHOD_CONTROL && frame.header("type") == Some("ping");
                        if let Ok(mut s) = shared.lock() {
                            s.frames.push(frame.clone());
                        }
                        if ping {
                            let pong = Frame {
                                service: frame.service,
                                method: METHOD_CONTROL,
                                headers: vec![("type".to_owned(), "pong".to_owned())],
                                payload: Some(br#"{"PingInterval":120}"#.to_vec()),
                                ..Frame::default()
                            };
                            if conn.send_binary(&lark_pb::encode(&pong)).is_err() {
                                return;
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(_) => return,
                }
            }
        });
        let (shared, address) = (state.clone(), format!("{}?service_id={SERVICE}", ws.url()));
        let (id, secret) = (app_id.to_owned(), app_secret.to_owned());
        let http = FakeHttp::start(move |request| handle(request, &shared, &address, &id, &secret));
        Self { http, ws, state }
    }

    /// The API base to put in the connector's endpoint.
    #[must_use]
    pub fn url(&self) -> String {
        self.http.url()
    }

    fn push_envelope(&self, event_id: &str, event: &Value, pieces: usize) {
        let envelope = json!({"schema": "2.0",
            "header": {"event_id": event_id, "event_type": "im.message.receive_v1", "app_id": "cli_fake"},
            "event": event})
        .to_string()
        .into_bytes();
        let pieces = pieces.max(1);
        let size = envelope.len().div_ceil(pieces);
        if let Ok(mut state) = self.state.lock() {
            for (seq, chunk) in envelope.chunks(size).enumerate() {
                let frame = Frame {
                    seq_id: seq as u64 + 1,
                    log_id: 1,
                    service: SERVICE,
                    method: METHOD_DATA,
                    headers: vec![
                        ("type".to_owned(), "event".to_owned()),
                        ("message_id".to_owned(), format!("frame-{event_id}")),
                        ("sum".to_owned(), pieces.to_string()),
                        ("seq".to_owned(), seq.to_string()),
                        ("trace_id".to_owned(), "t1".to_owned()),
                    ],
                    payload: Some(chunk.to_vec()),
                    ..Frame::default()
                };
                state.outbound.push_back(lark_pb::encode(&frame));
            }
        }
    }

    /// Queue a text message. `chat_type` is `p2p` or `group`; `mention` mentions the bot.
    pub fn push_text(
        &self,
        event_id: &str,
        chat: &str,
        chat_type: &str,
        user: &str,
        text: &str,
        mention: bool,
    ) {
        let body = if mention {
            format!("@_user_1 {text}")
        } else {
            text.to_owned()
        };
        let mentions = if mention {
            json!([{"key": "@_user_1", "id": {"open_id": "ou_bot"}, "name": "bot"}])
        } else {
            json!([])
        };
        let event = json!({
            "sender": {"sender_id": {"open_id": user}, "sender_type": "user"},
            "message": {"message_id": format!("om_{event_id}"), "chat_id": chat, "chat_type": chat_type,
                "message_type": "text", "content": json!({"text": body}).to_string(), "mentions": mentions,
                "create_time": "1700000000000"}
        });
        self.push_envelope(event_id, &event, 1);
    }

    /// Queue a text message split over `pieces` frames.
    pub fn push_fragmented(
        &self,
        event_id: &str,
        chat: &str,
        user: &str,
        text: &str,
        pieces: usize,
    ) {
        let event = json!({
            "sender": {"sender_id": {"open_id": user}, "sender_type": "user"},
            "message": {"message_id": format!("om_{event_id}"), "chat_id": chat, "chat_type": "p2p",
                "message_type": "text", "content": json!({"text": text}).to_string()}
        });
        self.push_envelope(event_id, &event, pieces);
    }

    /// Queue a message whose body is only an image.
    pub fn push_image(&self, event_id: &str, chat: &str, user: &str) {
        let event = json!({
            "sender": {"sender_id": {"open_id": user}, "sender_type": "user"},
            "message": {"message_id": format!("om_{event_id}"), "chat_id": chat, "chat_type": "p2p",
                "message_type": "image", "content": r#"{"image_key":"img_v2_1"}"#}
        });
        self.push_envelope(event_id, &event, 1);
    }

    /// Make the next `/callback/ws/endpoint` answer with this body (once).
    pub fn fail_next_endpoint(&self, body: &Value) {
        if let Ok(mut state) = self.state.lock() {
            state.endpoint_failures.push_back(body.clone());
        }
    }

    /// Make the next send answer "token expired" once, as after the real token's lifetime.
    pub fn expire_token_on_next_send(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.expire_next_send = true;
        }
    }

    /// Make the next send answer with this HTTP status and body (once).
    pub fn fail_next_send(&self, status: u16, body: &Value) {
        if let Ok(mut state) = self.state.lock() {
            state.send_failures.push_back((status, body.clone()));
        }
    }

    /// Frames the client sent (pings and acknowledgements), in order.
    #[must_use]
    pub fn frames(&self) -> Vec<Frame> {
        self.state
            .lock()
            .map(|s| s.frames.clone())
            .unwrap_or_default()
    }

    /// Messages the bot sent.
    #[must_use]
    pub fn sent(&self) -> Vec<LarkSent> {
        self.state
            .lock()
            .map(|s| s.sent.clone())
            .unwrap_or_default()
    }

    /// How many tenant tokens were issued.
    #[must_use]
    pub fn tokens_issued(&self) -> usize {
        self.state
            .lock()
            .map(|s| s.tokens_issued)
            .unwrap_or_default()
    }

    /// How many times a socket address was requested.
    #[must_use]
    pub fn endpoint_calls(&self) -> usize {
        self.state
            .lock()
            .map(|s| s.endpoint_calls)
            .unwrap_or_default()
    }

    /// How many websocket connections were accepted.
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

fn handle(
    request: &HttpRequest,
    shared: &Mutex<State>,
    address: &str,
    app_id: &str,
    app_secret: &str,
) -> HttpResponse {
    let Ok(mut state) = shared.lock() else {
        return HttpResponse::status_json(500, &json!({"code": 1, "msg": "poisoned"}));
    };
    let body = request.json();
    let credentials_ok = |id_key: &str, secret_key: &str| {
        body.get(id_key).and_then(Value::as_str) == Some(app_id)
            && body.get(secret_key).and_then(Value::as_str) == Some(app_secret)
    };
    let path = request.path.as_str();
    match path {
        "/open-apis/auth/v3/tenant_access_token/internal" => {
            if credentials_ok("app_id", "app_secret") {
                state.tokens_issued += 1;
                HttpResponse::json(&json!({"code": 0, "msg": "ok",
                    "tenant_access_token": format!("t-token-{}", state.tokens_issued), "expire": 7200}))
            } else {
                HttpResponse::json(&json!({"code": 10003, "msg": "invalid param"}))
            }
        }
        "/callback/ws/endpoint" => {
            state.endpoint_calls += 1;
            if let Some(failure) = state.endpoint_failures.pop_front() {
                return HttpResponse::json(&failure);
            }
            if credentials_ok("AppID", "AppSecret") {
                HttpResponse::json(&json!({"code": 0, "msg": "", "data": {
                    "URL": address, "ClientConfig": {"PingInterval": 120, "ReconnectCount": -1}}}))
            } else {
                HttpResponse::json(&json!({"code": 1_000_040_345_i64, "msg": "invalid app"}))
            }
        }
        _ => {
            let bearer = request
                .header("authorization")
                .unwrap_or_default()
                .trim_start_matches("Bearer ")
                .to_owned();
            let current = format!("t-token-{}", state.tokens_issued);
            if state.tokens_issued == 0 || bearer != current {
                return HttpResponse::json(
                    &json!({"code": 99_991_663_i64, "msg": "Invalid access token"}),
                );
            }
            if path == "/open-apis/bot/v3/info" {
                return HttpResponse::json(&json!({"code": 0, "msg": "ok",
                    "bot": {"open_id": "ou_bot", "app_name": "Fake Bot", "activate_status": 2}}));
            }
            let reply = path
                .strip_prefix("/open-apis/im/v1/messages/")
                .and_then(|rest| rest.strip_suffix("/reply"));
            if reply.is_none() && path != "/open-apis/im/v1/messages" {
                return HttpResponse::status_json(404, &json!({"code": 404, "msg": "not found"}));
            }
            if state.expire_next_send {
                state.expire_next_send = false;
                // The token is no longer valid: the next token request issues a new one.
                state.tokens_issued += 1;
                return HttpResponse::json(
                    &json!({"code": 99_991_663_i64, "msg": "token expired"}),
                );
            }
            if let Some((status, failure)) = state.send_failures.pop_front() {
                return HttpResponse::status_json(status, &failure).with_header("Retry-After", "0");
            }
            let content: Value =
                serde_json::from_str(body.get("content").and_then(Value::as_str).unwrap_or("{}"))
                    .unwrap_or(Value::Null);
            let target = reply.map_or_else(
                || {
                    body.get("receive_id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                },
                str::to_owned,
            );
            state.sent.push(LarkSent {
                target,
                reply: reply.is_some(),
                text: content
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                in_thread: body
                    .get("reply_in_thread")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
            HttpResponse::json(
                &json!({"code": 0, "msg": "success", "data": {"message_id": "om_reply"}}),
            )
        }
    }
}
