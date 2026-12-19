//! The approvals queue: paired phones append decisions, the desktop claims them.
//!
//! Appends and claims are serialised by a lock file; a claim renames the queue away first, so a
//! concurrent append lands in a fresh file instead of being lost between read and delete.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use lumen_core::fsutil::FileLock;
use serde::Serialize;

use super::MAX_STATE_BYTES;
use super::fsio::{open_private_append, read_capped};

const APPROVALS_FILE: &str = "approvals.queue.json";
const APPROVALS_LOCK_FILE: &str = "approvals.queue.lock";
/// Long enough for a holder that is descheduled for a moment to release the lock; the lock is
/// only held for one file append or rename.
const APPROVALS_LOCK_TIMEOUT: Duration = Duration::from_secs(5);
/// A decision older than this is dropped when the desktop claims the queue: a tap that sat in the file
/// (desktop closed, phone offline) must not approve whatever request later reuses its number. Ids are
/// per-process counters, so after a restart `#3` means a different tool call than it did.
const DECISION_TTL_SECS: u64 = 120;
/// Clock skew tolerated between the phone-facing server and the claiming process.
const FUTURE_SKEW_SECS: u64 = 30;

static CLAIM_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A decision on a pending tool approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Approve,
    Deny,
}

impl Decision {
    /// Strict wire form accepted from phones.
    pub(crate) fn from_request(raw: &str) -> Option<Self> {
        match raw {
            "approve" => Some(Self::Approve),
            "deny" => Some(Self::Deny),
            _ => None,
        }
    }

    /// Lenient form accepted when reading the queue back (other writers use synonyms).
    fn from_queue(raw: &str) -> Option<Self> {
        match raw {
            "approve" | "approved" | "allow" => Some(Self::Approve),
            "deny" | "denied" | "reject" => Some(Self::Deny),
            _ => None,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Deny => "deny",
        }
    }
}

/// One queue line; fields are in key order to match the previous `serde_json::Value` rendering.
#[derive(Serialize)]
struct QueueEntry {
    decision: &'static str,
    id: u64,
    kind: &'static str,
    unix: u64,
}

fn lock(data_dir: &Path) -> Option<FileLock> {
    FileLock::acquire(&data_dir.join(APPROVALS_LOCK_FILE), APPROVALS_LOCK_TIMEOUT)
}

pub(crate) fn append_approval(data_dir: &Path, id: u64, decision: Decision) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|err| format!("io: {err}"))?;
    let _lock =
        lock(data_dir).ok_or_else(|| "io: timed out locking approvals queue".to_string())?;
    let path = data_dir.join(APPROVALS_FILE);
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() >= MAX_STATE_BYTES) {
        return Err("io: approvals queue is full".to_string());
    }
    let mut file =
        open_private_append(&path).map_err(|err| format!("open approvals queue: {err}"))?;
    let mut line = serde_json::to_string(&QueueEntry {
        decision: decision.as_str(),
        id,
        kind: "approval",
        unix: lumen_core::timeutil::now_secs(),
    })
    .map_err(|err| format!("encode approval: {err}"))?;
    line.push('\n');
    file.write_all(line.as_bytes())
        .map_err(|err| format!("write approvals queue: {err}"))
}

