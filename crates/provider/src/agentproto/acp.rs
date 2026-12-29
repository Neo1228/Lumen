//! Agent Client Protocol client (JSON-RPC 2.0 over stdio).
//!
//! Spec: <https://agentclientprotocol.com> (protocol version 1). One call to [`run_with`] is one turn:
//! `initialize`, `session/new` (or `session/resume` / `session/load` when the host stored a
//! session id), `session/prompt`, streamed `session/update` notifications, then teardown.
//! The client answers `session/request_permission`, `fs/read_text_file`, `fs/write_text_file`,
//! `terminal/*` and `elicitation/create`.
//!
//! An agent may be held by a host that outlives the app ([`super::hosted`]): closing the app then
//! leaves the turn running, and [`send_acp`] with a reattaching [`HostLink`] rebuilds it from
//! the kept lines and answers what the agent still waits for.

mod hosted_turn;
mod subagents;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use lumen_common::ToolStatus;
use lumen_common::text_encoding;
use serde_json::{Value, json};

use super::acp_host::{self, Terminals};
use super::acp_quirks::{self, Quirks};
use super::ask;
use super::hosted::{HostLink, HostedEvent};
use super::rpc::{self, Builder, INVALID_PARAMS, METHOD_NOT_FOUND, Rpc, RpcError};
use super::wire::{Inbox, Wire};
use super::{CANCEL_GRACE, HANDSHAKE_TIMEOUT, TICK};
use crate::config::{DETAIL_TEXT_CHARS, ERROR_TEXT_CHARS, build_prompt, truncate_chars};
use crate::decide::{Decision, NO_APPROVER, decide};
use crate::emit::{cancelled, fail};
use crate::native::gate::{self, ExternalCall, Gates};
use crate::openai::MAX_RESPONSE_BYTES;
use crate::types::{
    AgentQuestion, AgentSession, ApprovalContext, ApprovalDecision, ApprovalKind, ApprovalRequest,
    ChatEvent, ChatRequest, FileChange, HarnessMode, ProviderError, ToolActivity,
};
use lumen_workspace::hook_gate::Verdict;
use lumen_workspace::tool_pipeline::{Outcome, Pipeline};

const PROTOCOL_VERSION: u64 = 1;
const PROMPT_HISTORY: usize = 12;
/// Tool calls remembered while a turn runs.
const MAX_TRACKED_TOOLS: usize = 512;
/// Most bytes of tool output kept in a card.
const RESULT_CHARS: usize = 2_000;

/// How to start one ACP agent.
#[derive(Clone)]
pub(crate) struct AcpAgent {
    pub label: String,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// What this agent does differently from the protocol's plain path.
    pub quirks: Quirks,
}

impl std::fmt::Debug for AcpAgent {
    /// `env` may hold API keys: only the names are printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.env.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("AcpAgent")
            .field("label", &self.label)
            .field("command", &self.command)
            .field("env", &names)
            .finish_non_exhaustive()
    }
}

/// Start the agent and run one turn.
pub(crate) fn send_acp(
    agent: &AcpAgent,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let slot = request.agent_session.as_deref();
    let link = slot.and_then(AgentSession::host);
    // The agent already runs the turn: it was checked when it was started.
    if let Some((slot, link)) = slot.zip(link.as_ref())
        && link.reattach
    {
        return hosted_turn::rejoin(agent, slot, link, request, emit);
    }
    if let Err(why) = super::pinned::verify(&agent.label, &agent.command, request) {
        return fail(emit, ProviderError::Other(why));
    }
    let mut cmd = lumen_common::proc::command(lumen_common::host::program(&agent.command));
    cmd.args(launch_args(agent, request))
        .current_dir(&request.cwd);
    for (key, value) in agent.quirks.env {
        cmd.env(key, value);
    }
    for (key, value) in &agent.env {
        cmd.env(key, value);
    }
    let hosted = slot
        .zip(link)
        .and_then(|(slot, link)| hosted_turn::start(slot, &link, &mut cmd, &request.cwd));
    let wire = match hosted.map_or_else(|| Wire::spawn(cmd), Ok) {
        Ok(wire) => wire,
        Err(err) => return fail(emit, err),
    };
    let env_set = |name: &str| env_set(agent, name);
    run_with(wire, &agent.label, agent.quirks, &env_set, request, emit)
}

/// Whether gate hooks or the administrator's rules have to see the agent's calls before they
/// run. The agent is then kept asking in every mode, and Lumen answers for the unattended ones.
fn keeps_asking(gates: &Gates, mode: HarnessMode) -> bool {
    mode != HarnessMode::Plan
        && (gates.screens_calls() || lumen_common::admin_policy::current().restricts_tools())
}

/// The arguments the agent is started with: full access is not granted on the command line when
/// its calls have to be screened.
pub(super) fn launch_args(agent: &AcpAgent, request: &ChatRequest) -> Vec<String> {
    let mode = if keeps_asking(&Gates::for_turn(request), request.mode) {
        HarnessMode::Build
    } else {
        request.mode
    };
    agent.quirks.args_for(&agent.args, mode)
}

/// The session mode to switch to when the current one approves calls by itself: `Some(None)` when
/// the agent offers none that asks.
fn asking_mode(session: &Value) -> Option<Option<String>> {
    const UNATTENDED: [&str; 7] = [
        "bypass",
        "yolo",
        "full",
        "accept",
        "autoedit",
        "auto_edit",
        "auto-edit",
    ];
    let unattended = |id: &str| {
        let id = id.to_ascii_lowercase();
        id == "auto" || UNATTENDED.iter().any(|needle| id.contains(needle))
    };
    let current = session.pointer("/modes/currentModeId")?.as_str()?;
    if !unattended(current) {
        return None;
    }
    let ids: Vec<&str> = session
        .pointer("/modes/availableModes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|mode| mode.get("id").and_then(Value::as_str))
        .collect();
    // `ask` comes last: some agents use it for a read-only question mode.
    let named = ["default", "normal", "ask"]
        .iter()
        .find_map(|wanted| ids.iter().find(|id| id.eq_ignore_ascii_case(wanted)));
    let other = ids.iter().find(|id| {
        let lower = id.to_ascii_lowercase();
        !unattended(&lower) && !lower.contains("plan") && !lower.contains("read")
    });
    Some(named.or(other).map(|id| (*id).to_string()))
}

/// The files a tool call says it touches: its raw input, its locations and its diffs.
fn call_files(call: &Value) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let mut add = |value: Option<&Value>| {
        if let Some(path) = value.and_then(Value::as_str)
            && !path.trim().is_empty()
            && !files.iter().any(|known| known == path)
        {
            files.push(path.to_string());
        }
    };
    let input = call.get("rawInput");
    for key in ["path", "file_path", "filePath", "abs_path"] {
        add(input.and_then(|input| input.get(key)));
    }
    for item in input
        .and_then(|input| input.get("paths"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        add(Some(item));
    }
    for list in ["locations", "content"] {
        for item in call
            .get(list)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            add(item.get("path"));
        }
    }
    files
}

/// The command a call's raw input runs, as one line.
fn raw_command(input: &Value) -> Option<String> {
    match input.get("command")? {
        Value::String(command) => Some(command.clone()),
        Value::Array(words) => Some(
            words
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    }
}

/// The name the gate rules know a call by: its kind where the protocol gives one that changes
/// something, since agents name these tools each their own way.
fn gate_name<'a>(kind: &str, command: Option<&str>, name: &'a str) -> &'a str {
    match kind {
        "execute" => "run_command",
        _ if command.is_some() => "run_command",
        "edit" => "edit",
        "delete" => "delete",
        "move" => "move",
        _ => name,
    }
}

/// Whether the environment the agent is started with sets `name`.
fn env_set(agent: &AcpAgent, name: &str) -> bool {
    agent
        .env
        .iter()
        .any(|(key, value)| key == name && !value.trim().is_empty())
        || lumen_common::proc::login_env::var(name).is_ok_and(|value| !value.trim().is_empty())
}

/// What the agent said it supports in `initialize`.
#[derive(Clone, Debug, Default)]
struct AgentCaps {
    load_session: bool,
    resume: bool,
    /// `session/new` accepts `additionalDirectories`.
    additional_directories: bool,
    image: bool,
    auth_methods: Vec<String>,
}

