//! Chat turns: system prompt, history, submit, streaming start/stop and @mentions.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::Instant;

use lumen_provider::{ChatEvent, ChatMessage, ChatRequest, ProviderRegistry, Role};

use lumen_core::markdown::{Block, parse_blocks};
use lumen_core::timeutil::now_secs;

use crate::State;
use crate::approvals::MAIN_TURN_OWNER;
use crate::chat_context::{
    CONTEXT_TOKEN_BUDGET, build_context, compose_system_prompt, estimate_tokens, expand_mentions,
    is_context_marker, marker_text,
};
use crate::model::{Msg, NEW_SESSION_TITLE, RoleKind};
use crate::plugins::plugin_mcp_servers;
use crate::status::StatusMessage;
use crate::turn_machine::{Refusal, Run};
use crate::util::{clamp_boundary, shorten};
use lumen_core::text::is_slash_command;

/// Prompts held while a turn runs; the oldest is dropped past this (matches the CLI queue cap).
pub(super) const MAX_PENDING_PROMPTS: usize = 32;

pub(super) type MarkdownCache = RefCell<MarkdownEntries>;

/// Entries the markdown cache keeps; past this it is emptied.
const MARKDOWN_CACHE_ENTRIES: usize = 512;

/// Source text the markdown cache keeps (a streaming reply caches one longer text per frame, so a
/// count alone would let a long reply pin hundreds of near-identical copies).
pub(super) const MARKDOWN_CACHE_BYTES: usize = 4 * 1024 * 1024;

/// The source text and its parsed blocks.
type CachedMarkdown = (String, Arc<Vec<Block>>);

/// Parsed markdown by content hash, with the bytes of source text it holds.
#[derive(Default)]
pub(super) struct MarkdownEntries {
    map: HashMap<(u64, usize), CachedMarkdown>,
    bytes: usize,
}

impl MarkdownEntries {
    fn get(&self, key: &(u64, usize), text: &str) -> Option<Arc<Vec<Block>>> {
        self.map
            .get(key)
            .filter(|(cached, _)| cached == text)
            .map(|(_, blocks)| Arc::clone(blocks))
    }

    fn insert(&mut self, key: (u64, usize), text: &str, blocks: Arc<Vec<Block>>) {
        if self.map.len() >= MARKDOWN_CACHE_ENTRIES
            || self.bytes.saturating_add(text.len()) > MARKDOWN_CACHE_BYTES
        {
            self.map.clear();
            self.bytes = 0;
        }
        if let Some((old, _)) = self.map.insert(key, (text.to_owned(), blocks)) {
            self.bytes = self.bytes.saturating_sub(old.len());
        }
        self.bytes = self.bytes.saturating_add(text.len());
    }

    /// Bytes of source text currently cached.
    #[cfg(test)]
    pub(super) fn cached_bytes(&self) -> usize {
        self.bytes
    }
}

#[derive(Clone, Debug)]
pub(super) struct PendingPrompt {
    pub(super) text: String,
    pub(super) workspace: Option<String>,
    pub(super) session: Option<String>,
}

/// Events a provider thread may have queued for the UI before it is made to wait: a stalled UI thread
/// slows the stream down instead of letting an unbounded queue grow.
const CHAT_EVENT_QUEUE: usize = 512;

/// Run `request` on a worker thread and return the stream of its events. The stream always ends with
/// `Done` or `Error`; dropping the receiver ends the worker at its next event.
pub(super) fn spawn_provider_turn(
    providers: Arc<ProviderRegistry>,
    request: ChatRequest,
) -> mpsc::Receiver<ChatEvent> {
    stream_events(move |emit| {
        let _ = providers.send(&request, emit);
    })
}

/// What a turn prepares on its own thread: the workspace instructions and `@file` attachments are
/// read there, never on the UI thread, and bounded ([`crate::chat_context`]).
pub(super) struct TurnPrep {
    pub(super) base_system: String,
    pub(super) prompt: String,
    pub(super) cwd: PathBuf,
}

