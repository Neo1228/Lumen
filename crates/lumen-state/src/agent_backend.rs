//! State side of the structured agent backends: resumable agent sessions, the question card
//! (agent asks the user, with options and free text) and the plan-review card.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_provider::{AgentQuestion, AgentSession, ApprovalDecision, ApprovalKind, QuestionAnswer};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::approvals::ApprovalExtra;
use crate::model::{Msg, RoleKind};
use crate::status::StatusMessage;

/// Providers that run the built-in agent loop, whose subagents can be stopped one at a time.
fn runs_native_loop(provider: &str) -> bool {
    lumen_provider::provider_traits(provider).native_loop
}

const STORE_FILE: &str = "agent_sessions.json";
/// Stored agent sessions kept (oldest dropped first).
const MAX_ENTRIES: usize = 512;

/// What is remembered about one chat session's external agent session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Stored {
    /// The agent's own session or thread id.
    id: String,
    /// Length of the Lumen chat history right after the turn that produced `id`. Without a
    /// `history_fp` (a session bound to an imported transcript) the rows past it must all be
    /// ones that are not replayed.
    history_len: usize,
    /// Fingerprint of the rows a later turn replays ([`replayable_fingerprint`]) right after that
    /// turn. A different one at the next turn (rewind, retry, compaction, edit) means the agent's
    /// memory no longer matches the transcript, so the next turn starts a fresh agent session.
    /// Notes Lumen adds for the user do not change it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    history_fp: Option<u64>,
    #[serde(default)]
    updated: u64,
    /// Cumulative cost (USD) the agent reported after the last turn (ACP agents count the
    /// whole session), so the next turn charges only the difference.
    #[serde(default)]
    cost: Option<f64>,
}

#[derive(Default)]
pub(crate) struct AgentSessions {
    loaded: bool,
    dir: Option<PathBuf>,
    entries: BTreeMap<String, Stored>,
    /// Slots handed to turns that have not been flushed yet: key, slot, history length after.
    live: HashMap<String, (Arc<AgentSession>, usize)>,
}

/// Whether `msg` is part of the conversation itself: a prompt, a reply or a compaction summary,
/// not a note Lumen added for the user.
fn is_replayable(msg: &Msg) -> bool {
    match msg.role {
        RoleKind::User => true,
        RoleKind::Assistant => !msg.error,
        // Not a placeholder: it comes and goes without changing the conversation.
        RoleKind::System => crate::chat_context::is_live_summary(msg),
    }
}

/// Fingerprint of the conversation rows of `messages`, by role and text.
pub(crate) fn replayable_fingerprint(messages: &[Msg]) -> u64 {
    lumen_core::session::rows_fingerprint(
        messages
            .iter()
            .filter(|msg| is_replayable(msg))
            .map(|msg| (msg.role, msg.text.as_str())),
    )
}

fn key(session_id: &str, provider: &str) -> String {
    format!("{session_id}|{provider}")
}

/// The session of a [`key`].
fn session_of(key: &str) -> &str {
    key.rsplit_once('|').map_or(key, |(session, _)| session)
}

