//! Tool-approval gate shared by the main turn and subagents.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use lumen_provider::{ApprovalDecision, ApprovalHook, ApprovalRequest};

use crate::State;
use crate::status::StatusMessage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalMode {
    Auto,
    Ask,
    Deny,
}

impl ApprovalMode {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" | "on" | "allow" => Some(ApprovalMode::Auto),
            "ask" | "prompt" | "manual" => Some(ApprovalMode::Ask),
            "deny" | "off" | "block" => Some(ApprovalMode::Deny),
            _ => None,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            ApprovalMode::Auto => "auto",
            ApprovalMode::Ask => "ask",
            ApprovalMode::Deny => "deny",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PendingApproval {
    pub id: u64,
    pub tool: String,
    pub detail: String,
    /// Subagent id that raised the request; `MAIN_TURN_OWNER` for the chat turn.
    pub(crate) owner: u32,
}

/// Approval owner id used by the foreground chat turn (subagent ids start at 1).
pub(super) const MAIN_TURN_OWNER: u32 = 0;

/// First approval id of this process: a random 32-bit salt above a 20-bit counter, so ids stay
/// JSON-safe integers (below 2^53) yet two Lumen processes sharing a data dir, or one process
/// before and after a restart, do not hand out the same id. A decision queued for an id from
/// another instance then matches nothing instead of approving someone else's tool call.
fn instance_id_base() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos()),
    );
    (hasher.finish() & 0xFFFF_FFFF) << 20
}

/// How long a tool call waits for a human decision before it is denied.
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

/// Wake-up interval while a request waits, so deadline checks never stall.
const APPROVAL_WAIT_SLICE: Duration = Duration::from_millis(250);

pub(super) struct GateInner {
    pub(super) pending: Vec<PendingApproval>,
    pub(super) decisions: HashMap<u64, ApprovalDecision>,
}

pub(crate) struct ApprovalGate {
    pub(super) inner: Mutex<GateInner>,
    pub(super) cond: Condvar,
    pub(super) next_id: AtomicU64,
}

impl ApprovalGate {
    pub(super) fn new() -> Self {
        Self {
            inner: Mutex::new(GateInner {
                pending: Vec::new(),
                decisions: HashMap::new(),
            }),
            cond: Condvar::new(),
            next_id: AtomicU64::new(instance_id_base()),
        }
    }

    pub(super) fn request(&self, owner: u32, request: ApprovalRequest) -> ApprovalDecision {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let Ok(mut inner) = self.inner.lock() else {
            return ApprovalDecision::Deny;
        };
        inner.pending.push(PendingApproval {
            id,
            tool: request.tool,
            detail: request.detail,
            owner,
        });
        let deadline = Instant::now() + APPROVAL_TIMEOUT;
        loop {
            if let Some(decision) = inner.decisions.remove(&id) {
                return decision;
            }
            let now = Instant::now();
            if now >= deadline {
                inner.pending.retain(|item| item.id != id);
                return ApprovalDecision::Deny;
            }
            let wait = (deadline - now).min(APPROVAL_WAIT_SLICE);
            match self.cond.wait_timeout(inner, wait) {
                Ok((guard, _)) => inner = guard,
                Err(_) => return ApprovalDecision::Deny,
            }
        }
    }

    pub(crate) fn pending(&self) -> Vec<PendingApproval> {
        self.inner
            .lock()
            .map(|inner| inner.pending.clone())
            .unwrap_or_default()
    }

    /// True while a request raised by `owner` waits for a decision.
    pub(crate) fn has_pending(&self, owner: u32) -> bool {
        self.inner
            .lock()
            .is_ok_and(|inner| inner.pending.iter().any(|item| item.owner == owner))
    }

    pub(crate) fn pending_count(&self) -> usize {
        self.inner
            .lock()
            .map(|inner| inner.pending.len())
            .unwrap_or(0)
    }

