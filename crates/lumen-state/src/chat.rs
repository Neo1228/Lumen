//! Chat turns: system prompt, history, submit, streaming start/stop and @mentions.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::Instant;

use lumen_provider::HarnessMode;
use lumen_provider::{ChatEvent, ChatMessage, ChatRequest, ProviderRegistry, Role};

use lumen_core::markdown::{Block, parse_blocks};
use lumen_core::timeutil::now_secs;

use crate::State;
use crate::approvals::Owner;
use crate::chat_compact::{
    CompactionPlan, SummaryOutcome, local_summary, pinned_summary, summarize_routed,
    summary_request,
};
use crate::chat_context::{
    ShakenRow, applies_shake, base_system_prompt, build_context_for_model_with_images,
    compose_system_prompt, estimate_messages_for_model, estimate_tokens_for_model, expand_mentions,
    is_context_marker, marker_message, shaken_rows,
};
use crate::chat_shake::ShakeMode;
use crate::model::{Msg, NEW_SESSION_TITLE, RoleKind};
use crate::plugins::plugin_mcp_servers;
use crate::status::StatusMessage;
use crate::turn_machine::{Blocked, PhaseKind, Run};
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

/// A text at least this long is parsed from its last settled block on when it grows.
const MARKDOWN_STREAM_BYTES: usize = 4 * 1024;
/// Growing texts followed at once.
const MARKDOWN_STREAMS: usize = 4;

/// The settled head of a long text and its blocks: whatever is appended cannot change them.
#[derive(Default)]
struct MarkdownStream {
    head: String,
    blocks: Vec<Block>,
}

/// Parsed markdown by content hash, with the bytes of source text it holds.
#[derive(Default)]
pub(super) struct MarkdownEntries {
    map: HashMap<(u64, usize), CachedMarkdown>,
    bytes: usize,
    streams: Vec<MarkdownStream>,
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

    /// [`parse_blocks`] that reads a grown text only from the last settled block of the one it
    /// grew from, so a streamed reply costs what it gained.
    fn parse(&mut self, text: &str) -> Vec<Block> {
        if text.len() < MARKDOWN_STREAM_BYTES {
            return parse_blocks(text);
        }
        let known = self
            .streams
            .iter()
            .enumerate()
            .filter(|(_, stream)| text.starts_with(&stream.head))
            .max_by_key(|(_, stream)| stream.head.len())
            .map(|(at, _)| at);
        let mut stream = known.map_or_else(MarkdownStream::default, |at| self.streams.remove(at));
        let settled = stream.head.len();
        let more = settled_bytes(&text[settled..]);
        if more > 0 {
            let piece = &text[settled..settled + more];
            stream.blocks.extend(parse_blocks(piece));
            stream.head.push_str(piece);
        }
        let mut blocks = stream.blocks.clone();
        blocks.extend(parse_blocks(&text[stream.head.len()..]));
        if !stream.head.is_empty() {
            if self.streams.len() >= MARKDOWN_STREAMS {
                self.streams.remove(0);
            }
            self.streams.push(stream);
        }
        blocks
    }

    /// Bytes of source text currently cached.
    #[cfg(test)]
    pub(super) fn cached_bytes(&self) -> usize {
        self.bytes
    }
}

/// How much of `text` (which starts outside any fence) holds only finished blocks: up to the
/// last complete blank line outside a fence. Every construct of [`parse_blocks`] ends there.
fn settled_bytes(text: &str) -> usize {
    let (mut fenced, mut at, mut settled) = (false, 0, 0);
    for line in text.split_inclusive('\n') {
        if !line.ends_with('\n') {
            break;
        }
        at += line.len();
        if fenced {
            fenced = !line.trim_start().starts_with("```");
        } else if line.starts_with("```") {
            // A table would take such a line as a row instead: stop before guessing.
            if line.contains('|') {
                break;
            }
            fenced = true;
        } else if line.trim().is_empty() {
            settled = at;
        }
    }
    settled
}

/// The cache's hash of a text, a word at a time (entries compare the text itself).
fn text_key(text: &str) -> (u64, usize) {
    let (words, rest) = text.as_bytes().as_chunks::<8>();
    let step =
        |hash: u64, word: u64| (hash.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    let hash = words.iter().fold(1469598103934665603, |hash, word| {
        step(hash, u64::from_le_bytes(*word))
    });
    let mut tail = [0u8; 8];
    for (to, from) in tail.iter_mut().zip(rest) {
        *to = *from;
    }
    (step(hash, u64::from_le_bytes(tail)), text.len())
}

#[derive(Clone, Debug)]
pub(super) struct PendingPrompt {
    pub(super) text: String,
    pub(super) workspace: Option<String>,
    pub(super) session: Option<String>,
    /// A paired phone's request id: the turn must not move the desktop (`remote_prompt.rs`).
    pub(super) remote: Option<String>,
    /// Review notes this prompt carries: they count as sent once its turn starts.
    pub(super) notes: Vec<u64>,
    /// Stop holds what was queued; only "Send now" releases it.
    pub(super) held: bool,
    /// The pane key of the terminal agent this is for, instead of a chat.
    pub(super) terminal: Option<String>,
    /// Provider and model picked when it was queued, so a later switch does not send this chat
    /// elsewhere.
    pub(super) model: Option<(String, String)>,
}

/// A reply the user cut off: it offers Retry like a failed one.
fn is_stopped_reply(msg: &Msg) -> bool {
    msg.role == RoleKind::Assistant && msg.text.ends_with("_Stopped_")
}

/// Events a provider thread may have queued for the UI before it is made to wait: a stalled UI thread
/// slows the stream down instead of letting an unbounded queue grow.
const CHAT_EVENT_QUEUE: usize = 512;

/// What a turn prepares on its own thread: the workspace instructions and `@file` attachments are
/// read there, never on the UI thread, and bounded ([`crate::chat_context`]).
pub(super) struct TurnPrep {
    pub(super) base_system: String,
    pub(super) prompt: String,
    pub(super) cwd: PathBuf,
    pub(super) images: Vec<lumen_provider::ImageAttachment>,
    /// Skills and commands the user disabled on the Skills page.
    pub(super) disabled_skills: Vec<String>,
    /// Approvals that instruction files and skills are checked against.
    pub(super) pins: crate::content_pins::ContentPins,
    /// Automatic compaction to summarize with the active model before this turn is sent.
    pub(super) compaction: Option<CompactionPlan>,
    /// Which parts of the turn go to a cheaper model.
    pub(super) models: crate::model_routing::TurnModels,
}

/// Summarize the old turns, announce the pinned summary, then send the real turn.
fn compact_before_turn(
    providers: &ProviderRegistry,
    request: &mut ChatRequest,
    plan: &CompactionPlan,
    side_model: Option<&str>,
    emit: &mut dyn FnMut(ChatEvent),
) -> bool {
    emit(ChatEvent::Status(crate::i18n::tr(
        "state.msg.compacting_context",
    )));
    let summary_request = summary_request(
        &request.provider,
        &request.model,
        request.effort,
        &request.cwd,
        &plan.old,
        "",
        Arc::clone(&request.cancel),
    );
    // A summary's input is not the chat's prompt: it is reported as a side request, which also
    // keeps it from calibrating the context meter.
    let model = summary_request.model.clone();
    let mut side = |event: ChatEvent| {
        emit(match event {
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => ChatEvent::RoutedUsage {
                model: model.clone(),
                purpose: lumen_provider::Purpose::Compaction,
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            },
            other => other,
        });
    };
    let summary = summarize_routed(providers, &summary_request, side_model, Some(&mut side));
    let outcome = match summary {
        Ok(outcome) => outcome,
        Err(_) if request.cancel.load(std::sync::atomic::Ordering::SeqCst) => {
            emit(ChatEvent::Error("cancelled".into()));
            return false;
        }
        Err(error) => {
            emit(ChatEvent::Status(crate::i18n::tr_args(
                "state.msg.compaction_model_failed_error_using_a_local_summary",
                &[(
                    "error",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&error)),
                )],
            )));
            SummaryOutcome {
                text: local_summary(&plan.old, ""),
                ..SummaryOutcome::default()
            }
        }
    };
    let pinned = pinned_summary(&outcome.text);
    emit(ChatEvent::Compacted {
        summary: pinned.clone(),
    });
    request.messages.insert(
        0,
        ChatMessage {
            role: Role::System,
            content: pinned,
            images: Vec::new(),
        },
    );
    true
}

