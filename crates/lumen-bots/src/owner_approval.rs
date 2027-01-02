//! Tool approvals for bot runs. A mutating tool call in `Build` mode asks the person who sent the
//! message, in the same chat, and waits for a yes or no. No answer within the timeout, a `/stop`
//! or a host shutdown all deny the call.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use lumen_provider::{ApprovalDecision, ApprovalHook, ApprovalKind, record};

/// How long a tool call waits for the owner before it is denied.
pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);
const POLL: Duration = Duration::from_millis(250);

/// A question a bot is waiting on, as the app's attention list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenApproval {
    /// Stable while the question is open; pass to [`answer_open_approval`].
    pub id: u64,
    /// The conversation that was asked, such as `telegram:42`.
    pub who: String,
    pub tool: String,
    pub detail: String,
    /// Unix seconds when an unanswered question is denied.
    pub expires: u64,
    /// The data folder of the bot that asks: one process can hold several (tests do).
    pub data_dir: PathBuf,
}

/// Every question of this process that was asked and is still waited on.
static OPEN: Mutex<Vec<(OpenApproval, Arc<Slot>)>> = Mutex::new(Vec::new());
/// The most recent finished questions, so that a late or repeated answer is told what happened.
static DONE: Mutex<VecDeque<(u64, Resolution)>> = Mutex::new(VecDeque::new());
const DONE_KEPT: usize = 256;

/// How a question ended: what was decided and by whom (`chat`, `app`, `phone`, `timeout`,
/// `cancelled`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub allowed: bool,
    pub by: &'static str,
}

/// What [`answer_open_approval`] did with an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answered {
    /// It was the first one and decides the request.
    Applied,
    /// Too late or a repeat: the request was already decided this way.
    AlreadyResolved(Resolution),
    /// No such question.
    Unknown,
}

fn open() -> std::sync::MutexGuard<'static, Vec<(OpenApproval, Arc<Slot>)>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn done() -> std::sync::MutexGuard<'static, VecDeque<(u64, Resolution)>> {
    DONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The questions bots are waiting on and nobody has answered, oldest first.
#[must_use]
pub fn open_approvals() -> Vec<OpenApproval> {
    open()
        .iter()
        .filter(|(_, slot)| !slot.cancel.load(Ordering::SeqCst) && slot.resolution().is_none())
        .map(|(asked, _)| asked.clone())
        .collect()
}

/// Answer an open question from the app or a paired phone (`by`). Only the first answer
/// counts, and none does once the run was stopped or the time ran out.
pub fn answer_open_approval(id: u64, allow: bool, by: &'static str) -> Answered {
    let slot = open()
        .iter()
        .find(|(asked, _)| asked.id == id)
        .map(|(_, slot)| Arc::clone(slot));
    match slot {
        Some(slot) => slot.settle(Resolution { allowed: allow, by }),
        None => done()
            .iter()
            .find(|(known, _)| *known == id)
            .map_or(Answered::Unknown, |(_, how)| {
                Answered::AlreadyResolved(*how)
            }),
    }
}

/// How question `id` ended; `None` while it is open or for one this process does not know.
#[must_use]
pub fn resolution(id: u64) -> Option<Resolution> {
    let open = open()
        .iter()
        .find(|(asked, _)| asked.id == id)
        .map(|(_, slot)| Arc::clone(slot));
    match open {
        Some(slot) if slot.cancel.load(Ordering::SeqCst) => Some(CANCELLED),
        Some(slot) => slot.resolution(),
        None => done()
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, how)| *how),
    }
}

/// The answer of a stopped run.
const CANCELLED: Resolution = Resolution {
    allowed: false,
    by: "cancelled",
};

struct Slot {
    user: String,
    answer: Mutex<Option<Resolution>>,
    wake: Condvar,
    cancel: Arc<AtomicBool>,
}

impl Slot {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Resolution>> {
        self.answer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn resolution(&self) -> Option<Resolution> {
        *self.lock()
    }

    /// Decide with `how` unless it is decided already or the run was stopped.
    fn settle(&self, how: Resolution) -> Answered {
        let mut answer = self.lock();
        if self.cancel.load(Ordering::SeqCst) {
            return Answered::AlreadyResolved(*answer.insert(CANCELLED));
        }
        if let Some(known) = *answer {
            return Answered::AlreadyResolved(known);
        }
        *answer = Some(how);
        self.wake.notify_all();
        Answered::Applied
    }
}

/// What a chat message meant for a conversation that may have a question open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// No question is open for this sender; handle the message normally.
    NoRequest,
    /// The message answered the open question.
    Resolved,
    /// A question is open and the message is not yes or no.
    Reminder,
}

