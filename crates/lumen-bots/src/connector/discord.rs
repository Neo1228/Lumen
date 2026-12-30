//! Discord over the Gateway: Hello, Identify, heartbeats, Resume, `MESSAGE_CREATE`; replies go
//! through the REST `create message` endpoint. After a new session, what was sent meanwhile is
//! read through REST (see [`super::discord_history`]).

use super::resume;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lumen_integrations::browser::{WsClient, close_code};
use serde_json::{Value, json};

use super::discord_history::{CatchUp, MAX_PAGES, PAGE, Pending, Positions, snowflake};
use super::net::{
    ConnectorError, ErrorKind, Http, MAX_RETRY_WAIT, Reply, redact, validate_endpoint,
    validate_socket_url, with_rate_limit_retry,
};
use super::{
    ConnectorEnv, ConnectorStatus, Delivery, Inbound, Poster, StatusCell, backoff, deliver_missed,
    set_status, sleep_unless_stopped,
};
use super::{ConnectorForm, ConnectorKind, ConnectorSpec};

const DEFAULT_BASE: &str = "https://discord.com/api/v10";
const SOCKET_DOMAINS: [&str; 2] = ["discord.gg", "discord.com"];
/// GUILDS | GUILD_MESSAGES | DIRECT_MESSAGES | MESSAGE_CONTENT (privileged).
pub(crate) const INTENTS: u64 = (1 << 0) | (1 << 9) | (1 << 12) | (1 << 15);
const SLICE: Duration = Duration::from_millis(100);

#[derive(Clone, Debug)]
struct Rest {
    base: String,
    token: String,
    http: Http,
}