/// Atomically claim queued approval decisions so a concurrent append cannot be
/// lost between read and delete. Returns `(id, "approve"|"deny")` pairs.
pub fn take_approvals(data_dir: &Path) -> Vec<(u64, String)> {
    let path = data_dir.join(APPROVALS_FILE);
    if !path.exists() {
        return Vec::new();
    }
    let Some(_lock) = lock(data_dir) else {
        return Vec::new();
    };
    if !path.exists() {
        return Vec::new();
    }
    let claimed = data_dir.join(format!(
        "approvals.queue.take.{}.{}",
        std::process::id(),
        CLAIM_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    if std::fs::rename(&path, &claimed).is_err() {
        return Vec::new();
    }
    let text =
        read_capped(&claimed, MAX_STATE_BYTES).and_then(|bytes| String::from_utf8(bytes).ok());
    let _ = std::fs::remove_file(&claimed);
    let now = lumen_core::timeutil::now_secs();
    text.as_deref()
        .map(|text| parse_queue(text, now))
        .unwrap_or_default()
}

/// Decisions from queue text; unreadable lines, unknown verdicts, entries without a timestamp and
/// entries outside the validity window (older than [`DECISION_TTL_SECS`], or stamped in the future) are
/// skipped.
fn parse_queue(text: &str, now: u64) -> Vec<(u64, String)> {
    text.lines()
        .filter_map(|line| {
            let value: serde_json::Value = serde_json::from_str(line).ok()?;
            let id = value.get("id")?.as_u64()?;
            let decision = Decision::from_queue(value.get("decision")?.as_str()?)?;
            let at = value.get("unix")?.as_u64()?;
            let fresh = at.saturating_add(DECISION_TTL_SECS) >= now
                && at <= now.saturating_add(FUTURE_SKEW_SECS);
            fresh.then(|| (id, decision.as_str().to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> Result<crate::test_dir::TestDir, String> {
        crate::test_dir::TestDir::new(&format!("approvals-{tag}"))
    }

    #[test]
    fn request_decisions_are_strict_and_queue_decisions_lenient() {
        assert_eq!(Decision::from_request("approve"), Some(Decision::Approve));
        assert_eq!(Decision::from_request("deny"), Some(Decision::Deny));
        assert_eq!(Decision::from_request("allow"), None);
        assert_eq!(Decision::from_request("Approve"), None);
        assert_eq!(Decision::from_queue("allow"), Some(Decision::Approve));
        assert_eq!(Decision::from_queue("reject"), Some(Decision::Deny));
        assert_eq!(Decision::from_queue("maybe"), None);
    }

    #[test]
    fn queue_lines_round_trip_and_bad_lines_are_skipped() {
        let text = concat!(
            "{\"decision\":\"approve\",\"id\":1,\"kind\":\"approval\",\"unix\":1000}\n",
            "garbage\n",
            "{\"id\":2,\"decision\":\"denied\",\"unix\":1000}\n",
            "{\"id\":3,\"decision\":\"maybe\",\"unix\":1000}\n",
            "{\"id\":-4,\"decision\":\"deny\",\"unix\":1000}\n",
            "{\"decision\":\"deny\",\"unix\":1000}\n"
        );
        assert_eq!(
            parse_queue(text, 1010),
            vec![(1, "approve".to_owned()), (2, "deny".to_owned())]
        );
    }

    #[test]
    fn stale_future_and_untimed_decisions_are_dropped() {
        let line = |unix: &str| format!("{{\"id\":9,\"decision\":\"approve\"{unix}}}\n");
        let now = 10_000;
        assert_eq!(parse_queue(&line(",\"unix\":10000"), now).len(), 1, "fresh");
        assert_eq!(
            parse_queue(&line(",\"unix\":9880"), now).len(),
            1,
            "exactly at the TTL"
        );
        assert!(
            parse_queue(&line(",\"unix\":9879"), now).is_empty(),
            "older than the TTL"
        );
        assert!(
            parse_queue(&line(",\"unix\":10031"), now).is_empty(),
            "stamped in the future"
        );
        assert!(
            parse_queue(&line(""), now).is_empty(),
            "no timestamp, no proof of freshness"
        );
        // The attack: an old tap queued for `#3` while the desktop was closed; the request that now
        // carries number 3 is a different tool call. Claiming the queue later returns nothing.
        let dir = scratch("replay").unwrap_or_else(|err| panic!("{err}"));
        let old = "{\"decision\":\"approve\",\"id\":3,\"kind\":\"approval\",\"unix\":1000}\n";
        std::fs::write(dir.join(APPROVALS_FILE), old).unwrap_or_else(|err| panic!("{err}"));
        assert!(take_approvals(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn append_then_take_drains_the_queue_once() -> Result<(), String> {
        let dir = scratch("drain")?;
        assert!(take_approvals(&dir).is_empty());
        append_approval(&dir, 7, Decision::Approve)?;
        append_approval(&dir, 8, Decision::Deny)?;
        let line = std::fs::read_to_string(dir.join(APPROVALS_FILE)).map_err(|e| e.to_string())?;
        assert!(
            line.starts_with(r#"{"decision":"approve","id":7,"kind":"approval","unix":"#),
            "{line}"
        );
        assert_eq!(
            take_approvals(&dir),
            vec![(7, "approve".to_owned()), (8, "deny".to_owned())]
        );
        assert!(take_approvals(&dir).is_empty(), "claimed entries are gone");
        assert!(!dir.join(APPROVALS_LOCK_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn oversized_queue_is_dropped_not_read() -> Result<(), String> {
        let dir = scratch("oversize")?;
        let line = "{\"id\":1,\"decision\":\"approve\"}\n";
        let big = line.repeat(MAX_STATE_BYTES as usize / line.len() + 2);
        std::fs::write(dir.join(APPROVALS_FILE), big).map_err(|e| e.to_string())?;
        assert!(take_approvals(&dir).is_empty());
        assert!(
            !dir.join(APPROVALS_FILE).exists(),
            "oversized file is still claimed and removed"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn concurrent_appends_are_not_lost() -> Result<(), String> {
        let dir = scratch("concurrent")?;
        std::thread::scope(|scope| -> Result<(), String> {
            let handles: Vec<_> = (0..8u64)
                .map(|id| {
                    let dir = &dir;
                    scope.spawn(move || append_approval(dir, id, Decision::Approve))
                })
                .collect();
            for handle in handles {
                handle
                    .join()
                    .map_err(|_panic| "thread panicked".to_string())??;
            }
            Ok(())
        })?;
        let mut ids: Vec<u64> = take_approvals(&dir).into_iter().map(|(id, _)| id).collect();
        ids.sort_unstable();
        assert_eq!(ids, (0..8).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
    #[test]
    fn a_full_approvals_queue_refuses_more_appends() -> Result<(), String> {
        let dir = scratch("full")?;
        let path = dir.join(APPROVALS_FILE);
        let line = "{\"id\":1,\"decision\":\"approve\"}\n";
        let big = line.repeat(MAX_STATE_BYTES as usize / line.len() + 2);
        std::fs::write(&path, &big).map_err(|e| e.to_string())?;
        assert!(append_approval(&dir, 9, Decision::Approve).is_err());
        let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
        assert_eq!(size, big.len() as u64, "full queue must not grow further");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
