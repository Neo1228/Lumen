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
    AgentQuestion, ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalRequest, ChatEvent,
    ImageAttachment, ToolActivity,
};
use serde_json::{Value, json};

use super::store::{HostKey, RemoteChat, RemoteModel};
use super::upload;
use super::{RemoteConnect, RemoteLink, RemoteStatus};
use crate::State;
use crate::approvals::Owner;
use crate::status::StatusMessage;
use crate::turn_machine::Run;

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

fn decision_request(approval: u64, decision: &ApprovalDecision) -> (&'static str, Value) {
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
        let mut events = 0;
        let Ok(id) = self.send(op, params) else {
            return TurnEnd::Lost { events };
        };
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
                    let decision = (hooks.approve)(request);
                    // Stop answers the card with a denial; the `stop` request above ends the turn.
                    if !hooks.cancel.load(Ordering::SeqCst) {
                        let (op, body) = decision_request(approval, &decision);
                        let _ = self.send(op, body);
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

/// Everything a turn's worker needs.
struct TurnJob {
    connect: RemoteConnect,
    workspace: String,
    /// `Some` to follow this turn instead of sending `text`.
    attach: Option<String>,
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
        let mut link = match self.connect.open(workspace.as_deref()) {
            Ok(link) => link,
            Err(err) => return ChatEvent::Error(err.into()),
        };
        let (op, params) = match &self.attach {
            Some(turn) => ("attach", json!({"turn": turn, "from": 0})),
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
        let mut end = self.drive(&mut link, op, params, emit);
        // One quiet reconnect: the turn outlives the connection that started it.
        if let TurnEnd::Lost { events } = end {
            let turn = lock(&self.meta).turn.clone();
            if let Some(turn) = turn
                && let Ok(mut again) = self.connect.open(None)
            {
                let params = json!({"turn": turn, "from": events});
                end = self.drive(&mut again, "attach", params, emit);
                link = again;
            }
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
    ) -> TurnEnd {
        let meta = Arc::clone(&self.meta);
        let approve = Arc::clone(&self.approve);
        link.drive_turn(
            op,
            params,
            &mut TurnHooks {
                approve: &move |request| approve(request),
                cancel: &self.cancel,
                detach: &self.detach,
                emit,
                started: &mut |turn, session| {
                    let mut meta = lock(&meta);
                    meta.turn = Some(turn.to_owned());
                    meta.remote_session = Some(session.to_owned());
                },
            },
        )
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
        let Some(session) = self.sessions.get_mut(index) else {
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
        let session_id = self.sessions.get(session_index)?.id.clone();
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
        let Some(session) = self.sessions.get_mut(session_index) else {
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
        attach: Option<String>,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        let detach = Arc::new(AtomicBool::new(false));
        let meta = Arc::new(Mutex::new(LiveMeta {
            turn: attach.clone(),
            remote_session: chat.remote_session.clone(),
            done: false,
        }));
        let turn_id = self.turn.next_id();
        let approve: ApprovalHook = self
            .approval_hook_for(Owner::Turn(turn_id), HOST_AGENT)
            .unwrap_or_else(|| Arc::new(|_| ApprovalDecision::Deny));
        let job = TurnJob {
            connect,
            workspace: chat.workspace.clone(),
            attach,
            text,
            images,
            mode: self.mode.as_str(),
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
        self.settings_ui.remote.live.push(LiveTurn {
            session: session.clone(),
            host: chat.host,
            meta,
            detach,
        });
        let run = Run::new(Some(rx), cancel, self.cwd.clone(), message);
        self.begin_chat_turn(&session, run, turn_id);
    }

    /// Record what running turns learned, and follow turns left running on a connected host.
    pub(crate) fn poll_remote_turns(&mut self) -> bool {
        let mut updates = Vec::new();
        self.settings_ui.remote.live.retain(|live| {
            // The worker dropped its handle: it sent its last event.
            let finished = Arc::strong_count(&live.meta) == 1;
            let meta = lock(&live.meta);
            let turn = (!meta.done).then(|| meta.turn.clone()).flatten();
            updates.push((live.session.clone(), turn, meta.remote_session.clone()));
            !finished
        });
        for (session, turn, remote_session) in updates {
            let changed = self
                .remote_chat(&session)
                .is_some_and(|chat| chat.turn != turn || chat.remote_session != remote_session);
            if changed {
                self.edit_remote_store(|store| {
                    if let Some(chat) = store.chats.get_mut(&session) {
                        chat.turn = turn;
                        chat.remote_session = remote_session;
                    }
                });
            }
        }
        self.remote_reattach()
    }

    /// Follow one turn a connected host still runs, when no local turn is in the way.
    fn remote_reattach(&mut self) -> bool {
        if self.context.compacting {
            return false;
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
                    && !self.settings_ui.remote.followed.contains(turn)
                    && !self
                        .settings_ui
                        .remote
                        .live
                        .iter()
                        .any(|live| live.session == *session);
                ready.then(|| (session.clone(), chat.clone(), turn.clone(), index))
            });
        let Some((session_id, chat, turn, host)) = found else {
            return false;
        };
        // Once per connection: a host that cannot answer is not asked again every tick.
        self.settings_ui.remote.followed.insert(turn.clone());
        let Some(session_index) = self.sessions.iter().position(|item| item.id == session_id)
        else {
            self.edit_remote_store(|store| {
                store.chats.remove(&session_id);
            });
            return false;
        };
        let Some(connect) = self.remote_connect_for(host) else {
            return false;
        };
        let Some(session) = self.sessions.get_mut(session_index) else {
            return false;
        };
        // The replay starts from the beginning of the turn, so the partial answer is redrawn.
        match session.messages.last_mut() {
            Some(last) if last.role == lumen_core::session::RoleKind::Assistant => {
                let timestamp = last.timestamp;
                *last = Msg::assistant("").at(timestamp);
            }
            _ => session.messages.push(Msg::assistant("").at(now_secs())),
        }
        let message = session.messages.len() - 1;
        self.run_remote_turn(
            session_id,
            message,
            connect,
            chat,
            String::new(),
            Vec::new(),
            Some(turn),
        );
        true
    }

    /// Leave the turns of `host` running there and drop their connections.
    pub(crate) fn detach_remote_turns(&mut self, host: &HostKey) {
        for live in self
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
