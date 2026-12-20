//! Routing decisions for inbound messages: who may ask, how often, and whether a message is a
//! command or a prompt. Pure logic with an explicit clock, so every rule is unit-tested.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::connector::Inbound;
use crate::model::ConnectorConfig;

/// Window of the per-sender rate limit.
pub const RATE_WINDOW: Duration = Duration::from_secs(60);
/// How often one sender is told they are not allowed (or rate limited).
pub const NOTICE_EVERY: Duration = Duration::from_secs(3600);
const RATE_NOTICE_EVERY: Duration = Duration::from_secs(60);

/// A slash command every connector understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Status,
    Stop,
    Help,
    /// Forget the conversation history of this chat.
    Reset,
}

/// The command in `text`, if the message is exactly one (`/status`, `/stop now`, `/start`).
#[must_use]
pub fn parse_command(text: &str) -> Option<Command> {
    let first = text.split_whitespace().next()?.strip_prefix('/')?;
    match first.to_lowercase().as_str() {
        "status" => Some(Command::Status),
        "stop" | "cancel" => Some(Command::Stop),
        "help" | "start" => Some(Command::Help),
        "reset" | "new" => Some(Command::Reset),
        _ => None,
    }
}

/// What the router does with one message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Group chatter that does not address the bot.
    Ignore,
    /// The sender is not on the allow-list; `notify` says whether to tell them.
    Decline {
        notify: bool,
    },
    /// The sender is over the rate limit.
    Limited {
        notify: bool,
    },
    Command(Command),
    Prompt,
}

/// Sliding-window rate limiter and notice throttle, keyed by sender.
#[derive(Debug, Default)]
pub struct Gate {
    hits: HashMap<String, VecDeque<Instant>>,
    noticed: HashMap<String, Instant>,
}

impl Gate {
    fn notice(&mut self, key: String, every: Duration, now: Instant) -> bool {
        let due = self
            .noticed
            .get(&key)
            .is_none_or(|last| now.duration_since(*last) >= every);
        if due {
            self.noticed.insert(key, now);
            if self.noticed.len() > 512 {
                self.noticed
                    .retain(|_, at| now.duration_since(*at) < NOTICE_EVERY);
            }
        }
        due
    }

    /// Count one message from `key`; false when it is over `limit` per [`RATE_WINDOW`].
    fn admit(&mut self, key: &str, limit: u32, now: Instant) -> bool {
        let hits = self.hits.entry(key.to_owned()).or_default();
        while hits
            .front()
            .is_some_and(|at| now.duration_since(*at) >= RATE_WINDOW)
        {
            hits.pop_front();
        }
        if hits.len() >= limit as usize {
            return false;
        }
        hits.push_back(now);
        true
    }