impl AgentSessions {
    fn ensure_loaded(&mut self, dir: &Path) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.dir = Some(dir.to_path_buf());
        if let Ok(text) = std::fs::read_to_string(dir.join(STORE_FILE))
            && let Ok(entries) = serde_json::from_str::<BTreeMap<String, Stored>>(&text)
        {
            self.entries = entries;
        }
    }

    /// The slot for the next turn of `session_id` on `provider`. `history_before` is the chat
    /// history length before the new prompt, `history_after` the length once the turn is done,
    /// and `history` the rows before the prompt, when the chat is at hand.
    pub(crate) fn slot(
        &mut self,
        dir: &Path,
        session_id: &str,
        provider: &str,
        history_before: usize,
        history_after: usize,
        history: Option<&[Msg]>,
    ) -> Arc<AgentSession> {
        self.ensure_loaded(dir);
        let k = key(session_id, provider);
        let resume = self
            .entries
            .get(&k)
            .filter(|stored| match (stored.history_fp, history) {
                (Some(fingerprint), Some(rows)) => fingerprint == replayable_fingerprint(rows),
                (None, Some(rows)) => rows
                    .get(stored.history_len..)
                    .is_some_and(|added| !added.iter().any(is_replayable)),
                (_, None) => stored.history_len == history_before,
            })
            .map(|stored| (stored.id.clone(), stored.cost));
        if resume.is_none() {
            self.entries.remove(&k);
        }
        let (id, cost) = resume.unzip();
        let slot = Arc::new(AgentSession::resumed(id, cost.flatten()));
        self.live.insert(k, (Arc::clone(&slot), history_after));
        slot
    }

    /// The agent conversation remembered for `session_id` on `provider`, and when it was last
    /// written.
    pub(crate) fn remembered(
        &mut self,
        dir: &Path,
        session_id: &str,
        provider: &str,
    ) -> Option<(String, u64)> {
        self.ensure_loaded(dir);
        self.entries
            .get(&key(session_id, provider))
            .map(|stored| (stored.id.clone(), stored.updated))
    }

    /// Whether any provider remembers an agent conversation of `session_id` (of the entries
    /// already read).
    fn knows(&self, session_id: &str) -> bool {
        let prefix = key(session_id, "");
        self.entries
            .range(prefix.clone()..)
            .next()
            .is_some_and(|(k, _)| k.starts_with(&prefix))
    }

    /// Every `(provider, agent session id)` remembered for `session_id`.
    pub(crate) fn ids_of(&mut self, dir: &Path, session_id: &str) -> Vec<(String, String)> {
        self.ensure_loaded(dir);
        let prefix = key(session_id, "");
        self.entries
            .range(prefix.clone()..)
            .map_while(|(k, stored)| Some((k.strip_prefix(&prefix)?.to_owned(), stored.id.clone())))
            .collect()
    }

    /// Tie `session_id` to a conversation the agent already has, whose transcript the chat
    /// holds `history_len` messages of, so the next turn resumes it.
    pub(crate) fn bind(
        &mut self,
        dir: &Path,
        session_id: &str,
        provider: &str,
        id: &str,
        history_len: usize,
        now: u64,
    ) {
        self.ensure_loaded(dir);
        self.entries.insert(
            key(session_id, provider),
            Stored {
                id: id.to_owned(),
                history_len,
                history_fp: None,
                updated: now,
                cost: None,
            },
        );
        self.persist();
    }

    fn persist(&self) {
        if let Some(dir) = &self.dir
            && let Ok(text) = serde_json::to_string(&self.entries)
        {
            let _ = lumen_core::fsutil::write_private(&dir.join(STORE_FILE), text);
        }
    }

    /// The slot of the turn of `session_id` on `provider` that has not been flushed.
    pub(crate) fn live_slot(&self, session_id: &str, provider: &str) -> Option<Arc<AgentSession>> {
        self.live
            .get(&key(session_id, provider))
            .map(|(slot, _)| Arc::clone(slot))
    }

    /// The live turn of `session_id` on an agent that can stop one subagent.
    fn stop_slot(&self, session_id: &str) -> Option<&Arc<AgentSession>> {
        ["claude-cli", "codex-cli", "lumen-native", "openai"]
            .iter()
            .find_map(|provider| self.live.get(&key(session_id, provider)))
            .map(|(slot, _)| slot)
    }

    /// Whether a live turn of `session_id` can stop single subagents.
    pub(crate) fn stoppable(&self, session_id: &str) -> bool {
        self.stop_slot(session_id).is_some()
    }

    /// Ask the live turn of `session_id` to stop the subagent call `call`.
    pub(crate) fn request_stop(&self, session_id: &str, call: &str) -> bool {
        let Some(slot) = self.stop_slot(session_id) else {
            return false;
        };
        slot.request_stop(call);
        true
    }

    /// Persist the ids the finished turns reported. Returns true when the file changed. A turn of
    /// a session `running` names keeps its slot: its reply is not written yet.
    /// `fingerprint` reads the history of a session as it now is.
    pub(crate) fn flush(
        &mut self,
        now: u64,
        running: &dyn Fn(&str) -> bool,
        fingerprint: &dyn Fn(&str) -> Option<u64>,
    ) -> bool {
        let (waiting, live): (HashMap<_, _>, HashMap<_, _>) = std::mem::take(&mut self.live)
            .into_iter()
            .partition(|(k, _)| running(session_of(k)));
        self.live = waiting;
        let mut changed = false;
        for (k, (slot, history_len)) in live {
            match slot.id() {
                Some(id) => {
                    let stored = Stored {
                        id,
                        history_len,
                        history_fp: fingerprint(session_of(&k)),
                        updated: now,
                        cost: slot.cost(),
                    };
                    if self
                        .entries
                        .get(&k)
                        .map(|s| (&s.id, s.history_len, s.history_fp, s.cost))
                        != Some((
                            &stored.id,
                            stored.history_len,
                            stored.history_fp,
                            stored.cost,
                        ))
                    {
                        changed = true;
                    }
                    self.entries.insert(k, stored);
                }
                None => changed |= self.entries.remove(&k).is_some(),
            }
        }
        if self.entries.len() > MAX_ENTRIES {
            let mut by_age: Vec<(u64, String)> = self
                .entries
                .iter()
                .map(|(k, v)| (v.updated, k.clone()))
                .collect();
            by_age.sort();
            for (_, k) in by_age.into_iter().take(self.entries.len() - MAX_ENTRIES) {
                self.entries.remove(&k);
            }
            changed = true;
        }
        if changed {
            self.persist();
        }
        changed
    }

    #[cfg(test)]
    pub(crate) fn stored_id(&self, session_id: &str, provider: &str) -> Option<String> {
        self.entries
            .get(&key(session_id, provider))
            .map(|s| s.id.clone())
    }
}

