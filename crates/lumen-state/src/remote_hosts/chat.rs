//! Chat turns that run on a remote host and render in the normal chat view.
//!
//! A turn has its own `lumen remote --stdio` session: its events become the same
//! [`ChatEvent`]s a local provider emits, tool approvals go through the local approval card,
//! and Stop sends `stop` to the host. A dropped connection leaves the turn running on the
//! host, where a later session follows it again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use lumen_core::session::{Msg, ToolStatus};
use lumen_core::timeutil::now_secs;
use lumen_provider::{
    AgentQuestion, ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalRequest, CacheBreakCause,
    ChatEvent, FileChange, FileContent, ImageAttachment, ToolActivity, routing::Purpose,
};
use serde_json::{Value, json};

use super::rejoin::{Answers, Asks, Joining};
use super::store::{HostKey, RemoteChat, RemoteModel};
use super::upload;
use super::{RemoteConnect, RemoteLink, RemoteStatus};
use crate::State;
use crate::approvals::Owner;
use crate::status::StatusMessage;
use crate::turn_machine::Run;

/// The composer line that asks the host to put the latest turn's files back.
const RESTORE_LINE: &str = "/rewind files";
/// Events queued between the worker and `tick`.
const EVENT_QUEUE: usize = 256;
/// A host's agent is an external one: its questions and plans reach the user in every
/// approval mode, and only its tool calls follow the mode.
const HOST_AGENT: &str = "acp-remote-host";
/// How often the worker looks at Stop and Disconnect while the host is quiet.
const POLL: Duration = Duration::from_millis(100);
/// How long a stopped turn may take to answer before it is given up on.
const STOP_GRACE: Duration = Duration::from_secs(10);

/// What the worker of a running remote turn knows; read by the UI thread.
#[derive(Debug, Default)]
pub(crate) struct LiveMeta {
    pub turn: Option<String>,
    pub remote_session: Option<String>,
    /// The turn ended, or the host says it is gone.
    pub done: bool,
    /// Spend and file records seen in this turn, and how many of them were files.
    records: usize,
    changed: usize,
    /// Files the host changed that the UI thread has not recorded yet.
    files: Vec<FileChange>,
    /// A followed turn is about to repeat its reply: the worker waits here until the partial
    /// one on screen is cleared.
    replay: Option<mpsc::SyncSender<()>>,
    replayed: bool,
    /// The link dropped and the turn still runs on the host.
    lost: bool,
    /// Answers the host did not confirm before the link dropped.
    answers: Answers,
}

/// A remote turn that has a worker.
#[derive(Debug)]
pub(crate) struct LiveTurn {
    pub session: String,
    pub host: HostKey,
    pub meta: Arc<Mutex<LiveMeta>>,
    /// Drop the connection and leave the turn running on the host.
    pub detach: Arc<AtomicBool>,
}

fn lock(meta: &Mutex<LiveMeta>) -> MutexGuard<'_, LiveMeta> {
    meta.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What [`RemoteLink::drive_turn`] reports to and asks of its caller.
pub struct TurnHooks<'a> {
    /// Answer a tool the host wants to run; may block until the user decides.
    pub approve: &'a dyn Fn(ApprovalRequest) -> ApprovalDecision,
    pub cancel: &'a AtomicBool,
    pub detach: &'a AtomicBool,
    pub emit: &'a mut dyn FnMut(ChatEvent),
    /// The host's ids of the turn and of its session.
    pub started: &'a mut dyn FnMut(&str, &str),
}

impl std::fmt::Debug for TurnHooks<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnHooks").finish_non_exhaustive()
    }
}

/// How a streamed turn ended.
#[derive(Debug, PartialEq, Eq)]
pub enum TurnEnd {
    Done,
    /// The host refused the request or the turn failed.
    Failed(String),
    /// Disconnected on purpose; the turn keeps running on the host.
    Detached,
    /// The connection dropped before the turn ended; `events` were received.
    Lost {
        events: u64,
    },
}

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(super) fn decision_request(
    approval: u64,
    decision: &ApprovalDecision,
) -> (&'static str, Value) {
    match decision {
        ApprovalDecision::Approve => ("approve", json!({"approval": approval})),
        ApprovalDecision::Answers(answers) => {
            ("approve", json!({"approval": approval, "answers": answers}))
        }
        ApprovalDecision::ApproveAlways => {
            ("approve", json!({"approval": approval, "always": true}))
        }
        ApprovalDecision::ApproveHunks(hunks) => {
            ("approve", json!({"approval": approval, "hunks": hunks}))
        }
        ApprovalDecision::Deny => ("deny", json!({"approval": approval})),
        ApprovalDecision::DenyWith(reason) => {
            ("deny", json!({"approval": approval, "reason": reason}))
        }
    }
}

