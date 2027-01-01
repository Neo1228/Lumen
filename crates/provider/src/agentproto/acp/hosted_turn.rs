//! A turn held by a host beyond the app's life: starting its agent there, and rebuilding the
//! turn from the kept lines in a later run.
//!
//! The history is replayed without side effects: reported text and tool calls are shown again,
//! requests that were already answered are left alone, and the ones the agent still waits for
//! are handled as if they had just arrived, so their cards come back.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use super::{AcpAgent, AgentSession, ChatEvent, ChatRequest, HostLink, HostedEvent, ProviderError};
use super::{Rpc, RpcError, Turn, Wire, ask, fail, pick, rpc, run_turn};
use crate::agentproto::hosted::AgentLaunch;

/// Longest note a host is asked to keep; a turn that needs more runs in the app.
const MAX_GUARD: usize = 1 << 20;

/// What both sides of a hosted agent had said when this run joined it.
pub(super) struct History(Vec<HostedEvent>);

/// The environment `command` would give the agent, as a host has to be told it.
fn launch_of(command: &mut Command, cwd: &Path) -> AgentLaunch {
    lumen_common::proc::apply_cwd_env(command);
    lumen_common::proc::withhold_lumen_secrets(command);
    lumen_common::proc::turn_env::apply(command);
    lumen_common::host::isolate(command);
    let mut env: BTreeMap<String, String> = lumen_common::proc::login_env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        // Windows keeps per-drive folders in variables that start with `=`.
        .filter(|(key, _)| !key.starts_with('='))
        .collect();
    for (key, value) in command.get_envs() {
        let key = key.to_string_lossy().into_owned();
        match value {
            Some(value) => env.insert(key, value.to_string_lossy().into_owned()),
            None => env.remove(&key),
        };
    }
    AgentLaunch {
        program: command.get_program().into(),
        args: command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect(),
        cwd: cwd.to_path_buf(),
        env: env.into_iter().collect(),
    }
}

/// Start the agent in the turn's host; `None` when it has to run in the app.
pub(super) fn start(
    slot: &AgentSession,
    link: &HostLink,
    command: &mut Command,
    cwd: &Path,
) -> Option<Wire> {
    let guard = slot.guard();
    if guard.as_ref().is_some_and(|guard| guard.len() > MAX_GUARD) {
        return None;
    }
    let mut agent = link.host.start(&link.key, &launch_of(command, cwd)).ok()?;
    if let Some(guard) = &guard {
        agent.control.keep_note(guard);
    }
    match Wire::hosted(agent) {
        Ok((wire, _)) => Some(wire),
        Err(_) => {
            link.host.stop(&link.key);
            None
        }
    }
}

/// Join the agent an earlier run started and finish its turn.
pub(super) fn rejoin(
    agent: &AcpAgent,
    slot: &AgentSession,
    link: &HostLink,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    let joined = link.host.attach(&link.key).and_then(|joined| {
        slot.set_guard(joined.note.clone());
        slot.set_truncated(joined.truncated);
        Wire::hosted(joined)
            .map(|(wire, events)| (wire, History(events)))
            .map_err(|err| err.to_string())
    });
    let (wire, history) = match joined {
        Ok(joined) => joined,
        Err(why) => {
            slot.set_held(false);
            let why = format!("{} could not be joined again: {why}", agent.label);
            return fail(emit, ProviderError::Other(why));
        }
    };
    run_turn(
        wire,
        &agent.label,
        agent.quirks,
        &|_| false,
        request,
        emit,
        Some(history),
    )
}

/// What the kept lines leave open.
#[derive(Default)]
struct Replay {
    /// Method of every request this client had sent, by id.
    sent: HashMap<u64, String>,
    prompt: Option<u64>,
    outcome: Option<Result<Value, RpcError>>,
    /// Requests of the agent nobody answered, oldest first.
    waiting: Vec<(Value, String, Value)>,
}

