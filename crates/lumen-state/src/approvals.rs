//! Tool-approval gate shared by the main turn and subagents.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use lumen_provider::{
    ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalPreview, ApprovalRequest,
};

use crate::State;
use crate::approval_risk::{ApprovalRisk, classify_request};
use crate::status::StatusMessage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalMode {
    Auto,
    Ask,
    Deny,
}

impl State {
    /// What happens to a tool call that needs permission.
    #[must_use]
    pub const fn approval_policy(&self) -> ApprovalMode {
        self.chat.approval_mode
    }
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
pub(super) const MAIN_TURN_OWNER: Owner = Owner::Turn(0);

/// Bits of an approval id that count; the salt of the process lies above them.
const ID_COUNTER_BITS: u32 = 20;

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
    (hasher.finish() & 0xFFFF_FFFF) << ID_COUNTER_BITS
}

/// Most automatic approvals one reply lists, and most that wait to be written.
const AUTO_KEPT_MAX: usize = 500;
const AUTO_QUEUE_MAX: usize = 1000;

struct AutoApproval {
    owner: Option<Owner>,
    folder: Option<std::path::PathBuf>,
    tool: String,
    detail: String,
    /// `accept_edits`, `auto_mode` or `saved_rule`.
    by: &'static str,
}

/// What the transcript keeps of a request's text: its first line, bounded.
fn first_line(detail: &str) -> String {
    detail
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(4_000)
        .collect()
}

/// How long a tool call waits for a human decision before it is denied.
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);
/// Finding a key or doing a step by hand takes longer than reading a command.
const USER_INPUT_TIMEOUT: Duration = Duration::from_secs(1800);

/// Wake-up interval while a request waits, so deadline checks never stall.
const APPROVAL_WAIT_SLICE: Duration = Duration::from_millis(250);

pub(super) struct GateInner {
    /// Shared, not copied: a card's diff preview can be large and every frame reads the list.
    pub(super) pending: Vec<Arc<PendingApproval>>,
    pub(super) decisions: HashMap<u64, ApprovalDecision>,
    /// What each pending request asks for beyond a tool call (question, plan review, "always").
    pub(super) extras: HashMap<u64, ApprovalExtra>,
    /// When each pending request was raised, in Unix seconds (how long it has waited).
    pub(super) raised: HashMap<u64, u64>,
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
    /// The first id drawn: everything above its counter bits names this process.
    pub(crate) id_base: u64,
    pub(super) next_id: AtomicU64,
    /// Why no secret can be typed in this session; `None` where a card can be answered.
    pub(super) no_secrets: std::sync::OnceLock<&'static str>,
    /// Requests of bots and orchestration workers, numbered like the cards here.
    pub(crate) external: Mutex<crate::attention_list::ExternalAttention>,
    /// Where paired phones learn how a request ended; set with the first hook.
    data_dir: std::sync::OnceLock<std::path::PathBuf>,
    /// Requests nobody answered in time, until the state writes them into the ledger.
    ran_out: Mutex<Vec<Arc<PendingApproval>>>,
    /// Calls allowed without asking, until the state writes them into the transcript.
    auto: Mutex<Vec<AutoApproval>>,
    /// Stands for the time-outs in tests.
    #[cfg(test)]
    pub(crate) limit: std::sync::OnceLock<Duration>,
}

