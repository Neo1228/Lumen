use super::*;

#[derive(Clone, Debug)]
pub struct PendingApproval {
    pub id: u64,
    pub tool: String,
    pub detail: String,
    /// Structured diff preview for file-editing tools.
    pub preview: Option<ApprovalPreview>,
    /// Who raised the request.
    pub(crate) owner: Owner,
}

impl PendingApproval {
    /// The whole diff of a file edit; the cut preview when the rest cannot be obtained.
    #[must_use]
    pub fn diff(&self) -> Option<&ApprovalPreview> {
        self.preview
            .as_ref()
            .map(|preview| preview.complete().unwrap_or(preview))
    }

    /// Why this call deserves a second look, from its request and diff. The card also reads the
    /// path the provider says it needs: see [`State::approval_risk`].
    #[must_use]
    pub fn risk(&self) -> Option<ApprovalRisk> {
        classify_request(
            &self.tool,
            &self.detail,
            self.diff(),
            &lumen_provider::ApprovalContext::default(),
        )
    }
}

/// Who an approval request belongs to: stopping one owner denies only its own requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    /// A chat turn, by turn id.
    Turn(u64),
    /// A subagent, by agent id.
    Agent(u32),
}

/// A chat turn no run stands behind (painted scenes, scripted requests): it belongs to the chat
/// on screen.
pub(crate) const MAIN_TURN_OWNER: Owner = Owner::Turn(0);

/// Bits of an approval id that count; the salt of the process lies above them.
pub(super) const ID_COUNTER_BITS: u32 = 20;

/// First approval id of this process: a random 32-bit salt above a 20-bit counter, so ids stay
/// JSON-safe integers (below 2^53) yet two Lumen processes sharing a data dir, or one process
/// before and after a restart, do not hand out the same id. A decision queued for an id from
/// another instance then matches nothing instead of approving someone else's tool call.
pub(super) fn instance_id_base() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos()),
    );
    (hasher.finish() & 0xFFFF_FFFF) << ID_COUNTER_BITS
}

/// Most automatic approvals one reply lists, and most that wait to be written.
pub(super) const AUTO_KEPT_MAX: usize = 500;

pub(super) const AUTO_QUEUE_MAX: usize = 1000;

pub(super) struct AutoApproval {
    pub(super) owner: Option<Owner>,
    pub(super) folder: Option<std::path::PathBuf>,
    pub(super) tool: String,
    pub(super) detail: String,
    /// `accept_edits`, `auto_mode`, `saved_rule`, `full_access` or `computer_setting`.
    pub(super) by: &'static str,
}

/// What the transcript keeps of a request's text: its first line, bounded.
pub(super) fn first_line(detail: &str) -> String {
    detail
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(4_000)
        .collect()
}

/// How long a tool call waits for a human decision before it is denied.
pub(super) const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

/// Finding a key or doing a step by hand takes longer than reading a command.
pub(super) const USER_INPUT_TIMEOUT: Duration = Duration::from_secs(1800);

/// Wake-up interval while a request waits, so deadline checks never stall.
pub(super) const APPROVAL_WAIT_SLICE: Duration = Duration::from_millis(250);

pub(crate) struct GateInner {
    /// Shared, not copied: a card's diff preview can be large and every frame reads the list.
    pub(crate) pending: Vec<Arc<PendingApproval>>,
    pub(crate) decisions: HashMap<u64, ApprovalDecision>,
    /// What each pending request asks for beyond a tool call (question, plan review, "always").
    pub(crate) extras: HashMap<u64, ApprovalExtra>,
    /// When each pending request was raised, in Unix seconds (how long it has waited).
    pub(crate) raised: HashMap<u64, u64>,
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
    pub(crate) inner: Mutex<GateInner>,
    pub(crate) cond: Condvar,
    /// The first id drawn: everything above its counter bits names this process.
    pub(crate) id_base: u64,
    pub(crate) next_id: AtomicU64,
    /// Why no secret can be typed in this session; `None` where a card can be answered.
    pub(crate) no_secrets: std::sync::OnceLock<&'static str>,
    /// Requests of bots and orchestration workers, numbered like the cards here.
    pub(crate) external: Mutex<crate::attention_list::ExternalAttention>,
    /// Where paired phones learn how a request ended; set with the first hook.
    pub(super) data_dir: std::sync::OnceLock<std::path::PathBuf>,
    /// The desktop window is open, so a request waits for the person instead of running out.
    pub(crate) attended: std::sync::atomic::AtomicBool,
    /// Requests nobody answered in time, until the state writes them into the ledger.
    pub(super) ran_out: Mutex<Vec<Arc<PendingApproval>>>,
    /// Calls allowed without asking, until the state writes them into the transcript.
    pub(super) auto: Mutex<Vec<AutoApproval>>,
    /// Stands for the time-outs in tests.
    #[cfg(test)]
    pub(crate) limit: std::sync::OnceLock<Duration>,
}