/// What a chat turn prepared on the UI thread for its worker.
#[derive(Default)]
struct TurnExtras {
    /// The chat's id, so a turn after compaction is still recognised as the same conversation.
    conversation: String,
    /// The prompt with its attachments already read, as the transcript remembers it.
    content: Option<String>,
    /// Messages sent shaken: what they name by `shake:` id is stored before the request goes.
    spills: Vec<ShakenRow>,
}

/// Run a prompt on a worker thread and return the stream of its events, which always ends with
/// `Done` or `Error`; dropping the receiver ends the worker at its next event.
/// `request.messages` holds the earlier conversation; the worker adds the system prompt and the
/// prompt with its attachments before sending.
pub(super) fn spawn_chat_turn(
    providers: Arc<ProviderRegistry>,
    request: ChatRequest,
    prep: TurnPrep,
) -> mpsc::Receiver<ChatEvent> {
    spawn_chat_turn_with(providers, request, prep, TurnExtras::default())
}

fn spawn_chat_turn_with(
    providers: Arc<ProviderRegistry>,
    mut request: ChatRequest,
    prep: TurnPrep,
    extras: TurnExtras,
) -> mpsc::Receiver<ChatEvent> {
    let language = crate::i18n::current();
    stream_events(move |emit| {
        crate::i18n::set_current(language);
        store_shaken(&extras.spills, &mut request.messages);
        request.system = crate::skills::filter_disabled_skills(
            compose_system_prompt(&prep.base_system, &prep.cwd, &prep.pins),
            &prep.cwd,
            &prep.disabled_skills,
        );
        if let Some(plan) = &prep.compaction
            && !compact_before_turn(
                &providers,
                &mut request,
                plan,
                prep.models.side.as_deref(),
                emit,
            )
        {
            return;
        }
        request.messages.push(ChatMessage {
            role: Role::User,
            content: extras
                .content
                .unwrap_or_else(|| expand_mentions(&prep.prompt, &prep.cwd)),
            images: prep.images,
        });
        let _ = lumen_provider::in_conversation(&extras.conversation, || {
            lumen_provider::routing::scope(prep.models.routing, || providers.send(&request, emit))
        });
    })
}

/// The events of a turn joined again after a restart: nothing is prepared or sent, the
/// provider rejoins the agent `request` names.
pub(crate) fn spawn_joined_turn(
    providers: Arc<ProviderRegistry>,
    request: ChatRequest,
) -> mpsc::Receiver<ChatEvent> {
    let language = crate::i18n::current();
    stream_events(move |emit| {
        crate::i18n::set_current(language);
        let _ = providers.send(&request, emit);
    })
}

/// The prompt as sent: `@file` content is read once here and replayed on later turns.
fn sent_prompt(raw: &str, cwd: &Path) -> String {
    if raw.contains('@') {
        expand_mentions(raw, cwd)
    } else {
        raw.to_owned()
    }
}

/// Where cut text is kept, inside the data folder.
pub(crate) const SPILL_DIR: &str = "shake";

/// Store what the request names, and once per run drop what nothing has used for a while. A
/// message one of whose texts cannot be stored (disk full, read-only folder) goes whole: its
/// stand-in would name text that is not there. Runs on a turn's worker thread.
fn store_shaken(rows: &[ShakenRow], messages: &mut [ChatMessage]) {
    crate::chat_purge::collect_old_spills();
    for row in rows {
        // Every text is tried, so the ones that can be written are.
        let stored = row
            .texts
            .iter()
            .filter(|text| lumen_provider::spill::put(text).is_some())
            .count();
        // Writing a stored attachment again keeps it from being collected while the chat runs.
        for id in &row.refs {
            if let Some(text) = crate::chat_shake::stored_text(id) {
                let _ = lumen_provider::spill::put(&text);
            }
        }
        if stored < row.texts.len() {
            for message in messages.iter_mut().filter(|m| m.content == row.sent) {
                message.content.clone_from(&row.whole);
            }
        }
    }
}

fn stream_events(
    run: impl FnOnce(&mut dyn FnMut(ChatEvent)) + Send + 'static,
) -> mpsc::Receiver<ChatEvent> {
    let (tx, rx) = mpsc::sync_channel::<ChatEvent>(CHAT_EVENT_QUEUE);
    std::thread::spawn(crate::i18n::inherit(move || {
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
    }));
    rx
}

/// Shown in place of (or after) the partial answer of a turn that never finished.
pub(super) const INTERRUPTED_NOTE: &str =
    "The app closed while this response was in progress. Use /retry to send the prompt again.";