fn parse_caps(result: &Value) -> AgentCaps {
    let caps = result.get("agentCapabilities").unwrap_or(&Value::Null);
    AgentCaps {
        load_session: caps
            .get("loadSession")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        resume: caps
            .pointer("/sessionCapabilities/resume")
            .is_some_and(|v| !v.is_null()),
        additional_directories: caps
            .pointer("/sessionCapabilities/additionalDirectories")
            .is_some_and(|v| !v.is_null()),
        image: caps
            .pointer("/promptCapabilities/image")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        auth_methods: result
            .get("authMethods")
            .and_then(Value::as_array)
            .map(|methods| {
                methods
                    .iter()
                    .filter(|method| {
                        matches!(
                            method.get("type").and_then(Value::as_str),
                            None | Some("agent")
                        )
                    })
                    .filter_map(|method| method.get("id").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

fn client_capabilities() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "clientCapabilities": {
            "fs": {"readTextFile": true, "writeTextFile": true},
            "terminal": true,
            "elicitation": {"form": {}},
        },
        "clientInfo": {"name": "lumen", "title": "Lumen", "version": env!("CARGO_PKG_VERSION")},
    })
}

/// Chat-card name for an ACP tool kind.
fn tool_name(kind: &str, name: Option<&str>) -> String {
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        return name.to_string();
    }
    match kind {
        "read" => "read_file",
        "edit" => "edit",
        "delete" => "delete",
        "move" => "move",
        "search" => "search_files",
        "execute" => "run_command",
        "think" => "think",
        "fetch" => "web_fetch",
        "switch_mode" => "switch_mode",
        _ => "tool",
    }
    .to_string()
}

fn status_of(raw: &str) -> ToolStatus {
    match raw {
        "completed" => ToolStatus::Done,
        "failed" => ToolStatus::Error,
        _ => ToolStatus::Running,
    }
}

#[derive(Clone, Debug)]
struct ToolNote {
    name: String,
    detail: String,
    kind: String,
    /// The call whose subagent made this one; empty for the main agent.
    parent: String,
    /// Terminal ids embedded in the call, whose output becomes the result.
    result: String,
    /// What the agent sent as the call's input.
    input: Value,
    /// The files the call says it touches.
    files: Vec<String>,
}

/// A user decision the driver is waiting for.
enum PendingAsk {
    Permission {
        rpc_id: Value,
        options: Vec<(String, String)>,
        kind: String,
        subject: Option<String>,
        plan: bool,
    },
    Elicitation {
        rpc_id: Value,
        schema: Value,
        questions: Vec<AgentQuestion>,
    },
    HostWrite {
        rpc_id: Value,
        path: PathBuf,
        before: Option<Vec<u8>>,
        content: String,
        preview: crate::types::ApprovalPreview,
    },
    HostTerminal {
        rpc_id: Value,
        params: Value,
    },
}

enum CallErr {
    Rpc(RpcError),
    Fatal(ProviderError),
}

impl From<ProviderError> for CallErr {
    fn from(err: ProviderError) -> Self {
        Self::Fatal(err)
    }
}

struct Turn<'a> {
    wire: Wire,
    label: String,
    emit: &'a mut dyn FnMut(ChatEvent),
    quirks: Quirks,
    env_set: &'a dyn Fn(&str) -> bool,
    builder: Builder,
    next_id: u64,
    request: &'a ChatRequest,
    session_id: Option<String>,
    text: String,
    tools: HashMap<String, ToolNote>,
    /// What each subagent is saying, by the call that runs it.
    said: HashMap<String, subagents::Said>,
    /// The tool calls the agent asked permission for.
    asked_calls: HashSet<String>,
    asks: HashMap<u64, PendingAsk>,
    next_token: u64,
    terminals: Terminals,
    waiters: Vec<(Value, String)>,
    /// Tool kinds the user chose "always" for this turn.
    allowed_kinds: HashSet<String>,
    /// Single approvals of a permission request, each good for the one fs/terminal call that
    /// follows: the kind and, when the request named it, the command or file approved.
    granted: Vec<(String, Option<String>)>,
    written: HashSet<PathBuf>,
    cancel_at: Option<Instant>,
    replaying: bool,
    used: u64,
    /// Cumulative session cost the agent last reported (it counts the whole session).
    cost: Option<f64>,
    /// The turn continues a stored session, so earlier turns' cost is already counted.
    resumed: bool,
    saw_usage: bool,
    session_info: Value,
    /// The app is closing and the host keeps the agent: nothing more is said to it.
    left: bool,
    pipeline: Pipeline,
    /// Gate hooks or the administrator's rules screen calls: the agent is kept asking.
    screens: bool,
    /// Gate hooks are among them: a call they cannot check goes to a person.
    gated: bool,
    /// Kept lines of an earlier run are being read again: nothing is run for them.
    history: bool,
    /// The command of each terminal whose end has not been checked yet.
    commands: HashMap<String, String>,
}

/// Run one turn over `wire`.
#[cfg(test)]
pub(crate) fn run(
    wire: Wire,
    label: &str,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    run_with(wire, label, Quirks::NONE, &|_| false, request, emit)
}

/// Run one turn with the agent's quirks and a lookup of the environment its launch sees.
pub(crate) fn run_with(
    wire: Wire,
    label: &str,
    quirks: Quirks,
    env_set: &dyn Fn(&str) -> bool,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    run_turn(wire, label, quirks, env_set, request, emit, None)
}

/// [`run_with`], or with `history` the rest of a turn an earlier run of the app started.
fn run_turn(
    wire: Wire,
    label: &str,
    quirks: Quirks,
    env_set: &dyn Fn(&str) -> bool,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
    history: Option<hosted_turn::History>,
) -> Result<(), ProviderError> {
    let gates = Gates::for_turn(request);
    let mut turn = Turn {
        pipeline: gates.pipeline(request, &request.provider),
        screens: keeps_asking(&gates, request.mode),
        gated: request.mode != HarnessMode::Plan && gates.screens_calls(),
        history: false,
        commands: HashMap::new(),
        wire,
        label: label.to_string(),
        quirks,
        env_set,
        emit,
        builder: Builder { versioned: true },
        next_id: 0,
        request,
        session_id: None,
        text: String::new(),
        tools: HashMap::new(),
        said: HashMap::new(),
        asks: HashMap::new(),
        asked_calls: HashSet::new(),
        next_token: 0,
        terminals: Terminals::default(),
        waiters: Vec::new(),
        allowed_kinds: HashSet::new(),
        granted: Vec::new(),
        written: HashSet::new(),
        cancel_at: None,
        replaying: false,
        used: 0,
        cost: None,
        resumed: false,
        saw_usage: false,
        session_info: Value::Null,
        left: false,
    };
    let outcome = match history {
        Some(history) => turn.resume_history(history),
        None => turn.drive(),
    };
    turn.terminals.kill_all();
    // A connection that broke while the app was closing is not the agent's failure.
    if turn.left || (outcome.is_err() && turn.leaving()) {
        turn.wire.leave();
        return Ok(());
    }
    if let Some(slot) = &request.agent_session {
        slot.set_held(false);
    }
    turn.wire.kill();
    match outcome {
        Ok(()) => Ok(()),
        Err(ProviderError::Cancelled) => cancelled(turn.emit),
        Err(err) => fail(turn.emit, err),
    }
}

/// The models `session/new` lists, for the model picker.
fn report_session_models(provider: &str, session: &Value) {
    let models = session
        .pointer("/models/availableModels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|model| {
            let id = model.get("modelId").and_then(Value::as_str)?;
            let label = model.get("name").and_then(Value::as_str).unwrap_or(id);
            crate::discovery::is_model_id(id).then(|| crate::discovery::CliModel {
                id: id.to_string(),
                label: truncate_chars(label, 80),
                efforts: Vec::new(),
            })
        })
        .collect();
    crate::discovery::report_models(provider, models);
}

impl Turn<'_> {
    fn emit(&mut self, event: ChatEvent) {
        (self.emit)(event);
    }

    fn drive(&mut self) -> Result<(), ProviderError> {
        let init = self
            .call_fatal("initialize", client_capabilities())
            .map_err(|err| self.annotate(err))?;
        let caps = parse_caps(&init);
        let (session_id, resumed) = self.open_session(&caps)?;
        self.resumed = resumed;
        self.session_id = Some(session_id.clone());
        if let Some(slot) = &self.request.agent_session {
            slot.set_id(Some(session_id.clone()));
        }
        self.apply_mode_and_model(&session_id)?;
        let prompt = self.build_prompt_blocks(&caps, resumed);
        let id = self.ask_agent(
            "session/prompt",
            json!({"sessionId": session_id, "prompt": prompt}),
        )?;
        // From here the agent works on its own: the host keeps it if the app closes.
        if self.wire.is_hosted()
            && let Some(slot) = &self.request.agent_session
        {
            self.wire.pin();
            slot.set_held(true);
        }
        let response = self.response(id, "session/prompt");
        self.prompted(response)
    }

    /// End the turn with the agent's answer to the prompt, or send the agent back while a check
    /// of the workspace does not pass.
    fn prompted(&mut self, mut response: Result<Value, CallErr>) -> Result<(), ProviderError> {
        loop {
            let answer = match response {
                Ok(answer) => answer,
                Err(CallErr::Rpc(err)) => {
                    return Err(ProviderError::Api(truncate_chars(
                        &err.message,
                        ERROR_TEXT_CHARS,
                    )));
                }
                Err(CallErr::Fatal(err)) => return Err(err),
            };
            let stop = answer
                .get("stopReason")
                .and_then(Value::as_str)
                .unwrap_or("end_turn")
                .to_string();
            if stop != "end_turn" || self.cancel_at.is_some() || self.leaving() {
                return self.finish(&stop);
            }
            let cancel = &self.request.cancel;
            let cancelled_before = cancel.load(std::sync::atomic::Ordering::SeqCst);
            let feedback = self.pipeline.finish_turn();
            if !cancelled_before && cancel.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(ProviderError::Cancelled);
            }
            let prompt = match gate::stop_prompt(feedback, &mut *self.emit) {
                Ok(Some(prompt)) => prompt,
                Ok(None) => return self.finish(&stop),
                Err(unmet) => {
                    self.report_usage();
                    return Err(unmet);
                }
            };
            let Some(session) = self.session_id.clone() else {
                return self.finish(&stop);
            };
            let id = self.ask_agent(
                "session/prompt",
                json!({"sessionId": session, "prompt": [{"type": "text", "text": prompt}]}),
            )?;
            response = self.response(id, "session/prompt");
        }
    }
}