/// Open approval questions, queued per conversation: the front one is the one asked.
#[derive(Default)]
pub struct PendingApprovals {
    data_dir: PathBuf,
    slots: Mutex<HashMap<String, VecDeque<Arc<Slot>>>>,
}

impl std::fmt::Debug for PendingApprovals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PendingApprovals")
    }
}

/// Whether `text` reads as a yes or a no.
pub(crate) fn is_answer(text: &str) -> bool {
    verdict(text).is_some()
}

fn verdict(text: &str) -> Option<bool> {
    match text
        .trim()
        .trim_end_matches(['.', '!'])
        .to_lowercase()
        .as_str()
    {
        "yes" | "y" | "ok" | "okay" | "approve" | "allow" | "/approve" | "/yes" => Some(true),
        "no" | "n" | "deny" | "reject" | "/deny" | "/no" => Some(false),
        _ => None,
    }
}

impl PendingApprovals {
    /// The questions of the bots that belong to `data_dir`.
    #[must_use]
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            ..Self::default()
        }
    }

    /// A hook that asks `user` through `ask` (which posts into their chat, and says whether the
    /// whole question arrived) and waits up to `timeout`. Every kind of request except a tool call is denied.
    pub fn hook(
        self: &Arc<Self>,
        key: String,
        user: String,
        ask: Box<dyn Fn(&str) -> bool + Send + Sync>,
        cancel: Arc<AtomicBool>,
        timeout: Duration,
    ) -> ApprovalHook {
        let pending = Arc::clone(self);
        Arc::new(move |request| {
            if request.kind != ApprovalKind::Tool {
                return ApprovalDecision::Deny;
            }
            let slot = Arc::new(Slot {
                user: user.clone(),
                answer: Mutex::new(None),
                wake: Condvar::new(),
                cancel: Arc::clone(&cancel),
            });
            let Ok(mut slots) = pending.slots.lock() else {
                return ApprovalDecision::Deny;
            };
            slots
                .entry(key.clone())
                .or_default()
                .push_back(Arc::clone(&slot));
            drop(slots);
            let allowed = pending.await_turn(&key, &slot, &cancel, timeout) && {
                // Never clipped: a yes approves all of it, so all of it has to be shown.
                ask(&format!(
                    "Allow {}? {}\nReply yes or no. No answer in {} minutes means no.",
                    request.tool,
                    request.detail,
                    timeout.as_secs().div_ceil(60)
                )) && {
                    static NEXT: AtomicU64 = AtomicU64::new(1);
                    let id = NEXT.fetch_add(1, Ordering::Relaxed);
                    let now = lumen_core::timeutil::now_secs();
                    open().push((
                        OpenApproval {
                            id,
                            who: key.clone(),
                            tool: request.tool.clone(),
                            detail: request.detail,
                            expires: now.saturating_add(timeout.as_secs()),
                            data_dir: pending.data_dir.clone(),
                        },
                        Arc::clone(&slot),
                    ));
                    let how = wait(&slot, timeout);
                    let mut finished = done();
                    finished.push_back((id, how));
                    if finished.len() > DONE_KEPT {
                        finished.pop_front();
                    }
                    drop(finished);
                    open().retain(|(asked, _)| asked.id != id);
                    record::answered_by(how.by);
                    how.allowed
                }
            };
            pending.leave(&key, &slot);
            if allowed {
                ApprovalDecision::Approve
            } else {
                ApprovalDecision::Deny
            }
        })
    }

    /// Wait until `slot` is the question of its conversation; a chat answers one at a time.
    fn await_turn(
        &self,
        key: &str,
        slot: &Arc<Slot>,
        cancel: &AtomicBool,
        limit: Duration,
    ) -> bool {
        let deadline = Instant::now() + limit;
        loop {
            let front = self.slots.lock().ok().and_then(|slots| {
                slots
                    .get(key)
                    .and_then(VecDeque::front)
                    .map(|front| Arc::ptr_eq(front, slot))
            });
            match front {
                Some(true) => return true,
                Some(false) if !cancel.load(Ordering::SeqCst) && Instant::now() < deadline => {
                    std::thread::sleep(POLL);
                }
                _ => return false,
            }
        }
    }

    fn leave(&self, key: &str, slot: &Arc<Slot>) {
        if let Ok(mut slots) = self.slots.lock()
            && let Some(queue) = slots.get_mut(key)
        {
            queue.retain(|other| !Arc::ptr_eq(other, slot));
            if queue.is_empty() {
                slots.remove(key);
            }
        }
    }

    /// Offer a chat message as the answer to the open question of `key`, if its sender is the
    /// person asked.
    pub fn answer(&self, key: &str, user: &str, text: &str) -> Reply {
        let slot = self
            .slots
            .lock()
            .ok()
            .and_then(|slots| slots.get(key).and_then(VecDeque::front).cloned());
        let Some(slot) = slot.filter(|slot| slot.user == user) else {
            return Reply::NoRequest;
        };
        let Some(allowed) = verdict(text) else {
            return Reply::Reminder;
        };
        // A second answer, or one after /stop, changes nothing.
        slot.settle(Resolution {
            allowed,
            by: "chat",
        });
        Reply::Resolved
    }
}

