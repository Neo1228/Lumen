//! The approvals queue: paired phones append decisions, the desktop claims them.
//!
//! Appends and claims are serialised by a lock file. A claim takes its own decisions and
//! replaces the queue by rename, so none is lost or taken twice.
//!
//! Beside the queue, `approvals.resolved.json` keeps who answered each request: the first
//! answer stands, whether it came from the desktop or a phone, and later ones are told so.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

use lumen_core::fsutil::FileLock;
use serde::{Deserialize, Serialize};

use super::MAX_STATE_BYTES;
use super::fsio::{open_private_append, read_capped, write_private_atomic};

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

const RESOLVED_FILE: &str = "approvals.resolved.json";
/// Answers remembered, oldest dropped first.
const RESOLVED_KEPT: usize = 256;
/// Answers older than this are no longer sent to phones.
const RESOLVED_SHOWN_SECS: u64 = 600;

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

#[cfg(test)]
pub(crate) fn append_approval(data_dir: &Path, id: u64, decision: Decision) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|err| format!("io: {err}"))?;
    let _lock =
        lock(data_dir).ok_or_else(|| "io: timed out locking approvals queue".to_string())?;
    append_locked(data_dir, id, decision).map(drop)
}

/// Append one decision; returns how long the queue was before, for [`withdraw`].
fn append_locked(data_dir: &Path, id: u64, decision: Decision) -> Result<u64, String> {
    let path = data_dir.join(APPROVALS_FILE);
    let before = std::fs::metadata(&path).map_or(0, |meta| meta.len());
    if before >= MAX_STATE_BYTES {
        return Err("io: approvals queue is full".to_string());
    }
    let torn = ends_mid_line(&path).map_err(|err| format!("read approvals queue: {err}"))?;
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
    // A crash or a full disk can leave half a line; the next decision must not be glued to it.
    if torn {
        line.insert(0, '\n');
    }
    file.write_all(line.as_bytes()).map_err(|err| {
        withdraw(data_dir, before);
        format!("write approvals queue: {err}")
    })?;
    Ok(before)
}

fn ends_mid_line(path: &Path) -> std::io::Result<bool> {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    if file.metadata()?.len() == 0 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0_u8; 1];
    file.read_exact(&mut last)?;
    Ok(last[0] != b'\n')
}

/// Take back what was appended after `len`. Call under the lock that covered the append, so
/// nobody has claimed or extended the queue. Shortening a file needs no free space.
fn withdraw(data_dir: &Path, len: u64) {
    let _ = std::fs::OpenOptions::new()
        .write(true)
        .open(data_dir.join(APPROVALS_FILE))
        .and_then(|file| file.set_len(len));
}

/// How a request was answered: what was decided and from where (`local`, `phone`, `remote`,
/// `chat`, `app`, `coordinator`, `timeout`, `cancelled`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub id: u64,
    pub allowed: bool,
    pub by: String,
    /// Unix seconds.
    pub at: u64,
    /// A phone's answer the desktop has not taken yet. It stands as long as the queued
    /// decision does, and whatever the desktop finds replaces it.
    #[serde(default)]
    pub queued: bool,
}

impl Answer {
    fn stands(&self, now: u64) -> bool {
        !self.queued || self.at.saturating_add(DECISION_TTL_SECS) >= now
    }
}

