//! Webhook ingress: verified webhook deliveries land in an inbox file written by the companion
//! server; the app drains it and turns matching events into bot runs.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Bot, WebhookConfig, WebhookProvider};

/// Inbox file under the bots directory.
pub const INBOX_FILE: &str = "webhook-inbox.jsonl";
/// Most payload characters kept in one inbox record.
pub const PAYLOAD_CAP: usize = 24_000;

/// One verified delivery.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WebhookEvent {
    pub at: u64,
    pub bot_id: String,
    pub hook_id: String,
    pub provider: WebhookProvider,
    /// Provider event name (`pull_request`, `Issue`, …).
    pub event: String,
    pub delivery: String,
    #[serde(default)]
    pub payload: Value,
}

/// A new webhook id (`wh_<12 hex>`).
#[must_use]
pub fn new_hook_id() -> String {
    crate::ids::new_id("wh")
}

/// The inbox file for a bots directory.
#[must_use]
pub fn inbox_path(bots_root: &Path) -> PathBuf {
    bots_root.join(INBOX_FILE)
}

/// Claim and parse the inbox. The file is renamed before reading so a delivery arriving at the
/// same time is never lost or read twice.
#[must_use]
pub fn take_inbox(bots_root: &Path) -> Vec<WebhookEvent> {
    let path = inbox_path(bots_root);
    if !path.exists() {
        return Vec::new();
    }
    let claimed = bots_root.join(format!("{INBOX_FILE}.{}.claimed", std::process::id()));
    if std::fs::rename(&path, &claimed).is_err() {
        return Vec::new();
    }
    let text = std::fs::read_to_string(&claimed).unwrap_or_default();
    let mut damaged = false;
    let events = text
        .lines()
        .filter_map(|line| {
            let event = serde_json::from_str::<WebhookEvent>(line).ok();
            damaged |= event.is_none() && !line.trim().is_empty();
            event
        })
        .collect();
    if damaged {
        // Keep undecodable deliveries for inspection instead of discarding them.
        lumen_core::fsutil::preserve_corrupt(&claimed);
    }
    let _ = std::fs::remove_file(&claimed);
    events
}

/// Whether `webhook` accepts `event` (enabled, provider matches, and the event name is in the
/// list when one is set).
#[must_use]
pub fn accepts(webhook: &WebhookConfig, event: &WebhookEvent) -> bool {
    webhook.enabled
        && webhook.provider == event.provider
        && (webhook.events.is_empty()
            || webhook
                .events
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&event.event)))
}

/// The prompt a bot runs when an accepted webhook arrives.
#[must_use]
pub fn prompt(bot: &Bot, event: &WebhookEvent) -> String {
    let payload = compact_payload(&event.payload);
    format!(
        "A {provider} webhook arrived for you: {kind} ({delivery}).\nPayload:\n{payload}\nDecide what {name} should do about it and report briefly. Do not write to {provider} unless the owner asked.",
        provider = event.provider.title(),
        kind = event.event,
        delivery = if event.delivery.is_empty() {
            "no delivery id"
        } else {
            event.delivery.as_str()
        },
        name = bot.name,
    )
}

fn compact_payload(payload: &Value) -> String {
    let text = match payload {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let clipped: String = text.chars().take(PAYLOAD_CAP).collect();
    clipped
}

/// Append one record line (used by tests and by the companion's ingress format).
#[must_use]
pub fn encode_event(event: &WebhookEvent) -> String {
    let mut line = serde_json::to_string(event).unwrap_or_default();
    if line.len() > PAYLOAD_CAP * 2 {
        let trimmed = WebhookEvent {
            payload: Value::String(compact_payload(&event.payload)),
            ..event.clone()
        };
        line = serde_json::to_string(&trimmed).unwrap_or_default();
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;
    use serde_json::json;

    fn event(provider: WebhookProvider, name: &str) -> WebhookEvent {
        WebhookEvent {
            at: 10,
            bot_id: "b1".into(),
            hook_id: "h1".into(),
            provider,
            event: name.into(),
            delivery: "d1".into(),
            payload: json!({"action": "opened", "number": 7}),
        }
    }

    #[test]
    fn inbox_round_trips_and_is_claimed_once() {
        let dir = TestDir::new("bot-webhook-inbox");
        let root = dir.join("bots");
        std::fs::create_dir_all(&root).expect("dir");
        let line = encode_event(&event(WebhookProvider::GitHub, "pull_request"));
        std::fs::write(inbox_path(&root), format!("{line}\nnot json\n")).expect("write");
        let taken = take_inbox(&root);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].event, "pull_request");
        assert!(take_inbox(&root).is_empty());
    }

    #[test]
    fn providers_are_stored_under_the_names_the_companion_verifies() {
        for provider in WebhookProvider::ALL {
            assert_eq!(
                serde_json::to_value(provider).ok(),
                Some(json!(provider.slug()))
            );
        }
        // Written by earlier builds.
        assert_eq!(
            serde_json::from_value::<WebhookProvider>(json!("git_hub")).ok(),
            Some(WebhookProvider::GitHub)
        );
    }

    #[test]
    fn acceptance_checks_provider_event_and_enabled() {
        let event = event(WebhookProvider::Linear, "Issue");
        let mut hook = WebhookConfig {
            id: "h1".into(),
            provider: WebhookProvider::Linear,
            enabled: true,
            events: vec!["Issue".into()],
        };
        assert!(accepts(&hook, &event));
        hook.events = vec!["Comment".into()];
        assert!(!accepts(&hook, &event));
        hook.events.clear();
        assert!(accepts(&hook, &event));
        hook.enabled = false;
        assert!(!accepts(&hook, &event));
        hook.enabled = true;
        hook.provider = WebhookProvider::GitHub;
        assert!(!accepts(&hook, &event));
    }

    #[test]
    fn prompt_names_the_event_and_keeps_the_payload_bounded() {
        let bot = Bot {
            id: "b1".into(),
            name: "Ada".into(),
            ..Bot::default()
        };
        let mut big = event(WebhookProvider::GitHub, "pull_request");
        big.payload = Value::String("x".repeat(PAYLOAD_CAP * 3));
        let text = prompt(&bot, &big);
        assert!(text.contains("pull_request") && text.contains("Ada"));
        assert!(text.len() < PAYLOAD_CAP + 500);
    }
}