pub(crate) fn mark_interrupted(msg: &mut Msg) {
    if msg.text.trim().is_empty() {
        msg.text = crate::i18n::tr_source(INTERRUPTED_NOTE);
    } else {
        msg.text.push_str("\n\n");
        msg.text.push_str(&crate::i18n::tr_source(INTERRUPTED_NOTE));
    }
    msg.error = true;
}

fn title_from_prompt(raw: &str) -> String {
    let line = raw.lines().next().unwrap_or(NEW_SESSION_TITLE).trim();
    if line.is_empty() {
        "Image".into()
    } else {
        shorten(line, 52)
    }
}

impl State {
    pub fn markdown_blocks(&self, text: &str) -> Arc<Vec<Block>> {
        let key = text_key(text);
        if let Some(blocks) = self.transcript.markdown_cache.borrow().get(&key, text) {
            return blocks;
        }
        let mut cache = self.transcript.markdown_cache.borrow_mut();
        let blocks = Arc::new(cache.parse(text));
        cache.insert(key, text, Arc::clone(&blocks));
        blocks
    }

    /// Provider name for failure sentences (crate::i18n::tr("korean.msg.the_agent") when none is known).
    pub(super) fn provider_agent_label(&self) -> String {
        self.models
            .providers
            .find(&self.models.provider, &self.models.model)
            .map(|spec| spec.provider_label.clone())
            .unwrap_or_else(|| "The agent".to_owned())
    }

    /// True when the last message of the active session is a failed assistant turn that
    /// [`State::retry_last_turn`] can resend (the view draws the retry action from this).
    pub fn can_retry_last_turn(&self) -> bool {
        !self.turn_is_here()
            && self.active_session().is_some_and(|session| {
                session
                    .messages
                    .last()
                    .is_some_and(|m| m.error || is_stopped_reply(m))
                    && session.messages.iter().any(|m| m.role == RoleKind::User)
            })
    }

    /// `(message index, signature)` of what is opened under the messages of chat `session_id`
    /// (tool rows, full outputs, reasoning): their heights change with it.
    #[must_use]
    pub fn open_details_of(&self, session_id: &str) -> HashMap<usize, u64> {
        let prefix = format!("{session_id}:");
        let mut open: HashMap<usize, u64> = HashMap::new();
        for key in &self.transcript.expanded_details {
            let Some((_, rest)) = key.split_once(prefix.as_str()) else {
                continue;
            };
            let digits = rest.len()
                - rest
                    .trim_start_matches(|ch: char| ch.is_ascii_digit())
                    .len();
            let Ok(index) = rest[..digits].parse::<usize>() else {
                continue;
            };
            // Summed, so the order of a hash set does not show.
            let signature = open.entry(index).or_default();
            *signature = signature.wrapping_add(lumen_core::textutil::fnv1a64(key.as_bytes()));
        }
        open
    }

    /// Resend the user prompt of the failed turn: drops the failed answer, keeps the prompt.
    pub fn retry_last_turn(&mut self) -> bool {
        if !self.can_retry_last_turn() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.nothing_to_retry"));
            return false;
        }
        let index = self.active_index();
        let Some(session) = self.chats.sessions.get_mut(index) else {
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
        self.transcript_cut(prompt_at);
        if !self.start_chat(index, raw) {
            if let Some(session) = self.chats.sessions.get_mut(index) {
                // Nothing was sent: put the turn back as it was, plus the new error row.
                let fresh = session
                    .messages
                    .split_off(prompt_at.min(session.messages.len()));
                session.messages.extend(removed);
                session.messages.extend(fresh);
            }
            self.refresh_chat_find(false);
            return false;
        }
        true
    }

    pub(super) fn push_system(&mut self, text: impl Into<String>) {
        if let Some(session) = self.active_session_mut() {
            session.messages.push(Msg::system(text).at(now_secs()));
            session.updated = now_secs();
        }
        self.save();
    }

    pub(crate) fn push_assistant_error(&mut self, text: impl Into<String>) {
        let failed_on = Box::new(self.picked_provider());
        if let Some(session) = self.active_session_mut() {
            let mut msg = Msg::assistant(text).at(now_secs());
            msg.error = true;
            msg.failed_on = Some(failed_on);
            session.messages.push(msg);
            session.updated = now_secs();
        }
        self.save();
    }

    pub fn submit(&mut self) {
        let raw = self.composer.draft.trim().to_owned();
        let has_images = !self.composer.pending_images.is_empty();
        if raw.is_empty() && !has_images {
            return;
        }
        if !raw.starts_with('!') && !is_slash_command(&raw) && self.answer_pending_with_draft(&raw)
        {
            return;
        }
        // In a remote chat these act on the host, not on this computer.
        if self.remote_intercept_line(&raw) {
            self.composer.draft.clear();
            self.composer.cursor = 0;
            self.composer.preedit.clear();
            self.clear_draft_history();
            return;
        }
        if let Some(command) = raw.strip_prefix('!') {
            if self.turn_is_here() {
                self.status =
                    StatusMessage::info(crate::i18n::tr("state.msg.busy_stop_or_wait_first"));
                return;
            }
            self.composer.draft.clear();
            self.composer.cursor = 0;
            self.composer.preedit.clear();
            self.clear_draft_history();
            let command = command.trim();
            if command.is_empty() {
                self.push_system(crate::i18n::tr("korean.msg.usage_shell_command"));
            } else {
                self.run_local_command(command);
            }
            return;
        }
        if is_slash_command(&raw) {
            let draft_before = std::mem::take(&mut self.composer.draft);
            let cursor_before = self.composer.cursor;
            self.composer.cursor = 0;
            self.composer.preedit.clear();
            self.clear_draft_history();
            if !self.handle_command_depth(&raw, 0) && self.composer.draft.is_empty() {
                // A mistyped command must not cost the user the message.
                self.composer.draft = draft_before;
                self.composer.cursor = clamp_boundary(&self.composer.draft, cursor_before);
                self.composer.draft_dirty = true;
                self.status = StatusMessage::info(crate::i18n::tr("fixup.depth.slash.kept_draft"));
            }
            return;
        }
        let id = self.active_session_id();
        if self.queue_behind_others(&id) {
            return;
        }
        if self.refuse_new_turn(&id, None) {
            return;
        }
        let draft_before = std::mem::take(&mut self.composer.draft);
        let cursor_before = self.composer.cursor;
        let images_before = std::mem::take(&mut self.composer.pending_images);
        self.composer.cursor = 0;
        self.composer.preedit.clear();
        self.clear_draft_history();
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let session_index = self.active_index();
        self.spend_confirm(session_index);
        if !self.start_chat_with_images(session_index, raw, images_before.clone()) {
            // Nothing was sent: keep the text and images so the user can retry.
            self.composer.draft = draft_before;
            self.composer.cursor = clamp_boundary(&self.composer.draft, cursor_before);
            self.composer.pending_images = images_before;
            self.composer.draft_dirty = true;
        }
    }

