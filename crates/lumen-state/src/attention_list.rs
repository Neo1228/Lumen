//! One list of everything waiting for a yes or no, whoever asked: the cards of chats and
//! `/spawn` agents, bots waiting on their owner and orchestration workers waiting in a run's
//! permission queue. An answer goes back to the waiter that asked, which keeps its own time
//! limit and denies when nobody answers. A request that ends without this window answering it
//! stays listed for a while as resolved, with who decided.

use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use lumen_companion::pwa::{
    AttentionCard, AttentionPublisher, claim_approval, release_approval, settle_approval,
};
use lumen_orchestration::{Decider, Orchestrator, PermissionStatus, Store};

use crate::State;
use crate::approvals::{Owner, PendingApproval, surface};
use crate::status::StatusMessage;
use lumen_i18n::Arg;

mod scenes;

/// What a worker's decision says when a paired phone made it.
pub const BY_PHONE: &str = "answered on a paired phone";
/// How long a resolved request stays listed unless dismissed, and the most kept. One that
/// timed out, which nobody may have seen, is then counted until it is dismissed.
const RESOLVED_FOR: Duration = Duration::from_secs(120);
const RESOLVED_MAX: usize = 3;
const MISSED_MAX: usize = 99;

/// Who waits for the decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttentionOwner {
    /// A chat's turn; `None` for a request with no chat to open.
    Chat { session: Option<String> },
    /// A `/spawn` agent.
    Agent(u32),
    /// A bot, asking the person in this conversation.
    Bot { conversation: String },
    /// A worker or reviewer of an orchestration run.
    Worker { run: String, task: String },
}

/// One decision somebody waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttentionItem {
    /// Pass to [`State::answer_attention`]. Chat and agent items are the approval's own id.
    pub id: u64,
    pub owner: AttentionOwner,
    pub tool: String,
    pub detail: String,
    /// Unix seconds when the asker gives up and takes it as a no, when it says so.
    pub expires: Option<u64>,
}

/// A request that ended without this window answering it: it takes no answer any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedAttention {
    pub item: AttentionItem,
    pub allowed: bool,
    /// Who decided, in the ledger's words: `phone`, `chat`, `timeout`, `coordinator` …
    pub by: &'static str,
}

/// Where the answer to a request from outside the chats goes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Waiter {
    Bot(u64),
    Permission { run: String, request: String },
}

/// The waiting requests from outside the chats, as of the last look.
#[derive(Debug, Default)]
pub(crate) struct ExternalAttention {
    items: Vec<(Waiter, AttentionItem)>,
    /// Phones were told about `items` (or, at first, that there are none).
    published: bool,
    /// This process's share of the cards in the data folder; set with the first look.
    publisher: Option<AttentionPublisher>,
    /// Requests that ended elsewhere, oldest first.
    resolved: Vec<(Instant, ResolvedAttention)>,
    /// Ids of timed-out requests whose rows have left the list, until dismissed.
    missed: Vec<u64>,
    /// The request this window has just answered: it needs no resolved row.
    here: Option<u64>,
    /// A painted scene: `items` stay as set.
    fixed: bool,
    /// The minute the time left on the cards was last drawn for.
    minute: u64,
}

impl ExternalAttention {
    fn resolve(&mut self, now: Instant, ended: ResolvedAttention) {
        // Nobody answered a cancelled request: the turn or run that asked was stopped.
        if ended.by == "cancelled" {
            return;
        }
        self.resolved
            .retain(|(_, known)| known.item.id != ended.item.id);
        self.resolved.push((now, ended));
        if self.resolved.len() > RESOLVED_MAX {
            let (_, oldest) = self.resolved.remove(0);
            self.miss(&oldest);
        }
    }

    /// Remember a row that leaves by itself when nobody answered its request in time.
    fn miss(&mut self, ended: &ResolvedAttention) {
        if ended.by == "timeout" && self.missed.len() < MISSED_MAX {
            self.missed.push(ended.item.id);
        }
    }

