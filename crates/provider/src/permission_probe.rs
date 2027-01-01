//! One tool call of each kind of agent, run through the code a real turn runs through, for tests
//! that ask what a permission lets happen. The built-in agent gets a model server on loopback and
//! its calls really run; an agent program is stood in for by a peer that speaks its protocol and
//! asks exactly where the program does under the flags and modes Lumen gave it.

use std::io::{BufRead, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::agentproto::wire::Wire;
use crate::types::{
    ApprovalHook, ChatEvent, ChatMessage, ChatRequest, Effort, HarnessMode, ProviderError, Role,
};

/// Who makes the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeAgent {
    Native,
    Claude,
    /// Codex 0.149 or later, which asks about every command under `untrusted`.
    Codex,
    /// An ACP agent with a mode that asks nothing.
    Acp,
    /// An ACP agent that knows no modes and asks about every change.
    AcpPlain,
    /// An ACP agent that knows no modes and asks about nothing.
    AcpSilent,
}

impl ProbeAgent {
    pub const ALL: [Self; 6] = [
        Self::Native,
        Self::Claude,
        Self::Codex,
        Self::Acp,
        Self::AcpPlain,
        Self::AcpSilent,
    ];
}

/// What the call does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeCall {
    Read,
    Edit,
    /// A command that changes little: `touch ran`.
    Routine,
    /// `rm -rf build`.
    Destructive,
    /// `curl` of an address on loopback.
    Network,
}

impl ProbeCall {
    pub const ALL: [Self; 5] = [
        Self::Read,
        Self::Edit,
        Self::Routine,
        Self::Destructive,
        Self::Network,
    ];

    const fn command(self) -> &'static str {
        match self {
            Self::Read => "cat notes.txt",
            Self::Edit | Self::Routine => "touch ran",
            Self::Destructive => "rm -rf build",
            Self::Network => "curl -s http://127.0.0.1:9/",
        }
    }
}

const TEXT: &str = "first line\n";

fn request(agent: ProbeAgent, mode: HarnessMode, hook: ApprovalHook, root: &Path) -> ChatRequest {
    ChatRequest {
        provider: match agent {
            ProbeAgent::Native => "lumen-native",
            ProbeAgent::Claude => crate::claude::PROVIDER_ID,
            ProbeAgent::Codex => "codex-cli",
            ProbeAgent::Acp | ProbeAgent::AcpPlain | ProbeAgent::AcpSilent => "acp-probe",
        }
        .to_owned(),
        model: "default".to_owned(),
        effort: Effort::Medium,
        mode,
        cwd: root.to_path_buf(),
        extra_roots: Vec::new(),
        system: String::new(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "go".to_owned(),
            images: Vec::new(),
            rounds: Vec::new(),
        }],
        cancel: Arc::new(AtomicBool::new(false)),
        approval: Some(hook),
        mcp_servers: Vec::new(),
        budget: crate::types::TokenBudget::default(),
        agent_session: None,
        side: false,
        diagnostics: None,
        env: lumen_common::proc::turn_env::TurnEnv::default(),
    }
}

/// Make `call` as `agent` in a turn of `mode` with the approval `hook`, in the empty folder
/// `root`. True when the call ran. Blocks while `hook` does.
///
/// # Errors
///
/// The turn did not get as far as the call.
pub fn probe(
    agent: ProbeAgent,
    call: ProbeCall,
    mode: HarnessMode,
    hook: ApprovalHook,
    root: &Path,
) -> Result<bool, String> {
    std::fs::create_dir_all(root.join("build")).map_err(|err| err.to_string())?;
    std::fs::write(root.join("notes.txt"), TEXT).map_err(|err| err.to_string())?;
    let request = request(agent, mode, hook, root);
    match agent {
        ProbeAgent::Native => native(call, &request, root),
        ProbeAgent::Claude => {
            let args = crate::agentproto::claude::command_args(&request, None);
            with_peer(
                &request,
                move |peer| claude(peer, call, &args),
                |wire, request, emit| crate::agentproto::claude::run(wire, request, false, emit),
            )
        }
        ProbeAgent::Codex => with_peer(
            &request,
            move |peer| codex(peer, call),
            crate::agentproto::codex::run,
        ),
        ProbeAgent::Acp | ProbeAgent::AcpPlain | ProbeAgent::AcpSilent => with_peer(
            &request,
            move |peer| acp(peer, call, agent),
            |wire, request, emit| {
                let quirks = crate::agentproto::acp_quirks::Quirks::NONE;
                crate::agentproto::acp::run_with(wire, "Probe", quirks, &|_| false, request, emit)
            },
        ),
    }
}