    /// Another chat is in the way: the composer's prompt waits its turn and says for what.
    fn queue_behind_others(&mut self, id: &str) -> bool {
        let Err(blocked @ (Blocked::Folder(_) | Blocked::Full)) = self.turn_admission(id, None)
        else {
            return false;
        };
        // A queued prompt carries no images and compaction refuses for itself.
        if !self.composer.pending_images.is_empty() || self.chat.context.compacting {
            return false;
        }
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        if self.queue_composer_draft()
            && let Some(reason) = self.blocked_reason(&blocked)
        {
            self.status = StatusMessage::info(reason);
        }
        true
    }

    /// Send `text` as a chat prompt and nothing else: no `!command` or `/command` routing, and the
    /// composer draft is untouched. For callers that already decided it is a prompt (CLI `ask`,
    /// SSH remote). False when nothing was sent (the reason is shown).
    pub fn send_prompt_text(&mut self, text: &str) -> bool {
        let raw = text.trim();
        if raw.is_empty() {
            return false;
        }
        let id = self.active_session_id();
        if self.refuse_new_turn(&id, None) {
            return false;
        }
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let session_index = self.active_index();
        self.start_chat(session_index, raw.to_owned())
    }

    /// Put `text` in line for `session`, to run in that chat's own folder. False (with the
    /// reason in the status line) when the queue is full; nothing is dropped.
    pub(crate) fn queue_prompt(
        &mut self,
        text: String,
        session: Option<String>,
        notes: Vec<u64>,
    ) -> bool {
        if self.chat.turn.queue.len() >= MAX_PENDING_PROMPTS {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.queue_full"));
            return false;
        }
        let folder = session
            .as_deref()
            .and_then(|id| self.session_home(id).map(str::to_owned))
            .unwrap_or_else(|| self.ws.cwd.to_string_lossy().into_owned());
        self.chat.turn.queue.push_back(PendingPrompt {
            text,
            workspace: Some(folder),
            session,
            remote: None,
            notes,
            held: false,
            terminal: None,
            model: Some((self.models.provider.clone(), self.models.model.clone())),
        });
        true
    }

    /// Start a turn; returns false when nothing was sent (error already shown).
    pub(super) fn start_chat(&mut self, session_index: usize, raw: String) -> bool {
        let images = std::mem::take(&mut self.composer.pending_images);
        let sent = self.start_chat_with_images(session_index, raw, images.clone());
        if !sent {
            self.composer.pending_images = images;
        }
        sent
    }

    pub(super) fn start_chat_with_images(
        &mut self,
        session_index: usize,
        raw: String,
        images: Vec<lumen_provider::ImageAttachment>,
    ) -> bool {
        // A remote chat's turns run on its host, with that machine's providers.
        if let Some(sent) = self.try_host_turn(session_index, &raw, &images) {
            return sent;
        }
        self.start_turn(session_index, raw, images, None, false)
    }

    /// A turn for a phone in `folder`, whatever workspace the desktop has open. The
    /// composer's attachments and standing goal stay with the desktop.
    pub(super) fn start_remote_chat(
        &mut self,
        session_index: usize,
        raw: String,
        folder: PathBuf,
    ) -> bool {
        if let Some(sent) = self.try_host_turn(session_index, &raw, &[]) {
            return sent;
        }
        self.start_turn(session_index, raw, Vec::new(), Some(folder), true)
    }

    /// The picked model as (provider, id, context window), or `None` after telling the user why
    /// no turn can use it.
    fn sendable_model(&mut self) -> Option<(String, String, usize)> {
        let Some(spec) = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
        else {
            self.push_assistant_error(crate::i18n::tr(
                "korean.msg.no_model_selected_pick_a_model_from_the",
            ));
            return None;
        };
        if !spec.available {
            self.push_assistant_error(crate::i18n::tr_with(
                "korean.msg.provider_unavailable",
                &[
                    ("a1", &spec.provider_label),
                    ("a2", &crate::error_text::localize(&spec.note)),
                ],
            ));
            return None;
        }
        Some((
            spec.provider.clone(),
            spec.id.clone(),
            spec.context_window(),
        ))
    }