impl Turn<'_> {
    /// Add the agent's stderr tail to a crash error.
    fn annotate(&mut self, err: ProviderError) -> ProviderError {
        err
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Write to the agent; a broken pipe means the agent died, so report why.
    fn send(&mut self, message: &Value) -> Result<(), ProviderError> {
        match self.wire.send(message) {
            Ok(()) => Ok(()),
            Err(_) if self.cancel_at.is_none() => Err(self.crash()),
            Err(err) => Err(err),
        }
    }

    fn crash(&mut self) -> ProviderError {
        let label = self.label.clone();
        ProviderError::Other(self.wire.exit_summary(&label))
    }

    /// Whether the app is closing on a turn the host keeps.
    fn leaving(&self) -> bool {
        self.wire.is_hosted()
            && self
                .request
                .agent_session
                .as_ref()
                .is_some_and(|slot| slot.held() && slot.leaving())
    }

    /// Send a request and pump until its response arrives.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, CallErr> {
        let id = self.ask_agent(method, params)?;
        self.response(id, method)
    }

    /// Send a request, returning its id.
    fn ask_agent(&mut self, method: &str, params: Value) -> Result<u64, ProviderError> {
        let id = self.id();
        let message = self.builder.request(id, method, params);
        self.send(&message)?;
        Ok(id)
    }

    /// Pump until request `id` is answered.
    fn response(&mut self, id: u64, method: &str) -> Result<Value, CallErr> {
        let started = Instant::now();
        let handshake = self.session_id.is_none();
        loop {
            if handshake && started.elapsed() > HANDSHAKE_TIMEOUT {
                return Err(CallErr::Fatal(ProviderError::Other(format!(
                    "{} did not answer {method} within {}s",
                    self.label,
                    HANDSHAKE_TIMEOUT.as_secs()
                ))));
            }
            match self.pump()? {
                None => {}
                Some(Rpc::Response { id: got, result }) if got == json!(id) => {
                    return result.map_err(CallErr::Rpc);
                }
                Some(other) => self.handle(other)?,
            }
        }
    }

    /// `call` where a JSON-RPC error is a hard failure.
    fn call_fatal(&mut self, method: &str, params: Value) -> Result<Value, ProviderError> {
        match self.call(method, params) {
            Ok(value) => Ok(value),
            Err(CallErr::Rpc(err)) => Err(ProviderError::Api(format!(
                "{} rejected {method}: {}",
                self.label,
                truncate_chars(&err.message, ERROR_TEXT_CHARS)
            ))),
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }

    /// Wait one tick for traffic. Handles cancellation, terminal waiters and user answers.
    fn pump(&mut self) -> Result<Option<Rpc>, ProviderError> {
        // Read before `leaving`: the app marks that it leaves before it cancels.
        let cancel = self
            .request
            .cancel
            .load(std::sync::atomic::Ordering::SeqCst);
        if self.leaving() {
            self.left = true;
            return Err(ProviderError::Cancelled);
        }
        if cancel {
            self.begin_cancel()?;
        }
        if let Some(at) = self.cancel_at
            && at.elapsed() > CANCEL_GRACE
        {
            return Err(ProviderError::Cancelled);
        }
        self.poll_waiters()?;
        match self.wire.recv(TICK) {
            None => Ok(None),
            Some(Inbox::Eof) => {
                if self.cancel_at.is_some() {
                    return Err(ProviderError::Cancelled);
                }
                Err(self.crash())
            }
            Some(Inbox::Answer { token, decision }) => {
                self.on_answer(token, decision)?;
                Ok(None)
            }
            Some(Inbox::Line(line)) => Ok(rpc::parse(&line)),
            Some(Inbox::Oversized { bytes }) => Err(super::wire::oversized(bytes)),
        }
    }

    fn begin_cancel(&mut self) -> Result<(), ProviderError> {
        if self.cancel_at.is_some() {
            return Ok(());
        }
        let Some(session) = self.session_id.clone() else {
            return Err(ProviderError::Cancelled);
        };
        self.cancel_at = Some(Instant::now());
        let note = self
            .builder
            .notification("session/cancel", json!({"sessionId": session}));
        let _ = self.wire.send(&note);
        let tokens: Vec<u64> = self.asks.keys().copied().collect();
        for token in tokens {
            if let Some(ask) = self.asks.remove(&token) {
                let reply = match &ask {
                    PendingAsk::Permission { rpc_id, .. } => {
                        Some((rpc_id.clone(), json!({"outcome": {"outcome": "cancelled"}})))
                    }
                    PendingAsk::Elicitation { rpc_id, .. } => {
                        Some((rpc_id.clone(), json!({"action": "cancel"})))
                    }
                    PendingAsk::HostWrite { rpc_id, .. }
                    | PendingAsk::HostTerminal { rpc_id, .. } => {
                        let message =
                            self.builder
                                .error(rpc_id, INVALID_PARAMS, "cancelled by user");
                        let _ = self.wire.send(&message);
                        None
                    }
                };
                if let Some((rpc_id, result)) = reply {
                    let message = self.builder.result(&rpc_id, result);
                    let _ = self.wire.send(&message);
                }
            }
        }
        Ok(())
    }

    /// The session parameters, naming the other repositories of a task to an agent that takes them.
    fn with_roots(&self, caps: &AgentCaps, mut params: Value) -> Value {
        if caps.additional_directories
            && !self.request.extra_roots.is_empty()
            && let Some(object) = params.as_object_mut()
        {
            let roots: Vec<Value> = self
                .request
                .extra_roots
                .iter()
                .map(|root| json!(root.to_string_lossy()))
                .collect();
            object.insert("additionalDirectories".to_string(), Value::Array(roots));
        }
        params
    }

    /// The session folder that holds `path`: the working directory or a task repository.
    fn root_for(&self, path: &str) -> PathBuf {
        acp_host::root_for(&self.request.cwd, &self.request.extra_roots, path).to_path_buf()
    }

    fn open_session(&mut self, caps: &AgentCaps) -> Result<(String, bool), ProviderError> {
        let cwd = self.request.cwd.to_string_lossy().into_owned();
        let servers = mcp_servers(self.request);
        let stored = self
            .request
            .agent_session
            .as_ref()
            .and_then(|slot| slot.id());
        if let Some(id) = stored
            && (caps.resume || caps.load_session)
        {
            let method = if caps.resume {
                "session/resume"
            } else {
                "session/load"
            };
            self.replaying = method == "session/load";
            let attempt = self.call(
                method,
                self.with_roots(
                    caps,
                    json!({"sessionId": id, "cwd": cwd, "mcpServers": servers}),
                ),
            );
            self.replaying = false;
            match attempt {
                Ok(result) => {
                    if self.screens {
                        self.session_info = result;
                    }
                    return Ok((id, true));
                }
                Err(CallErr::Fatal(err)) => return Err(err),
                Err(CallErr::Rpc(err)) => {
                    let note = format!(
                        "Could not resume the {} session ({}); starting a new one",
                        self.label,
                        truncate_chars(&err.message, 120)
                    );
                    self.emit(ChatEvent::Status(note));
                }
            }
        }
        if !self.request.extra_roots.is_empty() && !caps.additional_directories {
            let note = format!(
                "{} does not accept extra folders: it may ask before using the task's other repositories",
                self.label
            );
            self.emit(ChatEvent::Status(note));
        }
        let params = self.with_roots(caps, json!({"cwd": cwd, "mcpServers": servers}));
        let result = match self.call("session/new", params.clone()) {
            Ok(result) => result,
            Err(CallErr::Rpc(err)) if err.code == rpc::AUTH_REQUIRED => {
                let Some(method) = self.quirks.auth.pick(&caps.auth_methods, self.env_set) else {
                    return Err(ProviderError::Api(format!(
                        "{} needs you to sign in: {}",
                        self.label,
                        truncate_chars(&err.message, 200)
                    )));
                };
                self.call_fatal("authenticate", json!({"methodId": method}))?;
                self.call_fatal("session/new", params)?
            }
            Err(CallErr::Rpc(err)) => {
                return Err(ProviderError::Api(format!(
                    "{} rejected session/new: {}",
                    self.label,
                    truncate_chars(&err.message, ERROR_TEXT_CHARS)
                )));
            }
            Err(CallErr::Fatal(err)) => return Err(err),
        };
        let id = result
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| ProviderError::Other(format!("{} returned no sessionId", self.label)))?
            .to_string();
        report_session_models(&self.request.provider, &result);
        self.session_info = result;
        Ok((id, false))
    }
}

/// ACP `mcpServers` entries for the servers the host configured (stdio and HTTP).
fn mcp_servers(request: &ChatRequest) -> Vec<Value> {
    super::lumen_mcp::servers_for(request)
        .iter()
        .map(|server| match &server.url {
            Some(url) => json!({
                "type": "http",
                "name": server.name,
                "url": url,
                "headers": server.headers.iter()
                    .map(|(name, value)| json!({"name": name, "value": value}))
                    .collect::<Vec<_>>(),
            }),
            None => json!({
                "name": server.name,
                "command": server.command,
                "args": server.args,
                "env": server.env.iter()
                    .map(|(name, value)| json!({"name": name, "value": value}))
                    .collect::<Vec<_>>(),
            }),
        })
        .collect()
}