/// Pause after a single choice, in which the reader sees the option marked.
pub(crate) const QUESTION_ADVANCE_DELAY: std::time::Duration =
    std::time::Duration::from_millis(200);

/// A single-choice question whose options carry previews: a pick only selects.
#[must_use]
pub(crate) fn question_shows_previews(question: &AgentQuestion) -> bool {
    !question.multi_select
        && question
            .options
            .iter()
            .any(|option| option.preview.is_some())
}

/// Progress of one question card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestionUi {
    /// Question being shown.
    pub current: usize,
    /// First visible option row of the current question (0 while the card is not scrolled).
    pub scroll: usize,
    /// Chosen option indices per question.
    pub picks: Vec<BTreeSet<usize>>,
    /// Free-text answer per question (empty when none).
    pub other: Vec<String>,
}

impl QuestionUi {
    fn sized(count: usize) -> Self {
        Self {
            current: 0,
            scroll: 0,
            picks: vec![BTreeSet::new(); count],
            other: vec![String::new(); count],
        }
    }

    fn answered(&self, index: usize) -> bool {
        self.picks.get(index).is_some_and(|p| !p.is_empty())
            || self.other.get(index).is_some_and(|t| !t.trim().is_empty())
    }
}

/// The answers a finished card would send.
fn answers_of(questions: &[AgentQuestion], ui: &QuestionUi) -> Vec<QuestionAnswer> {
    questions
        .iter()
        .enumerate()
        .map(|(index, question)| {
            let mut answers: Vec<String> = ui
                .picks
                .get(index)
                .map(|picks| {
                    picks
                        .iter()
                        .filter_map(|pick| question.options.get(*pick))
                        .map(|option| option.label.clone())
                        .collect()
                })
                .unwrap_or_default();
            if let Some(text) = ui
                .other
                .get(index)
                .map(|t| t.trim())
                .filter(|t| !t.is_empty())
            {
                answers.push(text.to_string());
            }
            QuestionAnswer {
                id: question.id.clone(),
                question: question.question.clone(),
                answers,
            }
        })
        .collect()
}

impl State {
    /// Show a renamed session under its new title in the agents that hold it. Starting an agent
    /// takes a while, so it happens off the UI thread; a refusal changes nothing here.
    pub(crate) fn rename_in_agents(&mut self, session_id: &str, title: &str) {
        let folder = self.turn_folder(session_id);
        let sessions = &mut self.chat.approval.agent_sessions;
        for (provider, id) in sessions.ids_of(&self.host.data_dir, session_id) {
            if !provider.starts_with(lumen_provider::ACP_PREFIX) {
                continue;
            }
            let providers = Arc::clone(&self.models.providers);
            let (title, folder) = (title.to_owned(), folder.clone());
            let calls = self.models.agent_options.calls.clone();
            std::thread::spawn(move || {
                providers.rename_agent_session(&provider, &id, &title, &folder, &calls)
            });
        }
    }

