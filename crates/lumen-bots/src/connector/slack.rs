//! Slack over Socket Mode: `apps.connections.open` hands out a websocket URL, every envelope is
//! acknowledged by `envelope_id`, replies go out through `chat.postMessage`.

use super::session::{self, RecentIds};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;
use std::time::Duration;

use lumen_integrations::browser::{WsClient, close_code};
use serde_json::{Value, json};

use super::net::{
    ConnectorError, ErrorKind, Http, Reply, redact, validate_endpoint, validate_socket_url,
    with_rate_limit_retry,
};
use super::{
    ConnectorEnv, ConnectorStatus, Delivery, Inbound, Media, Poster, StatusCell, backoff, deliver,
    set_status, sleep_unless_stopped,
};
use super::{ConnectorForm, ConnectorKind, ConnectorSpec, SetupAction, SetupKind};

const DEFAULT_BASE: &str = "https://slack.com";
const SOCKET_DOMAINS: [&str; 2] = ["slack.com", "slack-msgs.com"];
/// Socket slice: how long one read waits before the stop flag is checked again.
const SLICE: Duration = Duration::from_millis(250);
/// Commands that keep their slash when they arrive as a Slack slash command.
const KEEP_SLASH: [&str; 4] = ["/status", "/stop", "/help", "/reset"];

#[derive(Clone, Debug)]
struct Web {
    base: String,
    http: Http,
}

impl Web {
    fn classify(reply: Reply, method: &str, secrets: &[&str]) -> Result<Value, ConnectorError> {
        if reply.status == 429 {
            return Err(ConnectorError::new(
                ErrorKind::RateLimited(reply.retry_after.unwrap_or(Duration::from_secs(5))),
                format!("Slack {method}: rate limited"),
            ));
        }
        if reply
            .json
            .get("ok")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Ok(reply.json);
        }
        let code = reply
            .json
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("request_failed");
        let message = redact(&format!("Slack {method}: {code}"), secrets);
        Err(match code {
            "invalid_auth" | "not_authed" | "account_inactive" | "token_revoked"
            | "token_expired" => ConnectorError::new(ErrorKind::Auth, message),
            "ratelimited" => {
                ConnectorError::new(ErrorKind::RateLimited(Duration::from_secs(5)), message)
            }
            _ if reply.status >= 500 => ConnectorError::transient(message),
            _ => ConnectorError::new(ErrorKind::Rejected, message),
        })
    }

    fn open_connection(&self, app_token: &str) -> Result<String, ConnectorError> {
        let url = format!("{}/api/apps.connections.open", self.base);
        let reply = self.http.post_empty(
            &url,
            &[("Authorization", format!("Bearer {app_token}"))],
            &[app_token],
        )?;
        let json = Self::classify(reply, "apps.connections.open", &[app_token])?;
        json.get("url")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ConnectorError::new(ErrorKind::Rejected, "Slack apps.connections.open: no url")
            })
    }

    fn auth_test(&self, bot_token: &str) -> Result<Value, ConnectorError> {
        let url = format!("{}/api/auth.test", self.base);
        let reply = self.http.post_empty(
            &url,
            &[("Authorization", format!("Bearer {bot_token}"))],
            &[bot_token],
        )?;
        Self::classify(reply, "auth.test", &[bot_token])
    }
}

#[derive(Debug)]
struct SlackPoster {
    web: Web,
    bot_token: String,
}

impl Poster for SlackPoster {
    fn post(
        &self,
        chat: &str,
        thread: Option<&str>,
        _reply_to: Option<&str>,
        text: &str,
    ) -> Result<(), ConnectorError> {
        let mut body = json!({"channel": chat, "text": text});
        if let Some(thread) = thread {
            body["thread_ts"] = Value::String(thread.to_owned());
        }
        let url = format!("{}/api/chat.postMessage", self.web.base);
        let headers = [("Authorization", format!("Bearer {}", self.bot_token))];
        with_rate_limit_retry(|| {
            let reply = self
                .web
                .http
                .post_json(&url, &headers, &body, &[&self.bot_token])?;
            Web::classify(reply, "chat.postMessage", &[&self.bot_token])
        })
        .map(|_| ())
    }
}