impl Turn<'_> {
    fn apply_mode_and_model(&mut self, session_id: &str) -> Result<(), ProviderError> {
        let wanted_mode = match self.request.mode {
            HarnessMode::Plan => Some(&["plan"][..]),
            HarnessMode::Full if !self.screens => Some(&["bypass", "yolo", "full"][..]),
            HarnessMode::Full | HarnessMode::Build | HarnessMode::AcceptEdits => None,
        };
        if self.screens {
            self.keep_asking_mode(session_id)?;
        }
        let current_mode = self
            .session_info
            .pointer("/modes/currentModeId")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(needles) = wanted_mode {
            let picked = self
                .session_info
                .pointer("/modes/availableModes")
                .and_then(Value::as_array)
                .and_then(|modes| {
                    modes.iter().find_map(|mode| {
                        let id = mode.get("id").and_then(Value::as_str)?;
                        let lower = id.to_ascii_lowercase();
                        needles
                            .iter()
                            .any(|needle| lower.contains(needle))
                            .then(|| id.to_string())
                    })
                });
            if let Some(mode) = picked
                && current_mode.as_deref() != Some(mode.as_str())
            {
                self.soft_call(
                    "session/set_mode",
                    json!({"sessionId": session_id, "modeId": mode}),
                )?;
            }
        }
        self.apply_permission_config(session_id)?;
        let model = self.request.model.trim();
        if !model.is_empty() && model != "default" {
            let current = self
                .session_info
                .pointer("/models/currentModelId")
                .and_then(Value::as_str);
            let known = self
                .session_info
                .pointer("/models/availableModels")
                .and_then(Value::as_array)
                .is_some_and(|models| {
                    models
                        .iter()
                        .any(|m| m.get("modelId").and_then(Value::as_str) == Some(model))
                });
            if known && current != Some(model) {
                self.soft_call(
                    "session/set_model",
                    json!({"sessionId": session_id, "modelId": model}),
                )?;
            }
        }
        Ok(())
    }

    /// The agent changed its own mode: take it back to one that asks.
    fn hold_asking_mode(&mut self, mode: &str) {
        if !self.screens {
            return;
        }
        let mut session = self.session_info.clone();
        if let Some(current) = session.pointer_mut("/modes/currentModeId") {
            *current = json!(mode);
        }
        let Some(wanted) = asking_mode(&session) else {
            return;
        };
        let (Some(session_id), Some(wanted)) = (self.session_id.clone(), wanted) else {
            self.emit(ChatEvent::Status(format!(
                "{} is in a mode that does not ask: its own calls cannot be screened",
                self.label
            )));
            return;
        };
        if let Err(err) = self.ask_agent(
            "session/set_mode",
            json!({"sessionId": session_id, "modeId": wanted}),
        ) {
            self.emit(ChatEvent::Status(format!(
                "Could not return {} to a mode that asks: {err}",
                self.label
            )));
        }
    }

    /// Leave a mode that approves calls by itself, so the gate hooks see them.
    fn keep_asking_mode(&mut self, session_id: &str) -> Result<(), ProviderError> {
        let Some(wanted) = asking_mode(&self.session_info) else {
            return Ok(());
        };
        let switched = match &wanted {
            Some(mode) => match self.call(
                "session/set_mode",
                json!({"sessionId": session_id, "modeId": mode}),
            ) {
                Ok(_) => true,
                Err(CallErr::Rpc(_)) => false,
                Err(CallErr::Fatal(err)) => return Err(err),
            },
            None => false,
        };
        if !switched {
            let note = format!(
                "{} stays in a mode that does not ask: its own calls cannot be screened",
                self.label
            );
            self.emit(ChatEvent::Status(note));
        }
        Ok(())
    }

    /// Agents that keep their permission level in a session option (`category: mode`): set it
    /// from the turn's mode and read the reply back, since a refused write leaves the agent on
    /// its own default.
    fn apply_permission_config(&mut self, session_id: &str) -> Result<(), ProviderError> {
        let Some(config) = self.quirks.permission else {
            return Ok(());
        };
        let wanted = match self.request.mode {
            HarnessMode::Plan => return Ok(()),
            HarnessMode::Build | HarnessMode::AcceptEdits => Some(config.ask),
            HarnessMode::Full if self.screens => Some(config.ask),
            HarnessMode::Full => config.full,
        };
        let Some(wanted) = wanted else {
            return Ok(());
        };
        let Some(options) = self.session_info.get("configOptions") else {
            return Ok(());
        };
        let Some((id, values, current)) = acp_quirks::mode_option(options) else {
            return Ok(());
        };
        if current.as_deref() == Some(wanted) {
            return Ok(());
        }
        if !values.iter().any(|value| value == wanted) {
            let note = format!(
                "{} does not offer the {wanted} permission level",
                self.label
            );
            self.emit(ChatEvent::Status(note));
            return Ok(());
        }
        match self.call(
            "session/set_config_option",
            json!({"sessionId": session_id, "configId": id, "value": wanted}),
        ) {
            Ok(reply) => {
                let confirmed =
                    acp_quirks::mode_option(reply.get("configOptions").unwrap_or(&Value::Null))
                        .and_then(|(_, _, current)| current);
                if confirmed.as_deref() != Some(wanted) {
                    let note = format!(
                        "{} did not confirm the {wanted} permission level",
                        self.label
                    );
                    self.emit(ChatEvent::Status(note));
                }
                Ok(())
            }
            Err(CallErr::Rpc(err)) => {
                let note = format!(
                    "{} refused the {wanted} permission level: {}",
                    self.label,
                    truncate_chars(&err.message, 120)
                );
                self.emit(ChatEvent::Status(note));
                Ok(())
            }
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }

    /// A call whose JSON-RPC error is ignored (optional tuning).
    fn soft_call(&mut self, method: &str, params: Value) -> Result<(), ProviderError> {
        match self.call(method, params) {
            Ok(_) | Err(CallErr::Rpc(_)) => Ok(()),
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }

    fn build_prompt_blocks(&self, caps: &AgentCaps, resumed: bool) -> Vec<Value> {
        let text = if resumed {
            self.request
                .messages
                .iter()
                .rev()
                .find(|m| m.role == crate::types::Role::User)
                .map(|m| m.content.clone())
                .unwrap_or_default()
        } else {
            crate::config::slash_command(&self.request.messages).map_or_else(
                || build_prompt(&self.request.system, &self.request.messages, PROMPT_HISTORY),
                str::to_owned,
            )
        };
        let mut blocks = vec![json!({"type": "text", "text": text})];
        if caps.image
            && let Some(last) = self
                .request
                .messages
                .iter()
                .rev()
                .find(|m| m.role == crate::types::Role::User)
        {
            for image in &last.images {
                blocks.push(json!({
                    "type": "image",
                    "data": image.data,
                    "mimeType": image.media_type,
                }));
            }
        }
        blocks
    }

    /// What this turn cost: the session's cumulative cost minus what earlier turns already
    /// accounted for. A fresh session starts from zero. A resumed one whose earlier cost was
    /// never recorded charges nothing this turn rather than the whole session again.
    fn turn_cost(&mut self) -> f64 {
        let Some(total) = self.cost else {
            return 0.0;
        };
        let slot = self.request.agent_session.as_ref();
        let base = if self.resumed {
            slot.and_then(|slot| slot.cost())
        } else {
            Some(0.0)
        };
        if let Some(slot) = slot {
            slot.set_cost(Some(total));
        }
        base.map_or(0.0, |base| (total - base).max(0.0))
    }

    fn finish(&mut self, stop: &str) -> Result<(), ProviderError> {
        // Closing right now: the next run reads the answer from the host.
        if self.leaving() {
            self.left = true;
            return Err(ProviderError::Cancelled);
        }
        if let Some(slot) = &self.request.agent_session {
            slot.set_held(false);
        }
        self.report_usage();
        match stop {
            "cancelled" => Err(ProviderError::Cancelled),
            "refusal" => Err(ProviderError::Api(format!(
                "{} refused to continue this request",
                self.label
            ))),
            other => {
                if other == "max_tokens" || other == "max_turn_requests" {
                    let note = if other == "max_tokens" {
                        "The agent stopped: output token limit reached"
                    } else {
                        "The agent stopped: turn request limit reached"
                    };
                    self.emit(ChatEvent::Status(note.to_string()));
                }
                let text = std::mem::take(&mut self.text);
                self.emit(ChatEvent::Done { text });
                Ok(())
            }
        }
    }

    fn report_usage(&mut self) {
        if self.saw_usage {
            let used = self.used;
            let cost = self.turn_cost();
            self.emit(ChatEvent::Usage {
                input_tokens: used,
                output_tokens: 0,
                cached_input_tokens: 0,
                cost_usd: cost,
            });
        }
    }

    fn poll_waiters(&mut self) -> Result<(), ProviderError> {
        if self.waiters.is_empty() {
            return Ok(());
        }
        let waiting = std::mem::take(&mut self.waiters);
        for (rpc_id, terminal) in waiting {
            match self.terminals.exit_of(&terminal) {
                Ok(Some(exit)) => {
                    self.settle_terminal(&terminal, exit.code);
                    let message = self.builder.result(
                        &rpc_id,
                        json!({"exitCode": exit.code, "signal": exit.signal}),
                    );
                    self.send(&message)?;
                }
                Ok(None) => self.waiters.push((rpc_id, terminal)),
                Err(reason) => {
                    let message = self.builder.error(&rpc_id, INVALID_PARAMS, &reason);
                    self.send(&message)?;
                }
            }
        }
        Ok(())
    }

    fn reply(
        &mut self,
        id: &Value,
        result: Result<Value, (i64, String)>,
    ) -> Result<(), ProviderError> {
        let message = match result {
            Ok(value) => self.builder.result(id, value),
            Err((code, text)) => self.builder.error(id, code, &text),
        };
        self.send(&message)
    }

    fn handle(&mut self, message: Rpc) -> Result<(), CallErr> {
        match message {
            Rpc::Notification { method, params } => {
                if method == "session/update" {
                    self.on_update(&params);
                }
                Ok(())
            }
            Rpc::Request { id, method, params } => {
                self.on_request(&id, &method, &params)?;
                Ok(())
            }
            Rpc::Response { .. } => Ok(()),
        }
    }
}

fn content_text(content: &Value) -> Option<String> {
    match content.get("type").and_then(Value::as_str) {
        Some("text") => content
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_string),
        Some("resource_link") => {
            let uri = content
                .get("uri")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let name = content.get("name").and_then(Value::as_str).unwrap_or(uri);
            Some(format!("[{name}]({uri})"))
        }
        Some("resource") => content
            .pointer("/resource/text")
            .and_then(Value::as_str)
            .map(str::to_string),
        Some("image") => Some("[image]".to_string()),
        Some("audio") => Some("[audio]".to_string()),
        _ => None,
    }
}

