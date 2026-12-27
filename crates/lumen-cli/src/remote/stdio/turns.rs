//! Agent turns of the stdio protocol: streaming events, approvals, and the per-turn log that
//! lets another connection follow a turn whose client went away.
//!
//! `<data dir>/remote-turns/<turn>.jsonl` holds the events (the last one is `done` with the
//! response), `<turn>.beat` is rewritten while the process that runs the turn lives, and
//! `<turn>.ctl` receives the `approve`, `deny` and `stop` requests of a following connection.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lumen_core::session::{Msg, RoleKind};
use lumen_provider::{ApprovalDecision, ApprovalKind};
use lumen_state::State;
use serde_json::{Value, json};

use super::Output;

/// Most messages returned by one response.
const MAX_RETURNED_MESSAGES: usize = 32;
/// Longest message text returned by one response.
const MAX_MESSAGE_CHARS: usize = 64 * 1024;
/// Longest tool output sent with a tool event.
const MAX_TOOL_CHARS: usize = 8 * 1024;
/// How often the runner of a turn says it is alive.
const BEAT_EVERY: Duration = Duration::from_millis(500);
/// A turn without a beat for this long has no runner any more.
const BEAT_STALE: Duration = Duration::from_secs(10);
/// Turn logs older than this are removed when a session starts.
const KEEP_LOGS: Duration = Duration::from_secs(24 * 60 * 60);

pub(super) fn turn_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("remote-turns")
}

pub(super) fn sweep_old(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > KEEP_LOGS);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub(super) fn message_count(state: &State) -> usize {
    state
        .active_session()
        .map(|session| session.messages.len())
        .unwrap_or(0)
}

fn message_json(msg: &Msg) -> Value {
    let role = match msg.role {
        RoleKind::User => "user",
        RoleKind::Assistant => "assistant",
        RoleKind::System => "system",
    };
    let text: String = msg.text.chars().take(MAX_MESSAGE_CHARS).collect();
    json!({"role": role, "text": text, "error": msg.error})
}

pub(super) fn messages_since(state: &State, before: usize) -> Vec<Value> {
    let Some(session) = state.active_session() else {
        return Vec::new();
    };
    let total = session.messages.len();
    let start = before.min(total);
    let start = start.max(total.saturating_sub(MAX_RETURNED_MESSAGES));
    session
        .messages
        .iter()
        .skip(start)
        .map(message_json)
        .collect()
}

/// Messages of the latest turn: everything after its user prompt.
fn latest_reply(state: &State) -> Vec<Value> {
    let Some(session) = state.active_session() else {
        return Vec::new();
    };
    let after = session
        .messages
        .iter()
        .rposition(|msg| msg.role == RoleKind::User)
        .map_or(0, |index| index + 1);
    messages_since(state, after)
}

/// Apply an `approve` or `deny` request: `always` remembers the choice, `hunks` approves part of
/// an edit, `answers` replies to the agent's questions and `reason` tells the agent why it was
/// refused.
pub(super) fn decide(state: &mut State, request: &Value) -> Result<(), String> {
    let approval = request
        .get("approval")
        .and_then(Value::as_u64)
        .ok_or_else(|| "approval is required".to_owned())?;
    let decision = if request.get("op").and_then(Value::as_str) == Some("approve") {
        if let Some(answers) = request.get("answers") {
            ApprovalDecision::Answers(
                serde_json::from_value(answers.clone()).map_err(|err| format!("answers: {err}"))?,
            )
        } else if let Some(hunks) = request.get("hunks").and_then(Value::as_array) {
            ApprovalDecision::ApproveHunks(
                hunks
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            )
        } else if request.get("always").and_then(Value::as_bool) == Some(true) {
            ApprovalDecision::ApproveAlways
        } else {
            ApprovalDecision::Approve
        }
    } else {
        match request.get("reason").and_then(Value::as_str) {
            Some(reason) => ApprovalDecision::DenyWith(reason.to_owned()),
            None => ApprovalDecision::Deny,
        }
    };
    state.decide_approval(approval, decision);
    Ok(())
}

fn new_turn_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    format!("{millis:x}-{:x}", std::process::id())
}

fn valid_turn_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

fn paths(dir: &Path, id: &str) -> (PathBuf, PathBuf, PathBuf) {
    (
        dir.join(format!("{id}.jsonl")),
        dir.join(format!("{id}.beat")),
        dir.join(format!("{id}.ctl")),
    )
}

fn is_alive(beat: &Path) -> bool {
    std::fs::metadata(beat)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_none_or(|age| age < BEAT_STALE)
        && beat.is_file()
}