impl ApprovalGate {
    pub(crate) fn new() -> Self {
        let id_base = instance_id_base();
        Self {
            inner: Mutex::new(GateInner {
                pending: Vec::new(),
                decisions: HashMap::new(),
                extras: HashMap::new(),
                raised: HashMap::new(),
            }),
            cond: Condvar::new(),
            id_base,
            next_id: AtomicU64::new(id_base),
            no_secrets: std::sync::OnceLock::new(),
            external: Mutex::default(),
            data_dir: std::sync::OnceLock::new(),
            attended: std::sync::atomic::AtomicBool::new(false),
            ran_out: Mutex::default(),
            auto: Mutex::default(),
            #[cfg(test)]
            limit: std::sync::OnceLock::new(),
        }
    }

    /// Tell paired phones that request `id` was denied without anyone answering it.
    pub(super) fn closed(&self, id: u64, by: &str) {
        if let Some(data_dir) = self.data_dir.get() {
            lumen_companion::pwa::settle_approval(data_dir, id, false, by, true);
        }
    }

    /// The requests that ran out of time since the last call.
    pub(super) fn take_ran_out(&self) -> Vec<Arc<PendingApproval>> {
        self.ran_out
            .lock()
            .map(|mut list| std::mem::take(&mut *list))
            .unwrap_or_default()
    }

    /// Keep a call that was allowed without a card, for [`State::record_auto_approvals`]. A
    /// saved rule has no owner: its `folder` names the turn.
    pub(crate) fn note_auto(
        &self,
        owner: Option<Owner>,
        folder: Option<std::path::PathBuf>,
        request: &ApprovalRequest,
        by: &'static str,
    ) {
        if let Ok(mut list) = self.auto.lock()
            && list.len() < AUTO_QUEUE_MAX
        {
            list.push(AutoApproval {
                owner,
                folder,
                tool: request.tool.clone(),
                detail: first_line(&request.detail),
                by,
            });
        }
    }

    pub(super) fn take_auto(&self) -> Vec<AutoApproval> {
        self.auto
            .lock()
            .map(|mut list| std::mem::take(&mut *list))
            .unwrap_or_default()
    }

    /// Whether this process numbered the request `id`.
    pub(crate) fn numbered(&self, id: u64) -> bool {
        id >> ID_COUNTER_BITS == self.id_base >> ID_COUNTER_BITS
    }

    /// A number no card of this process has had.
    pub(crate) fn new_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// [`Self::request`], except for a command that stays inside the sandbox in the mode that
    /// asks only about leaving it.
    pub(crate) fn request_unless_contained(
        &self,
        owner: Owner,
        request: ApprovalRequest,
    ) -> ApprovalDecision {
        let context = &request.context;
        if request.kind == ApprovalKind::Tool && context.contained && !context.explicit {
            self.note_auto(Some(owner), None, &request, "sandbox");
            return ApprovalDecision::Approve;
        }
        self.request(owner, request)
    }