impl ApprovalGate {
    pub(super) fn new() -> Self {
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
            ran_out: Mutex::default(),
            auto: Mutex::default(),
            #[cfg(test)]
            limit: std::sync::OnceLock::new(),
        }
    }

    /// Tell paired phones that request `id` was denied without anyone answering it.
    fn closed(&self, id: u64, by: &str) {
        if let Some(data_dir) = self.data_dir.get() {
            lumen_companion::pwa::settle_approval(data_dir, id, false, by, true);
        }
    }

    /// The requests that ran out of time since the last call.
    fn take_ran_out(&self) -> Vec<Arc<PendingApproval>> {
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

    fn take_auto(&self) -> Vec<AutoApproval> {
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

    pub(super) fn request(&self, owner: Owner, request: ApprovalRequest) -> ApprovalDecision {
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
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(decision) = inner.decisions.remove(&id) {
                return decision;
            }
            let now = Instant::now();
            // A withdrawn request takes its card with it: answering it would do nothing.
            let ran_out = now >= deadline;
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
            let wait = (deadline - now).min(APPROVAL_WAIT_SLICE);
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
    pub(super) fn deny_unowned_turns(&self) {
        self.deny_where(|item| item.owner == MAIN_TURN_OWNER);
    }

    /// Deny the requests of chat turns that no longer run: a provider thread can ask once more
    /// after its turn was stopped, and nobody may answer that in another turn's place.
    pub(super) fn deny_orphaned_turns(&self, running: impl Fn(u64) -> bool) {
        self.deny_where(|item| {
            item.owner != MAIN_TURN_OWNER && matches!(item.owner, Owner::Turn(id) if !running(id))
        });
    }

    /// Deny every pending request raised by one owner (a stopped turn, a cancelled subagent).
    pub(super) fn deny_owner(&self, owner: Owner) {
        self.deny_where(|item| item.owner == owner);
    }

    fn deny_where(&self, matches: impl Fn(&PendingApproval) -> bool) {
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

impl State {
    /// The only live work is a turn parked on a tool approval: nothing animates until
    /// the user answers, so the window may fall back to the slow idle poll.
    pub(crate) fn waiting_on_approval_only(&self) -> bool {
        self.chat.approval.gate.pending_count() > 0
            && self.active_agents() == 0
            && !self.pending_work_except("approval_gate")
    }

    /// The waiting tool calls, the chat on screen's first: the card and its keys answer the first
    /// one, which must not be another chat's while this one is asking.
    pub fn pending_approvals(&self) -> Vec<Arc<PendingApproval>> {
        let mut pending = self.chat.approval.gate.pending();
        if pending.len() > 1 {
            pending.sort_by_key(|item| {
                !self
                    .approval_session(item)
                    .is_some_and(|id| self.session_on_screen(&id))
            });
        }
        pending
    }

    /// Whether the chat on screen is the one to answer `item`. A request with no chat left to
    /// open (painted scenes, a deleted chat) is answered where it is shown.
    fn approval_is_here(&self, item: &PendingApproval) -> bool {
        self.approval_session(item).is_none_or(|id| {
            self.session_on_screen(&id) || self.chats.session_position(&id).is_none()
        })
    }

    /// The requests the card and its keys may answer: those of the chat on screen.
    #[must_use]
    pub fn visible_approvals(&self) -> Vec<Arc<PendingApproval>> {
        let mut pending = self.chat.approval.gate.pending();
        pending.retain(|item| self.approval_is_here(item));
        pending
    }

    /// Other chats waiting for an answer, as `(session id, title)`, the one asking longest first.
    #[must_use]
    pub fn foreign_approval_chats(&self) -> Vec<(String, String)> {
        let mut chats: Vec<(String, String)> = Vec::new();
        for item in self.chat.approval.gate.pending() {
            if self.approval_is_here(&item) {
                continue;
            }
            if let Some(id) = self.approval_session(&item)
                && !chats.iter().any(|(known, _)| *known == id)
                && let Some(title) = self.chats.chat_title(&id)
            {
                let title = title.to_owned();
                chats.push((id, title));
            }
        }
        chats
    }

    /// Show the chat that is waiting for an answer.
    pub fn open_waiting_chat(&mut self, session: &str) {
        if !self.open_notice_target(session) {
            self.report_missing_target();
        }
    }

    /// The chat that raised request `item`, when known.
    pub(crate) fn approval_session(&self, item: &PendingApproval) -> Option<String> {
        match item.owner {
            Owner::Turn(id) => self
                .chat
                .turn
                .turn(id)
                .map(|(session, _)| session.to_owned()),
            Owner::Agent(id) => self.fleet.chat_of(id).cloned(),
        }
        .or_else(|| self.attention.notify.approval_session(item.id))
    }

    /// The folder the caller of request `item` works in.
    pub(crate) fn approval_cwd(&self, item: &PendingApproval) -> std::path::PathBuf {
        match item.owner {
            Owner::Turn(id) => self.chat.turn.turn(id).map(|(_, run)| run.cwd.clone()),
            Owner::Agent(id) => self.fleet.folder_of(id).cloned(),
        }
        .unwrap_or_else(|| self.ws.cwd.clone())
    }

    /// The Allow and Deny keys answer only while the composer is empty; otherwise Enter sends.
    #[must_use]
    pub fn approval_keys_answer(&self) -> bool {
        self.composer.draft.is_empty()
    }

    /// Why pending request `id` deserves a second look. Plans and questions never do.
    #[must_use]
    pub fn approval_risk(&self, id: u64) -> Option<ApprovalRisk> {
        let extra = self.chat.approval.gate.extra(id);
        if extra.kind != ApprovalKind::Tool {
            return None;
        }
        let pending = self.chat.approval.gate.pending();
        let item = pending.iter().find(|item| item.id == id)?;
        classify_request(
            &item.tool,
            &item.detail,
            item.preview.as_ref(),
            &extra.context,
        )
    }

    /// Where pending request `id` runs, when that is not obvious: another workspace than the one on
    /// screen, or a linked worktree. `None` means the visible main checkout.
    #[must_use]
    pub fn approval_location(&self, id: u64) -> Option<String> {
        let pending = self.chat.approval.gate.pending();
        let item = pending.iter().find(|item| item.id == id)?;
        let cwd = &self.approval_cwd(item);
        let path = cwd.to_string_lossy();
        let row = self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.path == path);
        match row {
            Some(row) if row.main && *cwd == self.ws.cwd => None,
            Some(row) if row.branch.is_empty() => Some(row.name),
            Some(row) => Some(format!("{} · {}", row.name, row.branch)),
            None => (*cwd != self.ws.cwd).then(|| crate::attention::folder_name(cwd)),
        }
    }

    /// Answer the waiting tool call the card shows (the oldest one).
    pub fn decide_pending_approval(&mut self, approve: bool) {
        let pending = self.visible_approvals();
        let Some(id) = pending.first().map(|item| item.id) else {
            return;
        };
        // Enter answers what the card shows, never a request that has only just replaced it.
        if approve && !self.keys_reach("dock", id) {
            self.ask_to_look_again();
            return;
        }
        if approve && self.approval_secret(id).is_some() {
            self.secret_submit(id);
            return;
        }
        // With hunks skipped on the card, Enter allows the rest, as the card's button does.
        if approve && self.chat.approval.ui.denied.contains_key(&id) {
            self.approve_selected_approval(id);
            return;
        }
        let decision = if approve {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::Deny
        };
        self.decide_approval(id, decision);
    }

    /// Answer request `id` from a control of this computer. Allowing is refused while part of
    /// the request has not been on screen.
    pub fn decide_approval(&mut self, id: u64, decision: ApprovalDecision) {
        let by = self.chat.approval.answering.unwrap_or("local");
        if by == "local" && decision.is_approved() && !self.approval_armed(id) {
            self.ask_to_look_again();
            return;
        }
        if by == "local" && decision.is_approved() && self.approval_unread(id) {
            self.ask_to_read_first(Some(id));
            return;
        }
        self.decide_approval_from(id, decision, by);
    }

    /// [`Self::decide_approval`] for an answer that did not come from this computer's own
    /// windows: `by` (`phone`, `remote`) is kept with it in the evidence ledger. The first
    /// answer decides; a later or repeated one changes nothing, and where a paired phone's tap
    /// got in first, it is the tap that is applied.
    pub fn decide_approval_from(&mut self, id: u64, decision: ApprovalDecision, by: &'static str) {
        if self
            .answer_external(id, decision.is_approved(), by)
            .is_some()
        {
            return;
        }
        let pending = self
            .chat
            .approval
            .gate
            .pending()
            .iter()
            .any(|item| item.id == id);
        let (mut decision, mut by) = (decision, by);
        let mut overtaken = false;
        if pending
            && let Some(first) = lumen_companion::pwa::claim_approval(
                &self.host.data_dir,
                id,
                decision.is_approved(),
                by,
            )
        {
            by = surface(&first.by);
            if first.allowed != decision.is_approved() {
                overtaken = true;
                decision = if first.allowed {
                    ApprovalDecision::Approve
                } else {
                    ApprovalDecision::Deny
                };
            }
        }
        let Some(decision) = self.user_input_decision(id, decision) else {
            // The card stays up: nothing was answered.
            if pending {
                lumen_companion::pwa::release_approval(&self.host.data_dir, id);
            }
            return;
        };
        // "Always" is not offered for a risky call, so no surface may answer it that way.
        let decision =
            if decision == ApprovalDecision::ApproveAlways && self.approval_risk(id).is_some() {
                ApprovalDecision::Approve
            } else {
                decision
            };
        let asked = self
            .chat
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|item| item.id == id);
        let applied = self.chat.approval.gate.decide(id, decision.clone());
        if applied && let Some(asked) = asked {
            self.record_decision(&asked, &decision, by);
            if by != "local" {
                let session = self.approval_session(&asked);
                self.note_card_resolved(&asked, session, decision.is_approved(), by);
            }
        }
        self.chat.approval.last_pending = self.chat.approval.gate.pending_count();
        self.chat.approval.ui.denied.remove(&id);
        self.chat.approval.ui.layouts.remove(&id);
        self.chat.approval.ui.replies.remove(&id);
        self.drop_typed_secret(id);
        self.attention.notify.remove_approval_toasts(id);
        self.status = StatusMessage::from(if applied {
            match decision {
                ApprovalDecision::Approve | ApprovalDecision::ApproveAlways => {
                    crate::i18n::tr("chat_agents.approval.approved")
                }
                ApprovalDecision::Answers(_) => crate::i18n::tr("chat_agents.approval.answered"),
                ApprovalDecision::Deny | ApprovalDecision::DenyWith(_) => {
                    crate::i18n::tr("chat_agents.approval.denied")
                }
                ApprovalDecision::ApproveHunks(ids) => crate::i18n::tr_args(
                    "chat_agents.approval.approved_parts",
                    &[("n", crate::i18n::Arg::Usize(ids.len()))],
                ),
            }
        } else {
            crate::i18n::tr("chat_agents.approval.gone")
        });
        if overtaken {
            self.status =
                StatusMessage::info(crate::i18n::tr("surfaces.approval.answered_elsewhere"));
        }
        self.save();
    }

    /// Note an allow or deny on the reply that asked, so the transcript keeps it.
    fn record_decision(&mut self, asked: &PendingApproval, decision: &ApprovalDecision, by: &str) {
        let allowed = match decision {
            ApprovalDecision::Approve
            | ApprovalDecision::ApproveAlways
            | ApprovalDecision::ApproveHunks(_) => true,
            ApprovalDecision::Deny | ApprovalDecision::DenyWith(_) => false,
            ApprovalDecision::Answers(_) => return,
        };
        let turn_session = match asked.owner {
            Owner::Turn(id) => self
                .chat
                .turn
                .turn(id)
                .map(|(session, _)| session.to_owned()),
            Owner::Agent(_) => None,
        };
        let slot = turn_session.and_then(|id| self.turn_slot(&id)).or_else(|| {
            let session = self.active_index();
            let last = self
                .chats
                .sessions
                .get(session)?
                .messages
                .len()
                .checked_sub(1)?;
            Some((session, last))
        });
        self.note_decision(slot, asked, allowed);
        if let Some(id) = slot.and_then(|(session, _)| {
            self.chats
                .sessions
                .get(session)
                .map(|session| session.id.clone())
        }) {
            self.evidence_approval_by(&id, &asked.tool, &asked.detail, allowed, Some(by));
        }
    }

    fn note_decision(
        &mut self,
        slot: Option<(usize, usize)>,
        asked: &PendingApproval,
        allowed: bool,
    ) {
        if let Some((session, message)) = slot
            && let Some(msg) = self
                .chats
                .sessions
                .get_mut(session)
                .and_then(|session| session.messages.get_mut(message))
        {
            msg.decisions.push(lumen_core::session::Decision {
                tool: asked.tool.clone(),
                // The card showed all of it; the transcript keeps the start.
                detail: first_line(&asked.detail),
                allowed,
                by: None,
            });
        }
    }

    /// Write the calls allowed without asking into their replies and the ledger, each with what
    /// allowed it. True when there were any.
    fn record_auto_approvals(&mut self) -> bool {
        let taken = self.chat.approval.gate.take_auto();
        let found = !taken.is_empty();
        for call in taken {
            let Some(session) = self.auto_session(&call) else {
                continue;
            };
            let slot = self.turn_slot(&session).or_else(|| {
                let index = self.chats.session_position(&session)?;
                let last = self.chats.sessions[index].messages.len().checked_sub(1)?;
                Some((index, last))
            });
            if let Some((index, message)) = slot
                && let Some(msg) = self
                    .chats
                    .sessions
                    .get_mut(index)
                    .and_then(|session| session.messages.get_mut(message))
                && msg.decisions.iter().filter(|d| d.by.is_some()).count() < AUTO_KEPT_MAX
            {
                msg.decisions.push(lumen_core::session::Decision {
                    tool: call.tool.clone(),
                    detail: call.detail.clone(),
                    allowed: true,
                    by: Some(call.by.to_owned()),
                });
            }
            self.evidence_approval_by(&session, &call.tool, &call.detail, true, Some(call.by));
        }
        found
    }

    /// The chat whose call was allowed without asking.
    fn auto_session(&self, call: &AutoApproval) -> Option<String> {
        match call.owner {
            Some(Owner::Turn(id)) => self
                .chat
                .turn
                .turn(id)
                .map(|(session, _)| session.to_owned()),
            Some(Owner::Agent(id)) => self.fleet.chat_of(id).cloned(),
            // One turn at a time writes a folder.
            None => self
                .chat
                .turn
                .running()
                .find(|(_, run)| call.folder.as_ref() == Some(&run.cwd))
                .map(|(session, _)| session.to_owned()),
        }
        .or_else(|| {
            let active = self.active_session_id();
            (!active.is_empty()).then_some(active)
        })
    }

    /// Nobody answered `asked` in time and it was denied: the transcript and the ledger of the
    /// chat that asked say so.
    fn record_time_out(&mut self, asked: &PendingApproval) {
        let session = self
            .chat
            .approval
            .asked_in
            .remove(&asked.id)
            .or_else(|| self.approval_session(asked))
            .unwrap_or_else(|| self.active_session_id());
        let slot = self.turn_slot(&session).or_else(|| {
            let index = self
                .chats
                .sessions
                .iter()
                .position(|known| known.id == session)?;
            let last = self.chats.sessions[index].messages.len().checked_sub(1)?;
            Some((index, last))
        });
        self.note_decision(slot, asked, false);
        self.evidence_approval_by(&session, &asked.tool, &asked.detail, false, Some("timeout"));
        let known = (!session.is_empty()).then(|| session.clone());
        self.note_card_resolved(asked, known, false, "timeout");
        self.save();
    }

    /// Write the requests that ran out of time into the ledger. True when there were any.
    fn record_time_outs(&mut self) -> bool {
        // The chat of a waiting request, noted while its turn is still known.
        let waiting = self.chat.approval.gate.pending();
        for item in &waiting {
            if !self.chat.approval.asked_in.contains_key(&item.id)
                && let Some(session) = self.approval_session(item)
            {
                self.chat.approval.asked_in.insert(item.id, session);
            }
        }
        let ran_out = self.chat.approval.gate.take_ran_out();
        for item in &ran_out {
            self.record_time_out(item);
        }
        self.chat
            .approval
            .asked_in
            .retain(|id, _| waiting.iter().any(|item| item.id == *id));
        !ran_out.is_empty()
    }

    /// True when the user toggled hunk `hunk_id` of approval `id` to denied.
    pub fn approval_hunk_denied(&self, id: u64, hunk_id: &str) -> bool {
        self.chat
            .approval
            .ui
            .denied
            .get(&id)
            .is_some_and(|denied| denied.contains(hunk_id))
    }

    /// Mark one preview hunk approved or denied.
    pub fn set_approval_hunk_denied(&mut self, id: u64, hunk_id: &str, denied: bool) {
        let entry = self.chat.approval.ui.denied.entry(id).or_default();
        if denied {
            entry.insert(hunk_id.to_owned());
        } else {
            entry.remove(hunk_id);
        }
        if entry.is_empty() {
            self.chat.approval.ui.denied.remove(&id);
        }
    }

    /// Approve or deny every hunk of one preview file (used by per-file buttons).
    pub fn set_approval_file(&mut self, id: u64, hunk_ids: &[String], approve: bool) {
        if hunk_ids.is_empty() {
            return;
        }
        let entry = self.chat.approval.ui.denied.entry(id).or_default();
        for hunk in hunk_ids {
            if approve {
                entry.remove(hunk);
            } else {
                entry.insert(hunk.clone());
            }
        }
        if entry.is_empty() {
            self.chat.approval.ui.denied.remove(&id);
        }
    }

    /// Split (`true`) or inline (`false`) layout of the approval diff card.
    pub fn approval_layout_split(&self, id: u64) -> bool {
        self.chat
            .approval
            .ui
            .layouts
            .get(&id)
            .copied()
            .unwrap_or(false)
    }

    pub fn toggle_approval_layout(&mut self, id: u64) {
        let entry = self.chat.approval.ui.layouts.entry(id).or_insert(false);
        *entry = !*entry;
    }

    /// Approve every hunk not toggled off; a partial selection becomes `ApproveHunks`.
    pub fn approve_selected_approval(&mut self, id: u64) {
        let pending = self
            .chat
            .approval
            .gate
            .pending()
            .into_iter()
            .find(|item| item.id == id);
        let mut selected = Vec::new();
        let mut total = 0usize;
        let mut has_preview = false;
        // A file that cannot be shown has no hunk to skip: skipping every other hunk, or having
        // none at all, still leaves it to be allowed.
        let mut unseen = false;
        if let Some(item) = &pending
            && let Some(preview) = item.diff()
        {
            has_preview = true;
            for file in &preview.files {
                unseen |= file.unseen.is_some();
                for hunk in &file.hunks {
                    total += 1;
                    if !self.approval_hunk_denied(id, &hunk.id) {
                        selected.push(hunk.id.clone());
                    }
                }
            }
        }
        let decision = if selected.is_empty() && !unseen && (has_preview || total > 0) {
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
    pub(super) fn approval_hook(&self, owner: Owner) -> Option<ApprovalHook> {
        self.approval_hook_for(owner, "")
    }

    /// [`Self::approval_hook`] for a turn on `provider`. Built-in and external agent backends
    /// follow the same rules: questions and plan reviews always go to the user, and `Auto`
    /// only approves the tool calls.
    pub(super) fn approval_hook_for(&self, owner: Owner, _provider: &str) -> Option<ApprovalHook> {
        let gate = Arc::clone(&self.chat.approval.gate);
        gate.data_dir.get_or_init(|| self.host.data_dir.clone());
        if self.models.mode == lumen_provider::HarnessMode::AcceptEdits
            && self.chat.approval_mode == ApprovalMode::Ask
        {
            return Some(accept_edits_hook(gate, owner));
        }
        Some(match self.chat.approval_mode {
            // A gate hook or a change to a protected file is for a person, also in Auto mode.
            ApprovalMode::Auto => Arc::new(move |request| match request.kind {
                ApprovalKind::Tool if !request.context.explicit => {
                    gate.note_auto(Some(owner), None, &request, "auto_mode");
                    ApprovalDecision::Approve
                }
                _ => gate.request(owner, request),
            }),
            ApprovalMode::Deny => Arc::new(move |request| match request.kind {
                ApprovalKind::Tool => ApprovalDecision::Deny,
                _ => gate.request(owner, request),
            }),
            ApprovalMode::Ask => Arc::new(move |request| gate.request(owner, request)),
        })
    }

    pub(super) fn poll_companion_approvals(&mut self) -> bool {
        // Before the phone's answers are read: they may name a bot's or a worker's request.
        let mut changed = self.sync_attention();
        changed |= self.record_time_outs();
        changed |= self.record_auto_approvals();
        self.publish_chat_cards();
        // Only answers to this process's requests: another window's stay queued for it.
        let gate = Arc::clone(&self.chat.approval.gate);
        let decisions =
            lumen_companion::pwa::take_approvals_where(&self.host.data_dir, |id| gate.numbered(id));
        // A secret a phone typed answers its card, and the record says the phone did.
        self.chat.approval.answering = Some("phone");
        changed |= self.poll_secret_cards();
        self.chat.approval.answering = None;
        for (id, decision) in decisions {
            if self
                .answer_external(id, decision == "approve", "phone")
                .is_some()
            {
                changed = true;
                continue;
            }
            let pending = self
                .pending_approvals()
                .iter()
                .any(|approval| approval.id == id);
            if !pending {
                self.status = StatusMessage::info(crate::i18n::tr("chat_agents.approval.gone"));
                changed = true;
                continue;
            }
            let decision = match decision.as_str() {
                "approve" => ApprovalDecision::Approve,
                _ => ApprovalDecision::Deny,
            };
            // A phone sends a secret with its value, never as a bare approval.
            if decision.is_approved() && self.approval_secret(id).is_some() {
                lumen_companion::pwa::release_approval(&self.host.data_dir, id);
                continue;
            }
            self.decide_approval_from(id, decision, "phone");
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
    /// Who `decide_approval` answers for while a phone's secret is being taken in.
    answering: Option<&'static str>,
    /// The chat of each waiting request, for the ledger row of one that runs out of time.
    asked_in: HashMap<u64, String>,
    /// Per-approval card UI state: denied hunk ids and diff layout choice.
    pub(crate) ui: ApprovalUi,
    /// Resumable sessions of external agent backends.
    pub(crate) agent_sessions: crate::agent_backend::AgentSessions,
}

/// The surface an answer came from, as the ledger names it.
pub(crate) fn surface(by: &str) -> &'static str {
    [
        "local",
        "phone",
        "remote",
        "chat",
        "app",
        "coordinator",
        "timeout",
        "cancelled",
    ]
    .into_iter()
    .find(|known| *known == by)
    .unwrap_or("other")
}

/// Allow ordinary file edits, the calls that carry a diff; ask for everything else, and for
/// an edit that deletes a file or touches a secret or a path outside the workspace.
fn accept_edits_hook(gate: Arc<ApprovalGate>, owner: Owner) -> ApprovalHook {
    Arc::new(move |request| {
        // Every file is screened; a cut diff with no rest to read is for a person.
        let whole = request.preview.as_ref().and_then(ApprovalPreview::complete);
        // A binary or very large file is for a person: there is nothing to screen.
        let ordinary_edit = request.kind == ApprovalKind::Tool
            && !request.context.explicit
            && whole.is_some_and(|whole| whole.files.iter().all(|file| file.unseen.is_none()))
            && classify_request(&request.tool, &request.detail, whole, &request.context).is_none();
        if ordinary_edit {
            gate.note_auto(Some(owner), None, &request, "accept_edits");
            ApprovalDecision::Approve
        } else {
            gate.request(owner, request)
        }
    })
}

#[derive(Default)]
pub(crate) struct ApprovalUi {
    pub(crate) denied: HashMap<u64, HashSet<String>>,
    pub(crate) layouts: HashMap<u64, bool>,
    /// Question-card progress per pending request.
    pub(crate) questions: HashMap<u64, crate::agent_backend::QuestionUi>,
    /// Words typed on the reply line of an approval or plan card.
    pub(crate) replies: HashMap<u64, String>,
    /// Long requests being read, and those a card cannot show whole.
    pub(crate) readings: crate::approval_reading::Readings,
    /// A single-choice pick waiting to move its question card on: card id and due time.
    pub(crate) advance: Option<(u64, Instant)>,
    /// What is typed in the masked field, and for which card.
    pub(crate) secret: Option<(u64, lumen_common::secrets::Secret)>,
    /// The secret card whose field was last given the keyboard.
    pub(crate) secret_focused: Option<u64>,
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
            answering: None,
            asked_in: HashMap::new(),
            ui: ApprovalUi::default(),
            agent_sessions: crate::agent_backend::AgentSessions::default(),
        }
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    fn state_with_reply(tag: &str) -> (State, lumen_core::testutil::TestDir) {
        let data = lumen_core::testutil::TestDir::with_prefix("lumen-audit", tag);
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.new_session();
        if let Some(session) = state.active_session_mut() {
            session.messages = vec![
                lumen_core::session::Msg::user("go"),
                lumen_core::session::Msg::assistant(""),
            ];
        }
        let index = state.active_index();
        state.simulate_turn(Some((index, 1)));
        (state, data)
    }

    fn reasons(state: &State) -> Vec<String> {
        state
            .active_session()
            .and_then(|session| session.messages.get(1))
            .map(|msg| msg.decisions.iter().filter_map(|d| d.by.clone()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn approvals_given_without_asking_are_kept_with_their_reason() {
        let (mut state, _data) = state_with_reply("auto");
        state.chat.approval_mode = ApprovalMode::Auto;
        let hook = state.approval_hook(state.turn_owner()).expect("hook");
        assert_eq!(
            hook(ApprovalRequest::tool("run_command", "cargo test")),
            ApprovalDecision::Approve
        );
        assert!(state.record_auto_approvals());
        assert_eq!(reasons(&state), ["auto_mode"]);
        assert!(!state.record_auto_approvals(), "written once");
    }

    #[test]
    fn approving_a_plan_approves_no_later_tool_call() {
        let (mut state, _data) = state_with_reply("plan");
        let hook = state.approval_hook(state.turn_owner()).expect("hook");
        let ask = |request: ApprovalRequest| {
            let hook = Arc::clone(&hook);
            std::thread::spawn(move || hook(request))
        };
        let wait = |state: &State| {
            lumen_core::testutil::wait_for("a card", || !state.pending_approvals().is_empty());
            state.pending_approvals()[0].id
        };
        let mut plan = ApprovalRequest::tool("exit_plan_mode", "1. edit");
        plan.kind = ApprovalKind::PlanReview {
            markdown: "1. edit".into(),
        };
        let planned = ask(plan);
        let id = wait(&state);
        state.decide_approval(id, ApprovalDecision::Approve);
        assert_eq!(planned.join().ok(), Some(ApprovalDecision::Approve));

        let tool = ask(ApprovalRequest::tool("run_command", "cargo test"));
        let id = wait(&state);
        state.decide_approval(id, ApprovalDecision::Deny);
        assert_eq!(tool.join().ok(), Some(ApprovalDecision::Deny));
        assert!(reasons(&state).is_empty());
    }
}

#[cfg(test)]
mod withdrawal_tests {
    use super::*;

    #[test]
    fn a_withdrawn_request_takes_its_card_with_it() {
        let gate = Arc::new(ApprovalGate::new());
        let mark = lumen_provider::Withdrawal::default();
        let mut request = ApprovalRequest::tool("run_command", "ls");
        request.context.withdrawn = Some(mark.clone());
        let asking = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || asking.request(MAIN_TURN_OWNER, request));
        let deadline = Instant::now() + Duration::from_secs(10);
        while gate.pending_count() == 0 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(gate.pending_count(), 1);
        // Every reader shares one card: its diff is not copied per frame.
        assert!(Arc::ptr_eq(&gate.pending()[0], &gate.pending()[0]));
        mark.withdraw();
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
        assert_eq!(gate.pending_count(), 0);
    }
}