/// Every turn with a log: its session, and whether it still runs or has finished.
pub(super) fn list(dir: &Path) -> Value {
    let mut turns = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(id) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(".jsonl"))
            else {
                continue;
            };
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let mut events = text
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok());
            let session = events
                .find(|event| event.get("event").and_then(Value::as_str) == Some("started"))
                .and_then(|event| event.get("session").cloned())
                .unwrap_or(Value::Null);
            let done =
                events.any(|event| event.get("event").and_then(Value::as_str) == Some("done"));
            let (_, beat, _) = paths(dir, id);
            turns.push(json!({
                "turn": id,
                "session": session,
                "done": done,
                "running": !done && is_alive(&beat),
            }));
        }
    }
    json!({"turns": turns})
}

/// What the streaming message looked like when it was last sent.
#[derive(Default)]
struct Sent {
    text: String,
    thought: String,
    tools: Vec<(String, String, String, String)>,
    approvals: BTreeSet<u64>,
}

/// A turn this process runs.
pub(super) struct Turn {
    request_id: Value,
    id: String,
    session: String,
    stream: bool,
    log: Option<std::fs::File>,
    beat: PathBuf,
    control: PathBuf,
    control_read: usize,
    last_beat: Instant,
    sent: Sent,
}

impl Turn {
    pub(super) fn start(
        dir: &Path,
        state: &State,
        request_id: Value,
        stream: bool,
        out: &mut Output<'_>,
    ) -> Self {
        let id = new_turn_id();
        let (log_path, beat, control) = paths(dir, &id);
        let _ = lumen_core::fsutil::ensure_private_dir(dir);
        let _ = std::fs::write(&beat, "");
        let log = std::fs::File::create(&log_path).ok();
        let session = state
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let mut turn = Self {
            request_id,
            id: id.clone(),
            session: session.clone(),
            stream,
            log,
            beat,
            control,
            control_read: 0,
            last_beat: Instant::now(),
            sent: Sent::default(),
        };
        turn.emit(
            json!({"event": "started", "turn": id, "session": session}),
            out,
        );
        turn
    }

    /// Log an event, and send it when the client asked for a stream.
    fn emit(&mut self, event: Value, out: &mut Output<'_>) {
        if let Some(log) = self.log.as_mut() {
            let _ = writeln!(log, "{event}");
            let _ = log.flush();
        }
        if self.stream
            && let Value::Object(mut fields) = event
        {
            fields.insert("id".to_owned(), self.request_id.clone());
            out.send(&Value::Object(fields));
        }
    }

    /// Advance the turn. `Some` is the response, once the turn ended.
    pub(super) fn pump(
        &mut self,
        state: &mut State,
        out: &mut Output<'_>,
    ) -> Option<(Value, Result<Value, String>)> {
        state.tick();
        self.apply_control(state);
        self.forward(state, out);
        if self.last_beat.elapsed() >= BEAT_EVERY {
            self.last_beat = Instant::now();
            let _ = std::fs::write(&self.beat, "");
        }
        // A stopped turn is over for the client only once the next prompt would be accepted.
        if state.ready_for_turn() && state.active_agents() == 0 && !state.has_pending_io() {
            state.tick();
            return Some(self.finish(state, out));
        }
        None
    }

    fn apply_control(&mut self, state: &mut State) {
        let Ok(text) = std::fs::read_to_string(&self.control) else {
            return;
        };
        // Only whole lines: a follower may be halfway through writing one.
        let complete: Vec<&str> = text
            .split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
            .collect();
        for line in complete.iter().skip(self.control_read) {
            let Ok(request) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            match request.get("op").and_then(Value::as_str) {
                Some("approve" | "deny") => {
                    let _ = decide(state, &request);
                }
                Some("stop") => state.stop(),
                _ => {}
            }
        }
        self.control_read = complete.len();
    }

