//! Tool approvals for bot runs. A mutating tool call in `Build` mode asks the person who sent the
//! message, in the same chat, and waits for a yes or no. No answer within the timeout, a `/stop`
//! or a host shutdown all deny the call.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use lumen_provider::{ApprovalDecision, ApprovalHook, ApprovalKind};

/// How long a tool call waits for the owner before it is denied.
pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);
const POLL: Duration = Duration::from_millis(250);

struct Slot {
    user: String,
    answer: Mutex<Option<bool>>,
    wake: Condvar,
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
                )) && wait(&slot, &cancel, timeout)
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
        if let Ok(mut answer) = slot.answer.lock() {
            *answer = Some(allowed);
        }
        slot.wake.notify_all();
        Reply::Resolved
    }
}

fn wait(slot: &Slot, cancel: &AtomicBool, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let Ok(mut answer) = slot.answer.lock() else {
        return false;
    };
    loop {
        if let Some(allowed) = *answer {
            return allowed;
        }
        let now = Instant::now();
        if cancel.load(Ordering::SeqCst) || now >= deadline {
            return false;
        }
        let step = (deadline - now).min(POLL);
        match slot.wake.wait_timeout(answer, step) {
            Ok((guard, _)) => answer = guard,
            Err(_) => return false,
        }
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
}
