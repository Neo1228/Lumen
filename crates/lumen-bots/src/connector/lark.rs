//! Lark and Feishu over the event-subscription long connection: a tenant access token, the
//! websocket address from `/callback/ws/endpoint`, protobuf frames (see [`super::lark_pb`]) with
//! pings and acknowledgements, and replies through the IM REST API.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lumen_integrations::browser::WsClient;
use serde_json::{Value, json};

use super::lark_pb::{self, Fragments, Frame, METHOD_CONTROL, METHOD_DATA};
use super::net::{
    ConnectorError, ErrorKind, Http, Reply, redact, validate_endpoint, validate_socket_url,
    with_rate_limit_retry,
};
use super::{
    ConnectorEnv, ConnectorStatus, Delivery, Inbound, Poster, StatusCell, backoff, deliver,
    set_status, sleep_unless_stopped,
};
use crate::model::ConnectorKind;

/// Open-platform host of Lark (international).
pub(crate) const LARK_BASE: &str = "https://open.larksuite.com";
/// Open-platform host of Feishu (China).
pub(crate) const FEISHU_BASE: &str = "https://open.feishu.cn";
const SOCKET_DOMAINS: [&str; 3] = ["larksuite.com", "feishu.cn", "larkoffice.com"];
/// `/callback/ws/endpoint` code that asks the client to retry.
const WS_RETRY_CODE: i64 = 1_000_040_343;
/// Codes of an expired or missing tenant token.
const TOKEN_CODES: [i64; 4] = [99_991_661, 99_991_663, 99_991_668, 99_991_671];
/// Frequency-limit code of the IM API.
const RATE_CODE: i64 = 99_991_400;
const SLICE: Duration = Duration::from_millis(100);
const DEFAULT_PING: Duration = Duration::from_secs(120);
/// Events remembered for duplicate detection (the service redelivers unacknowledged ones).
const SEEN_CAP: usize = 256;
/// Event types turned into messages.
const MESSAGE_EVENT: &str = "im.message.receive_v1";

/// The REST side: token cache and calls.
#[derive(Debug)]
struct Api {
    base: String,
    app_id: String,
    app_secret: String,
    http: Http,
    token: Mutex<Option<(String, Instant)>>,
}

impl Api {
    fn secrets(&self) -> [&str; 2] {
        [&self.app_id, &self.app_secret]
    }

    fn code_of(reply: &Reply) -> i64 {
        reply.json.get("code").and_then(Value::as_i64).unwrap_or(
            if (200..300).contains(&reply.status) {
                0
            } else {
                -1
            },
        )
    }

    fn fail(&self, reply: &Reply, what: &str) -> ConnectorError {
        let code = Self::code_of(reply);
        let text = reply
            .json
            .get("msg")
            .and_then(Value::as_str)
            .unwrap_or("request refused");
        let message = redact(
            &format!("Lark {what}: {text} (code {code})"),
            &self.secrets(),
        );
        if reply.status == 429 || code == RATE_CODE {
            let wait = reply.retry_after.unwrap_or(Duration::from_secs(2));
            return ConnectorError::new(ErrorKind::RateLimited(wait), message);
        }
        if reply.status == 401 || reply.status == 403 {
            return ConnectorError::new(ErrorKind::Auth, message);
        }
        if reply.status >= 500 {
            return ConnectorError::transient(message);
        }
        ConnectorError::new(ErrorKind::Rejected, message)
    }

    /// A tenant access token, from the cache while it is fresh.
    fn tenant_token(&self, force: bool) -> Result<String, ConnectorError> {
        if !force
            && let Ok(cache) = self.token.lock()
            && let Some((token, until)) = cache.as_ref()
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let url = format!(
            "{}/open-apis/auth/v3/tenant_access_token/internal",
            self.base
        );
        let reply = self.http.post_json(
            &url,
            &[],
            &json!({"app_id": self.app_id, "app_secret": self.app_secret}),
            &self.secrets(),
        )?;
        let code = Self::code_of(&reply);
        let token = reply
            .json
            .get("tenant_access_token")
            .and_then(Value::as_str)
            .map(str::to_owned);
        match (code, token) {
            (0, Some(token)) => {
                let ttl = reply
                    .json
                    .get("expire")
                    .and_then(Value::as_u64)
                    .unwrap_or(7200)
                    .max(60);
                // Refresh a little early so a call never carries a token about to expire.
                let lead = (ttl / 5).min(300);
                if let Ok(mut cache) = self.token.lock() {
                    *cache = Some((
                        token.clone(),
                        Instant::now() + Duration::from_secs(ttl - lead),
                    ));
                }
                Ok(token)
            }
            _ if reply.status >= 500 || reply.status == 429 => Err(self.fail(&reply, "token")),
            _ => {
                let mut err = self.fail(&reply, "token");
                err.kind = ErrorKind::Auth;
                Err(err)
            }
        }
    }