    /// Kind and remember-choice label of pending request `id`.
    #[must_use]
    pub fn approval_extra(&self, id: u64) -> ApprovalExtra {
        self.chat.approval.gate.extra(id)
    }

    /// Questions of pending request `id` (empty unless it is a question card).
    #[must_use]
    pub fn approval_questions(&self, id: u64) -> Vec<AgentQuestion> {
        match self.chat.approval.gate.extra(id).kind {
            ApprovalKind::Questions(questions) => questions,
            _ => Vec::new(),
        }
    }

    /// Progress of question card `id`.
    #[must_use]
    pub fn question_ui(&self, id: u64) -> QuestionUi {
        let count = self.approval_questions(id).len();
        let mut ui = self
            .chat
            .approval
            .ui
            .questions
            .get(&id)
            .cloned()
            .unwrap_or_default();
        if ui.picks.len() != count {
            ui = QuestionUi::sized(count);
        }
        ui
    }

    pub(crate) fn question_ui_mut(&mut self, id: u64) -> Option<&mut QuestionUi> {
        let count = self.approval_questions(id).len();
        if count == 0 {
            return None;
        }
        let ui = self.chat.approval.ui.questions.entry(id).or_default();
        if ui.picks.len() != count {
            *ui = QuestionUi::sized(count);
        }
        Some(ui)
    }

    /// Choose (or, for multi-select, toggle) option `option` of question `index`. A single-choice
    /// pick shows as chosen for `QUESTION_ADVANCE_DELAY`, then moves to the next unanswered
    /// question (or submits after the last); picking it again retracts it. A question whose
    /// options carry previews only selects: the user confirms with the footer button.
    pub fn question_pick(&mut self, id: u64, index: usize, option: usize) {
        let questions = self.approval_questions(id);
        let Some(question) = questions.get(index) else {
            return;
        };
        if option >= question.options.len() {
            return;
        }
        let multi = question.multi_select;
        let previews = question_shows_previews(question);
        self.chat.approval.ui.advance = None;
        let Some(ui) = self.question_ui_mut(id) else {
            return;
        };
        if multi {
            if !ui.picks[index].remove(&option) {
                ui.picks[index].insert(option);
            }
            return;
        }
        let was_picked = ui.picks[index].contains(&option);
        if was_picked && !previews {
            ui.picks[index].clear();
            return;
        }
        ui.picks[index].clear();
        ui.picks[index].insert(option);
        ui.other[index].clear();
        if !previews {
            let due = self.store.clock.now() + QUESTION_ADVANCE_DELAY;
            self.chat.approval.ui.advance = Some((id, due));
        }
    }

    /// Fire a due auto-advance of a single-choice pick. True when the card moved.
    pub(crate) fn question_tick(&mut self) -> bool {
        let Some((id, due)) = self.chat.approval.ui.advance else {
            return false;
        };
        if self.store.clock.now() < due {
            return false;
        }
        self.chat.approval.ui.advance = None;
        if self.approval_questions(id).is_empty() {
            return false;
        }
        self.question_advance(id);
        true
    }

    /// Scroll the current question's option list by `delta` rows (wheel or keyboard helper).
    pub fn question_scroll_by(&mut self, id: u64, delta: isize) {
        let questions = self.approval_questions(id);
        let current = self.question_ui(id).current;
        let total = questions.get(current).map_or(0, |q| q.options.len());
        let max = total.saturating_sub(6);
        if let Some(ui) = self.question_ui_mut(id) {
            let next = (ui.scroll as isize + delta).clamp(0, max as isize);
            ui.scroll = next as usize;
        }
    }

    /// Whether any question of card `id` has an answer.
    #[must_use]
    pub fn question_any_answered(&self, id: u64) -> bool {
        let ui = self.question_ui(id);
        (0..self.approval_questions(id).len()).any(|index| ui.answered(index))
    }