    fn start_turn(
        &mut self,
        session_index: usize,
        raw: String,
        images: Vec<lumen_provider::ImageAttachment>,
        folder: Option<PathBuf>,
        phone: bool,
    ) -> bool {
        let id = self
            .chats
            .sessions
            .get(session_index)
            .map(|session| session.id.clone())
            .unwrap_or_default();
        if self.refuse_new_turn(&id, folder.as_deref()) || self.spend_hold(session_index) {
            return false;
        }
        if !self.has_connection() {
            self.push_assistant_error(crate::i18n::tr("sidebar_home.connect.send_blocked"));
            return false;
        }
        let Some((provider, model, window)) = self.sendable_model() else {
            return false;
        };
        if self.refuse_retired(&provider, &model) {
            return false;
        }
        let (effort, mode) = (self.models.effort, self.models.mode);
        let bot_binding = self.automation.bots.chat_binding_for(&id);
        let cwd = match &bot_binding {
            Some((bot_cwd, _)) => bot_cwd.clone(),
            None => folder.unwrap_or_else(|| self.turn_folder(&id)),
        };
        let base_system = match &bot_binding {
            Some((_, system)) => system.clone(),
            None => self.folder_system_prompt(&cwd, mode, phone),
        };
        let content = sent_prompt(&raw, &cwd);
        // Images have no text estimate; reserve a conservative allowance.
        let sent = estimate_tokens_for_model(&provider, &model, &content)
            .saturating_add(images.len().saturating_mul(1_024));
        let fixed_tokens = self
            .fixed_tokens(&provider, &model, mode, &cwd, &base_system)
            .saturating_add(sent);
        let history_budget = lumen_provider::input_budget(window)
            .saturating_sub(fixed_tokens)
            .max(256);
        let image_refs = self.persist_turn_images(&images);
        let trimmed = self.shake_before_turn(session_index, history_budget, &provider, &model);
        let Some((history, placeholder_index, session_id, compaction)) = self.prepare_chat_turn(
            session_index,
            (&raw, &content),
            &image_refs,
            history_budget,
            &provider,
            &model,
        ) else {
            self.push_assistant_error(crate::i18n::tr("korean.msg.session_no_longer_exists"));
            return false;
        };
        self.transcript.selection.current = None;
        let placeholder_index = if bot_binding.is_none() {
            self.note_folder_gone(session_index, &session_id, &cwd, placeholder_index)
        } else {
            placeholder_index
        };
        let placeholder_index = self.note_held_content(session_index, &cwd, placeholder_index);
        self.note_session_home(&session_id, &cwd);
        self.checkpoint_begin_turn(&session_id, placeholder_index, &cwd);
        let (cancel, turn_id) = (Arc::new(AtomicBool::new(false)), self.chat.turn.next_id());
        let hook = self.approval_hook_for(Owner::Turn(turn_id), &provider);
        let approval = self.with_saved_rules(hook, &provider, &cwd);
        // Resume the external agent's session when the transcript still matches it.
        let agent_session = self.agent_slot(
            &session_id,
            &provider,
            placeholder_index.saturating_sub(1),
            placeholder_index + 1,
        );
        let request = ChatRequest {
            provider,
            model,
            effort,
            mode,
            cwd: cwd.clone(),
            extra_roots: self.turn_extra_roots(bot_binding.is_some(), &cwd),
            system: String::new(),
            messages: history,
            cancel: Arc::clone(&cancel),
            approval,
            mcp_servers: plugin_mcp_servers(&self.ext.plugins),
            budget: self.turn_token_budget(),
            agent_session,
            side: false,
        };
        self.hold_agent_turn(&session_id, &request, placeholder_index);
        let extras = self.turn_extras(session_index, &request.provider, content);
        let prep = TurnPrep {
            models: self.turn_started(&session_id, &raw, &request.provider, &request.model),
            base_system,
            prompt: raw,
            cwd: cwd.clone(),
            images,
            disabled_skills: self.disabled_skill_paths(),
            pins: self.content_pins(),
            compaction,
        };
        let rx = spawn_chat_turn_with(Arc::clone(&self.models.providers), request, prep, extras);
        self.begin_chat_turn(
            &session_id,
            Run::new(Some(rx), cancel, cwd, placeholder_index),
            turn_id,
        );
        self.note_trimmed(session_id, trimmed);
        self.count_sent_prompt();
        true
    }

    /// Say so instead of sending to a model its vendor has retired: the API's own answer is a
    /// bare "not found".
    fn refuse_retired(&mut self, provider: &str, model: &str) -> bool {
        let Some(retired) = lumen_provider::lifecycle::retired_model(provider, model) else {
            return false;
        };
        self.push_assistant_error(crate::i18n::tr_with(
            "shake.model_retired",
            &[
                ("model", &model),
                ("date", &retired.date),
                ("replacement", &retired.replacement),
            ],
        ));
        true
    }

    /// Estimated tokens of what a request carries besides the history and the new prompt.
    fn fixed_tokens(
        &self,
        provider: &str,
        model: &str,
        mode: HarnessMode,
        cwd: &Path,
        base_system: &str,
    ) -> usize {
        let estimate = |text: &str| estimate_tokens_for_model(provider, model, text);
        let memory: usize = self
            .memory_files_in(cwd)
            .iter()
            .map(|file| estimate(&file.text).saturating_add(12))
            .sum();
        estimate(base_system)
            .saturating_add(memory)
            .saturating_add(self.tool_cost_tokens(provider, model, mode, cwd))
            .saturating_add(128)
    }

    /// Run the shake policy before a turn's history is built; the tokens it saved, when it did.
    fn shake_before_turn(
        &mut self,
        session_index: usize,
        history_budget: usize,
        provider: &str,
        model: &str,
    ) -> Option<usize> {
        lumen_provider::spill::set_root(&self.host.data_dir.join(SPILL_DIR));
        let mode = ShakeMode::current();
        self.auto_shake(session_index, history_budget, provider, model, mode)
    }

    fn turn_extras(&self, session_index: usize, provider: &str, content: String) -> TurnExtras {
        let spills = self
            .chats
            .sessions
            .get(session_index)
            .filter(|_| applies_shake(provider))
            .map(|session| shaken_rows(&session.messages))
            .unwrap_or_default();
        TurnExtras {
            conversation: self
                .chats
                .sessions
                .get(session_index)
                .map(|session| session.id.clone())
                .unwrap_or_default(),
            content: Some(content),
            spills,
        }
    }

    /// Say on the chat on screen that the policy trimmed it.
    fn note_trimmed(&mut self, session_id: String, saved: Option<usize>) {
        let Some(saved) = saved.filter(|_| self.session_on_screen(&session_id)) else {
            return;
        };
        let tokens = crate::context_info::format_context_tokens(saved);
        self.status = StatusMessage::info(crate::i18n::tr_with(
            "shake.trimmed",
            &[("tokens", &tokens)],
        ));
        self.chat.turn.status_line = Some((session_id, self.status.clone()));
    }

    /// Estimated tokens of what the request carries besides the history: the tool definitions,
    /// the MCP servers' definitions and the skills index.
    pub(crate) fn tool_cost_tokens(
        &self,
        provider: &str,
        model: &str,
        mode: HarnessMode,
        cwd: &Path,
    ) -> usize {
        let plan = mode == HarnessMode::Plan;
        let builtin = lumen_provider::fixed_cost::tool_definition_tokens(provider, model, plan);
        let skills = estimate_tokens_for_model(
            provider,
            model,
            &crate::chat_context::skills_index_estimate(cwd),
        );
        // Only the loops Lumen runs send the servers' definitions, and none of them in Plan mode.
        if builtin == 0 || plan {
            return builtin.saturating_add(skills);
        }
        let files: Vec<PathBuf> = [
            self.host.data_dir.join(lumen_core::paths::MCP_FILE),
            cwd.join(lumen_core::paths::LUMEN_DIR)
                .join(lumen_core::paths::MCP_FILE),
            cwd.join(lumen_core::paths::MCP_FILE),
        ]
        .into_iter()
        .filter(|path| path.is_file())
        .collect();
        let mut servers = plugin_mcp_servers(&self.ext.plugins);
        if !files.is_empty() {
            servers.extend(lumen_provider::load_mcp_config_from_paths(&files).servers);
        }
        // What each server's definitions cost when they were last listed.
        let mcp: usize = servers
            .iter()
            .filter_map(|config| lumen_provider::mcp_server_stats(&self.host.data_dir, cwd, config))
            .map(|stats| stats.tokens)
            .sum();
        builtin.saturating_add(skills).saturating_add(mcp)
    }

