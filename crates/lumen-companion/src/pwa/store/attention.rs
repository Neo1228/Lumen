//! Decisions waited on outside the desktop's chats (bots, orchestration workers), written by the
//! desktop beside its state snapshot so paired phones see them in the same approvals list.
//! A phone answers them like any other: by id, through the approvals queue.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_core::fsutil::FileLock;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::MAX_STATE_BYTES;
use super::fsio::{read_capped, write_private_atomic};

const ATTENTION_FILE: &str = "companion-attention.json";
/// Guards every read-modify-write of [`ATTENTION_FILE`] and of the liveness locks.
const ATTENTION_LOCK_FILE: &str = "companion-attention.lock";
/// One lock per publishing process, held while it lives.
const LIVE_DIR: &str = "companion-attention-live";
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
/// Bits of a card id below the number its process drew once: the rest names the publisher.
const COUNTER_BITS: u32 = 20;
/// What the desktop's own pending approvals are labelled with.
const DESKTOP_OWNER: &str = "chat";

/// One decision waited on outside the chats.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionCard {
    pub id: u64,
    /// `bot` or `orchestration`.
    pub owner: String,
    /// The card's heading: who asks, in the desktop's language.
    pub title: String,
    pub tool: String,
    pub detail: String,
    /// Unix seconds after which the asker has given up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<u64>,
}

/// Replace the cards phones are shown; an empty list removes them.
///
/// # Errors
/// The file cannot be written or removed.
pub fn publish_attention(data_dir: &Path, cards: &[AttentionCard]) -> Result<(), String> {
    let path = data_dir.join(ATTENTION_FILE);
    if cards.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(format!("io: {err}")),
            _ => Ok(()),
        };
    }
    let text = serde_json::to_vec(cards).map_err(|err| format!("encode attention: {err}"))?;
    write_private_atomic(&path, &text)
}

