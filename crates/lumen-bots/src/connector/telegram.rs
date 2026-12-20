//! Telegram Bot API over long polling: `getMe`, `getUpdates`, `sendMessage`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};

use super::net::{
    ConnectorError, ErrorKind, Http, Reply, redact, validate_endpoint, with_rate_limit_retry,
};
use super::{
    ConnectorEnv, ConnectorStatus, Inbound, Poster, StatusCell, backoff, set_status,
    sleep_unless_stopped,
};
use crate::model::ConnectorKind;

const DEFAULT_BASE: &str = "https://api.telegram.org";
/// Allowed update kinds; everything else is never delivered.
const ALLOWED_UPDATES: [&str; 1] = ["message"];

/// The Bot API for one token.
#[derive(Clone, Debug)]
pub(crate) struct Api {
    base: String,
    token: String,
    http: Http,
}

impl Api {
    pub(crate) fn new(base: &str, token: &str, timeout: Duration) -> Self {
        Self {
            base: base.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
            http: Http::new(timeout),
        }
    }

    fn classify(&self, reply: Reply, method: &str) -> Result<Value, ConnectorError> {
        let ok = reply
            .json
            .get("ok")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if ok {
            return Ok(reply.json.get("result").cloned().unwrap_or(Value::Null));
        }
        let code = reply
            .json
            .get("error_code")
            .and_then(Value::as_u64)
            .map_or(reply.status, |code| {
                u16::try_from(code).unwrap_or(reply.status)
            });
        let description = reply
            .json
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("request refused");
        let message = redact(&format!("Telegram {method}: {description}"), &[&self.token]);
        let wait = reply
            .json
            .pointer("/parameters/retry_after")
            .and_then(Value::as_u64)
            .map(Duration::from_secs)
            .or(reply.retry_after);
        Err(match code {
            401 | 404 => ConnectorError::new(ErrorKind::Auth, message),
            409 => ConnectorError::new(ErrorKind::Conflict, message),
            429 => ConnectorError::new(
                ErrorKind::RateLimited(wait.unwrap_or(Duration::from_secs(5))),
                message,
            ),
            500..=599 => ConnectorError::transient(message),
            _ => ConnectorError::new(ErrorKind::Rejected, message),
        })
    }

    pub(crate) fn call(&self, method: &str, body: &Value) -> Result<Value, ConnectorError> {
        let url = format!("{}/bot{}/{method}", self.base, self.token);
        let reply = self.http.post_json(&url, &[], body, &[&self.token])?;
        self.classify(reply, method)
    }
}

/// Parse one `Update`, returning the next offset and the inbound message when it is addressed
/// to the bot.
pub(crate) fn parse_update(
    update: &Value,
    bot_username: &str,
    bot_id: i64,
) -> (i64, Option<Inbound>) {
    let id = update
        .get("update_id")
        .and_then(Value::as_i64)
        .unwrap_or(-1);
    let next = id.saturating_add(1);
    let Some(message) = update.get("message") else {
        return (next, None);
    };
    let Some(text) = message.get("text").and_then(Value::as_str) else {
        return (next, None);
    };
    if message
        .pointer("/from/is_bot")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return (next, None);
    }
    let chat_id = message
        .pointer("/chat/id")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    let direct = message.pointer("/chat/type").and_then(Value::as_str) == Some("private");
    let handle = format!("@{bot_username}");
    let mention = !bot_username.is_empty()
        && text.split_whitespace().any(|word| {
            word.trim_end_matches([',', ':', '.', '!', '?'])
                .eq_ignore_ascii_case(&handle)
        });
    let reply_to_bot = message
        .pointer("/reply_to_message/from/id")
        .and_then(Value::as_i64)
        == Some(bot_id);
    // `/status@name` addresses this bot; strip the suffix and any plain mention.
    let mut cleaned = text.trim().to_owned();
    if !bot_username.is_empty() {
        let suffix = format!("@{bot_username}");
        cleaned = cleaned
            .split_whitespace()
            .map(|word| {
                if word.starts_with('/') {
                    word.strip_suffix(&suffix)
                        .or_else(|| {
                            let lower = word.to_lowercase();
                            lower
                                .strip_suffix(&suffix.to_lowercase())
                                .map(|_| &word[..word.len() - suffix.len()])
                        })
                        .unwrap_or(word)
                } else if word
                    .trim_end_matches([',', ':', '.', '!', '?'])
                    .eq_ignore_ascii_case(&handle)
                {
                    ""
                } else {
                    word
                }
            })
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
    }
    let command_addressed = text.trim().starts_with('/')
        && text.split_whitespace().next().is_some_and(|w| {
            w.to_lowercase()
                .ends_with(&format!("@{}", bot_username.to_lowercase()))
                && !bot_username.is_empty()
        });
    let user = message
        .pointer("/from/id")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    let user_name = message
        .pointer("/from/username")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            message
                .pointer("/from/first_name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    (
        next,
        Some(Inbound {
            kind: ConnectorKind::Telegram,
            chat: chat_id.to_string(),
            user: user.to_string(),
            user_name,
            text: cleaned,
            message_id: message
                .get("message_id")
                .and_then(Value::as_i64)
                .map(|n| n.to_string())
                .unwrap_or_default(),
            thread: None,
            direct,
            mentioned: mention || reply_to_bot || command_addressed,
        }),
    )
}