    /// The memory files of a turn in `cwd`; the open workspace's are already loaded.
    fn memory_files_in(&self, cwd: &Path) -> Vec<crate::chat_context::MemoryFile> {
        if cwd == self.ws.cwd {
            self.memory_files()
        } else {
            crate::chat_context::pinned_memory_files(cwd, &self.content_pins())
        }
    }

    /// The system prompt of a turn in `cwd`.
    fn folder_system_prompt(&self, cwd: &Path, mode: HarnessMode, phone: bool) -> String {
        // The standing goal belongs to the folder on screen.
        let goal = self
            .goal_for_prompt()
            .filter(|_| !phone && cwd == self.ws.cwd);
        let mut prompt = base_system_prompt(cwd, mode, goal);
        prompt.push_str(&self.task_prompt_section(cwd));
        prompt
    }

    /// Say so when the chat's own folder is gone and its turn runs in `cwd` instead. Returns
    /// where the reply now sits.
    fn note_folder_gone(
        &mut self,
        session_index: usize,
        session_id: &str,
        cwd: &Path,
        reply: usize,
    ) -> usize {
        let Some(home) = self
            .session_home(session_id)
            .filter(|home| !Path::new(home).is_dir())
            .map(str::to_owned)
        else {
            return reply;
        };
        let note = crate::i18n::tr_args(
            "checkpoint.folder_gone",
            &[
                ("old", crate::i18n::Arg::Str(&home)),
                ("new", crate::i18n::Arg::Str(&cwd.display().to_string())),
            ],
        );
        let Some(session) = self.chats.sessions.get_mut(session_index) else {
            return reply;
        };
        // Before this turn's prompt and reply.
        session
            .messages
            .insert(reply.saturating_sub(1), Msg::system(note));
        reply + 1
    }

    /// Register a started turn with its chat and, when that is on screen, show it working.
    pub(crate) fn begin_chat_turn(&mut self, session_id: &str, mut run: Run, turn_id: u64) {
        run.id = turn_id;
        run.folder = self.writer_folder(session_id, Some(&run.cwd));
        run.writes = self.turn_writes();
        run.provider = self.models.provider.clone();
        run.model = self.models.model.clone();
        self.drop_usage_notice(session_id);
        self.models.provider_headers.by_chat.remove(session_id);
        if run.writes {
            self.chat.checkpoints.drop_rewind_in(&run.folder);
        }
        // Admitted a moment ago and nothing ran in between.
        let _ = self.chat.turn.begin(session_id, run);
        if self.session_on_screen(session_id) {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.thinking"));
            self.chat.turn.status_line = Some((session_id.to_owned(), self.status.clone()));
            self.transcript.jump_to_end();
        }
        self.note_feature("agents");
        self.save();
    }

    fn prepare_chat_turn(
        &mut self,
        session_index: usize,
        // The prompt as typed and as sent.
        (raw, content): (&str, &str),
        image_refs: &[crate::model::MsgImage],
        history_budget: usize,
        provider: &str,
        model: &str,
    ) -> Option<(Vec<ChatMessage>, usize, String, Option<CompactionPlan>)> {
        let data_dir = self.host.data_dir.clone();
        let images_of = |msg: &Msg| crate::attachments::load_message_images(&data_dir, msg);
        let checkpoints = &mut self.chat.checkpoints;
        let prepared = self.chats.sessions.get_mut(session_index).map(|session| {
            if session.title == NEW_SESSION_TITLE {
                session.title = title_from_prompt(raw);
            }
            // The note about what the window leaves out is redrawn every turn.
            for at in (0..session.messages.len()).rev() {
                if is_context_marker(&session.messages[at]) {
                    session.messages.remove(at);
                    checkpoints.move_rows(&session.id, at, false);
                }
            }
            let mut compaction: Option<CompactionPlan> = None;
            let estimated = estimate_messages_for_model(&session.messages, provider, model);
            if estimated > history_budget
                && let Some(plan) = crate::chat_compact::auto_plan_for(
                    &session.messages,
                    history_budget,
                    &|text: &str| estimate_tokens_for_model(provider, model, text),
                    applies_shake(provider),
                )
            {
                // Replace the oldest turns with a pinned placeholder; the worker fills the
                // summary with the active model and emits `Compacted`.
                let removed = plan.cut;
                // The rows stay readable; context is built from the summary on.
                let replaced = removed - crate::chat_context::live_start(&session.messages);
                session.messages.insert(
                    removed,
                    Msg::system(crate::chat_compact::pending_summary(replaced)),
                );
                checkpoints.move_rows(&session.id, removed, true);
                compaction = Some(plan);
            }
            // What a compaction of this turn summarizes goes in the summary the worker adds.
            let from = compaction.as_ref().map_or(0, |plan| plan.cut + 1);
            let context = build_context_for_model_with_images(
                &session.messages[from..],
                history_budget,
                provider,
                model,
                &images_of,
            );
            if context.omitted > 0 {
                let at = (from + context.first_kept).min(session.messages.len());
                session.messages.insert(at, marker_message(context.omitted));
                checkpoints.move_rows(&session.id, at, true);
            }
            let placeholder_index = session.messages.len() + 1;
            let mut user_msg = Msg::user(raw.to_owned()).at(now_secs());
            user_msg.images = image_refs.to_vec();
            user_msg.attached = (content != raw).then(|| content.to_owned());
            session.messages.push(user_msg);
            session.messages.push(Msg::assistant("").at(now_secs()));
            session.updated = now_secs();
            (
                context.history,
                placeholder_index,
                session.id.clone(),
                compaction,
            )
        });
        // An over-cap attachment leaves the chat as soon as a worker has stored it.
        if let Some((_, reply, ..)) = &prepared {
            self.queue_detach(session_index, [reply - 1], provider, model);
        }
        prepared
    }

    /// The provider error that ended the on-screen chat's last turn, until its next turn starts
    /// or [`State::stop`] dismisses it (for callers that report a failure, such as `lumen ask`).
    pub fn turn_failure(&self) -> Option<&str> {
        self.chat.turn.chat(&self.active_session_id())?.failure()
    }

