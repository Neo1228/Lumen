//! Tool-approval gate shared by the main turn and subagents.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use lumen_provider::{
    ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalPreview, ApprovalRequest,
};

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
    /// Structured diff preview for file-editing tools.
    pub preview: Option<ApprovalPreview>,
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
    /// What each pending request asks for beyond a tool call (question, plan review, "always").
    pub(super) extras: HashMap<u64, ApprovalExtra>,
}

/// Kind and remember-choice label of a pending request (see [`ApprovalKind`]).
#[derive(Clone, Debug, Default)]
pub struct ApprovalExtra {
    pub kind: ApprovalKind,
    pub always_label: Option<String>,
    /// Description, reason and needed path the provider attached.
    pub context: lumen_provider::ApprovalContext,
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
                extras: HashMap::new(),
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
        inner.extras.insert(
            id,
            ApprovalExtra {
                kind: request.kind,
                always_label: request.always_label,
                context: request.context,
            },
        );
        inner.pending.push(PendingApproval {
            id,
            tool: request.tool,
            detail: request.detail,
            preview: request.preview,
            owner,
        });
        let deadline = Instant::now() + APPROVAL_TIMEOUT;
        loop {
            if let Some(decision) = inner.decisions.remove(&id) {
                return decision;
            }
            let now = Instant::now();
            if now >= deadline {
                inner.extras.remove(&id);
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

    /// Kind and "always" label of pending request `id`; the default (a tool call) otherwise.
    pub(crate) fn extra(&self, id: u64) -> ApprovalExtra {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.extras.get(&id).cloned())
            .unwrap_or_default()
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
        inner.extras.remove(&id);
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
                inner.extras.remove(&item.id);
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

    /// Answer the oldest waiting tool call, the main turn's first.
    pub fn decide_pending_approval(&mut self, approve: bool) {
        let pending = self.pending_approvals();
        let Some(id) = pending
            .iter()
            .find(|item| item.owner == MAIN_TURN_OWNER)
            .or_else(|| pending.first())
            .map(|item| item.id)
        else {
            return;
        };
        let decision = if approve {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::Deny
        };
        self.decide_approval(id, decision);
    }

    pub fn decide_approval(&mut self, id: u64, decision: ApprovalDecision) {
        let applied = self.approval.gate.decide(id, decision.clone());
        self.approval.last_pending = self.approval.gate.pending_count();
        self.approval.ui.denied.remove(&id);
        self.approval.ui.layouts.remove(&id);
        self.approval.ui.replies.remove(&id);
        self.remove_approval_toasts(id);
        self.status = StatusMessage::from(if applied {
            match decision {
                ApprovalDecision::Approve | ApprovalDecision::ApproveAlways => {
                    crate::i18n::tr_args(
                        "state.msg.approved_tool_call_id",
                        &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
                    )
                }
                ApprovalDecision::Answers(_) => crate::i18n::tr_args(
                    "state.msg.answered_request_id",
                    &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
                ),
                ApprovalDecision::Deny | ApprovalDecision::DenyWith(_) => crate::i18n::tr_args(
                    "state.msg.denied_tool_call_id",
                    &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
                ),
                ApprovalDecision::ApproveHunks(ids) => crate::i18n::tr_args(
                    "a11y_i18n.plural.state.msg.approved_n_hunk_s_of_tool_call_id",
                    &[
                        (
                            "n",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&(ids.len()))),
                        ),
                        ("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id))),
                    ],
                ),
            }
        } else {
            crate::i18n::tr_args(
                "state.msg.approval_id_is_no_longer_pending",
                &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
            )
        });
        self.save();
    }

    /// True when the user toggled hunk `hunk_id` of approval `id` to denied.
    pub fn approval_hunk_denied(&self, id: u64, hunk_id: &str) -> bool {
        self.approval
            .ui
            .denied
            .get(&id)
            .is_some_and(|denied| denied.contains(hunk_id))
    }

    pub fn toggle_approval_hunk(&mut self, id: u64, hunk_id: &str) {
        let denied = !self.approval_hunk_denied(id, hunk_id);
        self.set_approval_hunk_denied(id, hunk_id, denied);
    }

    /// Mark one preview hunk approved or denied.
    pub fn set_approval_hunk_denied(&mut self, id: u64, hunk_id: &str, denied: bool) {
        let entry = self.approval.ui.denied.entry(id).or_default();
        if denied {
            entry.insert(hunk_id.to_owned());
        } else {
            entry.remove(hunk_id);
        }
        if entry.is_empty() {
            self.approval.ui.denied.remove(&id);
        }
    }

    /// Approve or deny every hunk of one preview file (used by per-file buttons).
    pub fn set_approval_file(&mut self, id: u64, hunk_ids: &[String], approve: bool) {
        if hunk_ids.is_empty() {
            return;
        }
        let entry = self.approval.ui.denied.entry(id).or_default();
        for hunk in hunk_ids {
            if approve {
                entry.remove(hunk);
            } else {
                entry.insert(hunk.clone());
            }
        }
        if entry.is_empty() {
            self.approval.ui.denied.remove(&id);
        }
    }

    /// Split (`true`) or inline (`false`) layout of the approval diff card.
    pub fn approval_layout_split(&self, id: u64) -> bool {
        self.approval.ui.layouts.get(&id).copied().unwrap_or(false)
    }

    pub fn toggle_approval_layout(&mut self, id: u64) {
        let entry = self.approval.ui.layouts.entry(id).or_insert(false);
        *entry = !*entry;
    }

    /// Approve every hunk not toggled off; a partial selection becomes `ApproveHunks`.
    pub fn approve_selected_approval(&mut self, id: u64) {
        let pending = self
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|item| item.id == id);
        let mut selected = Vec::new();
        let mut total = 0usize;
        let mut has_preview = false;
        if let Some(item) = &pending
            && let Some(preview) = &item.preview
        {
            has_preview = true;
            for file in &preview.files {
                for hunk in &file.hunks {
                    total += 1;
                    if !self.approval_hunk_denied(id, &hunk.id) {
                        selected.push(hunk.id.clone());
                    }
                }
            }
        }
        let decision = if selected.is_empty() && (has_preview || total > 0) {
            ApprovalDecision::Deny
        } else if selected.len() == total {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::ApproveHunks(selected)
        };
        self.decide_approval(id, decision);
    }