#[derive(Debug)]
struct TelegramPoster {
    api: Api,
}

impl Poster for TelegramPoster {
    fn post(
        &self,
        chat: &str,
        _thread: Option<&str>,
        reply_to: Option<&str>,
        text: &str,
    ) -> Result<(), ConnectorError> {
        let mut body = json!({"chat_id": chat.parse::<i64>().map_or_else(|_| Value::String(chat.to_owned()), Value::from), "text": text});
        if let Some(id) = reply_to.and_then(|id| id.parse::<i64>().ok()) {
            body["reply_parameters"] =
                json!({"message_id": id, "allow_sending_without_reply": true});
        }
        with_rate_limit_retry(|| self.api.call("sendMessage", &body)).map(|_| ())
    }
}

fn offset_path(env: &ConnectorEnv) -> Option<std::path::PathBuf> {
    env.state_dir
        .as_ref()
        .map(|dir| dir.join(format!("telegram-{}.offset", env.bot_id)))
}

fn load_offset(env: &ConnectorEnv) -> i64 {
    offset_path(env)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

fn save_offset(env: &ConnectorEnv, offset: i64) {
    if let Some(path) = offset_path(env) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = lumen_core::fsutil::write_atomic(&path, offset.to_string());
    }
}

pub(super) fn spawn(
    env: ConnectorEnv,
    inbox: Sender<Inbound>,
    status: StatusCell,
    stop: Arc<AtomicBool>,
) -> (Arc<dyn Poster>, JoinHandle<()>) {
    let token = env.secret("bot_token").unwrap_or_default();
    let base = env.endpoint(DEFAULT_BASE);
    let poll = env.poll_secs.max(1);
    let api = Api::new(&base, &token, Duration::from_secs(poll + 15));
    let poster: Arc<dyn Poster> = Arc::new(TelegramPoster {
        api: Api::new(&base, &token, Duration::from_secs(30)),
    });
    let handle = std::thread::spawn(move || run(&env, &api, &token, &base, &inbox, &status, &stop));
    (poster, handle)
}