impl RemoteLink {
    /// Send `op` (`prompt` with `stream`, or `attach`) and forward what the host streams until
    /// its response.
    pub fn drive_turn(&mut self, op: &str, params: Value, hooks: &mut TurnHooks<'_>) -> TurnEnd {
        self.drive_asking(op, params, hooks, &mut Asks::new(None, Answers::new()))
    }

    /// [`Self::drive_turn`] with the approvals kept by the caller, who may follow the turn on
    /// another connection.
    fn drive_asking(
        &mut self,
        op: &str,
        params: Value,
        hooks: &mut TurnHooks<'_>,
        asks: &mut Asks,
    ) -> TurnEnd {
        let mut events = 0;
        let Ok(id) = self.send(op, params) else {
            return TurnEnd::Lost { events };
        };
        // The host takes these once it has attached.
        asks.resend(self);
        let mut stopped_at: Option<Instant> = None;
        let mut thought = String::new();
        let mut streamed = false;
        loop {
            if hooks.detach.load(Ordering::SeqCst) {
                return TurnEnd::Detached;
            }
            if hooks.cancel.load(Ordering::SeqCst) {
                match stopped_at {
                    None => {
                        let _ = self.send("stop", json!({}));
                        stopped_at = Some(Instant::now());
                    }
                    Some(at) if at.elapsed() > STOP_GRACE => return TurnEnd::Done,
                    Some(_) => {}
                }
            }
            asks.collect(self, hooks.cancel);
            let line = match self.lines.recv_timeout(POLL) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return TurnEnd::Lost { events },
            };
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if message.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            let Some(event) = message.get("event").and_then(Value::as_str) else {
                flush_thought(&mut thought, hooks);
                if message.get("ok").and_then(Value::as_bool) != Some(true) {
                    return TurnEnd::Failed(text_of(&message, "error").to_owned());
                }
                if !streamed {
                    emit_reply_messages(&message, hooks);
                }
                if message.get("failed").and_then(Value::as_bool) == Some(true) {
                    return TurnEnd::Failed(text_of(&message, "error").to_owned());
                }
                return TurnEnd::Done;
            };
            events += 1;
            match event {
                "started" => {
                    (hooks.started)(text_of(&message, "turn"), text_of(&message, "session"))
                }
                // Always "routed": the host's model is named, and its prompt size says nothing
                // about the context of the chat here.
                "usage" | "cache_break" => emit_spend(event, &message, hooks),
                // Paths and counts only: the files are on the host.
                "file_change" => (hooks.emit)(ChatEvent::FileChange(FileChange {
                    path: text_of(&message, "path").to_owned(),
                    before: FileContent::Unknown,
                    after: FileContent::Unknown,
                    added: u32::try_from(count_of(&message, "added")).unwrap_or(u32::MAX),
                    removed: u32::try_from(count_of(&message, "removed")).unwrap_or(u32::MAX),
                    executable: false,
                })),
                "thought" => thought.push_str(text_of(&message, "text")),
                "delta" => {
                    flush_thought(&mut thought, hooks);
                    streamed = true;
                    (hooks.emit)(ChatEvent::Delta(text_of(&message, "text").to_owned()));
                }
                "tool" => {
                    flush_thought(&mut thought, hooks);
                    streamed = true;
                    (hooks.emit)(ChatEvent::Tool(ToolActivity {
                        name: text_of(&message, "name").to_owned(),
                        detail: text_of(&message, "detail").to_owned(),
                        status: ToolStatus::parse(text_of(&message, "status")),
                        result: text_of(&message, "result").to_owned(),
                        id: text_of(&message, "call").to_owned(),
                        parent: text_of(&message, "parent").to_owned(),
                    }));
                }
                "approval" => {
                    flush_thought(&mut thought, hooks);
                    let Some(approval) = message.get("approval").and_then(Value::as_u64) else {
                        continue;
                    };
                    let mut request = ApprovalRequest::tool(
                        text_of(&message, "tool"),
                        text_of(&message, "detail"),
                    );
                    request.preview = message
                        .get("preview")
                        .and_then(|preview| serde_json::from_value(preview.clone()).ok());
                    let questions = message.get("questions").and_then(|questions| {
                        serde_json::from_value::<Vec<AgentQuestion>>(questions.clone()).ok()
                    });
                    if let Some(questions) = questions {
                        request.kind = ApprovalKind::Questions(questions);
                    } else if let Some(plan) = message.get("plan").and_then(Value::as_str) {
                        request.kind = ApprovalKind::PlanReview {
                            markdown: plan.to_owned(),
                        };
                    } else if let Some(step) = message.get("step").and_then(Value::as_str) {
                        request.kind = ApprovalKind::ManualStep {
                            instructions: step.to_owned(),
                        };
                    }
                    request.always_label = message
                        .get("always_label")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    asks.ask(self, approval, request, hooks.approve, hooks.cancel);
                }
                "approval_closed" => {
                    if let Some(approval) = message.get("approval").and_then(Value::as_u64) {
                        asks.close(approval);
                    }
                }
                _ => {}
            }
        }
    }
}

