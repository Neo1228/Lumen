use super::*;

pub(super) fn flush_thought(thought: &mut String, hooks: &mut TurnHooks<'_>) {
    if !thought.is_empty() {
        (hooks.emit)(ChatEvent::Thought(std::mem::take(thought)));
    }
}

/// A response without streamed events (a slash command, or an older host) carries its messages.
pub(super) fn emit_reply_messages(response: &Value, hooks: &mut TurnHooks<'_>) {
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
pub(super) const CHAT_COMMANDS: &[&str] = &[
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
    "/permission",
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

pub(super) fn count_of(message: &Value, key: &str) -> u64 {
    message.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// A host's usage or cache-miss record, its cache writes first as a local provider sends them.
pub(super) fn emit_spend(event: &str, message: &Value, hooks: &mut TurnHooks<'_>) {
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

pub(super) fn break_cause(name: &str) -> Option<CacheBreakCause> {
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

pub(super) fn usage_of(message: &Value) -> ChatEvent {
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
pub(super) struct TurnJob {
    /// Records of a followed turn that were already taken in.
    pub(super) skip: usize,
    pub(super) connect: RemoteConnect,
    pub(super) workspace: String,
    /// `Some` to follow this turn instead of sending `text`.
    pub(super) attach: Option<String>,
    /// The connection to follow it on, opened before the turn showed as running.
    pub(super) link: Option<RemoteLink>,
    /// Answers an earlier connection could not confirm.
    pub(super) answers: Answers,
    pub(super) text: String,
    pub(super) images: Vec<ImageAttachment>,
    /// Plan, build or full, as selected here.
    pub(super) mode: &'static str,
    pub(super) model: Option<RemoteModel>,
    pub(super) remote_session: Option<String>,
    pub(super) approve: ApprovalHook,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) detach: Arc<AtomicBool>,
    pub(super) meta: Arc<Mutex<LiveMeta>>,
}

impl TurnJob {
    /// Run the turn to its end and return its last event.
    pub(super) fn run(mut self, emit: &mut dyn FnMut(ChatEvent)) -> ChatEvent {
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
            |key: &str| ChatEvent::Error(lumen_i18n::tr_with(key, &[("host", &host)]).into());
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
            TurnEnd::Lost { .. } => ChatEvent::Error(
                super::super::classify_ssh_error(&link.stderr_text(), &host).into(),
            ),
        }
    }

    pub(super) fn drive(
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
    pub(super) fn clear_before_replay(&self) {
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