    /// Drop the rows older than [`RESOLVED_FOR`], except the one `held` by focus or the
    /// pointer. True when any left.
    fn expire(&mut self, now: Instant, held: impl Fn(u64) -> bool) -> bool {
        let (kept, left): (Vec<_>, Vec<_>) = std::mem::take(&mut self.resolved)
            .into_iter()
            .partition(|(at, ended)| {
                now.saturating_duration_since(*at) < RESOLVED_FOR || held(ended.item.id)
            });
        self.resolved = kept;
        for (_, ended) in &left {
            self.miss(ended);
        }
        !left.is_empty()
    }
}

/// The words of a phone notice about a bot or a worker: who is waiting, never what for.
pub(crate) fn push_text(owner: &AttentionOwner) -> Option<(String, String)> {
    let body = match owner {
        AttentionOwner::Bot { .. } => "surfaces.push.bot",
        AttentionOwner::Worker { .. } => "surfaces.push.worker",
        AttentionOwner::Chat { .. } | AttentionOwner::Agent(_) => return None,
    };
    Some((lumen_i18n::tr("surfaces.push.title"), lumen_i18n::tr(body)))
}

fn card(item: &AttentionItem) -> Option<AttentionCard> {
    let (owner, key, who) = match &item.owner {
        AttentionOwner::Bot { conversation } => {
            ("bot", "surfaces.attention.bot", conversation.as_str())
        }
        AttentionOwner::Worker { task, .. } => {
            ("orchestration", "surfaces.attention.worker", task.as_str())
        }
        AttentionOwner::Chat { .. } | AttentionOwner::Agent(_) => return None,
    };
    Some(AttentionCard {
        id: item.id,
        owner: owner.to_owned(),
        title: lumen_i18n::tr_args(key, &[("who", Arg::Str(who))]),
        tool: item.tool.clone(),
        detail: item.detail.clone(),
        expires: item.expires,
    })
}

impl State {
    /// Everything waiting for a decision: chat and agent cards first, then bots and workers as
    /// of the last poll.
    #[must_use]
    pub fn attention(&self) -> Vec<AttentionItem> {
        let chats = self
            .pending_approvals()
            .into_iter()
            .map(|item| AttentionItem {
                id: item.id,
                owner: match item.owner {
                    Owner::Agent(agent) => AttentionOwner::Agent(agent),
                    Owner::Turn(_) => AttentionOwner::Chat {
                        session: self.approval_session(&item),
                    },
                },
                tool: item.tool.clone(),
                detail: item.detail.clone(),
                expires: None,
            });
        let external = self
            .chat
            .approval
            .gate
            .external
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        chats
            .chain(external.items.iter().map(|(_, item)| item.clone()))
            .collect()
    }

    /// The requests that ended without this window answering them, oldest first.
    #[must_use]
    pub fn resolved_attention(&self) -> Vec<ResolvedAttention> {
        self.chat
            .approval
            .gate
            .external
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .resolved
            .iter()
            .map(|(_, ended)| ended.clone())
            .collect()
    }

    /// How many requests timed out unanswered and no longer have a row of their own.
    #[must_use]
    pub fn missed_attention(&self) -> usize {
        self.chat
            .approval
            .gate
            .external
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .missed
            .len()
    }

    /// Forget the count of [`Self::missed_attention`].
    pub fn dismiss_missed_attention(&mut self) {
        self.chat
            .approval
            .gate
            .external
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .missed
            .clear();
    }

    /// Take a resolved request off the list.
    pub fn dismiss_resolved_attention(&mut self, id: u64) {
        self.chat
            .approval
            .gate
            .external
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .resolved
            .retain(|(_, ended)| ended.item.id != id);
    }

    /// List a chat or agent card of `session` that was decided `by` somebody else.
    pub(crate) fn note_card_resolved(
        &self,
        asked: &PendingApproval,
        session: Option<String>,
        allowed: bool,
        by: &str,
    ) {
        let item = AttentionItem {
            id: asked.id,
            owner: match asked.owner {
                Owner::Agent(agent) => AttentionOwner::Agent(agent),
                Owner::Turn(_) => AttentionOwner::Chat { session },
            },
            tool: asked.tool.clone(),
            detail: asked.detail.clone(),
            expires: None,
        };
        let by = surface(by);
        self.chat
            .approval
            .gate
            .external
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .resolve(
                self.store.clock.now(),
                ResolvedAttention { item, allowed, by },
            );
    }