fn cards(data_dir: &Path) -> Vec<AttentionCard> {
    read_capped(&data_dir.join(ATTENTION_FILE), MAX_STATE_BYTES)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn live_path(data_dir: &Path, publisher: u64) -> PathBuf {
    data_dir.join(LIVE_DIR).join(format!("{publisher:x}.lock"))
}

fn chats_path(data_dir: &Path, publisher: u64) -> PathBuf {
    live_path(data_dir, publisher).with_extension("chats")
}

/// Whether the process behind `publisher` has exited. One that never registered counts as
/// running.
fn exited(data_dir: &Path, publisher: u64) -> bool {
    File::options()
        .write(true)
        .open(live_path(data_dir, publisher))
        .is_ok_and(|file| file.try_lock().is_ok())
}

/// This process's share of the cards phones are shown. Processes sharing a data folder each
/// publish their own; those of a process that exited are no longer shown.
#[derive(Debug)]
pub struct AttentionPublisher {
    data_dir: PathBuf,
    publisher: u64,
    alive: Option<FileLock>,
    /// The chat cards last written, so an unchanged list is not written again.
    chats: Vec<u8>,
}

impl AttentionPublisher {
    /// The publisher of the cards numbered like `first_id`: all above its low 20 bits.
    #[must_use]
    pub fn new(data_dir: &Path, first_id: u64) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            publisher: first_id >> COUNTER_BITS,
            alive: None,
            chats: Vec::new(),
        }
    }

    /// Replace the cards of this process; an empty list removes them. Those of other running
    /// processes stay.
    ///
    /// # Errors
    /// Another process holds the list too long, or it cannot be written or removed.
    pub fn publish(&mut self, own: &[AttentionCard]) -> Result<(), String> {
        let lock_path = self.data_dir.join(ATTENTION_LOCK_FILE);
        let _lock = FileLock::acquire(&lock_path, LOCK_TIMEOUT)
            .ok_or_else(|| "io: timed out locking the attention list".to_owned())?;
        if !own.is_empty() {
            self.register();
        }
        let mut all = cards(&self.data_dir);
        all.retain(|card| {
            let other = card.id >> COUNTER_BITS;
            other != self.publisher && !exited(&self.data_dir, other)
        });
        all.extend_from_slice(own);
        publish_attention(&self.data_dir, &all)?;
        self.forget_exited();
        Ok(())
    }

    /// Replace the chat cards of this process, as its own snapshot words them. The snapshot
    /// file holds only the chats of whichever process saved last, so phones are shown these too.
    ///
    /// # Errors
    /// Another process holds the list too long, or the cards cannot be written or removed.
    pub fn publish_chats(&mut self, own: &[Value]) -> Result<(), String> {
        let text = if own.is_empty() {
            Vec::new()
        } else {
            serde_json::to_vec(own).map_err(|err| format!("encode attention: {err}"))?
        };
        if text == self.chats {
            return Ok(());
        }
        let lock_path = self.data_dir.join(ATTENTION_LOCK_FILE);
        let _lock = FileLock::acquire(&lock_path, LOCK_TIMEOUT)
            .ok_or_else(|| "io: timed out locking the attention list".to_owned())?;
        let path = chats_path(&self.data_dir, self.publisher);
        if text.is_empty() {
            match std::fs::remove_file(&path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("io: {err}"));
                }
                _ => {}
            }
        } else {
            self.register();
            write_private_atomic(&path, &text)?;
        }
        self.chats = text;
        self.forget_exited();
        Ok(())
    }

    /// Hold this process's liveness lock. Call under the list lock, so no other process takes
    /// the new file for one left behind.
    fn register(&mut self) {
        if self.alive.is_none() {
            self.alive =
                FileLock::acquire(&live_path(&self.data_dir, self.publisher), LOCK_TIMEOUT);
        }
    }

    /// Remove what exited processes left. Call under the list lock, after their cards are gone.
    fn forget_exited(&self) {
        for entry in std::fs::read_dir(self.data_dir.join(LIVE_DIR))
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "lock")
                && File::options()
                    .write(true)
                    .open(&path)
                    .is_ok_and(|file| file.try_lock().is_ok())
            {
                let _ = std::fs::remove_file(path.with_extension("chats"));
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Append the chat cards of running processes that the snapshot does not list.
fn merge_chats(data_dir: &Path, approvals: &mut Vec<Value>) {
    let mut listed: HashSet<u64> = approvals
        .iter()
        .filter_map(|approval| approval.get("id")?.as_u64())
        .collect();
    let mut files: Vec<PathBuf> = std::fs::read_dir(data_dir.join(LIVE_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "chats"))
        .collect();
    files.sort();
    for path in files {
        let running = File::options()
            .write(true)
            .open(path.with_extension("lock"))
            .is_ok_and(|file| file.try_lock().is_err());
        let cards: Vec<Value> = running
            .then(|| read_capped(&path, MAX_STATE_BYTES))
            .flatten()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        approvals.extend(cards.into_iter().filter(|card| {
            card.get("id")
                .and_then(Value::as_u64)
                .is_some_and(|id| listed.insert(id))
        }));
    }
}

/// The ids of the requests phones are shown, `None` before the desktop wrote its snapshot.
#[must_use]
pub fn waiting_approvals(data_dir: &Path) -> Option<Vec<u64>> {
    super::snapshot::waiting_ids(data_dir)
}

/// The cards of running processes, each worker request once: every process lists the requests
/// of the shared run logs under its own numbers.
fn shown(data_dir: &Path) -> Vec<AttentionCard> {
    let mut all = cards(data_dir);
    all.retain(|card| !exited(data_dir, card.id >> COUNTER_BITS));
    all.sort_by_key(|card| card.id);
    let mut listed_by: HashMap<(String, String), u64> = HashMap::new();
    let mut seen = HashSet::new();
    all.retain(|card| {
        if card.owner != "orchestration" {
            return true;
        }
        let publisher = card.id >> COUNTER_BITS;
        let request = (card.title.clone(), card.detail.clone());
        seen.insert(card.id) && *listed_by.entry(request).or_insert(publisher) == publisher
    });
    all
}

/// Put the published cards that have not expired into the snapshot's `approvals`, each approval
/// saying who is waiting.
pub(super) fn merge(data_dir: &Path, state: &mut Value) {
    let Some(state) = state.as_object_mut() else {
        return;
    };
    let now = lumen_core::timeutil::now_secs();
    let waiting: Vec<Value> = shown(data_dir)
        .into_iter()
        .filter(|card| card.expires.is_none_or(|at| at > now))
        .filter_map(|card| serde_json::to_value(card).ok())
        .collect();
    if !state.contains_key("approvals") {
        let mut chats = Vec::new();
        merge_chats(data_dir, &mut chats);
        if waiting.is_empty() && chats.is_empty() {
            return;
        }
        state.insert("approvals".to_owned(), Value::Array(chats));
    }
    let Some(approvals) = state.get_mut("approvals").and_then(Value::as_array_mut) else {
        return;
    };
    merge_chats(data_dir, approvals);
    for approval in approvals.iter_mut().filter_map(Value::as_object_mut) {
        approval
            .entry("owner")
            .or_insert_with(|| Value::from(DESKTOP_OWNER));
    }
    approvals.extend(waiting);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pwa::store::state_body;

    #[test]
    fn phones_see_bot_and_orchestration_requests_in_the_approvals_list() -> Result<(), String> {
        let dir = crate::test_dir::TestDir::new("attention")?;
        std::fs::write(
            dir.join(lumen_core::paths::COMPANION_STATE_FILE),
            r#"{"approvals":[{"id":1,"tool":"run_command","detail":"ls"}]}"#,
        )
        .map_err(|err| err.to_string())?;
        let card = |id, expires| AttentionCard {
            id,
            owner: "bot".to_owned(),
            title: "A bot asks".to_owned(),
            tool: "run_command".to_owned(),
            detail: "deploy --token sk-abcdefghijklmnopqrstuvwxyz012345".to_owned(),
            expires,
        };
        publish_attention(&dir, &[card(2, None), card(3, Some(1))])?;
        let shown = |dir: &Path| -> Result<Value, String> {
            serde_json::from_slice(&state_body(dir).ok_or("no state")?)
                .map_err(|err| err.to_string())
        };
        let state = shown(&dir)?;
        let approvals = state["approvals"].as_array().ok_or("approvals")?;
        let listed: Vec<(u64, &str)> = approvals
            .iter()
            .filter_map(|item| Some((item["id"].as_u64()?, item["owner"].as_str()?)))
            .collect();
        assert_eq!(listed, [(1, "chat"), (2, "bot")], "expired cards are gone");
        assert!(
            !state.to_string().contains("abcdefghijklmnopqrstuvwxyz"),
            "a card is redacted like any approval"
        );
        publish_attention(&dir, &[])?;
        assert_eq!(shown(&dir)?["approvals"].as_array().map(Vec::len), Some(1));
        Ok(())
    }

    #[test]
    fn each_running_process_keeps_its_own_cards_and_a_worker_is_listed_once() -> Result<(), String>
    {
        let dir = crate::test_dir::TestDir::new("attention-publishers")?;
        let card = |id: u64, owner: &str, detail: &str| AttentionCard {
            id,
            owner: owner.to_owned(),
            title: "Asks".to_owned(),
            tool: "permission".to_owned(),
            detail: detail.to_owned(),
            expires: None,
        };
        let ids = |dir: &Path| -> Vec<u64> { shown(dir).iter().map(|card| card.id).collect() };
        let (one, two) = (1_u64 << COUNTER_BITS, 2_u64 << COUNTER_BITS);
        let mut first = AttentionPublisher::new(&dir, one);
        let mut second = AttentionPublisher::new(&dir, two);
        first.publish(&[card(one + 1, "orchestration", "rm -rf build")])?;
        second.publish(&[
            card(two + 1, "orchestration", "rm -rf build"),
            card(two + 2, "bot", "deploy"),
        ])?;
        assert_eq!(
            ids(&dir),
            [one + 1, two + 2],
            "the shared request shows once"
        );
        first.publish(&[])?;
        assert_eq!(ids(&dir), [two + 1, two + 2], "the other cards stay");
        drop(second);
        assert!(ids(&dir).is_empty(), "an exited process shows nothing");
        first.publish(&[])?;
        assert!(!dir.join(ATTENTION_FILE).exists());
        Ok(())
    }
}