fn run(
    env: &ConnectorEnv,
    api: &Api,
    token: &str,
    base: &str,
    inbox: &Sender<Inbound>,
    status: &StatusCell,
    stop: &AtomicBool,
) {
    if token.is_empty() {
        set_status(
            status,
            ConnectorStatus::Failed("No bot token saved".to_owned()),
        );
        return;
    }
    if let Err(problem) = validate_endpoint(base) {
        set_status(status, ConnectorStatus::Failed(problem));
        return;
    }
    let mut attempt = 0u32;
    let (username, bot_id) = loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match api.call("getMe", &json!({})) {
            Ok(me) => {
                break (
                    me.get("username")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    me.get("id").and_then(Value::as_i64).unwrap_or_default(),
                );
            }
            Err(err) if err.kind == ErrorKind::Auth => {
                set_status(
                    status,
                    ConnectorStatus::Failed(
                        "Token rejected. Reconnect with a new token.".to_owned(),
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
            }
        }
    };
    set_status(status, ConnectorStatus::Connected(format!("@{username}")));
    let mut offset = load_offset(env);
    attempt = 0;
    while !stop.load(Ordering::SeqCst) {
        let body = json!({"offset": offset, "timeout": env.poll_secs.max(1), "allowed_updates": ALLOWED_UPDATES});
        match api.call("getUpdates", &body) {
            Ok(Value::Array(updates)) => {
                attempt = 0;
                set_status(status, ConnectorStatus::Connected(format!("@{username}")));
                for update in &updates {
                    let (next, message) = parse_update(update, &username, bot_id);
                    offset = offset.max(next);
                    if let Some(message) = message
                        && inbox.send(message).is_err()
                    {
                        return;
                    }
                }
                if !updates.is_empty() {
                    save_offset(env, offset);
                }
            }
            Ok(_) => {}
            Err(err) => match err.kind {
                ErrorKind::Auth => {
                    set_status(
                        status,
                        ConnectorStatus::Failed(
                            "Token rejected. Reconnect with a new token.".to_owned(),
                        ),
                    );
                    return;
                }
                ErrorKind::Conflict => {
                    set_status(
                        status,
                        ConnectorStatus::Retrying(
                            "Polling conflict: another program reads this bot's messages."
                                .to_owned(),
                        ),
                    );
                    if !sleep_unless_stopped(Duration::from_secs(env.poll_secs.clamp(1, 5)), stop) {
                        return;
                    }
                }
                ErrorKind::RateLimited(wait) => {
                    if !sleep_unless_stopped(wait.min(Duration::from_secs(60)), stop) {
                        return;
                    }
                }
                _ => {
                    set_status(status, ConnectorStatus::Retrying(err.message));
                    if !sleep_unless_stopped(backoff(attempt), stop) {
                        return;
                    }
                    attempt += 1;
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(extra: Value) -> Value {
        let mut base = json!({
            "update_id": 10,
            "message": {"message_id": 5, "from": {"id": 42, "is_bot": false, "first_name": "Ada", "username": "ada"},
                        "chat": {"id": -100, "type": "supergroup"}, "date": 1, "text": "hello"}
        });
        for (key, value) in extra.as_object().cloned().unwrap_or_default() {
            base["message"][key] = value;
        }
        base
    }

    #[test]
    fn private_chats_are_direct_and_offsets_advance() {
        let update = json!({"update_id": 7, "message": {"message_id": 1, "from": {"id": 1, "is_bot": false, "first_name": "A"},
            "chat": {"id": 1, "type": "private"}, "text": "hi"}});
        let (next, inbound) = parse_update(&update, "lumen_bot", 99);
        assert_eq!(next, 8);
        let inbound = inbound.expect("inbound");
        assert!(inbound.direct && !inbound.mentioned);
        assert_eq!(
            (
                inbound.chat.as_str(),
                inbound.user.as_str(),
                inbound.text.as_str()
            ),
            ("1", "1", "hi")
        );
    }

    #[test]
    fn groups_need_a_mention_a_command_suffix_or_a_reply() {
        let (_, plain) = parse_update(&message(json!({})), "lumen_bot", 99);
        assert!(!plain.expect("inbound").mentioned);
        let (_, mention) = parse_update(
            &message(json!({"text": "@Lumen_Bot, what is up"})),
            "lumen_bot",
            99,
        );
        let mention = mention.expect("inbound");
        assert!(mention.mentioned);
        assert_eq!(mention.text, "what is up");
        let (_, command) = parse_update(
            &message(json!({"text": "/status@lumen_bot"})),
            "lumen_bot",
            99,
        );
        let command = command.expect("inbound");
        assert!(command.mentioned);
        assert_eq!(command.text, "/status");
        let (_, reply) = parse_update(
            &message(json!({"reply_to_message": {"from": {"id": 99}, "message_id": 3}})),
            "lumen_bot",
            99,
        );
        assert!(reply.expect("inbound").mentioned);
        let (_, other) = parse_update(
            &message(json!({"text": "/status@other_bot"})),
            "lumen_bot",
            99,
        );
        assert!(!other.expect("inbound").mentioned);
    }

    #[test]
    fn bots_and_non_text_updates_are_skipped_but_still_advance() {
        let from_bot = json!({"update_id": 3, "message": {"from": {"id": 2, "is_bot": true}, "chat": {"id": 1, "type": "private"}, "text": "x"}});
        assert_eq!(parse_update(&from_bot, "b", 1), (4, None));
        let sticker = json!({"update_id": 4, "message": {"from": {"id": 2, "is_bot": false}, "chat": {"id": 1, "type": "private"}, "sticker": {}}});
        assert_eq!(parse_update(&sticker, "b", 1), (5, None));
        let edited = json!({"update_id": 5, "edited_message": {"text": "x"}});
        assert_eq!(parse_update(&edited, "b", 1), (6, None));
    }
}