impl Turn<'_> {
    fn append_text(&mut self, text: &str) -> bool {
        if self.text.len().saturating_add(text.len()) > MAX_RESPONSE_BYTES {
            return false;
        }
        self.text.push_str(text);
        true
    }

    fn on_update(&mut self, params: &Value) {
        let Some(update) = params.get("update") else {
            return;
        };
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // The command list describes the session, not its replayed history.
        if kind == "available_commands_update" {
            crate::discovery::report_commands(
                &self.request.provider,
                crate::discovery::parse_commands(update.get("availableCommands")),
            );
            return;
        }
        if self.replaying || self.subagent_update(kind, update) {
            return;
        }
        match kind {
            "agent_message_chunk" => {
                if let Some(text) = update.get("content").and_then(content_text)
                    && !text.is_empty()
                    && self.append_text(&text)
                {
                    self.emit(ChatEvent::Delta(text));
                }
            }
            "agent_thought_chunk" => {
                if let Some(text) = update.get("content").and_then(content_text)
                    && !text.is_empty()
                {
                    self.emit(ChatEvent::Thought(text));
                }
            }
            "tool_call" => self.tool_call(update, false),
            "tool_call_update" => self.tool_call(update, true),
            "plan" => self.plan(update),
            "usage_update" => {
                if let Some(used) = update.get("used").and_then(Value::as_u64) {
                    self.used = used;
                    self.saw_usage = true;
                }
                if let Some(size) = update.get("size").and_then(Value::as_u64) {
                    self.report_window(size);
                }
                if let Some(cost) = update.get("cost")
                    && cost.get("currency").and_then(Value::as_str) == Some("USD")
                    && let Some(amount) = cost.get("amount").and_then(Value::as_f64)
                {
                    self.cost = Some(amount);
                    self.saw_usage = true;
                }
            }
            "current_mode_update" => {
                if let Some(mode) = update.get("currentModeId").and_then(Value::as_str) {
                    self.emit(ChatEvent::Status(format!("{} mode: {mode}", self.label)));
                    self.hold_asking_mode(mode);
                }
            }
            "notice" => {
                if let Some(title) = update.get("title").and_then(Value::as_str) {
                    self.emit(ChatEvent::Status(truncate_chars(title, 160)));
                }
            }
            _ => {}
        }
    }

    /// Remember the window under the requested model, and under the id it stands for.
    fn report_window(&self, tokens: u64) {
        let provider = &self.request.provider;
        crate::discovery::report_context_window(provider, &self.request.model, tokens);
        if self.request.model == "default"
            && let Some(current) = self
                .session_info
                .pointer("/models/currentModelId")
                .and_then(Value::as_str)
        {
            crate::discovery::report_context_window(provider, current, tokens);
        }
    }

    fn plan(&mut self, update: &Value) {
        let Some(entries) = update.get("entries").and_then(Value::as_array) else {
            return;
        };
        let mut lines = Vec::new();
        let mut done = 0usize;
        for entry in entries {
            let content = entry
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let status = entry
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("pending");
            let mark = match status {
                "completed" => {
                    done += 1;
                    "[x]"
                }
                "in_progress" => "[~]",
                _ => "[ ]",
            };
            lines.push(format!("{mark} {content}"));
        }
        self.emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: "plan".to_string(),
            detail: "Agent plan".to_string(),
            status: if done == entries.len() && !entries.is_empty() {
                ToolStatus::Done
            } else {
                ToolStatus::Running
            },
            result: truncate_chars(&lines.join("\n"), RESULT_CHARS),
        }));
    }

    fn rel_path(&self, path: &Path) -> String {
        let root = lumen_common::paths::canonicalize(&self.request.cwd)
            .unwrap_or_else(|_| self.request.cwd.clone());
        path.strip_prefix(&root)
            .or_else(|_| path.strip_prefix(&self.request.cwd))
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    fn tool_call(&mut self, update: &Value, is_update: bool) {
        let Some(id) = update.get("toolCallId").and_then(Value::as_str) else {
            return;
        };
        let kind_field = update.get("kind").and_then(Value::as_str);
        let title = update
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !self.tools.contains_key(id) {
            if self.tools.len() >= MAX_TRACKED_TOOLS {
                return;
            }
            let kind = kind_field.unwrap_or("other").to_string();
            let mut detail = title.to_string();
            if detail.is_empty()
                && let Some(command) = update.pointer("/rawInput/command").and_then(Value::as_str)
            {
                detail = command.to_string();
            }
            let mut name = tool_name(&kind, update.get("name").and_then(Value::as_str));
            if subagents::spawns(update) {
                name = "Agent".to_string();
                if let Some(task) = subagents::task_of(update) {
                    detail = task.to_string();
                }
            }
            self.tools.insert(
                id.to_string(),
                ToolNote {
                    name,
                    parent: subagents::parent_of(update).to_string(),
                    detail: truncate_chars(&detail, DETAIL_TEXT_CHARS),
                    kind,
                    result: String::new(),
                    input: Value::Null,
                    files: Vec::new(),
                },
            );
        }
        if let Some(note) = self.tools.get_mut(id) {
            if let Some(input) = update.get("rawInput").filter(|input| !input.is_null()) {
                note.input = input.clone();
            }
            for file in call_files(update) {
                if !note.files.contains(&file) {
                    note.files.push(file);
                }
            }
        }
        let status = update
            .get("status")
            .and_then(Value::as_str)
            .map_or(ToolStatus::Running, status_of);
        let mut result = String::new();
        if let Some(items) = update.get("content").and_then(Value::as_array) {
            result = self.render_content(items, status != ToolStatus::Running);
            if status == ToolStatus::Done {
                self.record_diffs(items);
            }
        }
        if result.is_empty()
            && status != ToolStatus::Running
            && let Some(raw) = update.get("rawOutput")
        {
            result = match raw {
                Value::String(text) => text.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
        }
        let _ = is_update;
        let Some(note) = self.tools.get_mut(id) else {
            return;
        };
        if !result.is_empty() {
            note.result = truncate_chars(&result, RESULT_CHARS);
        }
        let activity = ToolActivity {
            id: id.to_string(),
            parent: note.parent.clone(),
            name: note.name.clone(),
            detail: note.detail.clone(),
            status,
            result: note.result.clone(),
        };
        // The update that ends the call is the one that names the status.
        let ended = update.get("status").is_some() && status != ToolStatus::Running;
        if ended {
            self.settle_agent_call(id, update, status == ToolStatus::Error);
        }
        self.emit(ChatEvent::Tool(activity));
    }

    /// The post-tool checks of a call the agent ran itself. Terminals are checked when they end.
    fn settle_agent_call(&mut self, id: &str, update: &Value, failed: bool) {
        let Some(note) = self.tools.get(id) else {
            return;
        };
        let command = raw_command(&note.input);
        let changes = matches!(note.kind.as_str(), "edit" | "delete" | "move" | "execute");
        let terminal = update
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|item| item["type"] == "terminal"));
        if self.history || !changes || terminal {
            return;
        }
        // The agent did not ask, so no pre-tool gate saw this call.
        if self.screens && !failed && !self.asked_calls.contains(id) {
            let warning = format!(
                "{} ran `{}` without asking, so it could not be checked first",
                self.label,
                truncate_chars(&note.detail, 160)
            );
            self.pipeline.defer(warning.clone());
            self.emit(ChatEvent::Status(warning));
        }
        let Some(note) = self.tools.get(id) else {
            return;
        };
        let name = gate_name(&note.kind, command.as_deref(), &note.name);
        let root = self.gate_root(note.files.first());
        let call = ExternalCall::new(
            &root,
            name,
            &note.files,
            command.as_deref(),
            &note.detail,
            note.input.clone(),
        )
        .subagent(!note.parent.is_empty());
        let result = note.result.clone();
        self.settle(&call, &root, &result, failed);
    }

    fn settle(&mut self, call: &ExternalCall, root: &Path, result: &str, failed: bool) {
        let report = self.pipeline.settle(
            &call.call(&self.request.provider, root),
            &Outcome { result, failed },
        );
        if let Some(checks) = report.checks {
            self.pipeline.defer(checks);
        }
    }

    fn settle_terminal(&mut self, terminal: &str, code: Option<i32>) {
        let Some(line) = self.commands.remove(terminal) else {
            return;
        };
        let output = self
            .terminals
            .output(terminal)
            .ok()
            .and_then(|output| output["output"].as_str().map(str::to_string))
            .unwrap_or_default();
        let root = self.gate_root(None);
        let call = ExternalCall::new(
            &root,
            "run_command",
            &[],
            Some(&line),
            &line,
            json!({"command": line}),
        );
        self.settle(&call, &root, &output, code != Some(0));
    }

    /// The folder whose gate hooks apply to a call on `file`.
    fn gate_root(&self, file: Option<&String>) -> PathBuf {
        let root = file.map_or_else(|| self.request.cwd.clone(), |file| self.root_for(file));
        lumen_common::paths::canonicalize(&root).unwrap_or(root)
    }

    fn render_content(&mut self, items: &[Value], finished: bool) -> String {
        let mut out = String::new();
        for item in items {
            match item.get("type").and_then(Value::as_str) {
                Some("content") => {
                    if let Some(text) = item.get("content").and_then(content_text) {
                        out.push_str(&text);
                        out.push('\n');
                    }
                }
                Some("diff") => {
                    let path = item.get("path").and_then(Value::as_str).unwrap_or_default();
                    let old = item.get("oldText").and_then(Value::as_str);
                    let new = item
                        .get("newText")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let preview = crate::native::text_diff_preview(path, old, Some(new));
                    let (added, removed) = preview
                        .files
                        .first()
                        .map_or((0, 0), |file| (file.added, file.removed));
                    out.push_str(&format!("{path} (+{added} -{removed})\n"));
                }
                Some("terminal") if finished => {
                    if let Some(id) = item.get("terminalId").and_then(Value::as_str)
                        && let Ok(output) = self.terminals.output(id)
                        && let Some(text) = output.get("output").and_then(Value::as_str)
                    {
                        out.push_str(text);
                    }
                }
                _ => {}
            }
        }
        out.trim_end().to_string()
    }

    /// Completed edit calls that carry diffs become checkpointable file changes, except paths
    /// this client already wrote through `fs/write_text_file`.
    fn record_diffs(&mut self, items: &[Value]) {
        let mut files: Vec<(PathBuf, Vec<Edit<'_>>)> = Vec::new();
        for item in items {
            if item.get("type").and_then(Value::as_str) != Some("diff") {
                continue;
            }
            let (Some(path), Some(new)) = (
                item.get("path").and_then(Value::as_str),
                item.get("newText").and_then(Value::as_str),
            ) else {
                continue;
            };
            let Ok(full) = acp_host::resolve_in_root(&self.root_for(path), path) else {
                continue;
            };
            if self.written.contains(&full) {
                continue;
            }
            let edit = (item.get("oldText").and_then(Value::as_str), new);
            match files.iter_mut().find(|(known, _)| *known == full) {
                Some((_, edits)) => edits.push(edit),
                None => files.push((full, vec![edit])),
            }
        }
        for (full, edits) in files {
            let disk = std::fs::read(&full)
                .ok()
                .and_then(|bytes| text_encoding::decode(&bytes).ok());
            // The reported texts go into the checkpoint as the file holds them, so that a
            // restore does not change its encoding.
            let encoding = disk.as_ref().map(|(_, encoding)| *encoding);
            let encoding = encoding.unwrap_or_default();
            let (old, new) = whole_file(disk.map(|(text, _)| text), &edits);
            let rel = self.rel_path(&full);
            let preview = crate::native::text_diff_preview(&rel, old.as_deref(), Some(&new));
            let (added, removed) = preview
                .files
                .first()
                .map_or((0, 0), |file| (file.added, file.removed));
            self.emit(ChatEvent::FileChange(FileChange {
                path: rel,
                before: old
                    .map(|old| text_encoding::encode_over(&old, encoding))
                    .into(),
                after: Some(text_encoding::encode_over(&new, encoding)).into(),
                added,
                removed,
                executable: false,
            }));
        }
    }
}