    /// The id under which the worker's permission `request` of `run` is listed.
    pub(crate) fn attention_id_of_permission(&self, run: &str, request: &str) -> Option<u64> {
        let waits = Waiter::Permission {
            run: run.to_owned(),
            request: request.to_owned(),
        };
        self.chat
            .approval
            .gate
            .external
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .items
            .iter()
            .find(|(waiter, _)| *waiter == waits)
            .map(|(_, item)| item.id)
    }

    /// Say yes or no to an item of [`Self::attention`]. `false` when it no longer waits.
    pub fn answer_attention(&mut self, id: u64, allow: bool) -> bool {
        if allow && !self.approval_armed(id) {
            self.ask_to_look_again();
            return false;
        }
        if allow && self.approval_unread(id) {
            self.ask_to_read_first(Some(id));
            return false;
        }
        if let Some(answered) = self.answer_external(id, allow, "local") {
            return answered;
        }
        if !self.pending_approvals().iter().any(|item| item.id == id) {
            return false;
        }
        let decision = if allow {
            lumen_provider::ApprovalDecision::Approve
        } else {
            lumen_provider::ApprovalDecision::Deny
        };
        self.decide_approval(id, decision);
        true
    }

    /// Answer `id` when a bot or a worker asked it, `by` this computer or a phone; `None` when
    /// it is not one of theirs. `Some(false)` when somebody else answered first, a paired
    /// phone's tap that was still queued included: that tap is what is applied.
    pub(crate) fn answer_external(
        &mut self,
        id: u64,
        allow: bool,
        by: &'static str,
    ) -> Option<bool> {
        let waiter = {
            let external = self
                .chat
                .approval
                .gate
                .external
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            external
                .items
                .iter()
                .find(|(_, item)| item.id == id)
                .map(|(waiter, _)| waiter.clone())
        }?;
        let (mut allow, mut by) = (allow, by);
        let mut overtaken = false;
        let mut first_is_mine = by == "local";
        if let Some(first) = claim_approval(&self.host.data_dir, id, allow, by) {
            overtaken = first.allowed != allow;
            allow = first.allowed;
            by = surface(&first.by);
            first_is_mine = false;
        }
        let mut not_saved = None;
        let answered = match &waiter {
            Waiter::Bot(asked) => {
                let who = if by == "phone" { "phone" } else { "app" };
                lumen_bots::answer_open_approval(*asked, allow, who)
                    == lumen_bots::Answered::Applied
            }
            Waiter::Permission { run, request } => {
                let reason = if by == "phone" { BY_PHONE } else { "" };
                Orchestrator::open(&self.host.data_dir)
                    .decide_permission(run, request, allow, Decider::User, reason)
                    .map_err(|err| not_saved = Some(err.to_string()))
                    .is_ok()
            }
        };
        // A write that failed decided nothing: forget the claim so the next answer counts.
        if let Some(err) = not_saved
            && self.still_waits(&waiter)
        {
            release_approval(&self.host.data_dir, id);
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "surfaces.approval.not_saved",
                &[("err", Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
            return Some(false);
        }
        if !answered {
            let (allowed, by) = self.outcome(&waiter);
            settle_approval(&self.host.data_dir, id, allowed, by, true);
            self.status = StatusMessage::info(lumen_i18n::tr("chat_agents.approval.gone"));
        } else if overtaken {
            self.status =
                StatusMessage::info(lumen_i18n::tr("surfaces.approval.answered_elsewhere"));
        }
        let gate = Arc::clone(&self.chat.approval.gate);
        gate.external
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .here = (answered && first_is_mine).then_some(id);
        self.sync_attention();
        Some(answered && !overtaken)
    }

    /// Whether a worker's request is still listed as waiting for an answer.
    fn still_waits(&self, waiter: &Waiter) -> bool {
        let Waiter::Permission { run, request } = waiter else {
            return false;
        };
        Store::new(&self.host.data_dir)
            .pending_permissions()
            .iter()
            .any(|asked| asked.run_id == *run && asked.id == *request)
    }

    /// How a request from outside the chats ended, and from where.
    fn outcome(&self, waiter: &Waiter) -> (bool, &'static str) {
        match waiter {
            Waiter::Bot(asked) => lumen_bots::owner_approval::resolution(*asked)
                .map_or((false, "cancelled"), |how| (how.allowed, surface(how.by))),
            Waiter::Permission { run, request } => {
                let Ok(known) = Orchestrator::open(&self.host.data_dir).permission(run, request)
                else {
                    return (false, "cancelled");
                };
                let by = match known.decided_by {
                    Some(Decider::Timeout) => "timeout",
                    Some(Decider::Coordinator) => "coordinator",
                    Some(Decider::User) if known.decision_reason == BY_PHONE => "phone",
                    Some(Decider::User) => "local",
                    Some(Decider::Other) => "other",
                    None => "cancelled",
                };
                (known.status == PermissionStatus::Allowed, by)
            }
        }
    }

    /// Tell paired phones that a bot or a worker waits, through the same Web Push path and
    /// switches as a chat's approval. A locked screen shows no command, path or conversation.
    fn push_attention(&mut self, owner: &AttentionOwner) {
        let Some((title, body)) = push_text(owner) else {
            return;
        };
        let cwd = self.ws.cwd.clone();
        let decision = self.delivery_decision("approval", &cwd, false);
        self.push_to_phones("approval", decision, &title, &body, None);
    }

    /// Show phones this window's chat cards whichever window saved the snapshot last.
    pub(crate) fn publish_chat_cards(&mut self) {
        // The snapshot is only built while a card waits.
        let cards = (self.chat.approval.gate.pending_count() > 0)
            .then(|| self.companion_json())
            .flatten()
            .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok())
            .and_then(|mut state| {
                state
                    .get_mut("approvals")
                    .and_then(serde_json::Value::as_array_mut)
                    .map(std::mem::take)
            })
            .unwrap_or_default();
        let gate = Arc::clone(&self.chat.approval.gate);
        let mut external = gate.external.lock().unwrap_or_else(PoisonError::into_inner);
        // Tried again at the next look when the list is busy or cannot be written.
        let _ = external
            .publisher
            .get_or_insert_with(|| AttentionPublisher::new(&self.host.data_dir, gate.id_base))
            .publish_chats(&cards);
    }

    /// Look for bots and workers that wait, and show paired phones the same. True when the
    /// list changed.
    pub(crate) fn sync_attention(&mut self) -> bool {
        let mine = lumen_bots::open_approvals()
            .into_iter()
            .filter(|asked| asked.data_dir == self.host.data_dir);
        let bots = mine.map(|asked| {
            (
                Waiter::Bot(asked.id),
                AttentionItem {
                    id: 0,
                    owner: AttentionOwner::Bot {
                        conversation: asked.who,
                    },
                    tool: asked.tool,
                    detail: asked.detail,
                    expires: Some(asked.expires),
                },
            )
        });
        let workers = Store::new(&self.host.data_dir)
            .pending_permissions()
            .into_iter()
            .map(|asked| {
                (
                    Waiter::Permission {
                        run: asked.run_id.clone(),
                        request: asked.id,
                    },
                    AttentionItem {
                        id: 0,
                        owner: AttentionOwner::Worker {
                            run: asked.run_id,
                            task: asked.task_id,
                        },
                        tool: "permission".to_owned(),
                        detail: asked.action,
                        expires: None,
                    },
                )
            });
        let gate = Arc::clone(&self.chat.approval.gate);
        let mut external = gate.external.lock().unwrap_or_else(PoisonError::into_inner);
        if external.fixed {
            return false;
        }
        // A card with a limit says how long is left, to the minute.
        let minute = lumen_core::timeutil::now_secs() / 60;
        let ticked = external
            .items
            .iter()
            .any(|(_, item)| item.expires.is_some())
            && std::mem::replace(&mut external.minute, minute) != minute;
        let now = self.store.clock.now();
        let at = [self.keyboard_focused_key(), self.frame.hovered.as_deref()];
        let expired = external.expire(now, |id| {
            let row = [
                format!("attention.dismiss.{id}"),
                format!("attention.resolved.{id}"),
            ];
            at.iter()
                .flatten()
                .any(|key| row.iter().any(|known| known == key))
        });
        let here = external.here.take();
        let mut items: Vec<(Waiter, AttentionItem)> = bots
            .chain(workers)
            .map(|(waiter, mut item)| {
                // A request keeps its number for as long as it waits.
                item.id = external
                    .items
                    .iter()
                    .find(|(known, _)| *known == waiter)
                    .map_or_else(|| gate.new_id(), |(_, known)| known.id);
                (waiter, item)
            })
            .collect();
        // A request keeps its place while it waits, so the card drawn for it, and its Allow,
        // are not taken over by one that arrived later.
        items.sort_by_key(|(waiter, _)| {
            external
                .items
                .iter()
                .position(|(known, _)| known == waiter)
                .unwrap_or(usize::MAX)
        });
        let fresh: Vec<AttentionOwner> = items
            .iter()
            .filter(|(waiter, _)| !external.items.iter().any(|(known, _)| known == waiter))
            .map(|(_, item)| item.owner.clone())
            .collect();
        let gone: Vec<(Waiter, AttentionItem)> = external
            .items
            .iter()
            .filter(|(known, _)| !items.iter().any(|(waiter, _)| waiter == known))
            .cloned()
            .collect();
        let changed = items != external.items;
        // Before the cards change, so a phone never sees one vanish with no outcome.
        for (waiter, item) in gone {
            let (allowed, by) = self.outcome(&waiter);
            settle_approval(&self.host.data_dir, item.id, allowed, by, false);
            if here != Some(item.id) {
                external.resolve(now, ResolvedAttention { item, allowed, by });
            }
        }
        if changed || !external.published {
            external.items = items;
            let cards: Vec<AttentionCard> = external
                .items
                .iter()
                .filter_map(|(_, item)| card(item))
                .collect();
            // Tried again on the next change: a phone that misses a card leaves the request
            // waiting, and it is denied in time.
            external.published = external
                .publisher
                .get_or_insert_with(|| AttentionPublisher::new(&self.host.data_dir, gate.id_base))
                .publish(&cards)
                .is_ok();
        }
        drop(external);
        for owner in &fresh {
            self.push_attention(owner);
        }
        changed || expired || ticked
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;
    use std::thread::JoinHandle;
    use std::time::Instant;

    use lumen_common::testutil::TestDir;
    use lumen_core::timeutil::now_secs;
    use lumen_orchestration::model::{PermissionStatus, TaskSpec};
    use lumen_provider::{ApprovalDecision, ApprovalRequest};

    use super::*;
    use crate::approvals::MAIN_TURN_OWNER;

    fn state(name: &str) -> (TestDir, State) {
        let dir = TestDir::with_prefix("lumen-attention-list", name);
        let state = State::new_with_data_dir(dir.to_path_buf());
        (dir, state)
    }

    /// What a paired phone's tap leaves in the approvals queue.
    fn tap(data_dir: &Path, id: u64, decision: &str) {
        let line = serde_json::json!({
            "decision": decision, "id": id, "kind": "approval", "unix": now_secs(),
        });
        fs::write(data_dir.join("approvals.queue.json"), format!("{line}\n")).expect("queue");
    }

    /// A run with one worker waiting for permission: `(run, request, listed id)`.
    fn waiting_worker(state: &mut State, workspace: &Path) -> (String, String, u64) {
        let mut engine = Orchestrator::open(&state.host.data_dir);
        let spec = TaskSpec {
            id: "t1".into(),
            title: "Task".into(),
            prompt: "Do it".into(),
            deps: Vec::new(),
            agent: String::new(),
            gates: Vec::new(),
            max_retries: None,
            timeout_secs: None,
        };
        let run = engine
            .start_with_specs("goal", None, None, vec![spec], workspace.to_path_buf())
            .expect("run")
            .meta
            .id;
        let request = engine
            .request_permission(&run, "t1", "rm -rf build", "clean")
            .expect("request")
            .id;
        state.poll_companion_approvals();
        let id = state
            .attention_id_of_permission(&run, &request)
            .expect("listed");
        (run, request, id)
    }

    fn status(state: &State, run: &str, request: &str) -> (PermissionStatus, Option<Decider>) {
        let known = Orchestrator::open(&state.host.data_dir)
            .permission(run, request)
            .expect("request");
        (known.status, known.decided_by)
    }

    /// A chat card waiting on `cargo build`, with the thread that asked.
    fn waiting_card(state: &State) -> (u64, JoinHandle<ApprovalDecision>) {
        let gate = Arc::clone(&state.chat.approval.gate);
        let asking = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || {
            asking.request(
                MAIN_TURN_OWNER,
                ApprovalRequest::tool("run_command", "cargo build"),
            )
        });
        lumen_common::testutil::wait_for("the card", || gate.pending_count() == 1);
        (gate.pending()[0].id, waiter)
    }

    fn ended(state: &State, id: u64) -> Vec<(bool, &'static str)> {
        state
            .resolved_attention()
            .iter()
            .filter(|ended| ended.item.id == id)
            .map(|ended| (ended.allowed, ended.by))
            .collect()
    }

    #[test]
    fn answering_from_the_attention_list_resolves_a_request_exactly_once() {
        let (dir, mut state) = state("once");
        let (run, request, id) = waiting_worker(&mut state, &dir);
        assert!(state.answer_attention(id, true));
        assert!(!state.answer_attention(id, false), "it no longer waits");
        tap(&state.host.data_dir, id, "deny");
        state.poll_companion_approvals();
        assert_eq!(
            status(&state, &run, &request),
            (PermissionStatus::Allowed, Some(Decider::User))
        );
        assert!(state.attention().iter().all(|item| item.id != id));
        assert!(
            ended(&state, id).is_empty(),
            "answered here: nothing to tell"
        );
    }

    #[test]
    fn a_worker_answered_on_a_phone_is_listed_as_resolved_and_takes_no_answer() {
        let (dir, mut state) = state("phone-worker");
        let (run, request, id) = waiting_worker(&mut state, &dir);
        tap(&state.host.data_dir, id, "approve");
        state.poll_companion_approvals();
        assert_eq!(ended(&state, id), [(true, "phone")]);
        assert!(state.attention().iter().all(|item| item.id != id));
        assert!(!state.answer_attention(id, false));
        assert_eq!(status(&state, &run, &request).0, PermissionStatus::Allowed);
    }

    #[test]
    fn a_worker_answered_by_its_coordinator_says_so() {
        let (dir, mut state) = state("coordinator");
        state.orchestration_set_coordinator_approvals(true);
        let (run, request, id) = waiting_worker(&mut state, &dir);
        Orchestrator::open(&state.host.data_dir)
            .decide_permission(&run, &request, false, Decider::Coordinator, "not needed")
            .expect("decide");
        state.poll_companion_approvals();
        assert_eq!(ended(&state, id), [(false, "coordinator")]);
    }

    #[test]
    fn the_orchestration_page_answers_through_the_list() {
        let (dir, mut state) = state("page");
        let (run, request, id) = waiting_worker(&mut state, &dir);
        state.orchestration_refresh();
        state.orchestration_answer_permission(&request, false);
        assert_eq!(status(&state, &run, &request).0, PermissionStatus::Denied);
        assert!(ended(&state, id).is_empty());
        let answer =
            lumen_companion::pwa::approval_answer(&state.host.data_dir, id).expect("claimed");
        assert!(!answer.allowed && answer.by == "local", "{answer:?}");
    }

    #[test]
    fn a_card_answered_on_a_phone_is_resolved_and_one_answered_here_is_not() {
        let (_dir, mut state) = state("cards");
        let (id, waiter) = waiting_card(&state);
        state.decide_approval_from(id, ApprovalDecision::Approve, "phone");
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Approve));
        assert_eq!(ended(&state, id), [(true, "phone")]);
        assert!(!state.answer_attention(id, false), "no longer waits");
        state.dismiss_resolved_attention(id);
        assert!(ended(&state, id).is_empty());