    pub(crate) fn request(&self, owner: Owner, request: ApprovalRequest) -> ApprovalDecision {
        if let (ApprovalKind::Secret(_), Some(why)) = (&request.kind, self.no_secrets.get()) {
            return ApprovalDecision::DenyWith((*why).to_owned());
        }
        let id = self.new_id();
        let risky = request.kind == ApprovalKind::Tool
            && classify_request(
                &request.tool,
                &request.detail,
                request
                    .preview
                    .as_ref()
                    .map(|preview| preview.complete().unwrap_or(preview)),
                &request.context,
            )
            .is_some();
        let withdrawn = request.context.withdrawn.clone();
        let timeout = match request.kind {
            ApprovalKind::Secret(_) | ApprovalKind::ManualStep { .. } => USER_INPUT_TIMEOUT,
            _ => APPROVAL_TIMEOUT,
        };
        #[cfg(test)]
        let timeout = self.limit.get().copied().unwrap_or(timeout);
        let Ok(mut inner) = self.inner.lock() else {
            return ApprovalDecision::Deny;
        };
        inner.extras.insert(
            id,
            ApprovalExtra {
                kind: request.kind,
                // A risky call is asked about every time.
                always_label: request.always_label.filter(|_| !risky),
                context: request.context,
            },
        );
        inner.raised.insert(id, lumen_core::timeutil::now_secs());
        inner.pending.push(Arc::new(PendingApproval {
            id,
            tool: request.tool,
            detail: request.detail,
            preview: request.preview,
            owner,
        }));
        // The card must appear now, not at the next idle poll.
        lumen_core::jobs::notify_completion();
        let deadline = (!self.attended.load(Ordering::Relaxed)).then(|| Instant::now() + timeout);
        loop {
            if let Some(decision) = inner.decisions.remove(&id) {
                return decision;
            }
            let now = Instant::now();
            // A withdrawn request takes its card with it: answering it would do nothing.
            let ran_out = deadline.is_some_and(|deadline| now >= deadline);
            if ran_out || withdrawn.as_ref().is_some_and(|mark| mark.is_withdrawn()) {
                let asked = inner.pending.iter().find(|item| item.id == id).cloned();
                inner.extras.remove(&id);
                inner.raised.remove(&id);
                inner.pending.retain(|item| item.id != id);
                drop(inner);
                self.closed(id, if ran_out { "timeout" } else { "cancelled" });
                if ran_out
                    && let Some(asked) = asked
                    && let Ok(mut list) = self.ran_out.lock()
                {
                    list.push(asked);
                }
                return ApprovalDecision::Deny;
            }
            let wait = deadline.map_or(APPROVAL_WAIT_SLICE, |deadline| {
                (deadline - now).min(APPROVAL_WAIT_SLICE)
            });
            match self.cond.wait_timeout(inner, wait) {
                Ok((guard, _)) => inner = guard,
                Err(_) => return ApprovalDecision::Deny,
            }
        }
    }

    pub(crate) fn pending(&self) -> Vec<Arc<PendingApproval>> {
        self.inner
            .lock()
            .map(|inner| inner.pending.clone())
            .unwrap_or_default()
    }

    /// True while a request raised by `owner` waits for a decision.
    pub(crate) fn has_pending(&self, owner: Owner) -> bool {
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

    /// When pending request `id` was raised (`None` when unknown).
    pub(crate) fn raised_at(&self, id: u64) -> Option<u64> {
        self.inner.lock().ok()?.raised.get(&id).copied()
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
        inner.raised.remove(&id);
        inner.decisions.insert(id, decision);
        self.cond.notify_all();
        true
    }

    /// Deny the requests no run stands behind.
    pub(crate) fn deny_unowned_turns(&self) {
        self.deny_where(|item| item.owner == MAIN_TURN_OWNER);
    }

    /// Deny the requests of chat turns that no longer run: a provider thread can ask once more
    /// after its turn was stopped, and nobody may answer that in another turn's place.
    pub(crate) fn deny_orphaned_turns(&self, running: impl Fn(u64) -> bool) {
        self.deny_where(|item| {
            item.owner != MAIN_TURN_OWNER && matches!(item.owner, Owner::Turn(id) if !running(id))
        });
    }

    /// Deny every pending request raised by one owner (a stopped turn, a cancelled subagent).
    pub(crate) fn deny_owner(&self, owner: Owner) {
        self.deny_where(|item| item.owner == owner);
    }

    pub(super) fn deny_where(&self, matches: impl Fn(&PendingApproval) -> bool) {
        if let Ok(mut inner) = self.inner.lock() {
            let (denied, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut inner.pending)
                .into_iter()
                .partition(|item| matches(item));
            inner.pending = kept;
            if denied.is_empty() {
                return;
            }
            for item in &denied {
                inner.extras.remove(&item.id);
                inner.raised.remove(&item.id);
                inner.decisions.insert(item.id, ApprovalDecision::Deny);
            }
            self.cond.notify_all();
            drop(inner);
            for item in denied {
                self.closed(item.id, "cancelled");
            }
        }
    }
}

#[cfg(test)]
mod attended_tests {
    use super::*;

    #[test]
    fn a_window_card_waits_and_still_ends_with_its_turn() {
        let gate = Arc::new(ApprovalGate::new());
        let _ = gate.limit.set(Duration::from_millis(10));
        gate.attended.store(true, Ordering::Relaxed);
        let waiting = Arc::clone(&gate);
        let asked = std::thread::spawn(move || {
            waiting.request(
                Owner::Turn(7),
                ApprovalRequest::tool("run_command", "touch x"),
            )
        });
        std::thread::sleep(Duration::from_millis(600));
        assert!(
            gate.has_pending(Owner::Turn(7)),
            "no time limit at a window"
        );
        gate.deny_owner(Owner::Turn(7));
        assert_eq!(asked.join().ok(), Some(ApprovalDecision::Deny));
    }
}
