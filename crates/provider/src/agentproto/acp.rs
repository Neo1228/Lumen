//! Agent Client Protocol client (JSON-RPC 2.0 over stdio).
//!
//! Spec: Agent Client Protocol, version 1. One call to [`run_with`] is one turn:
//! `initialize`, `session/new` (or `session/resume` / `session/load` when the host stored a
//! session id), `session/prompt`, streamed `session/update` notifications, then teardown.
//! The client answers `session/request_permission`, `fs/read_text_file`, `fs/write_text_file`,
//! `terminal/*` and `elicitation/create`.
//!
//! An agent may be held by a host that outlives the app ([`super::hosted`]): closing the app then
//! leaves the turn running, and [`send_acp`] with a reattaching [`HostLink`] rebuilds it from
//! the kept lines and answers what the agent still waits for.

mod calls;
mod caps;
mod config_options;
mod fs;
mod requests;
mod session_config;
#[cfg(test)]
mod sessions_tests;
mod terminal;
mod turn_drive;
mod updates;
mod usage;
pub use calls::AgentCalls;
pub(super) use caps::launch_args;
use caps::{
    AgentCaps, asking_mode, call_files, client_capabilities, env_set, gate_name, keeps_asking,
    parse_caps, raw_command, status_of, tool_name,
};
#[cfg(test)]
pub(crate) use turn_drive::run;
pub(crate) use turn_drive::run_with;
use turn_drive::{report_session_models, run_turn};
#[cfg(test)]
use updates::whole_file;
use updates::{content_text, decoded, outcome, pick};

mod hosted_turn;
mod out_of_turn;

mod sessions;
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
    let mut cmd = lumen_common::proc::agent_command(lumen_common::host::program(&agent.command));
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
    /// A read of a secret path.
    HostRead {
        rpc_id: Value,
        path: PathBuf,
        line: Option<u64>,
        limit: Option<u64>,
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
    /// Calls the person always allows in this turn, as kind and subject: these and no others.
    always: Vec<(String, String)>,
    /// Single approvals of a permission request, each good for the one fs/terminal call that
    /// follows: the kind and, when the request named it, the command or file approved.
    granted: Vec<(String, Option<String>)>,
    written: HashSet<PathBuf>,
    cancel_at: Option<Instant>,
    replaying: bool,
    /// Tokens the prompts of this turn measured; `None` while no answer stated any.
    spent: Option<usage::Tokens>,
    /// Cumulative session cost the agent last reported (it counts the whole session).
    cost: Option<f64>,
    /// The turn continues a stored session, so earlier turns' cost is already counted.
    resumed: bool,
    /// The agent stated a cost during this turn.
    priced: bool,
    /// Child sessions the agent announced, by session id.
    children: HashMap<String, sessions::Child>,
    /// Messages a child sent to the main session: message id to the child's row.
    reports: HashMap<String, String>,
    /// The reported context compactions, by id.
    compactions: HashMap<String, sessions::Compaction>,
    session_info: Value,
    /// The `configOptions` of the open session, as last reported.
    config: Value,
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