    /// Stop the turn of the chat on screen and its subagents. Other chats keep running.
    pub fn stop(&mut self) {
        let id = self.active_session_id();
        self.chat.approval.gate.deny_unowned_turns();
        self.stop_chat_turn(&id);
        // A provider that already ended settles at once; a slow one is waited for in `tick`.
        self.cancel_chat_agents(&id);
        let held = self.chat.turn.queue.iter().any(|pending| pending.held);
        self.status = StatusMessage::success(crate::i18n::tr(if held {
            "state.msg.stopped_queue_held"
        } else {
            "chat.worker.state.stopped"
        }));
        self.save();
    }

    /// Cancel the turn of chat `id`: its approvals are denied and its queued prompts held.
    pub(crate) fn stop_chat_turn(&mut self, id: &str) {
        // A stopped turn is not one to join again.
        if self.hosted_slot(id).is_some() {
            self.forget_held_turn(id);
        }
        let worked = self.elapsed_secs(id);
        // A prompt for no chat in particular belongs to the one on screen.
        let on_screen = self.session_on_screen(id);
        for pending in &mut self.chat.turn.queue {
            if pending.terminal.is_none()
                && pending
                    .session
                    .as_deref()
                    .map_or(on_screen, |session| session == id)
            {
                pending.held = true;
            }
        }
        let position = self.chats.session_position(id);
        let now = self.store.clock.now();
        let mut stopped_message = None;
        if let Some(machine) = self.chat.turn.chat_mut(id) {
            machine.acknowledge();
            if let Some(run) = machine.current() {
                self.chat.approval.gate.deny_owner(Owner::Turn(run.id));
            }
            stopped_message = machine.request_stop(now).map(|stopped| stopped.message);
        }
        self.chat.approval.last_pending = self.chat.approval.gate.pending_count();
        if let Some(message) = stopped_message
            && let Some(msg) = position
                .and_then(|index| self.chats.sessions.get_mut(index))
                .and_then(|session| session.messages.get_mut(message))
        {
            msg.worked_secs = Some(worked);
            if msg.text.trim().is_empty() {
                msg.text = "_Stopped_".into();
            } else {
                msg.text.push_str("\n\n_Stopped_");
            }
        }
        // A provider that already ended settles here; a slow one settles in `tick`, and its
        // checkpoint stays open until then.
        self.wind_down_turn(id, now);
        self.chat.turn.prune();
        let winding_down = self
            .chat
            .turn
            .chat(id)
            .is_some_and(|machine| machine.kind() == PhaseKind::Stopping);
        if !winding_down {
            self.checkpoint_commit_turn(id);
            self.scm_reread_turn_scope();
        }
        self.flush_agent_sessions();
    }

    /// App exit with turns in flight: keep what already streamed, mark the answers interrupted
    /// (an error row, so the retry action shows) and cancel the provider threads. A turn whose
    /// agent the daemon holds is left running instead, for the next launch to join.
    pub(super) fn interrupt_turn_for_exit(&mut self) {
        let mut marked = false;
        for id in self.chat.turn.sessions() {
            // A stopped turn's reply is already marked; only what it wrote is still owed.
            let stopping = self
                .chat
                .turn
                .chat(&id)
                .is_some_and(|machine| machine.kind() == PhaseKind::Stopping);
            let hosted = self.hosted_slot(&id);
            // Before the cancel: the driver must not tell a held agent to stop.
            if let Some(slot) = &hosted
                && !stopping
            {
                slot.leave();
            }
            let Some(run) = self.chat.turn.abort(&id) else {
                continue;
            };
            let mut partial = String::new();
            let mut finished = false;
            if let Some(rx) = &run.rx {
                while let Ok(event) = rx.try_recv() {
                    match event {
                        ChatEvent::Delta(delta) if !stopping => partial.push_str(&delta),
                        ChatEvent::FileChange(change) => {
                            self.checkpoint_record_change(&id, change);
                        }
                        ChatEvent::Compacted { summary } => {
                            self.apply_compacted(&id, summary);
                            marked = true;
                        }
                        ChatEvent::Done { .. } => finished = true,
                        _ => {}
                    }
                }
            }
            let kept = !stopping && hosted.as_ref().is_some_and(|slot| slot.held());
            // A held agent that already answered has nothing left to interrupt.
            let answered = finished && hosted.is_some();
            if !kept && let Some(link) = hosted.and_then(|slot| slot.host()) {
                if !answered {
                    link.host.stop(&link.key);
                }
                self.forget_held_turn(&id);
            }
            if !stopping
                && let Some(msg) = self
                    .chats
                    .session_position(&id)
                    .and_then(|index| self.chats.sessions.get_mut(index))
                    .and_then(|session| session.messages.get_mut(run.message))
            {
                msg.text.push_str(&partial);
                if !kept && !answered {
                    mark_interrupted(msg);
                }
                marked = true;
            }
            marked |= self.retire_pending_summaries(&id);
            self.checkpoint_commit_turn(&id);
        }
        self.chat.checkpoints.commit_agents(|_| true);
        // No delete can be taken back once the app is gone.
        self.purge_deleted_chats(false);
        if marked {
            self.save();
        }
    }

