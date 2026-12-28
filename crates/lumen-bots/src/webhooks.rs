//! Webhook ingress: verified webhook deliveries land in an inbox file written by the companion
//! server; the app drains it and turns matching events into bot runs.

use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_common::fslock::lock_file;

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

/// Lock shared with the companion's ingress: held around each append and around intake.
const LOCK_FILE: &str = "webhook-inbox.jsonl.lock";
/// Folder of claimed events, one file each, kept until the event is handled.
const CLAIMED_DIR: &str = "webhook-claimed";
/// Keys of the latest handled events, one per line.
const HANDLED_FILE: &str = "webhook-handled.txt";
const HANDLED_CAP: usize = 2_000;
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// An event claimed for handling. It is locked while this value lives; dropping it without
/// [`Claim::finish`] (a stop or a crash) leaves it to be claimed again.
#[derive(Debug)]
pub struct Claim {
    pub event: WebhookEvent,
    root: PathBuf,
    key: String,
    _lock: File,
}

impl Claim {
    /// Names this delivery: the same across redeliveries.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Record the event as handled and delete it.
    pub fn finish(self) {
        // Recorded first: a crash in between must not run it again. Without the lock the claim
        // stays and comes back, which beats forgetting it.
        let Ok(_inbox) = lock_file(&self.root.join(LOCK_FILE), LOCK_WAIT) else {
            return;
        };
        let mut handled = read_handled(&self.root);
        handled.push(self.key.clone());
        let skip = handled.len().saturating_sub(HANDLED_CAP);
        let text: String = handled[skip..]
            .iter()
            .map(|key| format!("{key}\n"))
            .collect();
        if lumen_core::fsutil::write_private(&self.root.join(HANDLED_FILE), text).is_err() {
            return;
        }
        let path = self.root.join(CLAIMED_DIR).join(&self.key);
        let _ = std::fs::remove_file(path.with_extension("json"));
        let _ = std::fs::remove_file(path.with_extension("lock"));
    }
}

fn read_handled(root: &Path) -> Vec<String> {
    std::fs::read_to_string(root.join(HANDLED_FILE))
        .map(|text| text.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// FNV-1a: stable across builds, and safe as a file name whatever the provider sent.
fn hashed(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// Turn the inbox, and any batch a crash left half-way, into one claim file per new event.
fn intake(root: &Path) {
    let inbox = inbox_path(root);
    let leftover = |name: &str| name.starts_with(INBOX_FILE) && name.ends_with(".claimed");
    let batches = || -> Vec<PathBuf> {
        std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_str().is_some_and(leftover))
            .map(|entry| entry.path())
            .collect()
    };
    if !inbox.exists() && batches().is_empty() {
        return;
    }
    let Ok(_inbox) = lock_file(&root.join(LOCK_FILE), LOCK_WAIT) else {
        return;
    };
    if inbox.exists() {
        let batch = root.join(format!("{INBOX_FILE}.{}.claimed", crate::ids::new_id("in")));
        let _ = std::fs::rename(&inbox, batch);
    }
    let claimed = root.join(CLAIMED_DIR);
    if std::fs::create_dir_all(&claimed).is_err() {
        return;
    }
    let handled: HashSet<String> = read_handled(root).into_iter().collect();
    for batch in batches() {
        let Ok(bytes) = std::fs::read(&batch) else {
            continue;
        };
        let (mut damaged, mut stored) = (false, true);
        for (index, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            let Ok(event) = serde_json::from_str::<WebhookEvent>(line) else {
                damaged |= !line.trim().is_empty();
                continue;
            };
            // Without a delivery id only the place in this batch names the event.
            let key = hashed(&if event.delivery.is_empty() {
                format!("{}\u{1f}{index}", batch.display())
            } else {
                format!(
                    "{}\u{1f}{}\u{1f}{}",
                    event.bot_id, event.hook_id, event.delivery
                )
            });
            let path = claimed.join(&key).with_extension("json");
            if !handled.contains(&key) && !path.exists() {
                stored &= lumen_core::fsutil::write_private(&path, line).is_ok();
            }
        }
        if damaged {
            // Keep undecodable deliveries for inspection instead of discarding them.
            lumen_core::fsutil::preserve_corrupt(&batch);
        }
        if stored {
            let _ = std::fs::remove_file(&batch);
        }
    }
}

/// Claim every event waiting to be handled, oldest first: new arrivals and those whose earlier
/// holder went away. Events another holder (thread or process) is handling are skipped.
#[must_use]
pub fn claim_inbox(bots_root: &Path) -> Vec<Claim> {
    intake(bots_root);
    let claimed = bots_root.join(CLAIMED_DIR);
    let mut claims: Vec<Claim> = std::fs::read_dir(&claimed)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()? != "json" {
                return None;
            }
            let key = path.file_stem()?.to_str()?.to_owned();
            let lock = lock_file(&path.with_extension("lock"), Duration::ZERO).ok()?;
            // Read under the lock: the last holder may just have finished it.
            let Ok(text) = std::fs::read_to_string(&path) else {
                let _ = std::fs::remove_file(path.with_extension("lock"));
                return None;
            };
            let event = serde_json::from_str(&text).ok()?;
            Some(Claim {
                event,
                root: bots_root.to_path_buf(),
                key,
                _lock: lock,
            })
        })
        .collect();
    claims.sort_by(|a, b| (a.event.at, &a.key).cmp(&(b.event.at, &b.key)));
    claims
}

