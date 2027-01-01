use super::*;

/// What the worker of a running remote turn knows; read by the UI thread.
#[derive(Debug, Default)]
pub(crate) struct LiveMeta {
    pub turn: Option<String>,
    pub remote_session: Option<String>,
    /// The turn ended, or the host says it is gone.
    pub done: bool,
    /// Spend and file records seen in this turn, and how many of them were files.
    pub(super) records: usize,
    pub(super) changed: usize,
    /// Files the host changed that the UI thread has not recorded yet.
    pub(super) files: Vec<FileChange>,
    /// A followed turn is about to repeat its reply: the worker waits here until the partial
    /// one on screen is cleared.
    pub(super) replay: Option<mpsc::SyncSender<()>>,
    pub(super) replayed: bool,
    /// The link dropped and the turn still runs on the host.
    pub(super) lost: bool,
    /// Answers the host did not confirm before the link dropped.
    pub(super) answers: Answers,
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

pub(super) fn lock(meta: &Mutex<LiveMeta>) -> MutexGuard<'_, LiveMeta> {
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

pub(super) fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(crate) fn decision_request(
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
    pub(super) fn drive_asking(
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
                    let holds = |key: &str| message.get(key).and_then(Value::as_bool) == Some(true);
                    request.context.explicit = holds("explicit");
                    request.context.leaves = holds("leaves");
                    request.context.network = holds("network");
                    request.context.reason = message
                        .get("reason")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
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