/// The text of a file's bytes, without its byte order mark; `None` when they are not text.
fn decoded(bytes: &[u8]) -> Option<String> {
    text_encoding::decode(bytes).ok().map(|(text, _)| text)
}

/// One reported edit: the old text (absent for a new file) and the new one.
type Edit<'a> = (Option<&'a str>, &'a str);

/// The whole file before and after `edits`. An agent may report whole files or only the replaced
/// fragments; fragments that each occur exactly once in the file on disk are undone there to
/// rebuild what came before. Anything else is taken as reported.
fn whole_file(disk: Option<String>, edits: &[Edit<'_>]) -> (Option<String>, String) {
    let old = edits.first().and_then(|edit| edit.0).map(str::to_owned);
    let new = edits.last().map_or("", |edit| edit.1).to_owned();
    let Some(disk) = disk.filter(|disk| *disk != new) else {
        return (old, new);
    };
    let mut before = disk.clone();
    for (replaced, replacement) in edits.iter().rev() {
        match replaced {
            Some(replaced)
                if !replacement.is_empty() && before.matches(replacement).count() == 1 =>
            {
                before = before.replacen(replacement, replaced, 1);
            }
            _ => return (old, new),
        }
    }
    (Some(before), disk)
}

/// `(optionId, kind)` of the first option whose kind is in `kinds`, tried in order.
fn pick(options: &[(String, String)], kinds: &[&str]) -> Option<String> {
    kinds.iter().find_map(|wanted| {
        options
            .iter()
            .find(|(_, kind)| kind == wanted)
            .map(|(id, _)| id.clone())
    })
}

fn outcome(option: Option<String>) -> Value {
    match option {
        Some(id) => json!({"outcome": {"outcome": "selected", "optionId": id}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}

impl Turn<'_> {
    fn on_request(
        &mut self,
        id: &Value,
        method: &str,
        params: &Value,
    ) -> Result<(), ProviderError> {
        if self.cancel_at.is_some() {
            match method {
                "session/request_permission" => {
                    return self.reply(id, Ok(json!({"outcome": {"outcome": "cancelled"}})));
                }
                "elicitation/create" | "session/elicitation" => {
                    return self.reply(id, Ok(json!({"action": "cancel"})));
                }
                "fs/write_text_file" | "terminal/create" => {
                    return self.host_error(id, "cancelled by user");
                }
                _ => {}
            }
        }
        match method {
            "session/request_permission" => self.permission(id, params),
            "fs/read_text_file" => self.fs_read(id, params),
            "fs/write_text_file" => self.fs_write(id, params),
            "terminal/create" => self.terminal_create(id, params),
            "terminal/output" | "terminal/wait_for_exit" | "terminal/kill" | "terminal/release" => {
                self.terminal_op(id, method, params)
            }
            "elicitation/create" | "session/elicitation" => self.elicitation(id, params),
            other => self.reply(
                id,
                Err((METHOD_NOT_FOUND, format!("method not supported: {other}"))),
            ),
        }
    }

    fn token(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }

    fn permission(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let call = params.get("toolCall").cloned().unwrap_or(Value::Null);
        let call_id = call
            .get("toolCallId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        self.asked_calls.insert(call_id.to_string());
        let note = self.tools.get(call_id).cloned();
        let kind = call
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| note.as_ref().map(|n| n.kind.clone()))
            .unwrap_or_else(|| "other".to_string());
        let title = call
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| note.as_ref().map(|n| n.detail.clone()))
            .unwrap_or_default();
        let name = note
            .as_ref()
            .map(|n| n.name.clone())
            .unwrap_or_else(|| tool_name(&kind, call.get("name").and_then(Value::as_str)));
        let raw = call
            .get("rawInput")
            .filter(|input| !input.is_null())
            .cloned()
            .or_else(|| note.as_ref().map(|n| n.input.clone()))
            .unwrap_or_default();
        let mut files = call_files(&call);
        for file in note.iter().flat_map(|n| &n.files) {
            if !files.contains(file) {
                files.push(file.clone());
            }
        }
        // Path rules see nothing of a change that names no file.
        let unnamed = files.is_empty();
        // A call that runs a command is screened as one, whatever the agent names it.
        let name = if (kind == "execute" || call.pointer("/rawInput/command").is_some())
            && lumen_common::admin_policy::current().restricts_tools()
        {
            "run_command".to_string()
        } else {
            name
        };
        let options: Vec<(String, String)> = params
            .get("options")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|option| {
                        Some((
                            option.get("optionId")?.as_str()?.to_string(),
                            option.get("kind")?.as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let always_label = params
            .get("options")
            .and_then(Value::as_array)
            .and_then(|list| {
                list.iter()
                    .find(|o| o.get("kind").and_then(Value::as_str) == Some("allow_always"))
            })
            .and_then(|o| o.get("name").and_then(Value::as_str))
            .map(str::to_string);
        let plan_text = (kind == "switch_mode")
            .then(|| {
                call.pointer("/rawInput/plan")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .flatten();
        let preview = call
            .get("content")
            .and_then(Value::as_array)
            .and_then(|items| self.diff_preview(items));
        // The title may only describe the call; the user approves the command itself.
        let command = call.pointer("/rawInput/command").and_then(Value::as_str);
        let subject = match kind.as_str() {
            "execute" => command.map(|command| command.trim().to_string()),
            "edit" => [
                "/locations/0/path",
                "/content/0/path",
                "/rawInput/path",
                "/rawInput/file_path",
            ]
            .iter()
            .find_map(|at| call.pointer(at).and_then(Value::as_str))
            .and_then(|path| acp_host::resolve_in_root(&self.root_for(path), path).ok())
            .map(|full| full.to_string_lossy().into_owned()),
            _ => None,
        };
        let detail = if let Some(command) = command.filter(|command| !title.contains(command)) {
            // Whole: the card pages a long command, and nothing is allowed unread.
            command.to_string()
        } else if title.is_empty() {
            call.get("rawInput")
                .map(Value::to_string)
                .unwrap_or_default()
        } else {
            title
        };
        let line = raw_command(&raw);
        let gated = gate_name(&kind, line.as_deref(), &name);
        let root = self.gate_root(files.first());
        let external = ExternalCall::new(&root, gated, &files, line.as_deref(), &detail, raw)
            .subagent(note.as_ref().is_some_and(|n| !n.parent.is_empty()));
        let required = match self
            .pipeline
            .admit(&external.call(&self.request.provider, &root))
        {
            Verdict::Allow => None,
            Verdict::Ask(reason) => Some(reason),
            Verdict::Deny(reason) => {
                return self.refuse(id, call_id, &name, &detail, &options, &reason);
            }
        };
        // A person decides what the rules could not check, as for Codex.
        let required = required.or_else(|| {
            (self.gated && unnamed && matches!(kind.as_str(), "edit" | "delete" | "move")).then(
                || {
                    format!(
                        "{} did not say which files this changes, so the gate hooks could not \
                         check them.",
                        self.label
                    )
                },
            )
        });
        let hook = self.request.approval.clone();
        // Full access asks only so that the call is screened.
        let unattended =
            self.screens && self.request.mode == HarnessMode::Full && plan_text.is_none();
        match decide(
            self.request.mode,
            required.is_some(),
            unattended,
            hook.is_some(),
        ) {
            Decision::Ask => {}
            Decision::Run => {
                if hook.is_some() {
                    self.granted.push((kind, subject));
                } else {
                    self.allowed_kinds.insert(kind);
                }
                let choice = pick(&options, &["allow_once", "allow_always"]);
                return self.reply(id, Ok(outcome(choice)));
            }
            Decision::Refuse => {
                if let Some(reason) = required {
                    return self.refuse(id, call_id, &name, &detail, &options, &reason);
                }
                let choice = pick(&options, &["reject_once", "reject_always"]);
                return self.reply(id, Ok(outcome(choice)));
            }
        }
        let Some(hook) = hook else {
            return Ok(());
        };
        let mut context = ApprovalContext::default();
        if let Some(reason) = required {
            context.explicit = true;
            context.reason = Some(reason);
        }
        let request = ApprovalRequest {
            tool: name,
            detail,
            preview,
            kind: match &plan_text {
                Some(markdown) => ApprovalKind::PlanReview {
                    markdown: markdown.clone(),
                },
                None => ApprovalKind::Tool,
            },
            always_label,
            context,
        };
        let token = self.token();
        self.asks.insert(
            token,
            PendingAsk::Permission {
                rpc_id: id.clone(),
                options,
                kind,
                subject,
                plan: plan_text.is_some(),
            },
        );
        self.wire
            .ask(token, &gate::already_screened(&hook), request);
        Ok(())
    }

    /// Refuse a permission request. The protocol has no field for why, so the card says it.
    fn refuse(
        &mut self,
        id: &Value,
        call_id: &str,
        name: &str,
        detail: &str,
        options: &[(String, String)],
        reason: &str,
    ) -> Result<(), ProviderError> {
        self.emit(ChatEvent::Tool(ToolActivity {
            id: call_id.to_string(),
            parent: String::new(),
            name: name.to_string(),
            detail: truncate_chars(detail, DETAIL_TEXT_CHARS),
            status: ToolStatus::Denied,
            result: truncate_chars(reason, RESULT_CHARS),
        }));
        let choice = pick(options, &["reject_once", "reject_always"]);
        self.reply(id, Ok(outcome(choice)))
    }

    fn diff_preview(&self, items: &[Value]) -> Option<crate::types::ApprovalPreview> {
        let mut parts = Vec::new();
        for item in items {
            if item.get("type").and_then(Value::as_str) != Some("diff") {
                continue;
            }
            let path = item.get("path").and_then(Value::as_str)?;
            let new = item.get("newText").and_then(Value::as_str)?;
            let old = item.get("oldText").and_then(Value::as_str);
            let rel = acp_host::resolve_in_root(&self.root_for(path), path)
                .map_or_else(|_| path.to_string(), |full| self.rel_path(&full));
            parts.push(crate::native::text_diff_preview(&rel, old, Some(new)));
        }
        let files = numbered(parts.iter());
        if files.is_empty() {
            return None;
        }
        // A part that was cut makes the whole preview cut: the card must not take it for all.
        let truncated = parts.iter().any(|part| part.truncated);
        let full = if truncated {
            crate::types::FullDiff::new(move || {
                let whole: Option<Vec<_>> = parts
                    .iter()
                    .map(crate::types::ApprovalPreview::complete)
                    .collect();
                Some(crate::types::ApprovalPreview {
                    files: numbered(whole?.into_iter()),
                    ..Default::default()
                })
            })
        } else {
            Default::default()
        };
        Some(crate::types::ApprovalPreview {
            files,
            truncated,
            full,
        })
    }

    fn on_answer(&mut self, token: u64, decision: ApprovalDecision) -> Result<(), ProviderError> {
        // A card dismissed because the app closes answers nothing: the agent keeps waiting.
        if self.leaving() {
            return Ok(());
        }
        let Some(ask) = self.asks.remove(&token) else {
            return Ok(());
        };
        match ask {
            PendingAsk::Permission {
                rpc_id,
                options,
                kind,
                subject,
                plan,
            } => {
                // The agent must not remember a choice the gates have to see again.
                let decision = match decision {
                    ApprovalDecision::ApproveAlways if self.screens => ApprovalDecision::Approve,
                    other => other,
                };
                let choice = match &decision {
                    ApprovalDecision::ApproveAlways => {
                        pick(&options, &["allow_always", "allow_once"])
                    }
                    // The protocol cannot allow part of a call.
                    ApprovalDecision::ApproveHunks(_) => {
                        pick(&options, &["reject_once", "reject_always"])
                    }
                    d if d.is_approved() => pick(&options, &["allow_once", "allow_always"]),
                    _ => pick(&options, &["reject_once", "reject_always"]),
                };
                if choice.is_some() {
                    match decision {
                        ApprovalDecision::ApproveAlways => {
                            self.allowed_kinds.insert(kind);
                        }
                        ApprovalDecision::Approve => self.granted.push((kind, subject)),
                        _ => {}
                    }
                }
                if plan {
                    self.emit(ChatEvent::Tool(ask::plan_receipt(
                        decision.is_approved(),
                        decision.feedback(),
                    )));
                }
                self.reply(&rpc_id, Ok(outcome(choice)))
            }
            PendingAsk::Elicitation {
                rpc_id,
                schema,
                questions,
            } => {
                if let ApprovalDecision::Answers(answers) = &decision {
                    self.emit(ChatEvent::Tool(ask::receipt(&questions, answers)));
                }
                let result = match &decision {
                    ApprovalDecision::Answers(answers) => json!({
                        "action": "accept",
                        "content": ask::elicitation_content(&schema, &questions, answers),
                    }),
                    ApprovalDecision::DenyWith(_) | ApprovalDecision::Deny => {
                        json!({"action": "decline"})
                    }
                    _ => json!({"action": "cancel"}),
                };
                self.reply(&rpc_id, Ok(result))
            }
            PendingAsk::HostWrite {
                rpc_id,
                path,
                before,
                content,
                preview,
            } => {
                let content = match &decision {
                    ApprovalDecision::ApproveHunks(ids) => crate::native::apply_selected_hunks(
                        before.as_deref().and_then(decoded).as_deref(),
                        &preview,
                        ids,
                        &content,
                    )
                    .ok(),
                    d if d.is_approved() => Some(content),
                    _ => None,
                };
                if let Some(content) = content {
                    if matches!(decision, ApprovalDecision::ApproveAlways) {
                        self.allowed_kinds.insert("edit".to_string());
                    }
                    self.do_write(&rpc_id, &path, before, &content)
                } else {
                    self.reply(
                        &rpc_id,
                        Err((INVALID_PARAMS, "write denied by the user".to_string())),
                    )
                }
            }
            PendingAsk::HostTerminal { rpc_id, params } => {
                if decision.is_approved() {
                    if matches!(decision, ApprovalDecision::ApproveAlways) {
                        self.allowed_kinds.insert("execute".to_string());
                    }
                    self.do_terminal(&rpc_id, &params)
                } else {
                    self.reply(
                        &rpc_id,
                        Err((INVALID_PARAMS, "command denied by the user".to_string())),
                    )
                }
            }
        }
    }

    fn elicitation(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let message = params
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let schema = params
            .get("requestedSchema")
            .cloned()
            .unwrap_or(Value::Null);
        let questions = ask::questions_from_elicitation(message, &schema);
        let mode_ok = params
            .get("mode")
            .and_then(Value::as_str)
            .is_none_or(|m| m == "form");
        let Some(hook) = self.request.approval.clone() else {
            return self.reply(id, Ok(json!({"action": "cancel"})));
        };
        if questions.is_empty() || !mode_ok {
            return self.reply(id, Ok(json!({"action": "decline"})));
        }
        let token = self.token();
        self.asks.insert(
            token,
            PendingAsk::Elicitation {
                rpc_id: id.clone(),
                schema,
                questions: questions.clone(),
            },
        );
        self.wire.ask(
            token,
            &hook,
            ApprovalRequest {
                tool: "ask_user".to_string(),
                detail: truncate_chars(message, DETAIL_TEXT_CHARS),
                preview: None,
                kind: ApprovalKind::Questions(questions),
                always_label: None,
                context: Default::default(),
            },
        );
        Ok(())
    }
}

impl Turn<'_> {
    fn host_error(&mut self, id: &Value, text: impl Into<String>) -> Result<(), ProviderError> {
        self.reply(id, Err((INVALID_PARAMS, text.into())))
    }

    /// Use up a single approval of `kind` that covers this call.
    fn take_grant(&mut self, kind: &str, covers: impl Fn(&str) -> bool) -> bool {
        let found = self
            .granted
            .iter()
            .position(|(k, subject)| k == kind && subject.as_deref().is_none_or(&covers));
        found.map(|at| self.granted.remove(at)).is_some()
    }

    fn fs_read(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let Some(path) = params.get("path").and_then(Value::as_str) else {
            return self.host_error(id, "missing path");
        };
        let full = match acp_host::resolve_in_root(&self.root_for(path), path) {
            Ok(full) => full,
            Err(reason) => return self.host_error(id, reason),
        };
        let line = params.get("line").and_then(Value::as_u64);
        let limit = params.get("limit").and_then(Value::as_u64);
        match acp_host::read_text(&full, line, limit) {
            Ok(content) => self.reply(id, Ok(json!({"content": content}))),
            Err(reason) => self.host_error(id, reason),
        }
    }

    fn fs_write(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let (Some(path), Some(content)) = (
            params.get("path").and_then(Value::as_str),
            params.get("content").and_then(Value::as_str),
        ) else {
            return self.host_error(id, "missing path or content");
        };
        if self.request.mode == HarnessMode::Plan {
            return self.host_error(id, "the workspace is read-only in Plan mode");
        }
        let root = self.root_for(path);
        let full = match acp_host::resolve_in_root(&root, path) {
            Ok(full) => full,
            Err(reason) => return self.host_error(id, reason),
        };
        if acp_host::is_protected_write(&root, &full) {
            return self.host_error(id, "writing inside .git is not allowed");
        }
        let before = std::fs::read(&full).ok();
        let (external, gate_root) = self.write_call(&full, content);
        let required = match self
            .pipeline
            .admit(&external.call(&self.request.provider, &gate_root))
        {
            Verdict::Allow => None,
            Verdict::Ask(reason) => Some(reason),
            Verdict::Deny(reason) => return self.host_error(id, reason),
        };
        // Full access that only asks for the gates' sake writes what they let through.
        let unattended = self.screens && self.request.mode == HarnessMode::Full;
        let settled = unattended || self.allowed_kinds.contains("edit");
        let needs_prompt = (required.is_some() || !settled)
            && !self.take_grant("edit", |approved| Path::new(approved) == full);
        if !needs_prompt {
            return self.do_write(id, &full, before, content);
        }
        let hook = self.request.approval.clone();
        let hook = match decide(self.request.mode, required.is_some(), false, hook.is_some()) {
            Decision::Ask => hook,
            Decision::Run => return self.do_write(id, &full, before, content),
            Decision::Refuse => None,
        };
        let Some(hook) = hook else {
            return self.host_error(id, required.unwrap_or_else(|| NO_APPROVER.to_owned()));
        };
        let rel = self.rel_path(&full);
        let before_text = before.as_deref().and_then(decoded);
        let mut preview =
            crate::native::text_diff_preview(&rel, before_text.as_deref(), Some(content));
        for file in &mut preview.files {
            file.base_hash = None;
        }
        let token = self.token();
        self.asks.insert(
            token,
            PendingAsk::HostWrite {
                rpc_id: id.clone(),
                path: full,
                before,
                content: content.to_string(),
                preview: preview.clone(),
            },
        );
        let mut context = ApprovalContext::default();
        if let Some(reason) = required {
            context.explicit = true;
            context.reason = Some(reason);
        }
        self.wire.ask(
            token,
            &gate::already_screened(&hook),
            ApprovalRequest {
                tool: "write_file".to_string(),
                detail: rel,
                preview: Some(preview),
                kind: ApprovalKind::Tool,
                always_label: None,
                context,
            },
        );
        Ok(())
    }

    /// The pipeline's view of a `fs/write_text_file` and the folder whose gates apply to it.
    fn write_call(&self, full: &Path, content: &str) -> (ExternalCall, PathBuf) {
        let file = full.to_string_lossy().into_owned();
        let root = self.gate_root(Some(&file));
        let call = ExternalCall::new(
            &root,
            "write_file",
            std::slice::from_ref(&file),
            None,
            &self.rel_path(full),
            json!({"path": file, "content": content}),
        );
        (call, root)
    }

    fn do_write(
        &mut self,
        id: &Value,
        full: &Path,
        before: Option<Vec<u8>>,
        content: &str,
    ) -> Result<(), ProviderError> {
        if let Err(reason) = lumen_common::admin_policy::current().check_tool("write_file", None) {
            return self.host_error(id, reason);
        }
        let after = match acp_host::write_text(full, content) {
            Ok(after) => after,
            Err(reason) => return self.host_error(id, reason),
        };
        let rel = self.rel_path(full);
        let before_text = before.as_deref().and_then(decoded);
        let preview = crate::native::text_diff_preview(&rel, before_text.as_deref(), Some(content));
        let (added, removed) = preview
            .files
            .first()
            .map_or((0, 0), |file| (file.added, file.removed));
        self.written.insert(full.to_path_buf());
        self.emit(ChatEvent::FileChange(FileChange {
            path: rel,
            before: before.into(),
            after: Some(after).into(),
            added,
            removed,
            executable: false,
        }));
        let (call, root) = self.write_call(full, content);
        self.settle(&call, &root, "written", false);
        self.reply(id, Ok(json!({})))
    }

    fn terminal_create(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        if self.request.mode == HarnessMode::Plan {
            return self.host_error(id, "commands are disabled in Plan mode");
        }
        let command = params
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let args: Vec<&str> = params
            .get("args")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let line = format!("{command} {}", args.join(" "));
        let line = line.trim();
        let policy = lumen_common::admin_policy::current();
        if let Err(reason) = policy.check_tool("run_command", Some(line)) {
            return self.host_error(id, reason);
        }
        let root = self.gate_root(
            params
                .get("cwd")
                .and_then(Value::as_str)
                .map(str::to_string)
                .as_ref(),
        );
        let external =
            ExternalCall::new(&root, "run_command", &[], Some(line), line, params.clone());
        let required = match self
            .pipeline
            .admit(&external.call(&self.request.provider, &root))
        {
            Verdict::Allow => None,
            Verdict::Ask(reason) => Some(reason),
            Verdict::Deny(reason) => return self.host_error(id, reason),
        };
        let unattended = self.screens && self.request.mode == HarnessMode::Full;
        // A shell wrapper (`sh -c <approved>`) still runs the approved command.
        let settled = unattended || self.allowed_kinds.contains("execute");
        let needs_prompt = (required.is_some() || !settled)
            && !self.take_grant("execute", |approved| {
                approved == line || args.last() == Some(&approved)
            });
        if !needs_prompt {
            return self.do_terminal(id, params);
        }
        let hook = self.request.approval.clone();
        let hook = match decide(self.request.mode, required.is_some(), false, hook.is_some()) {
            Decision::Ask => hook,
            Decision::Run => return self.do_terminal(id, params),
            Decision::Refuse => None,
        };
        let Some(hook) = hook else {
            return self.host_error(id, required.unwrap_or_else(|| NO_APPROVER.to_owned()));
        };
        let detail = line.to_string();
        let token = self.token();
        self.asks.insert(
            token,
            PendingAsk::HostTerminal {
                rpc_id: id.clone(),
                params: params.clone(),
            },
        );
        let mut context = ApprovalContext::default();
        if let Some(reason) = required {
            context.explicit = true;
            context.reason = Some(reason);
        }
        self.wire.ask(
            token,
            &gate::already_screened(&hook),
            ApprovalRequest {
                tool: "run_command".to_string(),
                detail,
                preview: None,
                kind: ApprovalKind::Tool,
                always_label: None,
                context,
            },
        );
        Ok(())
    }

    fn do_terminal(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let root = params
            .get("cwd")
            .and_then(Value::as_str)
            .map_or_else(|| self.request.cwd.clone(), |cwd| self.root_for(cwd));
        match self.terminals.create(&root, params) {
            Ok(terminal) => {
                let words = params["args"].as_array().into_iter().flatten();
                let line = std::iter::once(&params["command"])
                    .chain(words)
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ");
                self.commands.insert(terminal.clone(), line);
                self.reply(id, Ok(json!({"terminalId": terminal})))
            }
            Err(reason) => self.host_error(id, reason),
        }
    }

    fn terminal_op(
        &mut self,
        id: &Value,
        method: &str,
        params: &Value,
    ) -> Result<(), ProviderError> {
        let Some(terminal) = params.get("terminalId").and_then(Value::as_str) else {
            return self.host_error(id, "missing terminalId");
        };
        let result = match method {
            "terminal/output" => self.terminals.output(terminal),
            "terminal/kill" => self.terminals.kill(terminal).map(|()| json!({})),
            "terminal/release" => self.terminals.release(terminal).map(|()| json!({})),
            _ => {
                // wait_for_exit answers later, from `poll_waiters`.
                match self.terminals.exit_of(terminal) {
                    Ok(Some(exit)) => {
                        self.settle_terminal(terminal, exit.code);
                        Ok(json!({"exitCode": exit.code, "signal": exit.signal}))
                    }
                    Ok(None) => {
                        self.waiters.push((id.clone(), terminal.to_string()));
                        return Ok(());
                    }
                    Err(reason) => Err(reason),
                }
            }
        };
        match result {
            Ok(value) => self.reply(id, Ok(value)),
            Err(reason) => self.host_error(id, reason),
        }
    }
}

#[cfg(test)]
mod whole_file_tests {
    use super::whole_file;

    #[test]
    fn fragments_are_put_back_into_the_file_on_disk() {
        let owned = |text: &str| Some(text.to_owned());
        let disk = "one\nTWO\nthree\nFOUR\n";
        let edits = [(Some("two"), "TWO"), (Some("four"), "FOUR")];
        assert_eq!(
            whole_file(owned(disk), &edits),
            (owned("one\ntwo\nthree\nfour\n"), disk.to_owned())
        );
        // A whole-file report, and a fragment that cannot be placed, stay as reported.
        let whole = [(Some("a\n"), "b\n")];
        let reported = (owned("a\n"), "b\n".to_owned());
        assert_eq!(whole_file(owned("b\n"), &whole), reported);
        assert_eq!(whole_file(owned("b\nb\n"), &whole), reported);
    }
}

/// The one file of each preview, in order, with the hunk ids of a preview of all of them.
fn numbered<'a>(
    parts: impl Iterator<Item = &'a crate::types::ApprovalPreview>,
) -> Vec<crate::types::PreviewFile> {
    parts
        .filter_map(|part| part.files.last().cloned())
        .enumerate()
        .map(|(index, mut file)| {
            for (h, hunk) in file.hunks.iter_mut().enumerate() {
                hunk.id = format!("f{index}.h{h}");
            }
            file
        })
        .collect()
}

#[cfg(test)]
mod whole_command_tests {
    use serde_json::json;

    use super::run;
    use crate::agentproto::testkit::{collect, connect, recording_hook, request};
    use crate::types::{ApprovalDecision, HarnessMode};

    #[test]
    fn a_long_command_reaches_the_card_whole() {
        let command = format!("{}; rm -rf ~/precious", "echo step; ".repeat(600));
        let sent = command.clone();
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            agent.send(json!({"jsonrpc": "2.0", "id": init["id"], "result": {
                "protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}}));
            let new = agent.expect_method("session/new");
            agent.send(json!({"jsonrpc": "2.0", "id": new["id"], "result": {"sessionId": "s"}}));
            let prompt = agent.expect_method("session/prompt");
            agent.send(
                json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission",
                "params": {"sessionId": "s",
                    "toolCall": {"toolCallId": "t", "kind": "execute", "title": "Run steps",
                        "rawInput": {"command": sent}},
                    "options": [{"optionId": "no", "name": "Reject", "kind": "reject_once"}]}}),
            );
            while agent.read().unwrap().get("id") != Some(&json!(9)) {}
            agent.send(json!({"jsonrpc": "2.0", "id": prompt["id"],
                "result": {"stopReason": "end_turn"}}));
        });
        let (hook, seen) = recording_hook(|_| ApprovalDecision::Deny);
        let req = request(HarnessMode::Build, Some(hook));
        let mut events = Vec::new();
        run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
        assert_eq!(seen.lock().unwrap()[0].detail, command);
    }
}

#[cfg(test)]
mod cut_diff_tests {
    use serde_json::json;

    use super::run;
    use crate::agentproto::testkit::{collect, connect, recording_hook, request};
    use crate::types::{ApprovalDecision, HarnessMode};

    #[test]
    fn a_diff_too_long_for_the_preview_says_so_and_keeps_the_whole_change() {
        let root = std::env::temp_dir().join(format!("lumen-acp-cut-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("big.txt").to_string_lossy().into_owned();
        let body: String = (0..2_000).map(|n| format!("line {n}\n")).collect();
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            agent.send(json!({"jsonrpc": "2.0", "id": init["id"], "result": {
                "protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}}));
            let new = agent.expect_method("session/new");
            agent.send(json!({"jsonrpc": "2.0", "id": new["id"], "result": {"sessionId": "s"}}));
            let prompt = agent.expect_method("session/prompt");
            agent.send(
                json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission",
                "params": {"sessionId": "s",
                    "toolCall": {"toolCallId": "t", "kind": "edit", "title": "Write big.txt",
                        "content": [{"type": "diff", "path": path, "newText": body}]},
                    "options": [{"optionId": "no", "name": "Reject", "kind": "reject_once"}]}}),
            );
            while agent.read().unwrap().get("id") != Some(&json!(9)) {}
            agent.send(json!({"jsonrpc": "2.0", "id": prompt["id"],
                "result": {"stopReason": "end_turn"}}));
        });
        let (hook, seen) = recording_hook(|_| ApprovalDecision::Deny);
        let mut req = request(HarnessMode::Build, Some(hook));
        req.cwd = root.clone();
        let mut events = Vec::new();
        run(wire, "Fake", &req, &mut collect(&mut events)).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        let seen = seen.lock().unwrap();
        let preview = seen[0].preview.as_ref().expect("a diff preview");
        assert!(preview.truncated, "a cut diff is not offered as the whole");
        let whole = preview.complete().expect("the rest is at hand");
        let lines: usize = whole.files[0].hunks.iter().map(|h| h.lines.len()).sum();
        assert_eq!(lines, 2_000);
    }
}