fn answers(data_dir: &Path) -> Vec<Answer> {
    read_capped(&data_dir.join(RESOLVED_FILE), MAX_STATE_BYTES)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn standing(list: &[Answer], id: u64, now: u64) -> Option<&Answer> {
    list.iter()
        .find(|answer| answer.id == id && answer.stands(now))
}

/// Replace what is remembered about `answer.id` with `answer`. Call under the lock.
fn remember(data_dir: &Path, mut list: Vec<Answer>, answer: Answer) -> Result<(), String> {
    list.retain(|known| known.id != answer.id);
    list.push(answer);
    let surplus = list.len().saturating_sub(RESOLVED_KEPT);
    list.drain(..surplus);
    let bytes = serde_json::to_vec(&list).map_err(|err| format!("approvals: {err}"))?;
    write_private_atomic(&data_dir.join(RESOLVED_FILE), &bytes)
}

fn answer_of(id: u64, allowed: bool, by: &str, queued: bool) -> Answer {
    Answer {
        id,
        allowed,
        by: by.to_owned(),
        at: lumen_core::timeutil::now_secs(),
        queued,
    }
}

/// Why a phone's answer was not accepted.
#[derive(Debug)]
pub(crate) enum Refused {
    /// The request was answered before.
    Answered(Answer),
    Io(String),
}

/// Take a phone's answer to request `id`: the first one is queued for the desktop, any other is
/// told how the request was answered. Atomic across processes.
pub(crate) fn answer_from_phone(
    data_dir: &Path,
    id: u64,
    decision: Decision,
) -> Result<(), Refused> {
    std::fs::create_dir_all(data_dir).map_err(|err| Refused::Io(format!("io: {err}")))?;
    let _lock = lock(data_dir)
        .ok_or_else(|| Refused::Io("io: timed out locking approvals queue".to_owned()))?;
    let list = answers(data_dir);
    if let Some(first) = standing(&list, id, lumen_core::timeutil::now_secs()) {
        return Err(Refused::Answered(first.clone()));
    }
    let before = append_locked(data_dir, id, decision).map_err(Refused::Io)?;
    let allowed = decision == Decision::Approve;
    // The phone is told this failed, so the desktop must not find the decision.
    remember(data_dir, list, answer_of(id, allowed, "phone", true)).map_err(|err| {
        withdraw(data_dir, before);
        Refused::Io(err)
    })
}

/// How request `id` was answered; `None` while it waits.
#[must_use]
pub fn approval_answer(data_dir: &Path, id: u64) -> Option<Answer> {
    let list = answers(data_dir);
    standing(&list, id, lumen_core::timeutil::now_secs()).cloned()
}

/// The desktop is about to apply an answer to request `id`. `Some` is an earlier answer from
/// somewhere else (or a different one), which stands and is the one to apply; `None` means this
/// answer is the first.
pub fn claim_approval(data_dir: &Path, id: u64, allowed: bool, by: &str) -> Option<Answer> {
    let _lock = lock(data_dir)?;
    let list = answers(data_dir);
    let earlier = standing(&list, id, lumen_core::timeutil::now_secs()).cloned();
    let taken = earlier.clone().map_or_else(
        || answer_of(id, allowed, by, false),
        |first| Answer {
            queued: false,
            ..first
        },
    );
    // A memory that cannot be written leaves the desktop's own first-answer rule.
    let _ = remember(data_dir, list, taken);
    earlier.filter(|first| first.allowed != allowed || first.by != by)
}

/// The desktop closed request `id` on its own (time ran out, the turn stopped, somebody
/// answered in a chat): this replaces whatever a phone queued and was not taken.
/// `overrule` also replaces an answer the desktop took.
pub fn settle_approval(data_dir: &Path, id: u64, allowed: bool, by: &str, overrule: bool) {
    let Some(_lock) = lock(data_dir) else {
        return;
    };
    let list = answers(data_dir);
    if !overrule && list.iter().any(|known| known.id == id && !known.queued) {
        return;
    }
    let _ = remember(data_dir, list, answer_of(id, allowed, by, false));
}

/// Forget the answer to request `id`: it could not be applied and the request still waits.
pub fn release_approval(data_dir: &Path, id: u64) {
    let Some(_lock) = lock(data_dir) else {
        return;
    };
    let mut list = answers(data_dir);
    let before = list.len();
    list.retain(|known| known.id != id);
    if list.len() != before
        && let Ok(bytes) = serde_json::to_vec(&list)
    {
        let _ = write_private_atomic(&data_dir.join(RESOLVED_FILE), &bytes);
    }
}

/// The recent answers, for the phones' state snapshot, and every id that is answered.
pub(super) fn recent_answers(data_dir: &Path) -> (Vec<Answer>, Vec<u64>) {
    let now = lumen_core::timeutil::now_secs();
    let list: Vec<Answer> = answers(data_dir)
        .into_iter()
        .filter(|answer| answer.stands(now))
        .collect();
    let ids = list.iter().map(|answer| answer.id).collect();
    let recent = list
        .into_iter()
        .filter(|answer| answer.at.saturating_add(RESOLVED_SHOWN_SECS) >= now)
        .collect();
    (recent, ids)
}

/// Claim every queued decision; see [`take_approvals_where`].
pub fn take_approvals(data_dir: &Path) -> Vec<(u64, String)> {
    take_approvals_where(data_dir, |_| true)
}

/// Claim the queued decisions `mine` names, each exactly once. Returns `(id, "approve"|"deny")`
/// pairs.
///
/// Every process on a data folder shares the queue, so the other decisions stay in it for the
/// process that asked, until they are too old to count.
pub fn take_approvals_where(data_dir: &Path, mine: impl Fn(u64) -> bool) -> Vec<(u64, String)> {
    let path = data_dir.join(APPROVALS_FILE);
    if !path.exists() {
        return Vec::new();
    }
    let Some(_lock) = lock(data_dir) else {
        return Vec::new();
    };
    let Some(bytes) = read_capped(&path, MAX_STATE_BYTES) else {
        // A queue past the cap is damaged: nothing in it is trusted.
        if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > MAX_STATE_BYTES) {
            let _ = std::fs::remove_file(&path);
        }
        return Vec::new();
    };
    let now = lumen_core::timeutil::now_secs();
    let mut taken = Vec::new();
    let mut kept = Vec::new();
    let mut dropped = false;
    for line in bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        match parse_line(line, now) {
            Some((id, decision)) if mine(id) => taken.push((id, decision)),
            Some(_) => {
                kept.extend_from_slice(line);
                kept.push(b'\n');
            }
            None => dropped = true,
        }
    }
    if taken.is_empty() && !dropped {
        return taken;
    }
    let rewritten = if kept.is_empty() {
        std::fs::remove_file(&path).is_ok()
    } else {
        write_private_atomic(&path, &kept).is_ok()
    };
    // A queue that cannot be rewritten is read again at the next poll: nothing is taken twice.
    if rewritten { taken } else { Vec::new() }
}