impl Turn<'_> {
    /// Rebuild the turn from `history`, answer what the agent waits for and finish it.
    pub(super) fn resume_history(&mut self, history: History) -> Result<(), ProviderError> {
        let mut replay = Replay::default();
        // What the kept lines report was checked by the run that saw it.
        self.history = true;
        for event in history.0 {
            match event {
                HostedEvent::Client(line) => self.replay_ours(&mut replay, &line),
                HostedEvent::Agent(line) => self.replay_theirs(&mut replay, &line),
                HostedEvent::Oversized { bytes } => {
                    return Err(crate::agentproto::wire::oversized(bytes));
                }
                HostedEvent::Live | HostedEvent::Exit { .. } => {}
            }
        }
        self.replaying = false;
        self.history = false;
        if let Some(slot) = &self.request.agent_session {
            slot.set_id(self.session_id.clone());
        }
        let Some(prompt) = replay.prompt else {
            return Err(ProviderError::Other(format!(
                "{} had not received the prompt when the app closed",
                self.label
            )));
        };
        if let Some(outcome) = replay.outcome {
            return self.prompted(outcome.map_err(super::CallErr::Rpc));
        }
        for (id, method, params) in replay.waiting {
            self.on_request(&id, &method, &params)?;
        }
        let response = self.response(prompt, "session/prompt");
        self.prompted(response)
    }

    /// A line an earlier run wrote: what it asked and what it answered.
    fn replay_ours(&mut self, replay: &mut Replay, line: &str) {
        match rpc::parse(line) {
            Some(Rpc::Request { id, method, params }) => {
                let Some(id) = id.as_u64() else {
                    return;
                };
                self.next_id = self.next_id.max(id);
                let session = params.get("sessionId").and_then(Value::as_str);
                match method.as_str() {
                    "session/prompt" => {
                        replay.prompt = Some(id);
                        // A stop check sent the agent back: only the last answer ends the turn.
                        replay.outcome = None;
                        self.session_id = session.map(str::to_string);
                    }
                    "session/resume" | "session/load" => {
                        self.resumed = true;
                        self.replaying = method == "session/load";
                        self.session_id = session.map(str::to_string);
                    }
                    _ => {}
                }
                replay.sent.insert(id, method);
            }
            Some(Rpc::Response { id, result }) => {
                if let Some(at) = replay.waiting.iter().position(|(asked, ..)| *asked == id) {
                    let (_, method, params) = replay.waiting.remove(at);
                    if let Ok(result) = result {
                        self.replay_answer(&method, &params, &result);
                    }
                }
            }
            Some(Rpc::Notification { .. }) | None => {}
        }
    }

    /// A line the agent wrote: an answer to us, a report, or a request of its own.
    fn replay_theirs(&mut self, replay: &mut Replay, line: &str) {
        match rpc::parse(line) {
            Some(Rpc::Response { id, result }) => {
                let Some(id) = id.as_u64() else {
                    return;
                };
                match replay.sent.get(&id).map(String::as_str) {
                    Some(_) if replay.prompt == Some(id) => replay.outcome = Some(result),
                    Some("session/new") => {
                        if let Ok(result) = result {
                            self.session_id = result
                                .get("sessionId")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            self.session_info = result;
                            self.resumed = false;
                        }
                    }
                    Some("session/resume" | "session/load") => {
                        self.replaying = false;
                        match result {
                            Ok(result) => self.session_info = result,
                            Err(_) => self.resumed = false,
                        }
                    }
                    _ => {}
                }
            }
            Some(Rpc::Notification { method, params }) => {
                if method == "session/update" {
                    self.on_update(&params);
                }
            }
            Some(Rpc::Request { id, method, params }) => {
                replay.waiting.push((id, method, params));
            }
            None => {}
        }
    }

    /// What an earlier answer still means for the rest of the turn.
    fn replay_answer(&mut self, method: &str, params: &Value, result: &Value) {
        let scoped = self.child_request(method, params);
        let params = scoped.as_ref().unwrap_or(params);
        match method {
            "fs/write_text_file" => {
                // Already reported as a change by the run that wrote it.
                if let Some(path) = params.get("path").and_then(Value::as_str)
                    && let Ok(full) =
                        crate::agentproto::acp_host::resolve_in_root(&self.root_for(path), path)
                {
                    self.written.insert(full);
                }
            }
            "session/request_permission" => {
                let chosen = result.pointer("/outcome/optionId").and_then(Value::as_str);
                let options: Vec<(String, String)> = params
                    .get("options")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|option| {
                        Some((
                            option.get("optionId")?.as_str()?.to_string(),
                            option.get("kind")?.as_str()?.to_string(),
                        ))
                    })
                    .collect();
                let allowed =
                    |kinds: &[&str]| chosen.is_some() && pick(&options, kinds).as_deref() == chosen;
                let kind = params
                    .pointer("/toolCall/kind")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| {
                        let call = params.pointer("/toolCall/toolCallId")?.as_str()?;
                        self.tools.get(call).map(|note| note.kind.clone())
                    });
                let Some(kind) = kind else {
                    return;
                };
                if kind == "switch_mode" {
                    let approved = allowed(&["allow_once"]) || allowed(&["allow_always"]);
                    self.emit(ChatEvent::Tool(ask::plan_receipt(approved, None)));
                }
                // Only the lasting choice carries over; a single approval is asked again.
                if allowed(&["allow_always"]) {
                    let subject = self.subject_of(&kind, &params["toolCall"]);
                    if subject.is_some() {
                        self.grant_always(kind, subject);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::agentproto::acp_quirks::Quirks;
    use crate::agentproto::testkit::{collect, deltas, recording_hook, request};
    use crate::types::{ApprovalDecision, HarnessMode};

    fn client(value: Value) -> HostedEvent {
        HostedEvent::Client(value.to_string())
    }

    fn agent(value: Value) -> HostedEvent {
        HostedEvent::Agent(value.to_string())
    }

    fn update(text: &str) -> HostedEvent {
        agent(
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s",
            "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}}),
        )
    }

    fn permission(id: u64, command: &str) -> HostedEvent {
        agent(
            json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission","params":{
            "sessionId":"s",
            "toolCall":{"toolCallId":format!("c{id}"),"kind":"execute","title":command},
            "options":[{"optionId":"yes","kind":"allow_once","name":"Allow"},
                       {"optionId":"no","kind":"reject_once","name":"Reject"}]}}),
        )
    }

    #[test]
    fn answered_requests_are_left_alone_and_the_open_one_is_asked_again() {
        let history = vec![
            client(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})),
            client(
                json!({"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"sessionId":"s"}}),
            ),
            update("before "),
            permission(70, "first"),
            client(
                json!({"jsonrpc":"2.0","id":70,"result":{"outcome":{"outcome":"selected","optionId":"yes"}}}),
            ),
            permission(71, "second"),
        ];
        let (answer_tx, answer_rx) = std::sync::mpsc::channel();
        // The joined agent: it finishes once its open request is answered.
        let wire = crate::agentproto::testkit::connect(move |mut agent| {
            if let Some(reply) = agent.read() {
                let _ = answer_tx.send(reply);
            }
            agent.send(json!({"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}));
            while agent.read().is_some() {}
        });
        let (hook, asked) = recording_hook(|_| ApprovalDecision::Approve);
        let request = request(HarnessMode::Build, Some(hook));
        let mut events = Vec::new();
        let result = run_turn(
            wire,
            "Agent",
            Quirks::NONE,
            &|_| false,
            &request,
            &mut collect(&mut events),
            Some(History(history)),
        );
        assert!(result.is_ok(), "{result:?}");
        let asked = asked.lock().map(|asked| asked.len()).unwrap_or(0);
        assert_eq!(asked, 1, "only the unanswered request is a card again");
        let reply = answer_rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap_or_default();
        assert_eq!(reply["id"], 71);
        assert_eq!(reply["result"]["outcome"]["optionId"], "yes");
        assert_eq!(deltas(&events), "before ");
        assert!(matches!(events.last(), Some(ChatEvent::Done { text }) if text == "before "));
    }

    #[test]
    fn a_finished_turn_is_collected_and_one_without_a_prompt_fails() {
        let turn = |history: Vec<HostedEvent>| {
            let wire =
                crate::agentproto::testkit::connect(|mut agent| while agent.read().is_some() {});
            let mut events = Vec::new();
            let request = request(HarnessMode::Build, None);
            let result = run_turn(
                wire,
                "Agent",
                Quirks::NONE,
                &|_| false,
                &request,
                &mut collect(&mut events),
                Some(History(history)),
            );
            (result, events)
        };
        let (done, events) = turn(vec![
            client(
                json!({"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"sessionId":"s"}}),
            ),
            update("all of it"),
            agent(json!({"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}})),
        ]);
        assert!(done.is_ok(), "{done:?}");
        assert_eq!(deltas(&events), "all of it");
        let (lost, _) = turn(vec![update("x")]);
        assert!(lost.is_err_and(|err| err.to_string().contains("had not received the prompt")));
    }

    #[test]
    fn a_follow_up_prompt_is_waited_for_not_ended_by_the_first_answer() {
        let prompt = |id: u64| {
            client(
                json!({"jsonrpc":"2.0","id":id,"method":"session/prompt","params":{"sessionId":"s"}}),
            )
        };
        // The stop check sent the agent back, and the app closed while it worked on that.
        let history = vec![
            prompt(3),
            update("first "),
            agent(json!({"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}})),
            prompt(4),
        ];
        let wire = crate::agentproto::testkit::connect(|mut joined| {
            let HostedEvent::Agent(line) = update("second") else {
                return;
            };
            joined.send(serde_json::from_str(&line).unwrap_or_default());
            joined.send(json!({"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn"}}));
            while joined.read().is_some() {}
        });
        let mut events = Vec::new();
        let result = run_turn(
            wire,
            "Agent",
            Quirks::NONE,
            &|_| false,
            &request(HarnessMode::Build, None),
            &mut collect(&mut events),
            Some(History(history)),
        );
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(deltas(&events), "first second");
    }
}