        let (id, waiter) = waiting_card(&state);
        assert!(state.answer_attention(id, false));
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
        assert!(ended(&state, id).is_empty());
    }

    #[test]
    fn a_timed_out_card_is_resolved_and_leaves_the_list_after_a_while() {
        let (_dir, mut state) = state("timeout");
        state
            .chat
            .approval
            .gate
            .limit
            .set(Duration::from_millis(200))
            .expect("limit");
        let (id, waiter) = waiting_card(&state);
        assert_eq!(waiter.join().ok(), Some(ApprovalDecision::Deny));
        state.store.clock.freeze();
        state.poll_companion_approvals();
        assert_eq!(ended(&state, id), [(false, "timeout")]);
        state.store.clock.advance(RESOLVED_FOR);
        assert!(state.sync_attention(), "the row leaving repaints");
        assert!(ended(&state, id).is_empty());
    }

    #[test]
    fn only_the_newest_resolved_requests_are_kept() {
        let mut list = ExternalAttention::default();
        let now = Instant::now();
        for id in 1..=5 {
            let item = AttentionItem {
                id,
                owner: AttentionOwner::Agent(1),
                tool: "run_command".into(),
                detail: "ls".into(),
                expires: None,
            };
            let by = if id == 5 { "cancelled" } else { "phone" };
            list.resolve(
                now,
                ResolvedAttention {
                    item,
                    allowed: true,
                    by,
                },
            );
        }
        let kept: Vec<u64> = list.resolved.iter().map(|(_, e)| e.item.id).collect();
        assert_eq!(kept, [2, 3, 4], "a stopped run answers nothing");
    }

    #[test]
    fn a_new_bot_or_worker_request_never_takes_the_place_of_one_that_waits() {
        let (dir, mut state) = state("order");
        let (_, _, first) = waiting_worker(&mut state, &dir);
        let pending = Arc::new(lumen_bots::owner_approval::PendingApprovals::in_data_dir(
            &state.host.data_dir,
        ));
        let hook = pending.hook(
            "telegram:1".into(),
            "u1".into(),
            Box::new(|_| true),
            Arc::default(),
            Duration::from_secs(20),
        );
        let asking = std::thread::spawn(move || hook(ApprovalRequest::tool("run_command", "ls")));
        lumen_common::testutil::wait_for("the bot", || {
            lumen_bots::open_approvals()
                .iter()
                .any(|asked| asked.data_dir == state.host.data_dir)
        });
        state.poll_companion_approvals();
        let listed: Vec<u64> = state.attention().iter().map(|item| item.id).collect();
        assert_eq!(listed.first(), Some(&first), "{listed:?}");
        let bot = listed[1];
        state.answer_attention(bot, false);
        assert!(asking.join().is_ok());
    }

    #[test]
    fn an_unanswered_time_out_is_counted_until_somebody_takes_note() {
        let mut list = ExternalAttention::default();
        let now = Instant::now();
        let item = |id| AttentionItem {
            id,
            owner: AttentionOwner::Agent(1),
            tool: "run_command".into(),
            detail: "ls".into(),
            expires: None,
        };
        for (id, by) in [(1, "timeout"), (2, "phone")] {
            list.resolve(
                now,
                ResolvedAttention {
                    item: item(id),
                    allowed: false,
                    by,
                },
            );
        }
        assert!(list.expire(now + RESOLVED_FOR, |_| false));
        assert!(list.resolved.is_empty());
        assert_eq!(list.missed, [1], "a phone's answer was seen by its giver");
    }

    #[test]
    fn a_resolved_row_under_the_focus_or_the_pointer_stays() {
        let (_dir, mut state) = state("held");
        state.store.clock.freeze();
        let (id, waiter) = waiting_card(&state);
        state.decide_approval_from(id, ApprovalDecision::Approve, "phone");
        assert!(waiter.join().is_ok());
        state.frame.hovered = Some(format!("attention.dismiss.{id}"));
        state.store.clock.advance(RESOLVED_FOR);
        state.sync_attention();
        assert_eq!(ended(&state, id), [(true, "phone")]);
        state.frame.hovered = None;
        assert!(state.sync_attention());
        assert!(ended(&state, id).is_empty());
    }
}