    /// Decide what to do with `message` under `config`.
    pub fn decide(
        &mut self,
        config: &ConnectorConfig,
        message: &Inbound,
        now: Instant,
    ) -> Decision {
        if config.mention_only && !(message.direct || message.mentioned) {
            return Decision::Ignore;
        }
        if !config.allows(&message.chat, &message.user) {
            let notify = self.notice(
                format!("decline:{}:{}", message.chat, message.user),
                NOTICE_EVERY,
                now,
            );
            return Decision::Decline { notify };
        }
        let sender = format!("{}:{}", message.chat, message.user);
        if !self.admit(&sender, config.rate(), now) {
            let notify = self.notice(format!("rate:{sender}"), RATE_NOTICE_EVERY, now);
            return Decision::Limited { notify };
        }
        parse_command(&message.text).map_or(Decision::Prompt, Decision::Command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ConnectorKind;

    fn message(chat: &str, user: &str, text: &str) -> Inbound {
        Inbound {
            kind: ConnectorKind::Telegram,
            chat: chat.into(),
            user: user.into(),
            user_name: String::new(),
            text: text.into(),
            message_id: String::new(),
            thread: None,
            direct: true,
            mentioned: false,
            media: Vec::new(),
        }
    }

    fn config(rate: u32) -> ConnectorConfig {
        ConnectorConfig {
            allowed_users: vec!["u1".into()],
            rate_per_minute: rate,
            ..ConnectorConfig::new(ConnectorKind::Telegram)
        }
    }

    #[test]
    fn commands_parse() {
        assert_eq!(parse_command("/status"), Some(Command::Status));
        assert_eq!(parse_command("/STOP now"), Some(Command::Stop));
        assert_eq!(parse_command("/start"), Some(Command::Help));
        assert_eq!(parse_command("/new"), Some(Command::Reset));
        assert_eq!(parse_command("status"), None);
        assert_eq!(parse_command("/deploy"), None);
        assert_eq!(parse_command(""), None);
    }

    #[test]
    fn group_chatter_is_ignored_unless_addressed() {
        let mut gate = Gate::default();
        let mut chatter = message("g", "u1", "hello all");
        chatter.direct = false;
        assert_eq!(
            gate.decide(&config(6), &chatter, Instant::now()),
            Decision::Ignore
        );
        chatter.mentioned = true;
        assert_eq!(
            gate.decide(&config(6), &chatter, Instant::now()),
            Decision::Prompt
        );
    }

    #[test]
    fn strangers_are_declined_with_one_notice_an_hour() {
        let mut gate = Gate::default();
        let stranger = message("c", "x", "hi");
        let start = Instant::now();
        assert_eq!(
            gate.decide(&config(6), &stranger, start),
            Decision::Decline { notify: true }
        );
        assert_eq!(
            gate.decide(&config(6), &stranger, start + Duration::from_secs(5)),
            Decision::Decline { notify: false }
        );
        assert_eq!(
            gate.decide(
                &config(6),
                &stranger,
                start + NOTICE_EVERY + Duration::from_secs(1)
            ),
            Decision::Decline { notify: true }
        );
    }

    #[test]
    fn an_empty_allow_list_admits_nobody_and_a_chat_entry_admits_its_members() {
        let mut gate = Gate::default();
        let open = ConnectorConfig::new(ConnectorKind::Telegram);
        let now = Instant::now();
        assert!(matches!(
            gate.decide(&open, &message("c", "u1", "hi"), now),
            Decision::Decline { .. }
        ));
        let chat_only = ConnectorConfig {
            allowed_chats: vec!["c".into()],
            ..open
        };
        assert_eq!(
            gate.decide(&chat_only, &message("c", "anyone", "hi"), now),
            Decision::Prompt
        );
    }

    #[test]
    fn rate_limit_applies_per_sender_and_recovers_after_the_window() {
        let mut gate = Gate::default();
        let cfg = config(2);
        let start = Instant::now();
        assert_eq!(
            gate.decide(&cfg, &message("c", "u1", "a"), start),
            Decision::Prompt
        );
        assert_eq!(
            gate.decide(&cfg, &message("c", "u1", "b"), start),
            Decision::Prompt
        );
        assert_eq!(
            gate.decide(&cfg, &message("c", "u1", "c"), start),
            Decision::Limited { notify: true }
        );
        assert_eq!(
            gate.decide(&cfg, &message("c", "u1", "d"), start),
            Decision::Limited { notify: false }
        );
        assert_eq!(
            gate.decide(&cfg, &message("c2", "u1", "a"), start),
            Decision::Prompt,
            "another chat has its own budget"
        );
        assert_eq!(
            gate.decide(&cfg, &message("c", "u1", "e"), start + RATE_WINDOW),
            Decision::Prompt
        );
    }

    #[test]
    fn a_room_can_turn_off_mention_gating() {
        let mut gate = Gate::default();
        let mut group = message("g", "u1", "hello all");
        group.direct = false;
        let cfg = ConnectorConfig {
            mention_only: false,
            ..config(6)
        };
        assert_eq!(gate.decide(&cfg, &group, Instant::now()), Decision::Prompt);
    }

    #[test]
    fn commands_are_recognised_after_the_gates() {
        let mut gate = Gate::default();
        assert_eq!(
            gate.decide(&config(6), &message("c", "u1", "/status"), Instant::now()),
            Decision::Command(Command::Status)
        );
    }
}