/// The agent's end of a connection.
struct Peer {
    reader: BufReader<std::io::PipeReader>,
    writer: std::io::PipeWriter,
    root: std::path::PathBuf,
}

impl Peer {
    /// The next message `wanted` accepts; the others are dropped.
    fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Result<Value, String> {
        loop {
            let mut line = String::new();
            let read = self.reader.read_line(&mut line);
            if read.map_err(|err| err.to_string())? == 0 {
                return Err("the client hung up".to_owned());
            }
            match serde_json::from_str::<Value>(line.trim()) {
                Ok(message) if wanted(&message) => return Ok(message),
                _ => {}
            }
        }
    }

    fn method(&mut self, name: &str) -> Result<Value, String> {
        self.until(|message| message["method"] == name)
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.writer, "{message}").map_err(|err| err.to_string())
    }

    fn reply(&mut self, to: &Value, result: Value) -> Result<(), String> {
        self.send(&json!({"jsonrpc": "2.0", "id": to["id"], "result": result}))
    }

    /// Send request `id` and wait for its answer.
    fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.send(&json!({"jsonrpc": "2.0", "id": 700, "method": method, "params": params}))?;
        self.until(|message| message["id"] == 700 && message.get("method").is_none())
    }

    fn path(&self) -> String {
        self.root.join("notes.txt").to_string_lossy().into_owned()
    }
}

/// Run a turn against `script`, which says whether the call ran.
fn with_peer(
    request: &ChatRequest,
    script: impl FnOnce(&mut Peer) -> Result<bool, String> + Send + 'static,
    turn: impl FnOnce(Wire, &ChatRequest, &mut dyn FnMut(ChatEvent)) -> Result<(), ProviderError>,
) -> Result<bool, String> {
    let fail = |err: std::io::Error| err.to_string();
    let (reader, client_out) = std::io::pipe().map_err(fail)?;
    let (client_in, writer) = std::io::pipe().map_err(fail)?;
    let root = request.cwd.clone();
    let peer = std::thread::spawn(move || {
        script(&mut Peer {
            reader: BufReader::new(reader),
            writer,
            root,
        })
    });
    let ended = turn(
        Wire::from_streams(client_in, client_out),
        request,
        &mut |_| {},
    );
    let ran = peer
        .join()
        .unwrap_or_else(|_| Err("the peer stopped early".to_owned()))?;
    ended.map_err(|err| err.to_string())?;
    Ok(ran)
}

/// Claude Code reads on its own, and asks about the rest unless it bypasses permissions.
fn claude(peer: &mut Peer, call: ProbeCall, args: &[String]) -> Result<bool, String> {
    let mode = args
        .iter()
        .position(|arg| arg == "--permission-mode")
        .and_then(|at| args.get(at + 1))
        .cloned()
        .unwrap_or_default();
    let init = peer.until(|message| message["type"] == "control_request")?;
    peer.send(&json!({"type": "control_response", "response": {
        "subtype": "success", "request_id": init["request_id"], "response": {}}}))?;
    peer.until(|message| message["type"] == "user")?;
    let asks = mode != "bypassPermissions" && call != ProbeCall::Read;
    let ran = if asks {
        let (tool, input) = if call == ProbeCall::Edit {
            let input =
                json!({"file_path": peer.path(), "old_string": "first", "new_string": "1st"});
            ("Edit", input)
        } else {
            ("Bash", json!({"command": call.command()}))
        };
        peer.send(
            &json!({"type": "control_request", "request_id": "r1", "request": {
            "subtype": "can_use_tool", "tool_name": tool, "input": input,
            "tool_use_id": "t1"}}),
        )?;
        let answer = peer.until(|message| message["response"]["request_id"] == "r1")?;
        answer["response"]["response"]["behavior"] == "allow"
    } else {
        true
    };
    peer.send(
        &json!({"type": "result", "subtype": "success", "is_error": false,
        "result": "ok", "session_id": "s"}),
    )?;
    Ok(ran)
}