    /// The hook a provider turn gets. Every mode yields a hook (`Auto` installs an explicit
    /// approve-all hook), because a missing hook denies mutating tools. The default mode is `Ask`.
    pub(super) fn approval_hook(&self, owner: u32) -> Option<ApprovalHook> {
        self.approval_hook_for(owner, "")
    }

    /// [`Self::approval_hook`] for a turn on `provider`. External agent backends need a hook in
    /// every mode: questions and plan reviews always go to the user, and `Auto` only approves
    /// the tool calls.
    pub(super) fn approval_hook_for(&self, owner: u32, provider: &str) -> Option<ApprovalHook> {
        let gate = Arc::clone(&self.approval.gate);
        if crate::agent_backend::is_external_agent(provider) {
            return Some(match self.approval_mode {
                ApprovalMode::Ask => Arc::new(move |request| gate.request(owner, request)),
                ApprovalMode::Auto => Arc::new(move |request| match request.kind {
                    ApprovalKind::Tool => ApprovalDecision::Approve,
                    _ => gate.request(owner, request),
                }),
                ApprovalMode::Deny => Arc::new(move |request| match request.kind {
                    ApprovalKind::Tool => ApprovalDecision::Deny,
                    _ => gate.request(owner, request),
                }),
            });
        }
        match self.approval_mode {
            ApprovalMode::Auto => Some(lumen_provider::auto_approve_hook()),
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
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.ignored_stale_approval_id",
                    &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
                ));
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
    /// Per-approval card UI state: denied hunk ids and diff layout choice.
    pub(crate) ui: ApprovalUi,
    /// Resumable sessions of external agent backends.
    pub(crate) agent_sessions: crate::agent_backend::AgentSessions,
}

#[derive(Default)]
pub(crate) struct ApprovalUi {
    pub(crate) denied: HashMap<u64, HashSet<String>>,
    pub(crate) layouts: HashMap<u64, bool>,
    /// Question-card progress per pending request.
    pub(crate) questions: HashMap<u64, crate::agent_backend::QuestionUi>,
    /// Words typed on the reply line of an approval or plan card.
    pub(crate) replies: HashMap<u64, String>,
    /// A single-choice pick waiting to move its question card on: card id and due time.
    pub(crate) advance: Option<(u64, Instant)>,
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
            ui: ApprovalUi::default(),
            agent_sessions: crate::agent_backend::AgentSessions::default(),
        }
    }
}