/// [`spawn_provider_turn`] for a chat prompt: `request.messages` holds the earlier conversation; the
/// worker adds the system prompt and the prompt with its attachments before sending.
pub(super) fn spawn_chat_turn(
    providers: Arc<ProviderRegistry>,
    mut request: ChatRequest,
    prep: TurnPrep,
) -> mpsc::Receiver<ChatEvent> {
    stream_events(move |emit| {
        request.system = compose_system_prompt(&prep.base_system, &prep.cwd);
        request.messages.push(ChatMessage {
            role: Role::User,
            content: expand_mentions(&prep.prompt, &prep.cwd),
        });
        let _ = providers.send(&request, emit);
    })
}

fn stream_events(
    run: impl FnOnce(&mut dyn FnMut(ChatEvent)) + Send + 'static,
) -> mpsc::Receiver<ChatEvent> {
    let (tx, rx) = mpsc::sync_channel::<ChatEvent>(CHAT_EVENT_QUEUE);
    std::thread::spawn(move || {
        let mut finished = false;
        run(&mut |event: ChatEvent| {
            if matches!(event, ChatEvent::Done { .. } | ChatEvent::Error(_)) {
                finished = true;
            }
            let _ = tx.send(event);
        });
        if !finished {
            let _ = tx.send(ChatEvent::Done {
                text: String::new(),
            });
        }
    });
    rx
}

/// Shown in place of (or after) the partial answer of a turn that never finished.
pub(super) const INTERRUPTED_NOTE: &str =
    "The app closed while this response was in progress. Use /retry to send the prompt again.";

fn mark_interrupted(msg: &mut Msg) {
    if msg.text.trim().is_empty() {
        msg.text = INTERRUPTED_NOTE.into();
    } else {
        msg.text.push_str("\n\n");
        msg.text.push_str(INTERRUPTED_NOTE);
    }
    msg.error = true;
}

fn title_from_prompt(raw: &str) -> String {
    let line = raw.lines().next().unwrap_or(NEW_SESSION_TITLE).trim();
    if line.is_empty() {
        NEW_SESSION_TITLE.into()
    } else {
        shorten(line, 52)
    }
}