    /// After a load: an assistant answer that is still empty belongs to a turn that was cut off
    /// (crash, kill). Mark it so the transcript does not show a prompt with no reply.
    pub(super) fn repair_interrupted_turns(&mut self, running: &BTreeSet<String>) -> bool {
        let mut changed = false;
        for session in &mut self.chats.sessions {
            // No compaction outlives the process that ran it, a held turn's included: it is
            // done before the agent gets the prompt. Not a change to save by itself, so a
            // second window that only looks does not overwrite a compaction still running.
            crate::chat_compact::retire_pending(&mut session.messages);
            if !running.contains(&session.id)
                && let [.., user, assistant] = session.messages.as_mut_slice()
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

    /// Run `start` with `pin` as the selected provider and model, then put the selection back.
    pub(crate) fn with_pinned_model<R>(
        &mut self,
        pin: Option<&(String, String)>,
        start: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let Some((provider, model)) = pin.filter(|(provider, model)| {
            *provider != self.models.provider || *model != self.models.model
        }) else {
            return start(self);
        };
        let selected = (
            std::mem::replace(&mut self.models.provider, provider.clone()),
            std::mem::replace(&mut self.models.model, model.clone()),
        );
        let result = start(self);
        (self.models.provider, self.models.model) = selected;
        self.save();
        result
    }

    /// Start the oldest queued prompt whose chat may run now. A chat's prompts stay in order.
    pub(super) fn drain_pending_prompt(&mut self) -> bool {
        if self.chat.context.compacting {
            return false;
        }
        let mut blocked: Vec<String> = Vec::new();
        for next in 0..self.chat.turn.queue.len() {
            let Some(pending) = self.chat.turn.queue.get(next) else {
                break;
            };
            // Queued follow-ups stay queued while their chat's spending pause holds them.
            if pending.held {
                continue;
            }
            if let Some(pane) = &pending.terminal {
                if self.pane_agent_ready(pane) && self.deliver_queued_to_terminal(next) {
                    return true;
                }
                continue;
            }
            let position = pending
                .session
                .as_deref()
                .and_then(|id| self.chats.session_position(id));
            // A prompt whose chat is gone goes through at once, to report that.
            let gone = pending.session.is_some() && position.is_none();
            let target = position.unwrap_or_else(|| self.active_index());
            let id = self
                .chats
                .sessions
                .get(target)
                .map(|session| session.id.clone())
                .unwrap_or_default();
            let remote = pending.remote.is_some();
            if !gone {
                if blocked.contains(&id) {
                    continue;
                }
                let folder = pending.workspace.as_deref().map(PathBuf::from);
                if self.turn_admission(&id, folder.as_deref()).is_err()
                    || (!remote && self.spend_hold(target))
                {
                    blocked.push(id);
                    continue;
                }
            }
            let Some(pending) = self.chat.turn.queue.remove(next) else {
                return false;
            };
            if let Some(request) = &pending.remote {
                self.run_remote_prompt(request, &pending);
                return true;
            }
            let pin = pending.model.clone();
            self.with_pinned_model(pin.as_ref(), |state| state.run_queued_prompt(pending));
            return true;
        }
        false
    }

    /// Start a queued prompt in its own chat and folder. The view does not move.
    fn run_queued_prompt(&mut self, pending: PendingPrompt) {
        let text = pending.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let index = match &pending.session {
            Some(id) => {
                let Some(index) = self
                    .chats
                    .sessions
                    .iter()
                    .position(|session| &session.id == id)
                else {
                    let notice =
                        crate::i18n::tr("state.msg.queued_prompt_not_sent_session_deleted");
                    self.status = StatusMessage::error(notice.clone());
                    self.push_system(notice);
                    return;
                };
                index
            }
            None => {
                if self.chats.sessions.is_empty() {
                    self.new_session();
                }
                self.active_index()
            }
        };
        // A prompt for no chat in particular (the CLI naming a folder) opens that folder.
        if pending.session.is_none()
            && let Some(workspace) = &pending.workspace
            && Path::new(workspace).is_dir()
        {
            if self.code.editor.as_ref().is_some_and(|editor| editor.dirty)
                && lumen_common::paths::canonicalize(Path::new(workspace)).ok()
                    != lumen_common::paths::canonicalize(&self.ws.cwd).ok()
            {
                let notice = crate::i18n::tr(
                    "state.msg.queued_prompt_not_sent_save_or_discard_the_editor_buffer_first",
                );
                self.status = StatusMessage::from(notice.clone());
                self.push_system(notice);
                return;
            }
            self.set_workspace(Path::new(workspace));
        }
        let index = match &pending.session {
            Some(_) => index,
            None => self.active_index(),
        };
        let folder = pending
            .workspace
            .as_ref()
            .map_or_else(|| self.ws.cwd.clone(), PathBuf::from);
        if !folder.is_dir() {
            let notice = crate::i18n::tr_args(
                "state.msg.queued_prompt_not_sent_workspace_not_found_workspace",
                &[(
                    "workspace",
                    crate::i18n::Arg::Str(&folder.display().to_string()),
                )],
            );
            self.status = StatusMessage::from(notice.clone());
            self.push_system(notice);
            return;
        }
        if let Some(id) = self
            .chats
            .sessions
            .get(index)
            .map(|session| session.id.clone())
        {
            self.hydrate_session(&id);
        }
        // Queued text came from another process (the CLI, a phone) or was typed for the model:
        // it is never a command for this app, whatever it starts with.
        let sent = match self.try_host_turn(index, &text, &[]) {
            Some(sent) => sent,
            None => self.start_turn(index, text, Vec::new(), Some(folder), false),
        };
        if sent {
            self.mark_notes_sent(&pending.notes);
        }
    }

    pub(super) fn with_stream_msg(&mut self, id: &str, update: impl FnOnce(&mut Msg)) {
        if let Some((session_index, msg_index)) = self.turn_slot(id)
            && let Some(msg) = self
                .chats
                .sessions
                .get_mut(session_index)
                .and_then(|session| session.messages.get_mut(msg_index))
        {
            update(msg);
        }
    }

    pub(super) fn elapsed_secs(&self, id: &str) -> u32 {
        self.chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .map(|run| Instant::now().duration_since(run.started).as_secs() as u32)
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

#[cfg(test)]
mod markdown_stream_tests {
    use super::*;

    /// A reply made of every construct the parser knows, long enough to be followed.
    fn reply() -> String {
        let mut text = String::new();
        for n in 0..60 {
            text.push_str(&format!(
                "## Step {n}\n\nThe timer is re-armed in `state.rs` for turn {n} and the words \
                 wrap over a line.\n\n- one\n- two\n\n1. first\n2. second\n\n> quoted\n> more\n\n\
                 | a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn a() {{\n\n    b();\n}}\n```\n\r\n\
                 ```\n\nstill code\n\n  ```\nafter the fence\n"
            ));
        }
        text.push_str("\n\n```text\nan open fence\n\nwith a blank line");
        text
    }

    #[test]
    fn a_growing_text_parses_to_what_the_whole_text_parses_to() {
        let text = reply();
        assert!(text.len() > 3 * MARKDOWN_STREAM_BYTES);
        let mut cache = MarkdownEntries::default();
        let mut at = 0;
        let mut step = 1;
        while at < text.len() {
            at = (at + step).min(text.len());
            while !text.is_char_boundary(at) {
                at += 1;
            }
            step = step % 97 + 13;
            assert_eq!(
                cache.parse(&text[..at]),
                parse_blocks(&text[..at]),
                "at {at}"
            );
        }
        assert!(
            cache
                .streams
                .iter()
                .any(|stream| stream.head.len() > text.len() / 2),
            "the head settles as the text grows"
        );
        // A text that only shares a start with a followed one is still read right.
        let other = format!("{}\n\nanother ending\n", &text[..text.len() / 2]);
        assert_eq!(cache.parse(&other), parse_blocks(&other));
    }

    #[test]
    fn a_fence_line_a_table_could_swallow_is_never_settled_past() {
        let text = "intro\n\n| a |\n|---|\n``` | row\n\ntail\n";
        assert_eq!(settled_bytes(text), "intro\n\n".len());
    }
}