fn flush_thought(thought: &mut String, hooks: &mut TurnHooks<'_>) {
    if !thought.is_empty() {
        (hooks.emit)(ChatEvent::Thought(std::mem::take(thought)));
    }
}

/// A response without streamed events (a slash command, or an older host) carries its messages.
fn emit_reply_messages(response: &Value, hooks: &mut TurnHooks<'_>) {
    let Some(messages) = response.get("messages").and_then(Value::as_array) else {
        return;
    };
    let text: Vec<&str> = messages
        .iter()
        .filter(|message| text_of(message, "role") != "user")
        .map(|message| text_of(message, "text"))
        .filter(|text| !text.is_empty())
        .collect();
    if !text.is_empty() {
        (hooks.emit)(ChatEvent::Delta(text.join("\n\n")));
    }
}

/// Built-in commands that only touch the conversation or this window, so they
/// are safe in a remote chat. The rest act on this computer's files or shell.
const CHAT_COMMANDS: &[&str] = &[
    "/new",
    "/stop",
    "/retry",
    "/clear",
    "/delete",
    "/copy",
    "/rename",
    "/search",
    "/sessions",
    "/export",
    "/mode",
    "/model",
    "/models",
    "/effort",
    "/theme",
    "/split",
    "/layout",
    "/status",
    "/usage",
    "/stats",
    "/evidence",
    "/history",
    "/tree",
    "/help",
    "/jump",
];