    /// One authenticated call; a stale token is replaced once.
    fn call(&self, get: bool, path: &str, body: &Value) -> Result<Value, ConnectorError> {
        let url = format!("{}{path}", self.base);
        let mut forced = false;
        loop {
            let token = self.tenant_token(forced)?;
            let headers = [("Authorization", format!("Bearer {token}"))];
            let mut secrets = self.secrets().to_vec();
            secrets.push(&token);
            let reply = if get {
                self.http.get(&url, &headers, &secrets)?
            } else {
                self.http.post_json(&url, &headers, body, &secrets)?
            };
            let code = Self::code_of(&reply);
            if code == 0 {
                return Ok(reply.json);
            }
            if !forced && TOKEN_CODES.contains(&code) {
                forced = true;
                continue;
            }
            return Err(self.fail(&reply, path));
        }
    }

    /// `(open id, app name)` of the bot.
    fn bot_info(&self) -> Result<(String, String), ConnectorError> {
        let json = self.call(true, "/open-apis/bot/v3/info", &Value::Null)?;
        let bot = json.get("bot").or_else(|| json.pointer("/data/bot"));
        let text = |key: &str| {
            bot.and_then(|b| b.get(key))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Ok((text("open_id"), text("app_name")))
    }

    /// The websocket address and client settings, or why there is none.
    fn socket_endpoint(&self) -> Result<(String, Value), ConnectorError> {
        let url = format!("{}/callback/ws/endpoint", self.base);
        let reply = self.http.post_json(
            &url,
            &[("locale", "zh".to_owned())],
            &json!({"AppID": self.app_id, "AppSecret": self.app_secret}),
            &self.secrets(),
        )?;
        let code = Self::code_of(&reply);
        if reply.status >= 500 || code == WS_RETRY_CODE {
            return Err(ConnectorError::transient("Lark long connection is busy"));
        }
        if code != 0 {
            let mut err = self.fail(&reply, "long connection");
            // Bad app id or secret is reported here with its own code, not an HTTP status.
            if code == 1_000_040_345 || (400..500).contains(&reply.status) || code > 0 {
                err.kind = ErrorKind::Auth;
            }
            return Err(err);
        }
        let data = reply.json.get("data");
        let address = data
            .and_then(|d| d.get("URL"))
            .and_then(Value::as_str)
            .filter(|u| !u.is_empty())
            .ok_or_else(|| ConnectorError::transient("Lark returned no socket address"))?;
        Ok((
            address.to_owned(),
            data.and_then(|d| d.get("ClientConfig"))
                .cloned()
                .unwrap_or(Value::Null),
        ))
    }
}

#[derive(Debug)]
struct LarkPoster {
    api: Arc<Api>,
}

impl Poster for LarkPoster {
    fn post(
        &self,
        chat: &str,
        thread: Option<&str>,
        reply_to: Option<&str>,
        text: &str,
    ) -> Result<(), ConnectorError> {
        let content = json!({"text": text}).to_string();
        let uuid = unique_id();
        let (path, body) = match reply_to.filter(|id| !id.is_empty()) {
            Some(id) => (
                format!("/open-apis/im/v1/messages/{}/reply", encode(id)),
                json!({"msg_type": "text", "content": content, "uuid": uuid,
                    "reply_in_thread": thread.is_some()}),
            ),
            None => (
                "/open-apis/im/v1/messages?receive_id_type=chat_id".to_owned(),
                json!({"receive_id": chat, "msg_type": "text", "content": content, "uuid": uuid}),
            ),
        };
        with_rate_limit_retry(|| self.api.call(false, &path, &body)).map(|_| ())
    }
}

/// A fresh idempotency key: the service drops a second send with the same one.
fn unique_id() -> String {
    use std::sync::atomic::AtomicU64;
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(
        "lumen-{nanos:x}-{}",
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Percent-encode a path segment.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn string<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// The readable text of a message: `text` and `post` bodies, without the bot's own mention.
/// Messages that carry only a resource (image, file, audio, ...) have no text.
pub(crate) fn message_text(
    msg_type: &str,
    content: &str,
    mentions: &[Value],
    bot_open_id: &str,
) -> Option<String> {
    if matches!(msg_type, "image" | "file" | "audio" | "media" | "sticker") {
        return None;
    }
    let bot_keys: Vec<&str> = mentions
        .iter()
        .filter(|m| {
            !bot_open_id.is_empty()
                && (string(m, "/id/open_id") == bot_open_id || string(m, "/id") == bot_open_id)
        })
        .map(|m| string(m, "/key"))
        .filter(|key| !key.is_empty())
        .collect();
    let parsed: Option<Value> = serde_json::from_str(content).ok();
    let mut raw = match msg_type {
        "text" => string(parsed.as_ref().unwrap_or(&Value::Null), "/text").to_owned(),
        "post" => {
            let parsed = parsed?;
            let title = string(&parsed, "/title");
            let rows = parsed.get("content").and_then(Value::as_array);
            if title.is_empty() && rows.is_none() {
                return None;
            }
            let mut lines = vec![title.to_owned()];
            for row in rows.into_iter().flatten().filter_map(Value::as_array) {
                lines.push(post_row(row, &bot_keys));
            }
            lines
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => content.to_owned(),
    };
    for key in bot_keys {
        raw = remove_key(&raw, key);
    }
    let text = raw.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn post_row(row: &[Value], bot_keys: &[&str]) -> String {
    let mut out = String::new();
    let mut after_mention = false;
    for node in row {
        let tag = string(node, "/tag");
        let part = if tag == "at" {
            let key = string(node, "/user_id");
            if bot_keys.contains(&key) {
                String::new()
            } else {
                key.to_owned()
            }
        } else {
            let text = string(node, "/text");
            let href = string(node, "/href");
            let label = text.trim_end();
            if tag != "a" || href.is_empty() || label == href {
                text.to_owned()
            } else if label.is_empty() {
                href.to_owned()
            } else {
                format!("{label} ({href}){}", &text[label.len()..])
            }
        };
        if part.is_empty() {
            continue;
        }
        let starts_word = part
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '@');
        if after_mention && starts_word {
            out.push(' ');
        }
        out.push_str(&part);
        after_mention = tag == "at";
    }
    out
}

/// Remove `key` (`@_user_1`) where it is not the start of a longer name.
fn remove_key(text: &str, key: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(key) {
        out.push_str(&rest[..at]);
        let after = &rest[at + key.len()..];
        if after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            out.push_str(key);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Turn an `im.message.receive_v1` event into an inbound message when it is addressed to the bot.
pub(crate) fn parse_message(
    kind: ConnectorKind,
    event: &Value,
    bot_open_id: &str,
) -> Option<Inbound> {
    let message = event.get("message")?;
    let message_id = string(message, "/message_id");
    let chat = string(message, "/chat_id");
    if message_id.is_empty() || chat.is_empty() {
        return None;
    }
    let sender_type = string(event, "/sender/sender_type");
    if !sender_type.is_empty() && sender_type != "user" {
        return None;
    }
    let user = string(event, "/sender/sender_id/open_id");
    if user.is_empty() || user == bot_open_id {
        return None;
    }
    let mentions = message
        .get("mentions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let text = message_text(
        string(message, "/message_type"),
        string(message, "/content"),
        &mentions,
        bot_open_id,
    )?;
    let thread = string(message, "/thread_id");
    Some(Inbound {
        kind,
        chat: chat.to_owned(),
        user: user.to_owned(),
        user_name: user.to_owned(),
        text,
        message_id: message_id.to_owned(),
        thread: (!thread.is_empty()).then(|| thread.to_owned()),
        direct: string(message, "/chat_type") != "group"
            && string(message, "/chat_type") != "topic_group",
        mentioned: !bot_open_id.is_empty()
            && mentions.iter().any(|m| {
                string(m, "/id/open_id") == bot_open_id || string(m, "/id") == bot_open_id
            }),
        media: Vec::new(),
    })
}

pub(super) fn spawn(
    env: ConnectorEnv,
    inbox: Sender<Delivery>,
    status: StatusCell,
    stop: Arc<AtomicBool>,
) -> (Arc<dyn Poster>, JoinHandle<()>) {
    let default = if env.config.kind == ConnectorKind::Feishu {
        FEISHU_BASE
    } else {
        LARK_BASE
    };
    let api = Arc::new(Api {
        base: env.endpoint(default),
        app_id: env.secret("app_id").unwrap_or_default(),
        app_secret: env.secret("app_secret").unwrap_or_default(),
        http: Http::new(Duration::from_secs(30)),
        token: Mutex::new(None),
    });
    let poster: Arc<dyn Poster> = Arc::new(LarkPoster { api: api.clone() });
    let kind = env.config.kind;
    let handle = std::thread::spawn(move || run(kind, &api, &inbox, &status, &stop));
    (poster, handle)
}

fn fail(status: &StatusCell, text: &str) {
    set_status(status, ConnectorStatus::Failed(text.to_owned()));
}

fn run(
    kind: ConnectorKind,
    api: &Api,
    inbox: &Sender<Delivery>,
    status: &StatusCell,
    stop: &AtomicBool,
) {
    if api.app_id.is_empty() || api.app_secret.is_empty() {
        fail(status, "Add both the app id and the app secret");
        return;
    }
    if let Err(problem) = validate_endpoint(&api.base) {
        fail(status, &problem);
        return;
    }
    let mut attempt = 0u32;
    let (bot_open_id, name) = loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match api.bot_info() {
            Ok(info) => break info,
            Err(err) if err.kind == ErrorKind::Auth => {
                fail(
                    status,
                    "Lark rejected the app id or secret. Check them in the developer console.",
                );
                return;
            }
            Err(err) => {
                set_status(status, ConnectorStatus::Retrying(err.message));
                if !sleep_unless_stopped(backoff(attempt), stop) {
                    return;
                }
                attempt += 1;
            }
        }
    };
    let mut seen: VecDeque<String> = VecDeque::new();
    attempt = 0;
    while !stop.load(Ordering::SeqCst) {
        let (address, config) = match api.socket_endpoint() {
            Ok(found) => found,
            Err(err) if err.kind == ErrorKind::Auth => {
                fail(status, &err.message);
                return;
            }
            Err(err) => {
                set_status(status, ConnectorStatus::Retrying(err.message));
                if !sleep_unless_stopped(backoff(attempt), stop) {
                    return;
                }
                attempt += 1;
                continue;
            }
        };
        if let Err(problem) = validate_socket_url(&address, &SOCKET_DOMAINS) {
            fail(status, &problem);
            return;
        }
        let session = Session {
            kind,
            api,
            bot_open_id: &bot_open_id,
            name: &name,
            inbox,
            status,
            stop,
        };
        if session.run(&address, &config, &mut seen) {
            attempt = 0;
        } else {
            attempt += 1;
        }
        if !sleep_unless_stopped(backoff(attempt.min(3)), stop) {
            return;
        }
    }
}

struct Session<'a> {
    kind: ConnectorKind,
    api: &'a Api,
    bot_open_id: &'a str,
    name: &'a str,
    inbox: &'a Sender<Delivery>,
    status: &'a StatusCell,
    stop: &'a AtomicBool,
}

/// The `service_id` query parameter of the socket address.
fn service_id(address: &str) -> i32 {
    address
        .split_once('?')
        .and_then(|(_, query)| {
            query
                .split('&')
                .find_map(|pair| pair.strip_prefix("service_id="))
        })
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

fn seconds(config: &Value, key: &str) -> Option<Duration> {
    config
        .get(key)
        .and_then(Value::as_u64)
        .filter(|secs| (1..=86_400).contains(secs))
        .map(Duration::from_secs)
}

impl Session<'_> {
    /// Run one connection; true when it reached the connected state.
    fn run(&self, address: &str, config: &Value, seen: &mut VecDeque<String>) -> bool {
        let mut ws = match WsClient::connect(address) {
            Ok(ws) => ws,
            Err(err) => {
                set_status(
                    self.status,
                    ConnectorStatus::Retrying(redact(
                        &err.to_string(),
                        &[&self.api.app_id, &self.api.app_secret],
                    )),
                );
                return false;
            }
        };
        set_status(
            self.status,
            ConnectorStatus::Connected(if self.name.is_empty() {
                "Lark bot".to_owned()
            } else {
                self.name.to_owned()
            }),
        );
        let service = service_id(address);
        let mut ping_every = seconds(config, "PingInterval").unwrap_or(DEFAULT_PING);
        let mut fragments = Fragments::default();
        let mut last_ping = Instant::now()
            .checked_sub(ping_every)
            .unwrap_or_else(Instant::now);
        let mut last_heard = Instant::now();
        while !self.stop.load(Ordering::SeqCst) {
            if last_ping.elapsed() >= ping_every {
                last_ping = Instant::now();
                if ws
                    .send_binary(&lark_pb::encode(&Frame::ping(service)))
                    .is_err()
                {
                    return true;
                }
            }
            if last_heard.elapsed() > ping_every * 3 {
                set_status(
                    self.status,
                    ConnectorStatus::Retrying("the connection went quiet".to_owned()),
                );
                return true;
            }
            let bytes = match ws.recv_bytes_timeout(SLICE) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(err) => {
                    set_status(self.status, ConnectorStatus::Retrying(err.to_string()));
                    return true;
                }
            };
            last_heard = Instant::now();
            let Ok(frame) = lark_pb::decode(&bytes) else {
                continue;
            };
            match frame.method {
                METHOD_CONTROL => {
                    if frame.header("type") == Some("pong")
                        && let Some(body) = frame.payload.as_deref()
                        && let Ok(settings) = serde_json::from_slice::<Value>(body)
                        && let Some(every) = seconds(&settings, "PingInterval")
                    {
                        ping_every = every;
                    }
                }
                METHOD_DATA if frame.header("type") == Some("event") => {
                    let started = Instant::now();
                    let event = self.collect(&frame, &mut fragments);
                    // The service resends whatever is left unanswered, so the answer waits
                    // until the bot has the message. Like the official SDKs, the pieces of a
                    // split event are answered once, when it is whole.
                    let code = match &event {
                        Some(None) => continue,
                        Some(Some(event)) => {
                            if !self.deliver(event, seen) {
                                // The bot is going away: end without answering.
                                self.stop.store(true, Ordering::SeqCst);
                                return true;
                            }
                            200
                        }
                        None => 500,
                    };
                    let mut answer = frame.clone();
                    answer.headers.push((
                        "biz_rt".to_owned(),
                        started.elapsed().as_millis().to_string(),
                    ));
                    answer.payload = Some(json!({"code": code}).to_string().into_bytes());
                    if ws.send_binary(&lark_pb::encode(&answer)).is_err() {
                        return true;
                    }
                }
                _ => {}
            }
        }
        ws.close(1000);
        true
    }

    /// `Some(Some(event))` when a whole event arrived, `Some(None)` while pieces are missing,
    /// `None` when the frame is malformed.
    fn collect(&self, frame: &Frame, fragments: &mut Fragments) -> Option<Option<Value>> {
        let number = |key: &str| frame.header(key).and_then(|v| v.parse::<u64>().ok());
        let whole = fragments
            .add(
                frame.header("message_id").unwrap_or_default(),
                number("sum").unwrap_or(1),
                number("seq").unwrap_or(0),
                frame.payload.clone().unwrap_or_default(),
                Instant::now(),
            )
            .ok()?;
        let Some(whole) = whole else {
            return Some(None);
        };
        serde_json::from_slice::<Value>(&whole).ok().map(Some)
    }

    /// Hand the message of `envelope` to the bot; `false` when the bot did not take it.
    fn deliver(&self, envelope: &Value, seen: &mut VecDeque<String>) -> bool {
        let event_type = string(envelope, "/header/event_type");
        if event_type != MESSAGE_EVENT {
            return true;
        }
        let Some(event) = envelope.get("event") else {
            return true;
        };
        let id = string(envelope, "/header/event_id");
        let key = if id.is_empty() {
            string(event, "/message/message_id")
        } else {
            id
        };
        if !key.is_empty() && seen.iter().any(|known| known == key) {
            return true;
        }
        if let Some(message) = parse_message(self.kind, event, self.bot_open_id)
            && !deliver(self.inbox, message)
        {
            return false;
        }
        if !key.is_empty() {
            seen.push_back(key.to_owned());
            if seen.len() > SEEN_CAP {
                seen.pop_front();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_event(content: &str, chat_type: &str, mention_bot: bool) -> Value {
        let mentions = if mention_bot {
            json!([{"key": "@_user_1", "id": {"open_id": "ou_bot"}, "name": "bot"}])
        } else {
            json!([])
        };
        json!({
            "sender": {"sender_id": {"open_id": "ou_user"}, "sender_type": "user"},
            "message": {"message_id": "om_1", "chat_id": "oc_1", "chat_type": chat_type,
                "message_type": "text", "content": json!({"text": content}).to_string(),
                "mentions": mentions}
        })
    }

    #[test]
    fn a_direct_text_message_is_parsed() {
        let message = parse_message(
            ConnectorKind::Lark,
            &text_event("hello there", "p2p", false),
            "ou_bot",
        )
        .expect("parsed message");
        assert_eq!(message.text, "hello there");
        assert!(message.direct && !message.mentioned);
        assert_eq!(message.chat, "oc_1");
        assert_eq!(message.user, "ou_user");
        assert_eq!(message.message_id, "om_1");
    }

    #[test]
    fn a_group_mention_is_detected_and_stripped() {
        let message = parse_message(
            ConnectorKind::Feishu,
            &text_event("@_user_1 summarise this", "group", true),
            "ou_bot",
        )
        .expect("parsed message");
        assert_eq!(message.text, "summarise this");
        assert!(!message.direct && message.mentioned);
        assert_eq!(message.kind, ConnectorKind::Feishu);
    }

    #[test]
    fn messages_from_apps_or_the_bot_itself_are_dropped() {
        let mut event = text_event("hi", "p2p", false);
        event["sender"]["sender_type"] = json!("app");
        assert!(parse_message(ConnectorKind::Lark, &event, "ou_bot").is_none());
        let mut own = text_event("hi", "p2p", false);
        own["sender"]["sender_id"]["open_id"] = json!("ou_bot");
        assert!(parse_message(ConnectorKind::Lark, &own, "ou_bot").is_none());
    }

    #[test]
    fn resource_only_messages_have_no_text() {
        let mut event = text_event("x", "p2p", false);
        event["message"]["message_type"] = json!("image");
        event["message"]["content"] = json!(r#"{"image_key":"img_1"}"#);
        assert!(parse_message(ConnectorKind::Lark, &event, "ou_bot").is_none());
        assert_eq!(message_text("file", "{}", &[], ""), None);
        assert_eq!(message_text("text", r#"{"text":"   "}"#, &[], ""), None);
    }

    #[test]
    fn post_messages_keep_titles_rows_and_link_targets() {
        let content = json!({"title": "Plan", "content": [
            [{"tag": "text", "text": "see "}, {"tag": "a", "text": "docs", "href": "https://x.test/d"}],
            [{"tag": "at", "user_id": "@_user_1"}, {"tag": "text", "text": "go"}],
            [{"tag": "a", "text": "https://x.test", "href": "https://x.test"}],
        ]})
        .to_string();
        let mentions = vec![json!({"key": "@_user_1", "id": {"open_id": "ou_bot"}})];
        assert_eq!(
            message_text("post", &content, &mentions, "ou_bot").as_deref(),
            Some("Plan\nsee docs (https://x.test/d)\ngo\nhttps://x.test")
        );
        assert_eq!(message_text("post", "not json", &[], ""), None);
    }

    #[test]
    fn a_mention_key_inside_a_longer_name_stays() {
        assert_eq!(
            remove_key("@_user_1 and @_user_10", "@_user_1"),
            " and @_user_10"
        );
    }

    #[test]
    fn the_service_id_is_read_from_the_address() {
        assert_eq!(
            service_id("wss://x.feishu.cn/ws?device_id=1&service_id=33&a=b"),
            33
        );
        assert_eq!(service_id("wss://x.feishu.cn/ws"), 0);
    }

    #[test]
    fn path_segments_are_percent_encoded() {
        assert_eq!(encode("om_1"), "om_1");
        assert_eq!(encode("a/b c"), "a%2Fb%20c");
    }
}