/// Wait for the answer of `slot`. A stopped run and a passed time limit decide no, and are
/// written into the slot so that a later answer is refused.
fn wait(slot: &Slot, timeout: Duration) -> Resolution {
    let deadline = Instant::now() + timeout;
    let mut answer = slot.lock();
    loop {
        // Checked first: a yes that nothing has run on yet does not survive /stop.
        if slot.cancel.load(Ordering::SeqCst) {
            return *answer.insert(CANCELLED);
        }
        if let Some(how) = *answer {
            return how;
        }
        let now = Instant::now();
        if now >= deadline {
            return *answer.insert(Resolution {
                allowed: false,
                by: "timeout",
            });
        }
        let step = (deadline - now).min(POLL);
        answer = slot
            .wake
            .wait_timeout(answer, step)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_provider::ApprovalRequest;

    fn tool_request() -> ApprovalRequest {
        ApprovalRequest::tool("run_command", "ls".to_owned())
    }

    fn hook_for(pending: &Arc<PendingApprovals>, timeout: Duration) -> ApprovalHook {
        pending.hook(
            "c1".into(),
            "u1".into(),
            Box::new(|_| true),
            Arc::new(AtomicBool::new(false)),
            timeout,
        )
    }

    #[test]
    fn the_question_shows_the_whole_command_and_an_undelivered_one_denies() {
        let pending = Arc::new(PendingApprovals::default());
        let asked = Arc::new(Mutex::new(String::new()));
        let seen = Arc::clone(&asked);
        let hook = pending.hook(
            "c1".into(),
            "u1".into(),
            Box::new(move |text| {
                if let Ok(mut asked) = seen.lock() {
                    asked.push_str(text);
                }
                false
            }),
            Arc::new(AtomicBool::new(false)),
            Duration::from_secs(10),
        );
        let command = format!("echo {}\nrm -rf build", "a".repeat(600));
        let request = ApprovalRequest::tool("run_command", command.clone());
        assert_eq!(hook(request), ApprovalDecision::Deny);
        assert!(asked.lock().is_ok_and(|asked| asked.contains(&command)));
    }

    #[test]
    fn no_answer_denies() {
        let pending = Arc::new(PendingApprovals::default());
        let hook = hook_for(&pending, Duration::from_millis(300));
        assert_eq!(hook(tool_request()), ApprovalDecision::Deny);
    }

    #[test]
    fn owner_yes_approves_and_stranger_is_ignored() {
        let pending = Arc::new(PendingApprovals::default());
        let hook = hook_for(&pending, Duration::from_secs(10));
        let waiter = std::thread::spawn(move || hook(tool_request()));
        while pending.slots.lock().map_or(true, |s| s.is_empty()) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(pending.answer("c1", "other", "yes"), Reply::NoRequest);
        assert_eq!(pending.answer("c1", "u1", "maybe"), Reply::Reminder);
        assert_eq!(pending.answer("c1", "u1", "Yes."), Reply::Resolved);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
    }

    #[test]
    fn a_second_question_waits_its_turn() {
        let pending = Arc::new(PendingApprovals::default());
        let spawn = || {
            let hook = hook_for(&pending, Duration::from_secs(10));
            std::thread::spawn(move || hook(tool_request()))
        };
        let queued = |n| {
            while pending
                .slots
                .lock()
                .map_or(0, |s| s.get("c1").map_or(0, VecDeque::len))
                < n
            {
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let first = spawn();
        queued(1);
        let second = spawn();
        queued(2);
        assert_eq!(pending.answer("c1", "u1", "yes"), Reply::Resolved);
        assert_eq!(first.join().ok(), Some(ApprovalDecision::Approve));
        assert_eq!(pending.answer("c1", "u1", "no"), Reply::Resolved);
        assert_eq!(second.join().ok(), Some(ApprovalDecision::Deny));
    }

    #[test]
    fn cancel_denies_and_non_tool_requests_are_denied() {
        let pending = Arc::new(PendingApprovals::default());
        let cancel = Arc::new(AtomicBool::new(true));
        let hook = pending.hook(
            "c".into(),
            "u".into(),
            Box::new(|_| true),
            cancel,
            Duration::from_secs(10),
        );
        assert_eq!(hook(tool_request()), ApprovalDecision::Deny);
        let mut other = tool_request();
        other.kind = ApprovalKind::PlanReview {
            markdown: String::new(),
        };
        assert_eq!(hook(other), ApprovalDecision::Deny);
    }

    /// One asked question and the thread waiting for it.
    fn asked(
        conversation: &str,
        cancel: Arc<AtomicBool>,
        timeout: Duration,
    ) -> (u64, std::thread::JoinHandle<ApprovalDecision>) {
        let pending = Arc::new(PendingApprovals::default());
        let hook = pending.hook(
            conversation.into(),
            "u".into(),
            Box::new(|_| true),
            cancel,
            timeout,
        );
        let waiter = std::thread::spawn(move || hook(tool_request()));
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(open) = open_approvals()
                .into_iter()
                .find(|open| open.who == conversation)
            {
                return (open.id, waiter);
            }
            assert!(Instant::now() < deadline, "the question was never listed");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn of_two_racing_answers_exactly_one_decides() {
        for round in 0..20 {
            let (id, waiter) = asked(
                &format!("race:{round}"),
                Arc::new(AtomicBool::new(false)),
                Duration::from_secs(20),
            );
            let gate = Arc::new(std::sync::Barrier::new(2));
            let answers: Vec<_> = [(true, "app"), (false, "phone")]
                .map(|(allow, by)| {
                    let gate = Arc::clone(&gate);
                    std::thread::spawn(move || {
                        gate.wait();
                        (allow, answer_open_approval(id, allow, by))
                    })
                })
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .collect();
            let winners: Vec<bool> = answers
                .iter()
                .filter(|(_, answered)| *answered == Answered::Applied)
                .map(|(allow, _)| *allow)
                .collect();
            assert_eq!(winners.len(), 1, "{answers:?}");
            assert!(
                answers.iter().any(|(_, answered)| matches!(
                    answered,
                    Answered::AlreadyResolved(how) if how.allowed == winners[0]
                )),
                "the other is told the outcome: {answers:?}"
            );
            let expected = if winners[0] {
                ApprovalDecision::Approve
            } else {
                ApprovalDecision::Deny
            };
            assert_eq!(waiter.join().unwrap(), expected);
            // Replayed after a reconnect: same outcome, nothing changes.
            for _ in 0..2 {
                assert!(matches!(
                    answer_open_approval(id, !winners[0], "phone"),
                    Answered::AlreadyResolved(how) if how.allowed == winners[0]
                ));
            }
        }
    }

    #[test]
    fn an_answer_after_stop_or_timeout_is_refused() {
        let stop = Arc::new(AtomicBool::new(false));
        let (id, waiter) = asked("stopped:1", Arc::clone(&stop), Duration::from_secs(20));
        stop.store(true, Ordering::SeqCst);
        assert_eq!(
            answer_open_approval(id, true, "phone"),
            Answered::AlreadyResolved(CANCELLED)
        );
        assert_eq!(waiter.join().unwrap(), ApprovalDecision::Deny);

        let (id, waiter) = asked(
            "silent:1",
            Arc::new(AtomicBool::new(false)),
            Duration::from_millis(400),
        );
        assert_eq!(waiter.join().unwrap(), ApprovalDecision::Deny);
        assert_eq!(
            answer_open_approval(id, true, "app"),
            Answered::AlreadyResolved(Resolution {
                allowed: false,
                by: "timeout"
            })
        );
    }
}