fn count_of(message: &Value, key: &str) -> u64 {
    message.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// A host's usage or cache-miss record, its cache writes first as a local provider sends them.
fn emit_spend(event: &str, message: &Value, hooks: &mut TurnHooks<'_>) {
    if event == "cache_break" {
        if let Some(cause) = break_cause(text_of(message, "cause")) {
            (hooks.emit)(ChatEvent::CacheBreak {
                cause,
                prefix: text_of(message, "prefix").to_owned(),
            });
        }
        return;
    }
    let written = count_of(message, "cache_write_tokens");
    if written > 0 {
        (hooks.emit)(ChatEvent::CacheWrite { tokens: written });
    }
    (hooks.emit)(usage_of(message));
}

fn break_cause(name: &str) -> Option<CacheBreakCause> {
    use CacheBreakCause as Cause;
    [
        Cause::FirstRequest,
        Cause::ModelChanged,
        Cause::ToolsChanged,
        Cause::SystemChanged,
        Cause::ReasoningChanged,
        Cause::HistoryRewritten,
        Cause::Expired,
    ]
    .into_iter()
    .find(|cause| cause.as_str() == name)
}

fn usage_of(message: &Value) -> ChatEvent {
    ChatEvent::RoutedUsage {
        model: text_of(message, "model").to_owned(),
        purpose: match text_of(message, "purpose") {
            "explore" => Purpose::Explore,
            "compaction" => Purpose::Compaction,
            _ => Purpose::Side,
        },
        input_tokens: count_of(message, "input_tokens"),
        output_tokens: count_of(message, "output_tokens"),
        cached_input_tokens: count_of(message, "cached_input_tokens"),
        cost_usd: message
            .get("cost_usd")
            .and_then(Value::as_f64)
            .unwrap_or(0.0),
    }
}

/// Everything a turn's worker needs.
struct TurnJob {
    /// Records of a followed turn that were already taken in.
    skip: usize,
    connect: RemoteConnect,
    workspace: String,
    /// `Some` to follow this turn instead of sending `text`.
    attach: Option<String>,
    /// The connection to follow it on, opened before the turn showed as running.
    link: Option<RemoteLink>,
    /// Answers an earlier connection could not confirm.
    answers: Answers,
    text: String,
    images: Vec<ImageAttachment>,
    /// Plan, build or full, as selected here.
    mode: &'static str,
    model: Option<RemoteModel>,
    remote_session: Option<String>,
    approve: ApprovalHook,
    cancel: Arc<AtomicBool>,
    detach: Arc<AtomicBool>,
    meta: Arc<Mutex<LiveMeta>>,
}

impl TurnJob {
    /// Run the turn to its end and return its last event.
    fn run(mut self, emit: &mut dyn FnMut(ChatEvent)) -> ChatEvent {
        let host = self.connect.host.clone();
        let workspace = self.attach.is_none().then(|| self.workspace.clone());
        let opened = match self.link.take() {
            Some(link) => Ok(link),
            None => self.connect.open(workspace.as_deref()),
        };
        let mut link = match opened {
            Ok(link) => link,
            Err(err) => return ChatEvent::Error(err.into()),
        };
        let (op, params) = match &self.attach {
            Some(turn) => ("attach", json!({"turn": turn, "from": 0})),
            // The files are on the host, so the host puts them back.
            None if self.text.trim() == RESTORE_LINE => {
                ("restore", json!({"session": self.remote_session}))
            }
            None => {
                let mut text = std::mem::take(&mut self.text);
                for image in std::mem::take(&mut self.images) {
                    match upload::upload_image(&self.connect, &image) {
                        Ok(path) => text = format!("{text}\n@{path}"),
                        Err(err) => return ChatEvent::Error(err.into()),
                    }
                }
                let mut params = json!({
                    "text": text,
                    "stream": true,
                    "approvals": true,
                    "mode": self.mode,
                });
                if let Some(object) = params.as_object_mut() {
                    if let Some(model) = &self.model {
                        object.insert(
                            "model".to_owned(),
                            json!({"provider": model.provider, "id": model.id}),
                        );
                        if let Some(effort) = model.effort {
                            object.insert("effort".to_owned(), json!(effort));
                        }
                    }
                    match &self.remote_session {
                        Some(session) => object.insert("session".to_owned(), json!(session)),
                        None => object.insert("new_session".to_owned(), json!(true)),
                    };
                }
                ("prompt", params)
            }
        };
        let mut asks = Asks::new(
            Some(Arc::clone(&self.approve)),
            std::mem::take(&mut self.answers),
        );
        let mut end = self.drive(&mut link, op, params, emit, &mut asks);
        // One quiet reconnect: the turn outlives the connection that started it.
        if let TurnEnd::Lost { events } = end {
            let turn = lock(&self.meta).turn.clone();
            if let Some(turn) = turn
                && let Ok(mut again) = self.connect.open(None)
            {
                let params = json!({"turn": turn, "from": events});
                end = self.drive(&mut again, "attach", params, emit, &mut asks);
                link = again;
            }
        }
        // Cards still up are taken down; a turn followed again asks once more.
        let unconfirmed = asks.finish();
        if matches!(end, TurnEnd::Lost { .. } | TurnEnd::Detached) {
            let mut meta = lock(&self.meta);
            meta.answers = unconfirmed;
            meta.lost = matches!(end, TurnEnd::Lost { .. });
        }
        let lost =
            |key: &str| ChatEvent::Error(crate::i18n::tr_with(key, &[("host", &host)]).into());
        match end {
            TurnEnd::Done => {
                lock(&self.meta).done = true;
                ChatEvent::Done {
                    text: String::new(),
                }
            }
            TurnEnd::Failed(error) => {
                lock(&self.meta).done = true;
                drop(link);
                ChatEvent::Error(error.into())
            }
            TurnEnd::Detached => lost("terminal_browser.remote.turn_detached"),
            TurnEnd::Lost { .. } if lock(&self.meta).turn.is_some() => {
                lost("terminal_browser.remote.turn_lost")
            }
            TurnEnd::Lost { .. } => {
                ChatEvent::Error(super::classify_ssh_error(&link.stderr_text(), &host).into())
            }
        }
    }

    fn drive(
        &self,
        link: &mut RemoteLink,
        op: &str,
        params: Value,
        emit: &mut dyn FnMut(ChatEvent),
        asks: &mut Asks,
    ) -> TurnEnd {
        let meta = Arc::clone(&self.meta);
        let seen = Arc::clone(&self.meta);
        let skip = self.skip;
        let approve = Arc::clone(&self.approve);
        link.drive_asking(
            op,
            params,
            &mut TurnHooks {
                approve: &move |request| approve(request),
                cancel: &self.cancel,
                detach: &self.detach,
                emit: &mut |event| match event {
                    // Never the local turn's file event: that would checkpoint this folder.
                    ChatEvent::FileChange(change) => {
                        let mut meta = lock(&seen);
                        meta.records += 1;
                        meta.changed += 1;
                        if meta.records > skip {
                            meta.files.push(change);
                        }
                    }
                    ChatEvent::RoutedUsage { .. } => {
                        let fresh = {
                            let mut meta = lock(&seen);
                            meta.records += 1;
                            meta.records > skip
                        };
                        if fresh {
                            emit(event);
                        }
                    }
                    other => {
                        if self.attach.is_some()
                            && matches!(
                                other,
                                ChatEvent::Delta(_) | ChatEvent::Thought(_) | ChatEvent::Tool(_)
                            )
                        {
                            self.clear_before_replay();
                        }
                        emit(other);
                    }
                },
                started: &mut |turn, session| {
                    let mut meta = lock(&meta);
                    meta.turn = Some(turn.to_owned());
                    meta.remote_session = Some(session.to_owned());
                },
            },
            asks,
        )
    }

    /// Before the first replayed piece of a followed turn, have the old partial reply cleared.
    /// Not earlier: a turn that cannot be reached keeps what it showed.
    fn clear_before_replay(&self) {
        let (done, cleared) = mpsc::sync_channel(1);
        {
            let mut meta = lock(&self.meta);
            if std::mem::replace(&mut meta.replayed, true) {
                return;
            }
            meta.replay = Some(done);
        }
        while let Err(RecvTimeoutError::Timeout) = cleared.recv_timeout(POLL) {
            if self.cancel.load(Ordering::SeqCst) || self.detach.load(Ordering::SeqCst) {
                return;
            }
        }
    }
}

impl State {
    /// The host link of chat `session`, when its turns run remotely.
    #[must_use]
    pub fn remote_chat(&self, session: &str) -> Option<&RemoteChat> {
        self.remote_store().chats.get(session)
    }

    /// The host link of the chat on screen.
    #[must_use]
    pub fn active_remote_chat(&self) -> Option<&RemoteChat> {
        let session = self.active_session()?;
        self.remote_chat(&session.id)
    }

    /// Open a new chat whose turns run in the open workspace of saved host `index`.
    pub fn remote_new_chat(&mut self, index: usize) {
        let Some(host) = self.remote_hosts().get(index).cloned() else {
            self.status = StatusMessage::error(crate::i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        let Some(workspace) = self
            .remote_session(index)
            .filter(|session| session.status == RemoteStatus::Connected)
            .and_then(|session| session.workspace.clone())
        else {
            self.status = StatusMessage::error(crate::i18n::tr_with(
                "terminal_browser.remote.connect_first",
                &[("host", &host.label)],
            ));
            return;
        };
        self.new_session();
        let index = self.active_index();
        let title = format!("{} · {}", host.label, super::short_path(&workspace));
        let Some(session) = self.chats.sessions.get_mut(index) else {
            return;
        };
        session.title = title;
        let id = session.id.clone();
        self.edit_remote_store(|store| {
            store.chats.insert(
                id,
                RemoteChat {
                    model: None,
                    host: HostKey::of(&host),
                    label: host.label.clone(),
                    workspace,
                    remote_session: None,
                    turn: None,
                    recorded: 0,
                },
            );
        });
        self.close_settings();
        self.set_focus(crate::types::FocusArea::Chat);
        self.save();
    }

    /// Send `raw` to the host that chat `session_index` works on. `None` when the chat runs
    /// on this computer; else whether it was sent.
    pub(crate) fn try_host_turn(
        &mut self,
        session_index: usize,
        raw: &str,
        images: &[ImageAttachment],
    ) -> Option<bool> {
        let session_id = self.chats.sessions.get(session_index)?.id.clone();
        let chat = self.remote_chat(&session_id)?.clone();
        Some(
            !self.refuse_new_turn(&session_id, None)
                && self.start_host_turn(session_index, session_id, chat, raw, images),
        )
    }

    fn start_host_turn(
        &mut self,
        session_index: usize,
        session_id: String,
        chat: RemoteChat,
        raw: &str,
        images: &[ImageAttachment],
    ) -> bool {
        let Some(index) = self.remote_host_index(&chat.host) else {
            self.push_system(crate::i18n::tr_with(
                "terminal_browser.remote.chat_host_gone",
                &[("host", &chat.label)],
            ));
            return false;
        };
        let Some(connect) = self.remote_connect_for(index) else {
            return false;
        };
        let image_refs = self.persist_turn_images(images);
        let Some(session) = self.chats.sessions.get_mut(session_index) else {
            return false;
        };
        let mut user = Msg::user(raw.to_owned()).at(now_secs());
        user.images = image_refs;
        session.messages.push(user);
        session.messages.push(Msg::assistant("").at(now_secs()));
        session.updated = now_secs();
        let placeholder = session.messages.len() - 1;
        self.run_remote_turn(
            session_id,
            placeholder,
            connect,
            chat,
            raw.to_owned(),
            images.to_vec(),
            None,
        );
        true
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "one start point for sent and followed turns"
    )]
    fn run_remote_turn(
        &mut self,
        session: String,
        message: usize,
        connect: RemoteConnect,
        chat: RemoteChat,
        text: String,
        images: Vec<ImageAttachment>,
        attach: Option<(String, RemoteLink)>,
    ) {
        let (attach, link) = attach.map_or((None, None), |(turn, link)| (Some(turn), Some(link)));
        let answers = attach
            .as_ref()
            .and_then(|turn| self.app.settings_ui.remote.turns.answers.remove(turn))
            .unwrap_or_default();
        let cancel = Arc::new(AtomicBool::new(false));
        let detach = Arc::new(AtomicBool::new(false));
        let meta = Arc::new(Mutex::new(LiveMeta {
            turn: attach.clone(),
            remote_session: chat.remote_session.clone(),
            ..LiveMeta::default()
        }));
        let skip = if attach.is_some() { chat.recorded } else { 0 };
        if attach.is_none() && chat.recorded > 0 {
            self.edit_remote_store(|store| {
                if let Some(chat) = store.chats.get_mut(&session) {
                    chat.recorded = 0;
                }
            });
        }
        let turn_id = self.chat.turn.next_id();
        let approve: ApprovalHook = self
            .approval_hook_for(Owner::Turn(turn_id), HOST_AGENT)
            .unwrap_or_else(|| Arc::new(|_| ApprovalDecision::Deny));
        let job = TurnJob {
            skip,
            connect,
            workspace: chat.workspace.clone(),
            attach,
            link,
            answers,
            text,
            images,
            mode: self.models.mode.as_str(),
            model: chat.model,
            remote_session: chat.remote_session,
            approve,
            cancel: Arc::clone(&cancel),
            detach: Arc::clone(&detach),
            meta: Arc::clone(&meta),
        };
        let (tx, rx) = mpsc::sync_channel::<ChatEvent>(EVENT_QUEUE);
        let language = crate::i18n::current();
        std::thread::spawn(crate::i18n::inherit(move || {
            crate::i18n::set_current(language);
            let last = job.run(&mut |event| {
                let _ = tx.send(event);
            });
            let _ = tx.send(last);
        }));
        self.app.settings_ui.remote.live.push(LiveTurn {
            session: session.clone(),
            host: chat.host,
            meta,
            detach,
        });
        let run = Run::new(Some(rx), cancel, self.ws.cwd.clone(), message);
        self.begin_chat_turn(&session, run, turn_id);
    }

    /// Record what running turns learned, and follow turns left running on a connected host.
    pub(crate) fn poll_remote_turns(&mut self) -> bool {
        let mut updates = Vec::new();
        let mut files = Vec::new();
        let mut offers = Vec::new();
        let mut replays = Vec::new();
        let mut lost = Vec::new();
        let mut ended = Vec::new();
        self.app.settings_ui.remote.live.retain(|live| {
            // The worker dropped its handle: it sent its last event.
            let finished = Arc::strong_count(&live.meta) == 1;
            let mut meta = lock(&live.meta);
            if let Some(done) = meta.replay.take() {
                replays.push((live.session.clone(), done));
            }
            if finished && let Some(turn) = &meta.turn {
                if meta.done {
                    ended.push(turn.clone());
                } else {
                    lost.push((turn.clone(), meta.lost, std::mem::take(&mut meta.answers)));
                }
            }
            let turn = (!meta.done).then(|| meta.turn.clone()).flatten();
            updates.push((
                live.session.clone(),
                turn,
                meta.remote_session.clone(),
                meta.records,
            ));
            files.extend(
                std::mem::take(&mut meta.files)
                    .into_iter()
                    .map(|change| (live.session.clone(), change)),
            );
            if finished && meta.done && meta.changed > 0 {
                offers.push((live.session.clone(), meta.changed));
            }
            !finished
        });
        for turn in ended {
            self.app.settings_ui.remote.turns.forget(&turn);
        }
        for (turn, dropped, answers) in lost {
            if !answers.is_empty() {
                let memory = &mut self.app.settings_ui.remote.turns;
                memory.answers.insert(turn.clone(), answers);
            }
            if dropped {
                self.app.settings_ui.remote.followed.remove(&turn);
                self.app.settings_ui.remote.turns.later(&turn);
            }
        }
        for (session, done) in replays {
            if let Some((index, message)) = self.turn_slot(&session)
                && let Some(msg) = self
                    .chats
                    .sessions
                    .get_mut(index)
                    .and_then(|item| item.messages.get_mut(message))
            {
                *msg = Msg::assistant("").at(msg.timestamp);
            }
            let _ = done.send(());
        }
        for (session, mut change) in files {
            // A file on the host must not read as one on this computer.
            if let Some(chat) = self.remote_chat(&session) {
                change.path = format!("{}:{}", chat.label, change.path);
            }
            self.evidence_file(&session, &change);
        }
        for (session, turn, remote_session, records) in updates {
            let changed = self.remote_chat(&session).is_some_and(|chat| {
                chat.turn != turn
                    || chat.remote_session != remote_session
                    || chat.recorded < records
            });
            if changed {
                self.edit_remote_store(|store| {
                    if let Some(chat) = store.chats.get_mut(&session) {
                        chat.turn = turn;
                        chat.remote_session = remote_session;
                        chat.recorded = chat.recorded.max(records);
                    }
                });
            }
        }
        for (session, count) in offers {
            self.offer_remote_restore(&session, count);
        }
        self.remote_reattach()
    }

    /// Put the files of the chat on screen back to what they held before its latest turn that
    /// changed any: what the computer showing a remote chat asks its host for. The conversation
    /// stays, and the current files are backed up as for any restore.
    ///
    /// # Errors
    /// No turn changed files, or they can no longer be put back; the message says why.
    pub fn undo_latest_turn_files(&mut self) -> Result<String, String> {
        self.checkpoint_commit_stopping();
        let session = self.active_session_id();
        let message = self
            .checkpoint_turns()
            .last()
            .map(|turn| turn.message_index)
            .ok_or_else(|| crate::i18n::tr("state.msg.no_checkpoint_for_that_turn"))?;
        self.chat
            .checkpoints
            .request_message_rewind(&session, message)?;
        if self.confirm_file_rewind() {
            Ok(self.status().to_string())
        } else {
            Err(self.status().to_string())
        }
    }

    /// Say that the host changed files and how to put them back there.
    fn offer_remote_restore(&mut self, session: &str, count: usize) {
        let Some(label) = self.remote_chat(session).map(|chat| chat.label.clone()) else {
            return;
        };
        let text = crate::i18n::tr_args(
            "surfaces.remote.changed_files",
            &[
                ("host", crate::i18n::Arg::Str(&label)),
                ("n", crate::i18n::Arg::Usize(count)),
            ],
        );
        if let Some(chat) = self
            .chats
            .sessions
            .iter_mut()
            .find(|item| item.id == session)
        {
            chat.messages.push(Msg::system(text).at(now_secs()));
            self.save();
        }
    }

    /// Follow one turn a connected host still runs, when no local turn is in the way.
    fn remote_reattach(&mut self) -> bool {
        if self.chat.context.compacting {
            return false;
        }
        if self.app.settings_ui.remote.turns.joining.is_some() {
            return self.remote_join();
        }
        let found = self
            .remote_store()
            .chats
            .iter()
            .find_map(|(session, chat)| {
                let turn = chat.turn.as_ref()?;
                let index = self.remote_host_index(&chat.host)?;
                let connected = self
                    .remote_session(index)
                    .is_some_and(|host| host.status == RemoteStatus::Connected);
                let ready = connected
                    && self.turn_admission(session, None).is_ok()
                    && !self.app.settings_ui.remote.followed.contains(turn)
                    && self.app.settings_ui.remote.turns.due(turn)
                    && !self
                        .app
                        .settings_ui
                        .remote
                        .live
                        .iter()
                        .any(|live| live.session == *session);
                ready.then(|| (session.clone(), turn.clone(), index))
            });
        let Some((session_id, turn, host)) = found else {
            return false;
        };
        // One try at a time; a failed one is repeated later (see `TurnMemory::later`).
        self.app.settings_ui.remote.followed.insert(turn.clone());
        if !self.chats.sessions.iter().any(|item| item.id == session_id) {
            self.edit_remote_store(|store| {
                store.chats.remove(&session_id);
            });
            return false;
        }
        let Some(connect) = self.remote_connect_for(host) else {
            return false;
        };
        let (sender, link) = mpsc::sync_channel(1);
        let language = crate::i18n::current();
        std::thread::spawn(crate::i18n::inherit(move || {
            crate::i18n::set_current(language);
            let _ = sender.send(connect.open(None));
        }));
        self.app.settings_ui.remote.turns.joining = Some(Joining {
            turn,
            session: session_id,
            link,
        });
        false
    }

    /// Once the link to a turn is open, show the turn as running and replay it. The partial
    /// reply on screen stays until the replay reaches it.
    fn remote_join(&mut self) -> bool {
        let Some(joining) = self.app.settings_ui.remote.turns.joining.take() else {
            return false;
        };
        let link = match joining.link.try_recv() {
            Ok(link) => link,
            Err(mpsc::TryRecvError::Empty) => {
                self.app.settings_ui.remote.turns.joining = Some(joining);
                return false;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(String::new()),
        };
        let Joining { turn, session, .. } = joining;
        let Ok(link) = link else {
            self.app.settings_ui.remote.followed.remove(&turn);
            self.app.settings_ui.remote.turns.later(&turn);
            return false;
        };
        let chat = self
            .remote_chat(&session)
            .filter(|chat| chat.turn.as_ref() == Some(&turn))
            .cloned();
        let index = self
            .chats
            .sessions
            .iter()
            .position(|item| item.id == session);
        let connect = chat
            .as_ref()
            .and_then(|chat| self.remote_host_index(&chat.host))
            .and_then(|host| self.remote_connect_for(host));
        let (Some(chat), Some(index), Some(connect), true) = (
            chat,
            index,
            connect,
            self.turn_admission(&session, None).is_ok(),
        ) else {
            self.app.settings_ui.remote.followed.remove(&turn);
            return false;
        };
        let Some(item) = self.chats.sessions.get_mut(index) else {
            return false;
        };
        if item
            .messages
            .last()
            .is_none_or(|last| last.role != lumen_core::session::RoleKind::Assistant)
        {
            item.messages.push(Msg::assistant("").at(now_secs()));
        }
        let message = item.messages.len() - 1;
        self.run_remote_turn(
            session,
            message,
            connect,
            chat,
            String::new(),
            Vec::new(),
            Some((turn, link)),
        );
        true
    }

    /// Leave the turns of `host` running there and drop their connections.
    pub(crate) fn detach_remote_turns(&mut self, host: &HostKey) {
        for live in self
            .app
            .settings_ui
            .remote
            .live
            .iter()
            .filter(|live| live.host == *host)
        {
            live.detach.store(true, Ordering::SeqCst);
        }
    }

    /// Composer lines that would act on this computer in a remote chat; true when handled.
    pub(crate) fn remote_intercept_line(&mut self, raw: &str) -> bool {
        let Some(chat) = self.active_remote_chat().cloned() else {
            return false;
        };
        if raw.starts_with('!') {
            self.status = StatusMessage::error(crate::i18n::tr_with(
                "terminal_browser.remote.no_shell",
                &[("host", &chat.label)],
            ));
            return true;
        }
        let command = raw.split_whitespace().next().unwrap_or("");
        if raw.split_whitespace().eq(RESTORE_LINE.split_whitespace()) {
            let index = self.active_index();
            self.try_host_turn(index, RESTORE_LINE, &[]);
            return true;
        }
        if command != "/diff"
            && command != "/git"
            && crate::slash::is_built_in(command)
            && !CHAT_COMMANDS.contains(&command)
        {
            self.status = StatusMessage::error(crate::i18n::tr_with(
                "terminal_browser.remote.local_command",
                &[("command", &command), ("host", &chat.label)],
            ));
            return true;
        }
        if command == "/diff" || command == "/git" {
            match self.remote_host_index(&chat.host) {
                Some(index) => self.remote_show_changes(index, Some(chat.workspace)),
                None => {
                    self.status =
                        StatusMessage::error(crate::i18n::tr("settings_a.remote.host_gone"));
                }
            }
            return true;
        }
        false
    }
}

#[cfg(test)]
mod cache_relay_tests {
    use super::*;

    #[test]
    fn a_hosts_compaction_and_cache_break_keep_their_names() {
        let row = serde_json::json!({"model": "m", "purpose": "compaction", "output_tokens": 3});
        assert!(matches!(
            usage_of(&row),
            ChatEvent::RoutedUsage {
                purpose: Purpose::Compaction,
                output_tokens: 3,
                ..
            }
        ));
        assert_eq!(break_cause("tools"), Some(CacheBreakCause::ToolsChanged));
        assert_eq!(break_cause("unheard"), None);
    }
}