/// Claim and finish everything waiting, for callers that have nothing left to do once they
/// hold the events. A runner uses [`claim_inbox`] and finishes each claim after its run.
#[must_use]
pub fn take_inbox(bots_root: &Path) -> Vec<WebhookEvent> {
    claim_inbox(bots_root)
        .into_iter()
        .map(|claim| {
            let event = claim.event.clone();
            claim.finish();
            event
        })
        .collect()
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

    fn append(root: &Path, event: &WebhookEvent) {
        std::fs::create_dir_all(root).expect("dir");
        let mut text = std::fs::read_to_string(inbox_path(root)).unwrap_or_default();
        text.push_str(&encode_event(event));
        text.push('\n');
        std::fs::write(inbox_path(root), text).expect("write");
    }

    #[test]
    fn a_claimed_event_that_was_never_handled_comes_back() {
        let dir = TestDir::new("bot-webhook-redeliver");
        let root = dir.join("bots");
        append(&root, &event(WebhookProvider::GitHub, "push"));
        let held = claim_inbox(&root);
        assert_eq!(held.len(), 1);
        assert!(claim_inbox(&root).is_empty(), "one holder at a time");
        // The process stops between the claim and the handling.
        drop(held);
        let mut again = claim_inbox(&root);
        assert_eq!(again.len(), 1);
        again.remove(0).finish();
        assert!(claim_inbox(&root).is_empty());
    }

    #[test]
    fn a_delivery_id_is_handled_once() {
        let dir = TestDir::new("bot-webhook-dedupe");
        let root = dir.join("bots");
        let mut one = event(WebhookProvider::GitHub, "push");
        append(&root, &one);
        append(&root, &one);
        let mut claims = claim_inbox(&root);
        assert_eq!(claims.len(), 1);
        claims.remove(0).finish();
        // The provider sends it again.
        append(&root, &one);
        assert!(claim_inbox(&root).is_empty());
        // Without an id each delivery counts.
        one.delivery = String::new();
        append(&root, &one);
        append(&root, &one);
        assert_eq!(take_inbox(&root).len(), 2);
    }

    #[test]
    fn a_batch_left_by_a_crash_is_taken_in() {
        let dir = TestDir::new("bot-webhook-batch");
        let root = dir.join("bots");
        append(&root, &event(WebhookProvider::GitHub, "push"));
        std::fs::rename(
            inbox_path(&root),
            root.join(format!("{INBOX_FILE}.7.claimed")),
        )
        .expect("rename");
        assert_eq!(take_inbox(&root).len(), 1);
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