/// The decision on one queue line; unreadable lines, unknown verdicts, entries without a
/// timestamp and entries outside the validity window (older than [`DECISION_TTL_SECS`], or
/// stamped in the future) are none.
fn parse_line(line: &[u8], now: u64) -> Option<(u64, String)> {
    let value: serde_json::Value = serde_json::from_slice(line).ok()?;
    let id = value.get("id")?.as_u64()?;
    let decision = Decision::from_queue(value.get("decision")?.as_str()?)?;
    let at = value.get("unix")?.as_u64()?;
    let fresh =
        at.saturating_add(DECISION_TTL_SECS) >= now && at <= now.saturating_add(FUTURE_SKEW_SECS);
    fresh.then(|| (id, decision.as_str().to_owned()))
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
    fn the_first_answer_stands_for_phones_and_the_desktop() -> Result<(), String> {
        let dir = scratch("first")?;
        // Two phones at once: exactly one is taken.
        let taken: Vec<bool> = std::thread::scope(|scope| {
            [Decision::Approve, Decision::Deny]
                .map(|decision| {
                    let dir = &dir;
                    scope.spawn(move || answer_from_phone(dir, 1, decision).is_ok())
                })
                .into_iter()
                .map(|phone| phone.join().unwrap_or(false))
                .collect()
        });
        assert_eq!(taken.iter().filter(|taken| **taken).count(), 1, "{taken:?}");
        assert_eq!(take_approvals(&dir).len(), 1);
        let first = approval_answer(&dir, 1).ok_or("not remembered")?;
        assert_eq!(first.allowed, taken[0]);
        // Replayed after the desktop took it: still refused.
        assert_eq!(claim_approval(&dir, 1, first.allowed, "phone"), None);
        assert!(matches!(
            answer_from_phone(&dir, 1, Decision::Approve),
            Err(Refused::Answered(how)) if how.by == "phone" && !how.queued
        ));
        // The desktop answered first: the phone is late.
        assert_eq!(claim_approval(&dir, 2, false, "local"), None);
        assert!(matches!(
            answer_from_phone(&dir, 2, Decision::Approve),
            Err(Refused::Answered(how)) if how.by == "local" && !how.allowed
        ));
        // A phone got in before the desktop: its answer is the one to apply.
        assert!(answer_from_phone(&dir, 3, Decision::Deny).is_ok());
        let earlier = claim_approval(&dir, 3, true, "local").ok_or("no earlier answer")?;
        assert!(earlier.by == "phone" && !earlier.allowed);
        // Time ran out on a tap nobody took: it was a deny.
        assert!(answer_from_phone(&dir, 4, Decision::Approve).is_ok());
        settle_approval(&dir, 4, false, "timeout", false);
        let ran_out = approval_answer(&dir, 4).ok_or("not remembered")?;
        assert!(ran_out.by == "timeout" && !ran_out.allowed);
        release_approval(&dir, 4);
        assert_eq!(approval_answer(&dir, 4), None);
        Ok(())
    }

    #[test]
    fn a_refused_tap_queues_nothing() -> Result<(), String> {
        let dir = scratch("refused")?;
        assert!(answer_from_phone(&dir, 1, Decision::Deny).is_ok());
        // The memory of answers cannot be written, as on a full disk.
        std::fs::remove_file(dir.join(RESOLVED_FILE)).map_err(|err| err.to_string())?;
        std::fs::create_dir(dir.join(RESOLVED_FILE)).map_err(|err| err.to_string())?;
        assert!(matches!(
            answer_from_phone(&dir, 2, Decision::Approve),
            Err(Refused::Io(_))
        ));
        assert_eq!(take_approvals(&dir), vec![(1, "deny".to_owned())]);
        Ok(())
    }

    #[test]
    fn a_torn_queue_line_does_not_swallow_the_next_answer() -> Result<(), String> {
        let dir = scratch("torn")?;
        std::fs::write(dir.join(APPROVALS_FILE), "{\"decision\":\"appr")
            .map_err(|err| err.to_string())?;
        append_approval(&dir, 7, Decision::Approve)?;
        assert_eq!(take_approvals(&dir), vec![(7, "approve".to_owned())]);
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
    fn a_claim_takes_its_own_decisions_and_leaves_the_rest_queued() -> Result<(), String> {
        let dir = scratch("own")?;
        append_approval(&dir, 1, Decision::Approve)?;
        append_approval(&dir, 2, Decision::Deny)?;
        assert_eq!(
            take_approvals_where(&dir, |id| id == 2),
            [(2, "deny".to_owned())]
        );
        assert!(take_approvals_where(&dir, |id| id == 2).is_empty());
        assert_eq!(take_approvals(&dir), [(1, "approve".to_owned())]);
        assert!(!dir.join(APPROVALS_FILE).exists());
        Ok(())
    }
}