impl State {
    pub fn markdown_blocks(&self, text: &str) -> Arc<Vec<Block>> {
        let mut hash: u64 = 1469598103934665603;
        for byte in text.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(1099511628211);
        }
        let key = (hash, text.len());
        if let Some(blocks) = self.markdown_cache.borrow().get(&key, text) {
            return blocks;
        }
        let blocks = Arc::new(parse_blocks(text));
        self.markdown_cache
            .borrow_mut()
            .insert(key, text, Arc::clone(&blocks));
        blocks
    }

    /// Provider name for failure sentences ("The agent" when none is known).
    pub(super) fn provider_agent_label(&self) -> String {
        self.providers
            .find(&self.provider, &self.model)
            .map(|spec| spec.provider_label.clone())
            .unwrap_or_else(|| "The agent".to_owned())
    }

    /// True when the last message of the active session is a failed assistant turn that
    /// [`State::retry_last_turn`] can resend (the view draws the retry action from this).
    pub fn can_retry_last_turn(&self) -> bool {
        !self.busy()
            && self.active_session().is_some_and(|session| {
                session.messages.last().is_some_and(|m| m.error)
                    && session.messages.iter().any(|m| m.role == RoleKind::User)
            })
    }

    /// Resend the user prompt of the failed turn: drops the failed answer, keeps the prompt.
    pub fn retry_last_turn(&mut self) -> bool {
        if !self.can_retry_last_turn() {
            self.status = StatusMessage::info("Nothing to retry");
            return false;
        }
        let index = self.active_index();
        let Some(session) = self.sessions.get_mut(index) else {
            return false;
        };
        let Some(prompt_at) = session
            .messages
            .iter()
            .rposition(|m| m.role == RoleKind::User)
        else {
            return false;
        };
        let raw = session.messages[prompt_at].text.clone();
        let removed = session.messages.split_off(prompt_at);
        if !self.start_chat(index, raw) {
            if let Some(session) = self.sessions.get_mut(index) {
                // Nothing was sent: put the turn back as it was, plus the new error row.
                let fresh = session
                    .messages
                    .split_off(prompt_at.min(session.messages.len()));
                session.messages.extend(removed);
                session.messages.extend(fresh);
            }
            return false;
        }
        true
    }

    pub(super) fn push_system(&mut self, text: impl Into<String>) {
        if let Some(session) = self.active_session_mut() {
            session.messages.push(Msg::system(text));
            session.updated = now_secs();
        }
        self.save();
    }

    fn push_assistant_error(&mut self, text: impl Into<String>) {
        if let Some(session) = self.active_session_mut() {
            let mut msg = Msg::assistant(text);
            msg.error = true;
            session.messages.push(msg);
            session.updated = now_secs();
        }
        self.save();
    }

    pub fn submit(&mut self) {
        let raw = self.draft.trim().to_owned();
        if raw.is_empty() {
            return;
        }
        if let Some(command) = raw.strip_prefix('!') {
            if self.turn.admits().is_err() {
                self.status = StatusMessage::info("Busy — stop or wait first");
                return;
            }
            self.draft.clear();
            self.cursor = 0;
            self.preedit.clear();
            self.clear_draft_history();
            let command = command.trim();
            if command.is_empty() {
                self.push_system("Usage: !<shell command>");
            } else {
                self.run_local_command(command);
            }
            return;
        }
        if is_slash_command(&raw) {
            self.draft.clear();
            self.cursor = 0;
            self.preedit.clear();
            self.clear_draft_history();
            self.handle_command(&raw);
            return;
        }
        if self.refuse_new_turn() {
            return;
        }
        let draft_before = std::mem::take(&mut self.draft);
        let cursor_before = self.cursor;
        self.cursor = 0;
        self.preedit.clear();
        self.clear_draft_history();
        if self.sessions.is_empty() {
            self.new_session();
        }
        let session_index = self.active_index();
        if !self.start_chat(session_index, raw) {
            // Nothing was sent: keep the text so the user can retry after fixing the model.
            self.draft = draft_before;
            self.cursor = clamp_boundary(&self.draft, cursor_before);
            self.draft_dirty = true;
        }
    }

    /// Submit `text` as if typed, for headless callers (CLI `ask`, SSH remote). The
    /// desktop composer draft is left exactly as it was, even when the send fails.
    pub fn submit_text(&mut self, text: &str) {
        let saved_draft = std::mem::replace(&mut self.draft, text.to_owned());
        let saved_cursor = std::mem::replace(&mut self.cursor, text.len());
        self.submit();
        self.draft = saved_draft;
        self.cursor = clamp_boundary(&self.draft, saved_cursor);
        self.draft_dirty = false;
    }

    /// Send `text` as a chat prompt and nothing else: no `!command` or `/command` routing, and the
    /// composer draft is untouched. For callers that already decided it is a prompt (CLI `ask`,
    /// SSH remote). False when nothing was sent (the reason is shown).
    pub fn send_prompt_text(&mut self, text: &str) -> bool {
        let raw = text.trim();
        if raw.is_empty() {
            return false;
        }
        if self.refuse_new_turn() {
            return false;
        }
        if self.sessions.is_empty() {
            self.new_session();
        }
        let session_index = self.active_index();
        self.start_chat(session_index, raw.to_owned())
    }

    /// Show why a new turn cannot start now; true when it cannot.
    pub(super) fn refuse_new_turn(&mut self) -> bool {
        match self.turn.admits() {
            Ok(()) => false,
            Err(Refusal::Busy) => {
                self.status = StatusMessage::info("Busy — press Esc or /stop first");
                true
            }
            Err(Refusal::Stopping) => {
                self.status = StatusMessage::info("Stopping the previous turn…");
                true
            }
        }
    }

    /// Start a turn; returns false when nothing was sent (error already shown).
    pub(super) fn start_chat(&mut self, session_index: usize, raw: String) -> bool {
        if self.refuse_new_turn() {
            return false;
        }
        let Some(spec) = self.providers.find(&self.provider, &self.model) else {
            self.push_assistant_error("No model selected. Pick a model from the composer.");
            return false;
        };
        if !spec.available {
            self.push_assistant_error(format!(
                "Provider unavailable: {} ({}).",
                spec.provider_label, spec.note
            ));
            return false;
        }
        let provider = spec.provider.clone();
        let model = spec.id.clone();
        let effort = self.effort;
        let mode = self.mode;
        let cwd = self.cwd.clone();
        let base_system = format!(
            "You are Lumen, a concise coding agent inside the Lumen native desktop app. Working directory: {}. Harness mode: {}. Inspect files before editing, keep changes minimal, and never reveal or request secrets.",
            cwd.display(),
            mode.label()
        );

        let budget = CONTEXT_TOKEN_BUDGET.saturating_sub(estimate_tokens(&raw));
        let Some((history, placeholder_index)) =
            self.sessions.get_mut(session_index).map(|session| {
                if session.title == NEW_SESSION_TITLE {
                    session.title = title_from_prompt(&raw);
                }
                // The note about what the window leaves out is redrawn every turn.
                session.messages.retain(|msg| !is_context_marker(msg));
                let context = build_context(&session.messages, budget);
                if context.omitted > 0 {
                    session.messages.insert(
                        context.first_kept,
                        Msg::system(marker_text(context.omitted)),
                    );
                }
                let placeholder_index = session.messages.len() + 1;
                session.messages.push(Msg::user(raw.clone()));
                session.messages.push(Msg::assistant(""));
                session.updated = now_secs();
                (context.history, placeholder_index)
            })
        else {
            self.push_assistant_error("Session no longer exists.");
            return false;
        };
        self.selection.current = None;

        let cancel = Arc::new(AtomicBool::new(false));
        let providers = Arc::clone(&self.providers);
        let approval = self.approval_hook(MAIN_TURN_OWNER);
        let request = ChatRequest {
            provider,
            model,
            effort,
            mode,
            cwd: cwd.clone(),
            system: String::new(),
            messages: history,
            cancel: Arc::clone(&cancel),
            approval,
            mcp_servers: plugin_mcp_servers(&self.plugins),
        };
        let prep = TurnPrep {
            base_system,
            prompt: raw,
            cwd: cwd.clone(),
        };
        let rx = spawn_chat_turn(providers, request, prep);
        // `admits` held a moment ago and nothing ran in between.
        let _ = self.turn.begin(Run::new(
            Some(rx),
            cancel,
            cwd,
            (session_index, placeholder_index),
        ));
        self.status = StatusMessage::info("Thinking…");
        self.scroll_up = 0.0;
        self.chat_scroll_extra.set(0.0);
        self.save();
        true
    }

    /// The provider error that ended the last turn, until the next turn starts or [`State::stop`]
    /// dismisses it (for callers that report a failure, such as `lumen ask`).
    pub fn turn_failure(&self) -> Option<&str> {
        self.turn.failure()
    }

    pub fn stop(&mut self) {
        self.turn.acknowledge();
        self.approval.gate.deny_all();
        self.approval.last_pending = 0;
        if let Some(stopped) = self.turn.request_stop(Instant::now()) {
            if let Some((session_index, msg_index)) = stopped.slot
                && let Some(msg) = self
                    .sessions
                    .get_mut(session_index)
                    .and_then(|s| s.messages.get_mut(msg_index))
            {
                if msg.text.trim().is_empty() {
                    msg.text = "_Stopped_".into();
                } else {
                    msg.text.push_str("\n\n_Stopped_");
                }
            }
            // A provider that already ended settles at once; a slow one is waited for in `tick`.
            self.turn.poll_stopping(Instant::now());
        }
        self.cancel_all_agents();
        self.status = StatusMessage::success("Stopped");
        self.save();
    }

    /// App exit with a turn in flight: keep what already streamed, mark the answer interrupted
    /// (an error row, so the retry action shows) and cancel the provider thread.
    pub(super) fn interrupt_turn_for_exit(&mut self) {
        let Some(run) = self.turn.abort() else {
            return;
        };
        let mut partial = String::new();
        if let Some(rx) = &run.rx {
            while let Ok(event) = rx.try_recv() {
                if let ChatEvent::Delta(delta) = event {
                    partial.push_str(&delta);
                }
            }
        }
        if let Some((session_index, msg_index)) = run.slot
            && let Some(msg) = self
                .sessions
                .get_mut(session_index)
                .and_then(|s| s.messages.get_mut(msg_index))
        {
            msg.text.push_str(&partial);
            mark_interrupted(msg);
        }
        self.save();
    }

    /// After a load: an assistant answer that is still empty belongs to a turn that was cut off
    /// (crash, kill). Mark it so the transcript does not show a prompt with no reply.
    pub(super) fn repair_interrupted_turns(&mut self) -> bool {
        let mut changed = false;
        for session in &mut self.sessions {
            if let [.., user, assistant] = session.messages.as_mut_slice()
                && user.role == RoleKind::User
                && assistant.role == RoleKind::Assistant
                && assistant.text.trim().is_empty()
                && !assistant.error
            {
                mark_interrupted(assistant);
                changed = true;
            }
        }
        changed
    }

    pub(super) fn drain_pending_prompt(&mut self) -> bool {
        if self.turn.admits().is_err() {
            return false;
        }
        let Some(pending) = self.turn.queue.pop_front() else {
            return false;
        };
        if let Some(workspace) = &pending.workspace {
            let path = PathBuf::from(workspace);
            if !path.is_dir() {
                let notice = format!("Queued prompt not sent: workspace not found: {workspace}");
                self.status = StatusMessage::from(notice.clone());
                self.push_system(notice);
                return true;
            }
            if self.editor.as_ref().is_some_and(|editor| editor.dirty)
                && fs::canonicalize(&path).ok() != fs::canonicalize(&self.cwd).ok()
            {
                let notice =
                    "Queued prompt not sent: save or discard the editor buffer first".to_owned();
                self.status = StatusMessage::from(notice.clone());
                self.push_system(notice);
                return true;
            }
            self.set_workspace(&path);
        }
        if let Some(session_id) = &pending.session {
            if let Some(index) = self
                .sessions
                .iter()
                .position(|session| &session.id == session_id)
            {
                self.select_session(index);
            } else {
                let notice =
                    format!("Queued session not found: {session_id} · routed to active session");
                self.status = StatusMessage::from(notice.clone());
                self.push_system(notice);
            }
        }
        let text = pending.text.trim().to_owned();
        if text.is_empty() {
            return true;
        }
        // Queued text came from another process (the CLI, a phone): it is a prompt for the model,
        // never a command for this app, whatever it starts with.
        if self.sessions.is_empty() {
            self.new_session();
        }
        let session_index = self.active_index();
        self.start_chat(session_index, text);
        true
    }

    pub(super) fn with_stream_msg(&mut self, update: impl FnOnce(&mut Msg)) {
        if let Some((session_index, msg_index)) = self.turn.slot()
            && let Some(msg) = self
                .sessions
                .get_mut(session_index)
                .and_then(|session| session.messages.get_mut(msg_index))
        {
            update(msg);
        }
    }

    pub(super) fn elapsed_secs(&self) -> u32 {
        self.turn
            .started()
            .map(|started| Instant::now().duration_since(started).as_secs() as u32)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn a_stalled_consumer_slows_the_provider_instead_of_growing_the_queue() {
        let total = CHAT_EVENT_QUEUE * 4;
        let finished = Arc::new(AtomicBool::new(false));
        let worker_done = Arc::clone(&finished);
        let rx = stream_events(move |emit| {
            for n in 0..total {
                emit(ChatEvent::Delta(n.to_string()));
            }
            worker_done.store(true, Ordering::SeqCst);
        });
        // Nobody reads: an unbounded queue lets the worker finish at once, a bounded one parks it.
        let start = Instant::now();
        while !finished.load(Ordering::SeqCst) && start.elapsed() < Duration::from_millis(200) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !finished.load(Ordering::SeqCst),
            "the worker queued {total} events without a reader"
        );
        // Reading releases it, in order, and the stream ends with the synthetic `Done`.
        let events: Vec<ChatEvent> = rx.iter().collect();
        assert_eq!(events.len(), total + 1);
        assert_eq!(events.first(), Some(&ChatEvent::Delta("0".into())));
        assert!(matches!(events.last(), Some(ChatEvent::Done { text }) if text.is_empty()));
    }

    #[test]
    fn dropping_the_receiver_ends_a_blocked_worker() {
        let ended = Arc::new(AtomicBool::new(false));
        let worker_ended = Arc::clone(&ended);
        let rx = stream_events(move |emit| {
            for _ in 0..CHAT_EVENT_QUEUE * 2 {
                emit(ChatEvent::Delta("x".into()));
            }
            worker_ended.store(true, Ordering::SeqCst);
        });
        drop(rx);
        let start = Instant::now();
        while !ended.load(Ordering::SeqCst) {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "worker still blocked after the receiver was dropped"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_provider_that_ends_silently_still_gets_a_terminal_event() {
        let rx = stream_events(|emit| emit(ChatEvent::Status("hi".into())));
        let events: Vec<ChatEvent> = rx.iter().collect();
        assert_eq!(events.len(), 2);
        assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
    }
}