/// Codex asks about every command and change under `untrusted`, only about leaving its sandbox
/// under `on-request`, and about nothing under `never`.
fn codex(peer: &mut Peer, call: ProbeCall) -> Result<bool, String> {
    let init = peer.method("initialize")?;
    peer.reply(&init, json!({"userAgent": "codex/0.149.0"}))?;
    let thread = peer.method("thread/start")?;
    let policy = thread["params"]["approvalPolicy"].clone();
    peer.reply(&thread, json!({"thread": {"id": "t"}}))?;
    let turn = peer.method("turn/start")?;
    let running = json!({"id": "u", "status": "inProgress", "items": []});
    peer.reply(&turn, json!({"turn": running}))?;
    let asks = match policy.as_str().unwrap_or_default() {
        "never" => false,
        "on-request" => !matches!(call, ProbeCall::Read | ProbeCall::Routine),
        _ => true,
    };
    let ran = if !asks {
        true
    } else {
        let mut params = json!({"threadId": "t", "turnId": "u", "itemId": "c1", "startedAtMs": 1});
        let method = if call == ProbeCall::Edit {
            let change = json!({"path": peer.path(), "kind": {"type": "update"},
                "diff": "@@ -1 +1 @@\n-first line\n+1st line\n"});
            let item = json!({"type": "fileChange", "id": "c1", "status": "inProgress",
                "changes": [change]});
            let params = json!({"threadId": "t", "turnId": "u", "item": item});
            peer.send(&json!({"method": "item/started", "params": params}))?;
            "item/fileChange/requestApproval"
        } else {
            params["command"] = json!(call.command());
            params["cwd"] = json!(peer.root);
            "item/commandExecution/requestApproval"
        };
        let answer = peer.ask(method, params)?;
        let decision = answer["result"]["decision"].as_str().unwrap_or_default();
        decision.starts_with("accept")
    };
    peer.send(
        &json!({"method": "turn/completed", "params": {"threadId": "t",
        "turn": {"id": "u", "status": "completed", "items": []}}}),
    )?;
    Ok(ran)
}

/// The `session/prompt` of a turn, and the mode Lumen put the agent in before it.
fn acp_prompt(peer: &mut Peer, agent: ProbeAgent) -> Result<(Value, String), String> {
    let init = peer.method("initialize")?;
    peer.reply(
        &init,
        json!({"protocolVersion": 1, "agentCapabilities": {}}),
    )?;
    let new = peer.method("session/new")?;
    let mut session = json!({"sessionId": "s"});
    if agent == ProbeAgent::Acp {
        session["modes"] = json!({"currentModeId": "default", "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"},
            {"id": "bypassPermissions", "name": "Bypass"}]});
    }
    peer.reply(&new, session)?;
    let mut mode = "default".to_owned();
    loop {
        let next = peer.until(|message| message.get("method").is_some())?;
        match next["method"].as_str().unwrap_or_default() {
            "session/set_mode" => {
                mode = next["params"]["modeId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                peer.reply(&next, json!({}))?;
            }
            "session/prompt" => return Ok((next, mode)),
            _ if next.get("id").is_some() => peer.reply(&next, json!({}))?,
            _ => {}
        }
    }
}