    /// The footer button: the next question, or on the last one the answers (every answered
    /// question goes, an empty one sends nothing); with nothing answered the last step dismisses.
    pub fn question_confirm(&mut self, id: u64) {
        self.chat.approval.ui.advance = None;
        let total = self.approval_questions(id).len();
        if total == 0 {
            return;
        }
        let current = self.question_ui(id).current;
        if current + 1 < total {
            self.question_go(id, current + 1);
        } else if self.question_any_answered(id) {
            self.question_send(id);
        } else {
            self.question_dismiss(id);
        }
    }

    /// Previous question (`Back`).
    pub fn question_back(&mut self, id: u64) {
        self.chat.approval.ui.advance = None;
        let current = self.question_ui(id).current;
        self.question_go(id, current.saturating_sub(1));
    }

    /// Show question `index`.
    pub fn question_go(&mut self, id: u64, index: usize) {
        self.chat.approval.ui.advance = None;
        let count = self.approval_questions(id).len();
        if let Some(ui) = self.question_ui_mut(id) {
            ui.current = index.min(count.saturating_sub(1));
            ui.scroll = 0;
        }
    }

    /// Next unanswered question after the current one; submits when every question is answered.
    pub fn question_advance(&mut self, id: u64) {
        let questions = self.approval_questions(id);
        let Some(ui) = self.question_ui_mut(id) else {
            return;
        };
        let next = (0..questions.len())
            .map(|step| (ui.current + 1 + step) % questions.len())
            .find(|candidate| !ui.answered(*candidate));
        match next {
            Some(next) => ui.current = next,
            None => self.question_submit(id),
        }
    }

    /// Whether every question has an answer.
    #[must_use]
    pub fn question_complete(&self, id: u64) -> bool {
        let ui = self.question_ui(id);
        let count = self.approval_questions(id).len();
        count > 0 && (0..count).all(|index| ui.answered(index))
    }

    /// Send the answers (only when every question has one).
    pub fn question_submit(&mut self, id: u64) {
        if !self.question_complete(id) {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.answer_every_question"));
            return;
        }
        self.question_send(id);
    }

    /// Send the answers given so far; a skipped question answers with nothing.
    fn question_send(&mut self, id: u64) {
        let questions = self.approval_questions(id);
        let ui = self.question_ui(id);
        let answers = answers_of(&questions, &ui);
        self.chat.approval.ui.questions.remove(&id);
        self.decide_approval(id, ApprovalDecision::Answers(answers));
    }

    /// Dismiss the card without answering.
    pub fn question_dismiss(&mut self, id: u64) {
        self.chat.approval.ui.advance = None;
        self.chat.approval.ui.questions.remove(&id);
        self.decide_approval(id, ApprovalDecision::Deny);
    }

    /// Route composer text into the pending request: the typed answer of a question card, or the
    /// feedback of a plan review ("keep planning"). True when the text was consumed.
    pub(crate) fn answer_pending_with_draft(&mut self, text: &str) -> bool {
        // Words typed in one chat are never another chat's answer: they are its next prompt.
        let Some(item) = self.visible_approvals().into_iter().next() else {
            return false;
        };
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        let consumed = match self.chat.approval.gate.extra(item.id).kind {
            ApprovalKind::Questions(questions) => {
                let current = self.question_ui(item.id).current;
                let multi = questions.get(current).is_some_and(|q| q.multi_select);
                let Some(ui) = self.question_ui_mut(item.id) else {
                    return false;
                };
                ui.other[current] = text.to_string();
                if !multi {
                    ui.picks[current].clear();
                }
                self.question_advance(item.id);
                true
            }
            ApprovalKind::PlanReview { .. } | ApprovalKind::ManualStep { .. } => {
                self.decide_approval(item.id, ApprovalDecision::DenyWith(text.to_string()));
                true
            }
            // Composer text may be the secret itself: it goes nowhere, and stays where it is.
            ApprovalKind::Secret(_) => {
                self.status =
                    StatusMessage::info(lumen_i18n::tr("chat_agents.secret.not_in_composer"));
                return true;
            }
            ApprovalKind::Tool => false,
        };
        if consumed {
            self.composer.draft.clear();
            self.composer.cursor = 0;
            self.composer.preedit.clear();
            self.clear_draft_history();
        }
        consumed
    }