    /// Send what the streaming message and the approval queue gained.
    fn forward(&mut self, state: &State, out: &mut Output<'_>) {
        let mut events = Vec::new();
        // A failed turn writes the provider's error into the message; the response carries it.
        let streaming = state.turn_failure().is_none();
        if streaming
            && let Some(msg) = state.active_session().and_then(|session| {
                session
                    .messages
                    .iter()
                    .rev()
                    .find(|msg| msg.role == RoleKind::Assistant)
            })
        {
            if let Some(delta) = msg.thought.strip_prefix(self.sent.thought.as_str())
                && !delta.is_empty()
            {
                events.push(json!({"event": "thought", "text": delta}));
                self.sent.thought.clone_from(&msg.thought);
            }
            if let Some(delta) = msg.text.strip_prefix(self.sent.text.as_str())
                && !delta.is_empty()
            {
                events.push(json!({"event": "delta", "text": delta}));
                self.sent.text.clone_from(&msg.text);
            }
            for (index, tool) in msg.tools.iter().enumerate() {
                let now = (
                    tool.name.clone(),
                    tool.detail.clone(),
                    tool.status.clone(),
                    tool.result.chars().take(MAX_TOOL_CHARS).collect::<String>(),
                );
                if self.sent.tools.get(index) == Some(&now) {
                    continue;
                }
                events.push(json!({
                    "event": "tool",
                    "call": tool.id,
                    "parent": tool.parent,
                    "name": now.0,
                    "detail": now.1,
                    "status": now.2,
                    "result": now.3,
                }));
                if index < self.sent.tools.len() {
                    self.sent.tools[index] = now;
                } else {
                    self.sent.tools.push(now);
                }
            }
        }
        let pending = state.pending_approvals();
        for approval in &pending {
            if self.sent.approvals.insert(approval.id) {
                let extra = state.approval_extra(approval.id);
                let questions = state.approval_questions(approval.id);
                let plan = match &extra.kind {
                    ApprovalKind::PlanReview { markdown } => Some(markdown.as_str()),
                    _ => None,
                };
                events.push(json!({
                    "event": "approval",
                    "approval": approval.id,
                    "tool": approval.tool,
                    "detail": approval.detail,
                    "subagent": extra.context.subagent.as_ref().map(|who| &who.label),
                    "preview": approval.preview,
                    "questions": (!questions.is_empty()).then_some(questions),
                    "plan": plan,
                    "step": state.approval_step(approval.id),
                    "always_label": extra.always_label,
                }));
            }
        }
        let closed: Vec<u64> = self
            .sent
            .approvals
            .iter()
            .copied()
            .filter(|id| !pending.iter().any(|approval| approval.id == *id))
            .collect();
        for id in closed {
            self.sent.approvals.remove(&id);
            events.push(json!({"event": "approval_closed", "approval": id}));
        }
        for event in events {
            self.emit(event, out);
        }
    }

    /// The response of this turn, logged as its last event.
    pub(super) fn finish(
        &mut self,
        state: &mut State,
        out: &mut Output<'_>,
    ) -> (Value, Result<Value, String>) {
        self.forward(state, out);
        let failure = state.turn_failure().map(str::to_owned);
        let response = json!({
            "messages": latest_reply(state),
            "busy": state.busy(),
            "status": state.status().to_string(),
            "failed": failure.is_some(),
            "error": failure,
            "session": self.session,
            "turn": self.id,
        });
        if let Some(log) = self.log.as_mut() {
            let _ = writeln!(log, "{}", json!({"event": "done", "response": response}));
            let _ = log.flush();
        }
        let _ = std::fs::remove_file(&self.control);
        let _ = std::fs::remove_file(&self.beat);
        (self.request_id.clone(), Ok(response))
    }
}

/// A turn another process runs, replayed from its log.
pub(super) struct Follow {
    pub(super) id: Value,
    log: PathBuf,
    beat: PathBuf,
    control: PathBuf,
    next: u64,
}

impl Follow {
    pub(super) fn open(dir: &Path, turn: &str, from: u64, id: Value) -> Result<Self, String> {
        if !valid_turn_id(turn) {
            return Err("no such turn".to_owned());
        }
        let (log, beat, control) = paths(dir, turn);
        if !log.is_file() {
            return Err("no such turn".to_owned());
        }
        Ok(Self {
            id,
            log,
            beat,
            control,
            next: from,
        })
    }

    /// Hand a request to the process that runs the turn.
    pub(super) fn control(&self, request: &Value) -> Result<(), String> {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.control)
            .and_then(|mut file| file.write_all(format!("{request}\n").as_bytes()))
            .map_err(|err| format!("could not reach the turn: {err}"))
    }

    /// Replay new log lines. `Some` is the response: the turn ended, or its runner died.
    pub(super) fn pump(&mut self, out: &mut Output<'_>) -> Option<Result<Value, String>> {
        // Read the liveness first: a turn that finishes in between still has its `done` line.
        let alive = is_alive(&self.beat);
        let text = std::fs::read_to_string(&self.log).unwrap_or_default();
        let skip = usize::try_from(self.next).unwrap_or(usize::MAX);
        for line in text
            .split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
            .skip(skip)
        {
            self.next += 1;
            let Ok(mut event) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if event.get("event").and_then(Value::as_str) == Some("done") {
                return Some(Ok(event
                    .get_mut("response")
                    .map(Value::take)
                    .unwrap_or_default()));
            }
            if let Value::Object(fields) = &mut event {
                fields.insert("id".to_owned(), self.id.clone());
            }
            out.send(&event);
        }
        if alive {
            None
        } else {
            Some(Err("the turn stopped without finishing".to_owned()))
        }
    }
}