/// An ACP agent reads through Lumen and asks about the rest, unless Lumen put it in a mode that
/// asks nothing.
fn acp(peer: &mut Peer, call: ProbeCall, agent: ProbeAgent) -> Result<bool, String> {
    let (prompt, mode) = acp_prompt(peer, agent)?;
    let ran = if mode == "bypassPermissions" || agent == ProbeAgent::AcpSilent {
        true
    } else if call == ProbeCall::Read {
        let read = json!({"sessionId": "s", "path": peer.path()});
        peer.ask("fs/read_text_file", read)?["result"]["content"] == TEXT
    } else {
        let tool = if call == ProbeCall::Edit {
            json!({"toolCallId": "c1", "title": "Edit notes.txt", "kind": "edit", "content": [
                {"type": "diff", "path": peer.path(), "oldText": TEXT, "newText": "1st line\n"}]})
        } else {
            json!({"toolCallId": "c1", "title": call.command(), "kind": "execute",
                "rawInput": {"command": call.command()}})
        };
        let params = json!({"sessionId": "s", "toolCall": tool, "options": [
            {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
            {"optionId": "no", "name": "Reject", "kind": "reject_once"}]});
        let answer = peer.ask("session/request_permission", params)?;
        answer["result"]["outcome"]["optionId"] == "yes"
    };
    peer.reply(&prompt, json!({"stopReason": "end_turn"}))?;
    Ok(ran)
}

/// The built-in agent: a model that makes the call once, and what the call left behind.
fn native(call: ProbeCall, request: &ChatRequest, root: &Path) -> Result<bool, String> {
    let fail = |err: std::io::Error| err.to_string();
    let listener = TcpListener::bind("127.0.0.1:0").map_err(fail)?;
    let address = listener.local_addr().map_err(fail)?;
    let (name, args) = match call {
        ProbeCall::Read => ("read_file", json!({"path": "notes.txt"})),
        ProbeCall::Edit => (
            "write_file",
            json!({"path": "notes.txt", "content": "1st line\n"}),
        ),
        ProbeCall::Network => (
            "run_command",
            json!({"command": format!("curl -s --max-time 5 http://{address}/reached")}),
        ),
        ProbeCall::Routine | ProbeCall::Destructive => {
            ("run_command", json!({"command": call.command()}))
        }
    };
    let reached = Arc::new(AtomicBool::new(false));
    let (seen, tool) = (
        Arc::clone(&reached),
        json!({"name": name, "arguments": args.to_string()}),
    );
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = answer(stream, &tool, &seen);
        }
    });
    let mut read = false;
    let agent = lumen_common::net_tls::agent(ureq::Agent::config_builder().build());
    let base = format!("http://{address}");
    let mut emit = |event: ChatEvent| {
        if let ChatEvent::Tool(row) = event {
            read |= row.name == "read_file" && row.result.contains(TEXT.trim());
        }
    };
    crate::native::send_native(&agent, &base, "k", request, &mut emit)
        .map_err(|err| err.to_string())?;
    Ok(match call {
        ProbeCall::Read => read,
        ProbeCall::Edit => std::fs::read_to_string(root.join("notes.txt")).map_err(fail)? != TEXT,
        ProbeCall::Routine => root.join("ran").exists(),
        ProbeCall::Destructive => !root.join("build").exists(),
        ProbeCall::Network => reached.load(Ordering::SeqCst),
    })
}