/// Remove `<@BOT>` mentions and surrounding noise from Slack text.
fn clean_text(text: &str, bot_user: &str) -> String {
    let tag = format!("<@{bot_user}>");
    text.replace(&tag, " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The files of a message. They are named to the agent but not downloaded.
fn attached_files(event: &Value) -> Vec<Media> {
    let text = |file: &Value, key: &str| {
        file.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    event
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|file| Media {
            kind: "document".to_owned(),
            file_id: text(file, "id"),
            file_name: text(file, "name"),
            mime: text(file, "mimetype"),
            local_path: String::new(),
        })
        .collect()
}

/// A yes or no that does not mention the bot.
fn is_plain_answer(event: &Value, bot_user: &str) -> bool {
    event
        .get("text")
        .and_then(Value::as_str)
        .is_some_and(|text| {
            !text.contains(&format!("<@{bot_user}>")) && crate::owner_approval::is_answer(text)
        })
}

/// Turn one envelope payload into an inbound message, if it is addressed to the bot.
pub(crate) fn parse_envelope(kind: &str, payload: &Value, bot_user: &str) -> Option<Inbound> {
    match kind {
        "events_api" => {
            let event = payload.get("event")?;
            let event_type = event.get("type").and_then(Value::as_str)?;
            let user = event.get("user").and_then(Value::as_str)?;
            // Other subtypes are edits, joins and the like; these two are still a person talking.
            let talks = matches!(
                event.get("subtype").and_then(Value::as_str),
                None | Some("file_share" | "thread_broadcast")
            );
            if user == bot_user || event.get("bot_id").is_some() || !talks {
                return None;
            }
            let channel_type = event
                .get("channel_type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let (direct, mentioned) = match event_type {
                "app_mention" => (false, true),
                // Channel messages that mention the bot also arrive as `app_mention`; only
                // one-to-one messages are taken from the `message` event.
                "message" if channel_type == "im" => (true, false),
                // Except a bare yes or no, which may answer an open approval question.
                "message" if is_plain_answer(event, bot_user) => (false, false),
                _ => return None,
            };
            let ts = event
                .get("ts")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let thread = event
                .get("thread_ts")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| (!direct).then(|| ts.clone()));
            Some(Inbound {
                kind: ConnectorKind::Slack,
                chat: event.get("channel").and_then(Value::as_str)?.to_owned(),
                user: user.to_owned(),
                user_name: String::new(),
                text: clean_text(
                    event
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    bot_user,
                ),
                message_id: ts,
                thread,
                direct,
                mentioned,
                media: attached_files(event),
            })
        }
        "slash_commands" => {
            let command = payload.get("command").and_then(Value::as_str)?;
            let args = payload
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            let text = if KEEP_SLASH.contains(&command) {
                format!("{command} {args}").trim().to_owned()
            } else if args.is_empty() {
                command.to_owned()
            } else {
                args.to_owned()
            };
            Some(Inbound {
                kind: ConnectorKind::Slack,
                chat: payload
                    .get("channel_id")
                    .and_then(Value::as_str)?
                    .to_owned(),
                user: payload.get("user_id").and_then(Value::as_str)?.to_owned(),
                user_name: payload
                    .get("user_name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                text,
                message_id: payload
                    .get("trigger_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                thread: None,
                direct: true,
                mentioned: true,
                media: Vec::new(),
            })
        }
        _ => None,
    }
}

pub(super) const SPEC: ConnectorSpec = ConnectorSpec {
    slug: "slack",
    title: "Slack",
    message_limit: 3900,
    secret_fields: &[
        ("app_token", "App-level token (xapp-)"),
        ("bot_token", "Bot token (xoxb-)"),
        ("config_token", "Configuration token (xoxe-)"),
    ],
    form: ConnectorForm {
        setup: Some(SetupAction {
            kind: SetupKind::SlackApp,
            title: "Create Slack app",
            hint: "korean.bots.paste_a_configuration_token_xoxe_above_then_crea",
            key: "bots.slack.create_app",
        }),
        rooms: true,
        overhears_rooms: true,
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
    let app_token = env.secret("app_token").unwrap_or_default();
    let bot_token = env.secret("bot_token").unwrap_or_default();
    let base = env.endpoint(DEFAULT_BASE);
    let web = Web {
        base: base.clone(),
        http: Http::new(Duration::from_secs(30)),
    };
    let poster: Arc<dyn Poster> = Arc::new(SlackPoster {
        web: web.clone(),
        bot_token: bot_token.clone(),
    });
    let handle = std::thread::spawn(move || {
        run(&web, &base, &app_token, &bot_token, &inbox, &status, &stop)
    });
    (poster, handle)
}

fn fail(status: &StatusCell, text: &str) {
    set_status(status, ConnectorStatus::Failed(text.to_owned()));
}

fn run(
    web: &Web,
    base: &str,
    app_token: &str,
    bot_token: &str,
    inbox: &Sender<Delivery>,
    status: &StatusCell,
    stop: &AtomicBool,
) {
    if app_token.is_empty() || bot_token.is_empty() {
        fail(status, "Add both the app-level token and the bot token");
        return;
    }
    if let Err(problem) = validate_endpoint(base) {
        fail(status, &problem);
        return;
    }
    let Some((bot_user, identity)) = session::connect(
        status,
        stop,
        |_| "Slack rejected the bot token. Reconnect with a new token.".to_owned(),
        || {
            let me = web.auth_test(bot_token)?;
            let user = me
                .get("user_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let name = me.get("user").and_then(Value::as_str).unwrap_or("bot");
            let team = me.get("team").and_then(Value::as_str).unwrap_or_default();
            Ok((user, format!("{name} in {team}")))
        },
    ) else {
        return;
    };
    let mut seen = RecentIds::default();
    let mut attempt = 0u32;
    while !stop.load(Ordering::SeqCst) {
        let url = match web.open_connection(app_token) {
            Ok(url) => url,
            Err(err) if err.kind == ErrorKind::Auth => {
                fail(
                    status,
                    "Slack rejected the app-level token (needs connections:write).",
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
        };
        if let Err(problem) = validate_socket_url(&url, &SOCKET_DOMAINS) {
            fail(status, &problem);
            return;
        }
        match session(&url, &bot_user, &identity, inbox, status, stop, &mut seen) {
            End::Stopped => return,
            End::Reconnect => attempt = 0,
            End::Failed(text) => {
                set_status(status, ConnectorStatus::Retrying(text));
                if !sleep_unless_stopped(backoff(attempt), stop) {
                    return;
                }
                attempt += 1;
            }
            End::LinkDisabled => {
                set_status(
                    status,
                    ConnectorStatus::Retrying(
                        "Socket Mode is turned off for this Slack app.".to_owned(),
                    ),
                );
                if !sleep_unless_stopped(Duration::from_secs(10), stop) {
                    return;
                }
            }
        }
    }
}

enum End {
    Stopped,
    Reconnect,
    LinkDisabled,
    Failed(String),
}

fn session(
    url: &str,
    bot_user: &str,
    identity: &str,
    inbox: &Sender<Delivery>,
    status: &StatusCell,
    stop: &AtomicBool,
    seen: &mut RecentIds,
) -> End {
    let mut ws = match WsClient::connect(url) {
        Ok(ws) => ws,
        Err(err) => return End::Failed(format!("cannot open the Slack socket: {err}")),
    };
    while !stop.load(Ordering::SeqCst) {
        let text = match ws.recv_timeout(SLICE) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(err) => {
                let text = err.to_string();
                return if close_code(&text).is_some() {
                    End::Reconnect
                } else {
                    End::Failed(text)
                };
            }
        };
        let Ok(frame) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        match frame
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "hello" => set_status(status, ConnectorStatus::Connected(identity.to_owned())),
            "disconnect" => {
                let reason = frame
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if reason == "warning" {
                    continue;
                }
                return if reason == "link_disabled" {
                    End::LinkDisabled
                } else {
                    End::Reconnect
                };
            }
            kind @ ("events_api" | "slash_commands" | "interactive") => {
                let Some(envelope) = frame.get("envelope_id").and_then(Value::as_str) else {
                    continue;
                };
                let payload = frame.get("payload").cloned().unwrap_or(Value::Null);
                let event_id = payload
                    .get("event_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if !event_id.as_ref().is_some_and(|id| seen.contains(id)) {
                    // The acknowledgement stops Slack resending, so the bot takes it first.
                    if let Some(message) = parse_envelope(kind, &payload, bot_user)
                        && !deliver(inbox, message)
                    {
                        return End::Stopped;
                    }
                    if let Some(id) = event_id {
                        seen.remember(id);
                    }
                }
                if ws
                    .send_text(&json!({"envelope_id": envelope}).to_string())
                    .is_err()
                {
                    return End::Reconnect;
                }
            }
            _ => {}
        }
    }
    ws.close(1000);
    End::Stopped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(inner: Value) -> Value {
        json!({"type": "event_callback", "event_id": "Ev1", "event": inner})
    }

    #[test]
    fn mentions_in_channels_open_a_thread() {
        let payload = event(
            json!({"type": "app_mention", "user": "U1", "text": "<@UBOT> what is up?", "ts": "1.2", "channel": "C1"}),
        );
        let inbound = parse_envelope("events_api", &payload, "UBOT").expect("inbound");
        assert_eq!(inbound.text, "what is up?");
        assert_eq!(inbound.thread.as_deref(), Some("1.2"));
        assert!(inbound.mentioned && !inbound.direct);
    }

    #[test]
    fn direct_messages_are_direct_and_channel_messages_are_left_to_app_mention() {
        let dm = event(
            json!({"type": "message", "channel_type": "im", "user": "U1", "text": "hi", "ts": "1.3", "channel": "D1"}),
        );
        let inbound = parse_envelope("events_api", &dm, "UBOT").expect("inbound");
        assert!(inbound.direct && inbound.thread.is_none());
        let channel = event(
            json!({"type": "message", "channel_type": "channel", "user": "U1", "text": "<@UBOT> hi", "ts": "1.4", "channel": "C1"}),
        );
        assert!(parse_envelope("events_api", &channel, "UBOT").is_none());
    }

    #[test]
    fn own_bot_and_edited_messages_are_ignored() {
        let own = event(
            json!({"type": "app_mention", "user": "UBOT", "text": "x", "ts": "1", "channel": "C"}),
        );
        assert!(parse_envelope("events_api", &own, "UBOT").is_none());
        let bot = event(
            json!({"type": "message", "channel_type": "im", "user": "U2", "bot_id": "B1", "text": "x", "ts": "1", "channel": "D"}),
        );
        assert!(parse_envelope("events_api", &bot, "UBOT").is_none());
        let edited = event(
            json!({"type": "message", "subtype": "message_changed", "channel_type": "im", "user": "U2", "ts": "1", "channel": "D"}),
        );
        assert!(parse_envelope("events_api", &edited, "UBOT").is_none());
    }

    #[test]
    fn a_direct_message_with_a_file_is_delivered_with_the_file_named() {
        let shared = event(
            json!({"type": "message", "subtype": "file_share", "channel_type": "im", "user": "U1", "text": "", "ts": "1.5", "channel": "D1",
                "files": [{"id": "F1", "name": "notes.pdf", "mimetype": "application/pdf"}]}),
        );
        let inbound = parse_envelope("events_api", &shared, "UBOT").expect("inbound");
        assert_eq!(inbound.media[0].file_name, "notes.pdf");
    }

    #[test]
    fn slash_commands_keep_known_commands_and_unwrap_the_rest() {
        let status = json!({"command": "/status", "text": "", "channel_id": "C1", "user_id": "U1", "user_name": "ada", "trigger_id": "t"});
        assert_eq!(
            parse_envelope("slash_commands", &status, "UBOT")
                .expect("inbound")
                .text,
            "/status"
        );
        let ask = json!({"command": "/ask", "text": "summarise today", "channel_id": "C1", "user_id": "U1"});
        assert_eq!(
            parse_envelope("slash_commands", &ask, "UBOT")
                .expect("inbound")
                .text,
            "summarise today"
        );
    }
}