impl Rest {
    fn headers(&self) -> [(&'static str, String); 1] {
        [("Authorization", format!("Bot {}", self.token))]
    }

    fn classify(&self, reply: Reply, what: &str) -> Result<Value, ConnectorError> {
        if (200..300).contains(&reply.status) {
            return Ok(reply.json);
        }
        let description = reply
            .json
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("request refused");
        let message = redact(&format!("Discord {what}: {description}"), &[&self.token]);
        Err(match reply.status {
            401 => ConnectorError::new(ErrorKind::Auth, message),
            429 => {
                let wait = reply
                    .json
                    .get("retry_after")
                    .and_then(Value::as_f64)
                    .map(|secs| Duration::from_secs_f64(secs.clamp(0.0, 3600.0)))
                    .or(reply.retry_after)
                    .unwrap_or(Duration::from_secs(2));
                ConnectorError::new(ErrorKind::RateLimited(wait), message)
            }
            500..=599 => ConnectorError::transient(message),
            _ => ConnectorError::new(ErrorKind::Rejected, message),
        })
    }

    fn get(&self, path: &str) -> Result<Value, ConnectorError> {
        let reply = self.http.get(
            &format!("{}{path}", self.base),
            &self.headers(),
            &[&self.token],
        )?;
        self.classify(reply, path)
    }
}

#[derive(Debug)]
struct DiscordPoster {
    rest: Rest,
}

impl Poster for DiscordPoster {
    fn post(
        &self,
        chat: &str,
        _thread: Option<&str>,
        reply_to: Option<&str>,
        text: &str,
    ) -> Result<(), ConnectorError> {
        let mut body = json!({"content": text, "allowed_mentions": {"parse": []}});
        if let Some(id) = reply_to.filter(|id| !id.is_empty()) {
            body["message_reference"] = json!({"message_id": id, "fail_if_not_exists": false});
        }
        let url = format!("{}/channels/{chat}/messages", self.rest.base);
        with_rate_limit_retry(|| {
            let reply =
                self.rest
                    .http
                    .post_json(&url, &self.rest.headers(), &body, &[&self.rest.token])?;
            self.rest.classify(reply, "create message")
        })
        .map(|_| ())
    }
}

/// Remove `<@id>` / `<@!id>` mentions of the bot from message content.
fn clean_text(content: &str, bot_id: &str) -> String {
    content
        .replace(&format!("<@{bot_id}>"), " ")
        .replace(&format!("<@!{bot_id}>"), " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Turn a `MESSAGE_CREATE` payload into an inbound message when it is addressed to the bot.
pub(crate) fn parse_message(d: &Value, bot_id: &str) -> Option<Inbound> {
    let author = d.get("author")?;
    let author_id = author.get("id").and_then(Value::as_str)?;
    if author_id == bot_id || author.get("bot").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let direct = d.get("guild_id").is_none();
    let mentioned = d
        .get("mentions")
        .and_then(Value::as_array)
        .is_some_and(|list| {
            list.iter()
                .any(|m| m.get("id").and_then(Value::as_str) == Some(bot_id))
        })
        || d.pointer("/referenced_message/author/id")
            .and_then(Value::as_str)
            == Some(bot_id);
    Some(Inbound {
        kind: ConnectorKind::Discord,
        chat: d.get("channel_id").and_then(Value::as_str)?.to_owned(),
        user: author_id.to_owned(),
        user_name: author
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        text: clean_text(
            d.get("content").and_then(Value::as_str).unwrap_or_default(),
            bot_id,
        ),
        message_id: d
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        thread: None,
        direct,
        mentioned,
        media: Vec::new(),
    })
}

pub(super) const SPEC: ConnectorSpec = ConnectorSpec {
    slug: "discord",
    title: "Discord",
    message_limit: 2000,
    secret_fields: &[("bot_token", "Bot token")],
    form: ConnectorForm {
        rooms: true,
        ..ConnectorForm::BOT
    },
    spawn,
};

pub(super) fn spawn(
    env: ConnectorEnv,
    inbox: Sender<Delivery>,
    status: StatusCell,
    stop: Arc<AtomicBool>,
) -> (Arc<dyn Poster>, JoinHandle<()>) {
    let token = env.secret("bot_token").unwrap_or_default();
    let rest = Rest {
        base: env.endpoint(DEFAULT_BASE),
        token,
        http: Http::new(Duration::from_secs(30)),
    };
    let poster: Arc<dyn Poster> = Arc::new(DiscordPoster { rest: rest.clone() });
    let saved: Option<PathBuf> = resume::state_path(&env, "discord", "seen");
    let handle = std::thread::spawn(move || {
        run(&rest, &inbox, &status, &stop, &mut Positions::new(saved));
    });
    (poster, handle)
}

#[derive(Default)]
struct Resume {
    session_id: String,
    url: String,
    seq: Option<u64>,
    bot_id: String,
    name: String,
    catch_up: CatchUp,
}

enum End {
    /// The socket could not be opened: keep the session and back off.
    Unreachable,
    Stopped,
    /// Reconnect and resume the session.
    Resume,
    /// Drop the session and identify again.
    Identify,
    Fatal(String),
}

fn run(
    rest: &Rest,
    inbox: &Sender<Delivery>,
    status: &StatusCell,
    stop: &AtomicBool,
    positions: &mut Positions,
) {
    if rest.token.is_empty() {
        set_status(
            status,
            ConnectorStatus::Failed("No bot token saved".to_owned()),
        );
        return;
    }
    if let Err(problem) = validate_endpoint(&rest.base) {
        set_status(status, ConnectorStatus::Failed(problem));
        return;
    }
    let mut state = Resume::default();
    let mut attempt = 0u32;
    while !stop.load(Ordering::SeqCst) {
        let url = if state.session_id.is_empty() {
            match rest.get("/gateway/bot") {
                Ok(json) => json
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                Err(err) if err.kind == ErrorKind::Auth => {
                    set_status(
                        status,
                        ConnectorStatus::Failed(
                            "Discord rejected the bot token. Reconnect with a new token."
                                .to_owned(),
                        ),
                    );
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
            }
        } else {
            state.url.clone()
        };
        if let Err(problem) = validate_socket_url(&url, &SOCKET_DOMAINS) {
            set_status(status, ConnectorStatus::Failed(problem));
            return;
        }
        match gateway(rest, &url, &mut state, inbox, status, stop, positions) {
            End::Stopped => return,
            End::Unreachable => {
                if !sleep_unless_stopped(backoff(attempt), stop) {
                    return;
                }
                attempt += 1;
            }
            End::Resume => {
                attempt = 0;
                if !sleep_unless_stopped(Duration::from_millis(200), stop) {
                    return;
                }
            }
            End::Identify => {
                state = Resume::default();
                if !sleep_unless_stopped(backoff(attempt), stop) {
                    return;
                }
                attempt += 1;
            }
            End::Fatal(text) => {
                set_status(status, ConnectorStatus::Failed(text));
                return;
            }
        }
    }
}

fn socket_url(base: &str) -> String {
    const QUERY: &str = "v=10&encoding=json";
    if base.contains('?') {
        return format!("{base}&{QUERY}");
    }
    let after_scheme = base.split_once("://").map_or(base, |(_, rest)| rest);
    if after_scheme.contains('/') {
        format!("{base}?{QUERY}")
    } else {
        format!("{base}/?{QUERY}")
    }
}

fn jitter_fraction() -> f64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    f64::from(nanos % 1000) / 1000.0
}

fn send(ws: &mut WsClient, value: &Value) -> bool {
    ws.send_text(&value.to_string()).is_ok()
}

/// One page of a channel listing. `None` when Discord will not list it (no access, channel
/// gone), or still not after three tries.
fn page(rest: &Rest, path: &str, stop: &AtomicBool) -> Option<Vec<Value>> {
    for attempt in 0..3 {
        let wait = match rest.get(path) {
            Ok(Value::Array(list)) => return Some(list),
            Err(ConnectorError {
                kind: ErrorKind::RateLimited(wait),
                ..
            }) if wait <= MAX_RETRY_WAIT => wait,
            Err(err) if err.kind == ErrorKind::Transient => backoff(attempt),
            _ => return None,
        };
        if attempt == 2 || !sleep_unless_stopped(wait, stop) {
            break;
        }
    }
    None
}

/// What a channel holds that was not delivered.
struct Missed {
    /// Oldest first.
    messages: Vec<Value>,
    /// How many earlier ones, at least, are left out.
    skipped: usize,
}

/// Read `pending`'s channel backwards from its newest message until the saved position, the age
/// limit or [`MAX_PAGES`]; one page more then only counts what is left out.
fn missed(rest: &Rest, pending: &Pending, stop: &AtomicBool) -> Option<Missed> {
    let mut found = Missed {
        messages: Vec::new(),
        skipped: 0,
    };
    let mut before = String::new();
    for index in 0..=MAX_PAGES {
        let path = format!(
            "/channels/{}/messages?limit={PAGE}{before}",
            pending.channel
        );
        let list = page(rest, &path, stop)?;
        let full = list.len() >= PAGE;
        let oldest = list.iter().map(|m| snowflake(message_id(m))).min();
        for message in list {
            let id = snowflake(message_id(&message));
            if index < MAX_PAGES && id > pending.after {
                found.messages.push(message);
            } else if id > pending.stored
                && message.pointer("/author/bot").and_then(Value::as_bool) != Some(true)
                && !pending.done.iter().any(|done| done == message_id(&message))
            {
                found.skipped += 1;
            }
        }
        match oldest {
            Some(oldest) if full && oldest > pending.after => before = format!("&before={oldest}"),
            _ => break,
        }
    }
    found.messages.sort_by_key(|m| snowflake(message_id(m)));
    Some(found)
}

fn message_id(d: &Value) -> &str {
    d.get("id").and_then(Value::as_str).unwrap_or_default()
}

/// Pass one message on. `false` when the connector must stop.
fn take(
    d: &Value,
    bot_id: &str,
    positions: &mut Positions,
    inbox: &Sender<Delivery>,
    stop: &AtomicBool,
) -> bool {
    positions.pass(
        d.get("channel_id")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        message_id(d),
        d.get("guild_id").is_some(),
        parse_message(d, bot_id),
        inbox,
        stop,
    )
}

/// One step of the reading left after a new session: a channel, else a held live message.
fn catch_up(
    rest: &Rest,
    state: &mut Resume,
    positions: &mut Positions,
    inbox: &Sender<Delivery>,
    stop: &AtomicBool,
) -> bool {
    if let Some(pending) = state.catch_up.pending.front() {
        if let Some(found) = missed(rest, pending, stop) {
            // Said before delivering: the position then moves past what was left out.
            if found.skipped > 0
                && !deliver_missed(
                    inbox,
                    ConnectorKind::Discord,
                    &pending.channel,
                    found.skipped,
                )
            {
                return false;
            }
            for mut d in found.messages {
                if pending.guild {
                    // REST leaves out what marks a server message; without it, it reads as a DM.
                    d["guild_id"] = json!("guild");
                }
                if !take(&d, &state.bot_id, positions, inbox, stop) {
                    return false;
                }
            }
            positions.set_gap(&pending.channel, None, stop);
        } else {
            positions.set_gap(&pending.channel, Some(pending.stored), stop);
        }
        state.catch_up.pending.pop_front();
    } else if let Some(d) = state.catch_up.held.pop_front() {
        return take(&d, &state.bot_id, positions, inbox, stop);
    }
    true
}

fn gateway(
    rest: &Rest,
    url: &str,
    state: &mut Resume,
    inbox: &Sender<Delivery>,
    status: &StatusCell,
    stop: &AtomicBool,
    positions: &mut Positions,
) -> End {
    let mut ws = match WsClient::connect(&socket_url(url)) {
        Ok(ws) => ws,
        Err(err) => {
            set_status(
                status,
                ConnectorStatus::Retrying(redact(&err.to_string(), &[&rest.token])),
            );
            return End::Unreachable;
        }
    };
    let mut interval = Duration::from_secs(41);
    let mut next_beat: Option<Instant> = None;
    let mut acked = true;
    let mut sent_hello_reply = false;
    while !stop.load(Ordering::SeqCst) {
        if let Some(due) = next_beat
            && Instant::now() >= due
        {
            if !acked {
                // No ACK since the last heartbeat: a zombie connection.
                ws.close(4000);
                return End::Resume;
            }
            acked = false;
            if !send(&mut ws, &json!({"op": 1, "d": state.seq})) {
                return End::Resume;
            }
            next_beat = Some(Instant::now() + interval);
        }
        if state.catch_up.busy() && !catch_up(rest, state, positions, inbox, stop) {
            return End::Stopped;
        }
        // Keep reading while catching up, so that heartbeats are still answered.
        let slice = if state.catch_up.busy() {
            Duration::from_millis(1)
        } else {
            SLICE
        };
        let text = match ws.recv_timeout(slice) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(err) => return after_close(&err.to_string(), status),
        };
        let Ok(frame) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let d = frame.get("d").cloned().unwrap_or(Value::Null);
        match frame.get("op").and_then(Value::as_u64).unwrap_or(u64::MAX) {
            10 if !sent_hello_reply => {
                sent_hello_reply = true;
                let ms = d
                    .get("heartbeat_interval")
                    .and_then(Value::as_u64)
                    .unwrap_or(41_250)
                    .max(20);
                interval = Duration::from_millis(ms);
                next_beat = Some(Instant::now() + interval.mul_f64(jitter_fraction()));
                let hello = if state.session_id.is_empty() {
                    json!({"op": 2, "d": {"token": rest.token, "intents": INTENTS,
                        "properties": {"os": std::env::consts::OS, "browser": "lumen", "device": "lumen"}}})
                } else {
                    json!({"op": 6, "d": {"token": rest.token, "session_id": state.session_id, "seq": state.seq}})
                };
                if !send(&mut ws, &hello) {
                    return End::Resume;
                }
            }
            11 => acked = true,
            1 => {
                if !send(&mut ws, &json!({"op": 1, "d": state.seq})) {
                    return End::Resume;
                }
            }
            7 => {
                ws.close(4000);
                return End::Resume;
            }
            9 => {
                ws.close(4000);
                return if d.as_bool().unwrap_or(false) {
                    End::Resume
                } else {
                    End::Identify
                };
            }
            0 => {
                if let Some(seq) = frame.get("s").and_then(Value::as_u64) {
                    state.seq = Some(seq);
                }
                match frame.get("t").and_then(Value::as_str).unwrap_or_default() {
                    "READY" => {
                        state.session_id = d
                            .get("session_id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        state.url = d
                            .get("resume_gateway_url")
                            .and_then(Value::as_str)
                            .unwrap_or(url)
                            .to_owned();
                        state.bot_id = d
                            .pointer("/user/id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        state.name = d
                            .pointer("/user/username")
                            .and_then(Value::as_str)
                            .unwrap_or("bot")
                            .to_owned();
                        set_status(status, ConnectorStatus::Connected(state.name.clone()));
                        state.catch_up.pending = positions.pending();
                    }
                    "RESUMED" => set_status(status, ConnectorStatus::Connected(state.name.clone())),
                    "MESSAGE_CREATE" => {
                        if state.catch_up.busy() {
                            state.catch_up.held.push_back(d);
                        } else if !take(&d, &state.bot_id, positions, inbox, stop) {
                            return End::Stopped;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    ws.close(1000);
    End::Stopped
}

/// What to do after the gateway closed the socket with `error`.
fn after_close(error: &str, status: &StatusCell) -> End {
    match close_code(error) {
        Some(4004) => End::Fatal("Discord rejected the bot token. Reconnect with a new token.".to_owned()),
        Some(4014) => End::Fatal("The Message Content intent is off for this bot. Turn it on in the Discord Developer Portal.".to_owned()),
        Some(4010..=4013) => End::Fatal("Discord refused the gateway settings (intents or version).".to_owned()),
        Some(4007 | 4009) => End::Identify,
        Some(_) => End::Resume,
        None => {
            set_status(status, ConnectorStatus::Retrying(error.to_owned()));
            End::Resume
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intents_cover_guild_dm_and_content() {
        assert_eq!(INTENTS, 37377);
    }

    #[test]
    fn mention_dm_and_reply_detection() {
        let guild = json!({"id": "m1", "channel_id": "c1", "guild_id": "g1", "content": "<@B1> hello <@!B1>",
            "author": {"id": "u1", "username": "ada"}, "mentions": [{"id": "B1"}]});
        let inbound = parse_message(&guild, "B1").expect("inbound");
        assert!(inbound.mentioned && !inbound.direct);
        assert_eq!(inbound.text, "hello");
        let dm = json!({"id": "m2", "channel_id": "d1", "content": "hi", "author": {"id": "u1"}, "mentions": []});
        let inbound = parse_message(&dm, "B1").expect("inbound");
        assert!(inbound.direct && !inbound.mentioned);
        let reply = json!({"id": "m3", "channel_id": "c1", "guild_id": "g", "content": "yes", "author": {"id": "u1"},
            "mentions": [], "referenced_message": {"author": {"id": "B1"}}});
        assert!(parse_message(&reply, "B1").expect("inbound").mentioned);
    }

    #[test]
    fn bots_and_self_are_ignored() {
        let from_bot = json!({"id": "m", "channel_id": "c", "content": "x", "author": {"id": "u", "bot": true}});
        assert!(parse_message(&from_bot, "B1").is_none());
        let own = json!({"id": "m", "channel_id": "c", "content": "x", "author": {"id": "B1"}});
        assert!(parse_message(&own, "B1").is_none());
    }

    #[test]
    fn close_codes_choose_the_next_step() {
        let status = Arc::new(std::sync::Mutex::new(ConnectorStatus::default()));
        assert!(matches!(
            after_close("websocket closed by remote (code 4004)", &status),
            End::Fatal(_)
        ));
        assert!(
            matches!(after_close("websocket closed by remote (code 4014)", &status), End::Fatal(text) if text.contains("Message Content"))
        );
        assert!(matches!(
            after_close("websocket closed by remote (code 4007)", &status),
            End::Identify
        ));
        assert!(matches!(
            after_close("websocket closed by remote (code 1006)", &status),
            End::Resume
        ));
        assert!(matches!(
            after_close("connection reset", &status),
            End::Resume
        ));
    }

    #[test]
    fn an_unreachable_gateway_is_retried_with_backoff() {
        // Port 9 has no listener, so the socket fails while REST answers.
        let server = crate::fakes::FakeHttp::start(|_| {
            crate::fakes::HttpResponse::status_json(200, &json!({"url": "ws://127.0.0.1:9"}))
        });
        let rest = Rest {
            base: server.url(),
            token: "t".into(),
            http: Http::new(Duration::from_secs(5)),
        };
        let (inbox, _received) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let status = StatusCell::default();
        let worker = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                run(&rest, &inbox, &status, &stop, &mut Positions::new(None));
            })
        };
        std::thread::sleep(Duration::from_millis(2500));
        stop.store(true, Ordering::SeqCst);
        worker.join().expect("worker");
        assert!(server.requests().len() <= 3, "{}", server.requests().len());
    }

    #[test]
    fn socket_url_adds_version_and_encoding() {
        assert_eq!(
            socket_url("wss://gateway.discord.gg"),
            "wss://gateway.discord.gg/?v=10&encoding=json"
        );
        assert_eq!(
            socket_url("wss://gateway.discord.gg/"),
            "wss://gateway.discord.gg/?v=10&encoding=json"
        );
        assert_eq!(
            socket_url("ws://127.0.0.1:9/gw?x=1"),
            "ws://127.0.0.1:9/gw?x=1&v=10&encoding=json"
        );
    }
}