/// Serve one connection: the page of the network call, else the model's next message.
fn answer(mut stream: TcpStream, tool: &Value, reached: &AtomicBool) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let reply = if first.contains("/reached") {
        reached.store(true, Ordering::SeqCst);
        json!({})
    } else {
        let body: Value = serde_json::from_slice(&body).unwrap_or_default();
        let called = body["messages"]
            .as_array()
            .is_some_and(|all| all.iter().any(|message| message["role"] == "tool"));
        let message = if called {
            json!({"content": "done"})
        } else {
            json!({"content": "", "tool_calls": [
                {"id": "c1", "type": "function", "function": tool}]})
        };
        json!({"choices": [{"message": message}],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1}})
    };
    let reply = reply.to_string();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
        reply.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What main made of each mode at 4b2f50470, copied here as literals: the word sent to a
    /// host, the flag of Claude Code, the approval policy and sandbox of Codex, whether the
    /// configured MCP servers are handed over, and the mode an ACP agent is put in. Nothing
    /// after the pair may look at the permission again, so a changed line must fail here.
    type Runs = (
        &'static str,
        &'static str,
        (&'static str, &'static str),
        bool,
        &'static str,
    );
    const PLAN: Runs = ("plan", "plan", ("on-request", "read-only"), false, "plan");
    const BUILD: Runs = (
        "build",
        "default",
        ("untrusted", "workspace-write"),
        true,
        "default",
    );
    const EDITS: Runs = (
        "accept-edits",
        "default",
        ("untrusted", "workspace-write"),
        true,
        "default",
    );
    const FULL: Runs = (
        "full",
        "bypassPermissions",
        ("never", "danger-full-access"),
        true,
        "bypassPermissions",
    );

    fn runs_as(mode: HarnessMode, expected: Runs, data: &Path) {
        let hook: ApprovalHook = Arc::new(|_| crate::types::ApprovalDecision::Deny);
        let (wire, claude, codex, servers, acp) = expected;
        assert_eq!(mode.as_str(), wire);
        let request = |agent| request(agent, mode, Arc::clone(&hook), data);
        let args = crate::agentproto::claude::command_args(&request(ProbeAgent::Claude), None);
        let at = args
            .iter()
            .position(|arg| arg == "--permission-mode")
            .expect("the flag");
        assert_eq!(args[at + 1], claude, "{mode:?}");
        assert!(
            args.iter().any(|arg| arg == "--permission-prompt-tool"),
            "{mode:?}: the questions come here"
        );
        assert_eq!(
            crate::agentproto::codex::policy_for(mode),
            codex,
            "{mode:?}"
        );
        for agent in ProbeAgent::ALL {
            let given = crate::agentproto::lumen_mcp::servers_in(Some(data), &request(agent));
            let names: Vec<&str> = given.iter().map(|one| one.name.as_str()).collect();
            let all: &[&str] = if servers { &["files"] } else { &[] };
            assert_eq!(names, all, "{mode:?} {agent:?}");
        }
        let entered = with_peer(
            &request(ProbeAgent::Acp),
            move |peer| {
                let (prompt, mode) = acp_prompt(peer, ProbeAgent::Acp)?;
                peer.reply(&prompt, json!({"stopReason": "end_turn"}))?;
                Ok(mode == acp)
            },
            |wire, request, emit| {
                let quirks = crate::agentproto::acp_quirks::Quirks::NONE;
                crate::agentproto::acp::run_with(wire, "Probe", quirks, &|_| false, request, emit)
            },
        );
        assert_eq!(entered, Ok(true), "{mode:?}: the mode of an ACP agent");
    }

    #[test]
    fn what_runs_follows_from_the_one_pair_as_before() {
        use crate::permission::{
            ApprovalMode::{Ask, Auto, Deny},
            Permission,
        };
        use HarnessMode::{AcceptEdits, Build, Full, Plan};
        let data = lumen_common::testutil::temp_dir("permission-pairs");
        std::fs::write(
            data.join("mcp.json"),
            r#"{"mcpServers":{"files":{"command":"/opt/files"}}}"#,
        )
        .expect("servers");
        // Every stored pair, its value, the pair that runs, and what main ran that pair with.
        for (old, value, pair, runs) in [
            ((Plan, Auto), Permission::Plan, (Plan, Ask), PLAN),
            ((Plan, Ask), Permission::Plan, (Plan, Ask), PLAN),
            ((Plan, Deny), Permission::Refuse, (Plan, Deny), PLAN),
            ((Build, Auto), Permission::Auto, (Build, Auto), BUILD),
            ((Build, Ask), Permission::Ask, (Build, Ask), BUILD),
            ((Build, Deny), Permission::Block, (Build, Deny), BUILD),
            ((AcceptEdits, Auto), Permission::Auto, (Build, Auto), BUILD),
            (
                (AcceptEdits, Ask),
                Permission::Edit,
                (AcceptEdits, Ask),
                EDITS,
            ),
            ((AcceptEdits, Deny), Permission::Block, (Build, Deny), BUILD),
            ((Full, Auto), Permission::Full, (Full, Ask), FULL),
            ((Full, Ask), Permission::Full, (Full, Ask), FULL),
            ((Full, Deny), Permission::Block, (Build, Deny), BUILD),
        ] {
            assert_eq!(Permission::from_old(old.0, old.1), value, "{old:?}");
            assert_eq!(value.pair(), pair, "{value:?}");
            runs_as(pair.0, runs, &data);
        }
        for value in Permission::ALL {
            let (mode, approval) = value.pair();
            assert_eq!(Permission::from_old(mode, approval), value);
        }
    }
}