    pub(crate) fn decide(&self, id: u64, decision: ApprovalDecision) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        let before = inner.pending.len();
        inner.pending.retain(|item| item.id != id);
        if inner.pending.len() == before {
            return false;
        }
        inner.decisions.insert(id, decision);
        self.cond.notify_all();
        true
    }

    pub(super) fn deny_all(&self) {
        self.deny_where(|_| true);
    }

    /// Deny every pending request raised by one owner (a cancelled subagent).
    pub(super) fn deny_owner(&self, owner: u32) {
        self.deny_where(|item| item.owner == owner);
    }

    fn deny_where(&self, matches: impl Fn(&PendingApproval) -> bool) {
        if let Ok(mut inner) = self.inner.lock() {
            let (denied, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut inner.pending)
                .into_iter()
                .partition(|item| matches(item));
            inner.pending = kept;
            for item in denied {
                inner.decisions.insert(item.id, ApprovalDecision::Deny);
            }
            self.cond.notify_all();
        }
    }
}

impl State {
    /// The only live work is a turn parked on a tool approval: nothing animates until
    /// the user answers, so the window may fall back to the slow idle poll.
    pub(crate) fn waiting_on_approval_only(&self) -> bool {
        self.approval.gate.pending_count() > 0
            && self.active_agents() == 0
            && !self.pending_work_except("approval_gate")
    }

    pub fn pending_approvals(&self) -> Vec<PendingApproval> {
        self.approval.gate.pending()
    }

    pub fn decide_approval(&mut self, id: u64, decision: ApprovalDecision) {
        let applied = self.approval.gate.decide(id, decision);
        self.approval.last_pending = self.approval.gate.pending_count();
        self.status = StatusMessage::from(if applied {
            match decision {
                ApprovalDecision::Approve => format!("Approved tool call #{id}"),
                ApprovalDecision::Deny => format!("Denied tool call #{id}"),
            }
        } else {
            format!("Approval #{id} is no longer pending")
        });
        self.save();
    }

    /// The hook a provider turn gets. `None` means exactly one thing: the user chose `Auto` and
    /// every tool may run. `Deny` and `Ask` always yield a hook, so a provider that cannot honour
    /// one (an external CLI agent) must refuse to run rather than run unchecked. The default
    /// mode is `Ask`.
    pub(super) fn approval_hook(&self, owner: u32) -> Option<ApprovalHook> {
        match self.approval_mode {
            ApprovalMode::Auto => None,
            ApprovalMode::Deny => Some(Arc::new(|_| ApprovalDecision::Deny)),
            ApprovalMode::Ask => {
                let gate = Arc::clone(&self.approval.gate);
                Some(Arc::new(move |request| gate.request(owner, request)))
            }
        }
    }

    pub(super) fn poll_companion_approvals(&mut self) -> bool {
        let decisions = lumen_companion::pwa::take_approvals(&self.data_dir);
        let mut changed = false;
        for (id, decision) in decisions {
            let pending = self
                .pending_approvals()
                .iter()
                .any(|approval| approval.id == id);
            if !pending {
                self.status = StatusMessage::info(format!("Ignored stale approval #{id}"));
                changed = true;
                continue;
            }
            let decision = match decision.as_str() {
                "approve" => ApprovalDecision::Approve,
                _ => ApprovalDecision::Deny,
            };
            self.decide_approval(id, decision);
            changed = true;
        }
        changed
    }
}

/// Tool-approval gate and plugin-hook completion channel.
pub(crate) struct ApprovalState {
    pub(crate) gate: Arc<ApprovalGate>,
    pub(crate) last_pending: usize,
    pub(crate) hook_tx: std::sync::mpsc::Sender<String>,
    pub(crate) hook_rx: std::sync::mpsc::Receiver<String>,
    pub(crate) hooks_running: Arc<std::sync::atomic::AtomicUsize>,
}

impl ApprovalState {
    pub(crate) fn new() -> Self {
        let (hook_tx, hook_rx) = std::sync::mpsc::channel();
        Self {
            gate: Arc::new(ApprovalGate::new()),
            last_pending: 0,
            hook_tx,
            hook_rx,
            hooks_running: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }
}