    /// Deny the pending tool call and tell the agent why, with the composer text as the reason.
    pub fn deny_with_draft(&mut self, id: u64) {
        let reply = self.composer.draft.trim().to_string();
        if !reply.is_empty() {
            self.composer.draft.clear();
            self.composer.cursor = 0;
            self.composer.preedit.clear();
            self.clear_draft_history();
        }
        let decision = if reply.is_empty() {
            ApprovalDecision::Deny
        } else {
            ApprovalDecision::DenyWith(reply)
        };
        self.decide_approval(id, decision);
    }

    /// Keys for a pending question or plan card while the composer is empty: `1`-`9` choose an
    /// option of the current question, Left/Right switch questions, Enter submits a complete
    /// card or approves a plan. True when the key was used.
    pub(crate) fn agent_card_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        use lumen_input::KeyInput;
        if !self.composer.draft.is_empty() || !self.composer.preedit.is_empty() {
            return false;
        }
        let Some(item) = self.visible_approvals().into_iter().next() else {
            return false;
        };
        match self.chat.approval.gate.extra(item.id).kind {
            ApprovalKind::Questions(questions) => {
                let current = self.question_ui(item.id).current;
                match key {
                    KeyInput::Text(text) => {
                        let Some(digit) = text.chars().next().and_then(|c| c.to_digit(10)) else {
                            return false;
                        };
                        let Some(option) = (digit as usize).checked_sub(1) else {
                            return false;
                        };
                        if text.chars().count() != 1
                            || questions
                                .get(current)
                                .is_none_or(|q| option >= q.options.len())
                        {
                            return false;
                        }
                        self.question_pick(item.id, current, option);
                        true
                    }
                    KeyInput::Left => {
                        self.question_go(item.id, current.saturating_sub(1));
                        true
                    }
                    KeyInput::Right => {
                        self.question_go(item.id, current + 1);
                        true
                    }
                    KeyInput::Enter => {
                        if self.question_complete(item.id) {
                            self.question_submit(item.id);
                        } else {
                            self.question_advance(item.id);
                        }
                        true
                    }
                    _ => false,
                }
            }
            ApprovalKind::PlanReview { .. } if matches!(key, KeyInput::Enter) => {
                self.decide_approval(item.id, ApprovalDecision::Approve);
                true
            }
            _ => false,
        }
    }

    /// Read the remembered agent conversations, once, so menus can offer to continue them.
    pub(crate) fn load_agent_sessions(&mut self) {
        let dir = self.host.data_dir.clone();
        self.chat.approval.agent_sessions.ensure_loaded(&dir);
    }

    /// Whether chat `session_id` has an agent conversation a terminal could resume.
    pub(crate) fn chat_has_agent_session(&self, session_id: &str) -> bool {
        self.chat.approval.agent_sessions.knows(session_id)
    }

    /// Persist external agent sessions after a turn.
    pub(crate) fn flush_agent_sessions(&mut self) {
        let now = lumen_core::timeutil::now_secs();
        let (turn, sessions) = (&self.chat.turn, &self.chats.sessions);
        self.chat.approval.agent_sessions.flush(
            now,
            &|id| {
                turn.chat(id).is_some_and(|machine| {
                    machine.busy() && machine.kind() != crate::turn_machine::PhaseKind::Stopping
                })
            },
            &|id| {
                sessions
                    .iter()
                    .find(|session| session.id == id)
                    .map(|session| replayable_fingerprint(&session.messages))
            },
        );
    }

    /// The agent slot for a turn: an external agent's resumable session, or the built-in agent's
    /// way to be told to stop a subagent.
    pub(crate) fn agent_slot(
        &mut self,
        session_id: &str,
        provider: &str,
        history_before: usize,
        history_after: usize,
    ) -> Option<Arc<AgentSession>> {
        if !lumen_provider::provider_traits(provider).external_agent && !runs_native_loop(provider)
        {
            return None;
        }
        let dir = self.host.data_dir.clone();
        let history = self
            .chats
            .sessions
            .iter()
            .find(|session| session.id == session_id)
            .and_then(|session| session.messages.get(..history_before));
        Some(self.chat.approval.agent_sessions.slot(
            &dir,
            session_id,
            provider,
            history_before,
            history_after,
            history,
        ))
    }
}
