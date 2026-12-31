//! `lumen hook gate --agent <id>`: the workspace's pre-tool gates for an agent CLI running in a
//! terminal. The CLI's hook payload arrives on stdin and the decision leaves on stdout in that
//! CLI's own format. It reads the trusted `.lumen/hooks.json` from disk, so no app has to run.
//!
//! Gates apply in Lumen's terminal panes (`LUMEN_PANE_KEY`), and everywhere once the user says
//! so with `lumen hook everywhere on`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use super::invalid_argument;
use crate::error::CliError;
use lumen_state::{GATE_EVERYWHERE, GATED_AGENTS, GateReply, agent_hooks_dir, gate_protocol};
use lumen_workspace::hook_gate::Verdict;
use lumen_workspace::tool_pipeline::{GateSet, Pipeline, ToolCall};

/// Largest hook payload read.
const MAX_PAYLOAD: u64 = 8 * 1024 * 1024;
/// How long the gates may take. The installed hook entry is given 600 s, and most CLIs run the
/// call when a hook is late, so the refusal has to come first.
const DEADLINE: Duration = Duration::from_secs(570);

const USAGE: &str = "usage: lumen hook gate --agent <id> [--data-dir DIR] | lumen hook everywhere <on|off> [--data-dir DIR]";

pub(super) fn run_hook(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let mut agent = None;
    let mut data_dir = data_dir.map(Path::to_path_buf);
    let mut words = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--agent" => agent = rest.next().cloned(),
            "--data-dir" => data_dir = rest.next().map(PathBuf::from),
            other => words.push(other),
        }
    }
    let data_dir = data_dir.unwrap_or_else(lumen_provider::lumen_data_dir);
    match (words.as_slice(), agent) {
        (["gate"], Some(agent)) => {
            if !GATED_AGENTS.contains(&agent.as_str()) {
                return Err(invalid_argument(format!(
                    "no hook of '{agent}' can block a call; supported: {}",
                    GATED_AGENTS.join(", ")
                )));
            }
            let mut payload = String::new();
            // A payload that cannot be read is refused below, like one that is not JSON.
            let _ = std::io::stdin()
                .take(MAX_PAYLOAD)
                .read_to_string(&mut payload);
            let set = |name| {
                lumen_common::proc::login_env::var_os(name).is_some_and(|value| !value.is_empty())
            };
            let caller = Caller {
                in_pane: set("LUMEN_PANE_KEY"),
                chat_gated: set(lumen_provider::CHAT_GATED_ENV),
            };
            let project = lumen_common::proc::login_env::var_os("CLAUDE_PROJECT_DIR")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from);
            let limits = Limits {
                project,
                deadline: DEADLINE,
            };
            println!(
                "{}",
                gate_within(&agent, &payload, &data_dir, caller, limits)
            );
            Ok(0)
        }
        (["everywhere", state @ ("on" | "off")], None) => {
            let dir = agent_hooks_dir(&data_dir);
            let marker = dir.join(GATE_EVERYWHERE);
            let done = if *state == "on" {
                std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&marker, ""))
            } else {
                match std::fs::remove_file(&marker) {
                    Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
                    _ => Ok(()),
                }
            };
            done.map_err(|err| CliError::from(format!("{}: {err}", marker.display())))?;
            println!("gate hooks apply to agent CLIs outside Lumen: {state}");
            Ok(0)
        }
        _ => Err(invalid_argument(USAGE)),
    }
}

/// Where the hook was called from, as the environment tells.
#[derive(Clone, Copy)]
struct Caller {
    /// A terminal pane of Lumen.
    in_pane: bool,
    /// Under a chat of Lumen that gates this CLI itself.
    chat_gated: bool,
}

/// What the call of the hook command brings besides the payload.
struct Limits {
    /// The folder the CLI says its session started in.
    project: Option<PathBuf>,
    deadline: Duration,
}

/// The folder the call runs in: the nearest: the nearest one with a hook file, else the repository.
fn workspace_of(cwd: &Path) -> PathBuf {
    cwd.ancestors()
        .find(|dir| dir.join(".lumen/hooks.json").exists() || dir.join(".git").exists())
        .unwrap_or(cwd)
        .to_path_buf()
}

/// Whether the chat that marked its own CLI is the one calling: the mark is inherited by every
/// program that CLI starts, and only the chat's own session has someone to ask.
fn asked_by_chat(agent: &str, payload: &Value, data_dir: &Path, gates: &GateSet) -> bool {
    if !gate_protocol(agent).chat_asks {
        return false;
    }
    let Some(session) = payload.get("session_id").and_then(Value::as_str) else {
        // Claude Code always sends one; a payload without it cannot be told apart.
        return true;
    };
    if session.is_empty()
        || !session
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return false;
    }
    let Ok(folders) = std::fs::read_to_string(data_dir.join("chat-gated").join(session)) else {
        return false;
    };
    // The chat asks only for the rules of its own folders.
    let folders: Vec<PathBuf> = folders.lines().map(PathBuf::from).collect();
    gates
        .iter()
        .all(|(folder, _)| folders.iter().any(|known| known == folder))
}

#[cfg(test)]
fn gate(agent: &str, payload: &str, data_dir: &Path, caller: Caller) -> String {
    let limits = Limits {
        project: None,
        deadline: DEADLINE,
    };
    gate_within(agent, payload, data_dir, caller, limits)
}

/// The decision on one call of `agent`, ready to print.
fn gate_within(
    agent: &str,
    payload: &str,
    data_dir: &Path,
    caller: Caller,
    limits: Limits,
) -> String {
    let Caller {
        in_pane,
        chat_gated,
    } = caller;
    if !in_pane && !agent_hooks_dir(data_dir).join(GATE_EVERYWHERE).exists() {
        return no_decision(agent);
    }
    let payload: Option<Value> = serde_json::from_str(payload).ok();
    let cwd = payload
        .as_ref()
        .and_then(|payload| payload.get("cwd")?.as_str())
        .filter(|cwd| !cwd.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default();
    let cwd = lumen_common::paths::canonicalize(&cwd).unwrap_or(cwd);
    let workspace = workspace_of(&cwd);
    let input = payload
        .as_ref()
        .and_then(|payload| payload.get("tool_input"));
    let arguments = match input {
        // Some CLIs hand the arguments over as text.
        Some(Value::String(text)) => {
            serde_json::from_str(text).unwrap_or_else(|_| json!({"raw": text}))
        }
        Some(input) => input.clone(),
        None => json!({}),
    };
    // Relative paths are the CLI's, from the folder it works in.
    let paths: Vec<String> = ["path", "file_path", "notebook_path"]
        .iter()
        .find_map(|key| arguments.get(key)?.as_str())
        .map(|path| cwd.join(path).to_string_lossy().into_owned())
        .into_iter()
        .collect();
    let also: Vec<PathBuf> = limits.project.into_iter().collect();
    let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let gates = GateSet::load_for_terminal(data_dir, &cwd, &also, &files);
    if !gates.screens_calls() && !lumen_common::admin_policy::current().restricts_tools() {
        return no_decision(agent);
    }
    let Some(payload) = payload else {
        return reply(
            agent,
            &Verdict::Deny("Lumen's gate could not read the hook payload".to_owned()),
        );
    };
    let name = payload
        .get("tool_name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    // A payload of another shape would match no rule.
    if name.is_empty() || payload.get("tool_input").is_none_or(Value::is_null) {
        return reply(
            agent,
            &Verdict::Deny(
                "Lumen's gate could not tell which tool this hook call is about".to_owned(),
            ),
        );
    }
    let chat = chat_gated && asked_by_chat(agent, &payload, data_dir, &gates);
    let late = Arc::new(AtomicBool::new(false));
    let timer = Arc::clone(&late);
    let deadline = limits.deadline;
    // Ends with the process.
    std::thread::spawn(move || {
        std::thread::sleep(deadline);
        timer.store(true, Ordering::SeqCst);
    });
    let pipeline = Pipeline::new(Arc::new(gates), agent, Arc::clone(&late)).without_stop_checks();
    let call = ToolCall {
        agent,
        subagent: payload
            .get("agent_id")
            .is_some_and(|id| !id.is_null() && id != "main"),
        name,
        args: &arguments,
        paths: &paths,
        root: &workspace,
    };
    let verdict = pipeline.admit(&call);
    for unanswered in lumen_workspace::hook_gate::take_unanswered() {
        eprintln!(
            "lumen: plugin {} gave no answer before a tool call, so the call goes on: {}",
            unanswered.plugin, unanswered.reason
        );
    }
    if late.load(Ordering::SeqCst) {
        return reply(
            agent,
            &Verdict::Deny("Lumen's gate hooks did not finish in time".to_owned()),
        );
    }
    match verdict {
        // Lumen's chat runs this CLI and asks the person itself.
        Verdict::Ask(_) if chat => no_decision(agent),
        verdict => reply(agent, &verdict),
    }
}

/// What a CLI is told when the gates have nothing to say: its own permission rules apply.
fn no_decision(agent: &str) -> String {
    if gate_protocol(agent).silent_pass {
        String::new()
    } else {
        "{}".to_owned()
    }
}

fn reply(agent: &str, verdict: &Verdict) -> String {
    let (word, reason) = match verdict {
        Verdict::Allow => return no_decision(agent),
        Verdict::Ask(reason) => ("ask", reason.clone()),
        Verdict::Deny(reason) => ("deny", reason.clone()),
    };
    let protocol = gate_protocol(agent);
    // A hook that cannot ask a person refuses the call and says why.
    let (word, reason) = if word == "ask" && !protocol.can_ask {
        (
            "deny",
            format!("{reason} (this agent's hook cannot ask, so the call is refused)"),
        )
    } else {
        (word, reason)
    };
    match protocol.reply {
        GateReply::Decision => json!({"decision": word, "reason": reason}),
        GateReply::Flat => {
            json!({"permissionDecision": word, "permissionDecisionReason": reason})
        }
        GateReply::HookSpecificUnnamed => json!({"hookSpecificOutput": {
            "permissionDecision": word,
            "permissionDecisionReason": reason
        }}),
        GateReply::HookSpecific => json!({"hookSpecificOutput": {
            "hookEventName": protocol.event,
            "permissionDecision": word,
            "permissionDecisionReason": reason
        }}),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;
    use lumen_workspace::hooks;

    use super::*;

    fn trusted(config: &str) -> (TestDir, TestDir) {
        let root = TestDir::with_prefix("lumen-hook-gate", "root").canonical();
        let data = TestDir::with_prefix("lumen-hook-gate", "data").canonical();
        std::fs::create_dir_all(root.join(".lumen")).expect("mkdir");
        std::fs::create_dir_all(root.join("src")).expect("mkdir");
        std::fs::write(root.join(".lumen/hooks.json"), config).expect("write");
        let pending = hooks::pending_trust(&data, &root).expect("pending");
        hooks::trust(&data, &pending).expect("trust");
        (root, data)
    }

    fn payload(root: &Path, tool: &str, input: Value) -> String {
        // From a subfolder: the rules of the workspace still apply.
        json!({"hook_event_name": "PreToolUse", "cwd": root.join("src"),
               "tool_name": tool, "tool_input": input})
        .to_string()
    }

    const PANE: Caller = Caller {
        in_pane: true,
        chat_gated: false,
    };
    const OUTSIDE: Caller = Caller {
        in_pane: false,
        chat_gated: false,
    };

    #[cfg(unix)]
    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).expect("json")
    }

    #[cfg(unix)]
    #[test]
    fn each_agent_is_answered_in_its_own_format() {
        let (root, data) = trusted(
            r#"{"on_pre_tool_use":[
                {"command":"if grep -q '\"path\":\"secrets/'; then echo hands off >&2; exit 2; fi","tools":["write_file"]},
                {"command":"echo '{\"decision\":\"ask\",\"reason\":\"deploys\"}'","tools":["run_command"]}]}"#,
        );
        let secret = json!({"file_path": root.join("secrets/key"), "content": "x"});
        // Each CLI's own name for writing a file and for running a command.
        let agents = [
            ("claude", "Write", "Bash"),
            ("droid", "Create", "Execute"),
            ("qwen-code", "write_file", "run_shell_command"),
            ("kimi", "Write", "Bash"),
            ("copilot", "Write", "Bash"),
            ("gemini", "write_file", "run_shell_command"),
        ];
        assert_eq!(agents.len(), GATED_AGENTS.len());
        for (agent, write, shell) in agents {
            assert!(GATED_AGENTS.contains(&agent), "{agent}");
            let denied = parsed(&gate(
                agent,
                &payload(&root, write, secret.clone()),
                &data,
                PANE,
            ));
            let asked = parsed(&gate(
                agent,
                &payload(&root, shell, json!({"command": "deploy"})),
                &data,
                PANE,
            ));
            let decision = |reply: &Value| {
                reply
                    .get("decision")
                    .or_else(|| reply.get("permissionDecision"))
                    .or_else(|| reply.pointer("/hookSpecificOutput/permissionDecision"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            };
            assert_eq!(
                decision(&denied).as_deref(),
                Some("deny"),
                "{agent}: {denied}"
            );
            assert!(
                denied.to_string().contains("hands off"),
                "{agent}: {denied}"
            );
            let expected = if matches!(agent, "gemini" | "kimi") {
                "deny"
            } else {
                "ask"
            };
            assert_eq!(
                decision(&asked).as_deref(),
                Some(expected),
                "{agent}: {asked}"
            );
            let fine = gate(
                agent,
                &payload(&root, write, json!({"file_path": root.join("src/a")})),
                &data,
                PANE,
            );
            assert_eq!(fine, no_decision(agent), "{agent}");
        }
    }

    #[test]
    fn outside_a_lumen_pane_the_gates_wait_for_the_user_to_opt_in() {
        let (root, data) = trusted(r#"{"on_pre_tool_use":["exit 2"]}"#);
        let call = payload(&root, "Bash", json!({"command": "ls"}));
        assert_eq!(gate("claude", &call, &data, OUTSIDE), "{}");
        let marker = agent_hooks_dir(&data);
        std::fs::create_dir_all(&marker).expect("mkdir");
        std::fs::write(marker.join(GATE_EVERYWHERE), "").expect("write");
        assert!(gate("claude", &call, &data, OUTSIDE).contains("deny"));
    }

    #[test]
    fn a_folder_without_trusted_gates_is_left_alone_and_a_changed_one_is_refused() {
        let (root, data) = trusted(r#"{"on_pre_tool_use":["true"]}"#);
        let other = TestDir::with_prefix("lumen-hook-gate", "other").canonical();
        let call = payload(&other, "Bash", json!({"command": "ls"}));
        assert_eq!(gate("claude", &call, &data, PANE), "{}");
        assert_eq!(
            gate(
                "claude",
                "not json",
                &TestDir::new("lumen-hook-empty"),
                PANE
            ),
            "{}"
        );
        std::fs::write(root.join(".lumen/hooks.json"), r#"{"on_stop":["true"]}"#).expect("write");
        let call = payload(&root, "Bash", json!({"command": "ls"}));
        assert!(gate("claude", &call, &data, PANE).contains("deny"));
    }

    #[cfg(unix)]
    #[test]
    fn under_a_lumen_chat_the_hook_denies_but_does_not_ask_again() {
        let (root, data) = trusted(
            r#"{"on_pre_tool_use":[
                {"command":"echo '{\"decision\":\"ask\",\"reason\":\"r\"}'","tools":["web_fetch"]},
                {"command":"exit 2","tools":["run_command"]}]}"#,
        );
        let chat = Caller {
            in_pane: true,
            chat_gated: true,
        };
        let fetch = payload(&root, "WebFetch", json!({}));
        assert!(gate("claude", &fetch, &data, PANE).contains("ask"));
        assert_eq!(gate("claude", &fetch, &data, chat), "{}");
        let run = payload(&root, "Bash", json!({"command": "ls"}));
        assert!(gate("claude", &run, &data, chat).contains("deny"));
    }

    #[test]
    fn a_subfolder_with_its_own_git_keeps_the_repository_rules() {
        let (root, data) = trusted(r#"{"on_pre_tool_use":["exit 2"]}"#);
        std::fs::create_dir_all(root.join("vendor/lib/.git")).expect("mkdir");
        std::fs::create_dir_all(root.join("sub/.lumen")).expect("mkdir");
        std::fs::write(root.join("sub/.lumen/hooks.json"), "{}").expect("write");
        let outside = TestDir::with_prefix("lumen-hook-gate", "outside").canonical();
        for cwd in [root.join("vendor/lib"), root.join("sub")] {
            let call = json!({"cwd": cwd, "tool_name": "Bash",
                              "tool_input": {"command": "ls"}});
            let said = gate("claude", &call.to_string(), &data, PANE);
            assert!(said.contains("deny"), "{}: {said}", cwd.display());
        }
        // Standing elsewhere and writing into the repository, or started there.
        let call = json!({"cwd": &*outside, "tool_name": "Write",
                          "tool_input": {"file_path": root.join("secrets/k")}});
        assert!(gate("claude", &call.to_string(), &data, PANE).contains("deny"));
        let call = json!({"cwd": &*outside, "tool_name": "Bash",
                          "tool_input": {"command": "ls"}});
        assert_eq!(gate("claude", &call.to_string(), &data, PANE), "{}");
        let limits = Limits {
            project: Some(root.to_path_buf()),
            deadline: DEADLINE,
        };
        let said = gate_within("claude", &call.to_string(), &data, PANE, limits);
        assert!(said.contains("deny"), "{said}");
    }

    #[test]
    fn an_unknown_payload_shape_is_refused() {
        let (root, data) = trusted(r#"{"on_pre_tool_use":[{"command":"true","tools":["x"]}]}"#);
        for call in [
            json!({"cwd": &*root, "toolName": "bash"}),
            json!({"cwd": &*root, "tool_name": "", "tool_input": {}}),
            json!({"cwd": &*root, "tool_name": "Bash"}),
        ] {
            let said = gate("claude", &call.to_string(), &data, PANE);
            assert!(said.contains("deny"), "{call}: {said}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_gate_denies_before_the_agent_gives_up() {
        let (root, data) = trusted(r#"{"on_pre_tool_use":["sleep 5"]}"#);
        let limits = Limits {
            project: None,
            deadline: Duration::from_secs(1),
        };
        let call = payload(&root, "Bash", json!({"command": "ls"}));
        let started = std::time::Instant::now();
        let said = gate_within("claude", &call, &data, PANE, limits);
        assert!(said.contains("deny") && said.contains("in time"), "{said}");
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[cfg(unix)]
    #[test]
    fn an_inherited_chat_mark_does_not_answer_ask() {
        let (root, data) = trusted(r#"{"on_pre_tool_use":["echo '{\"decision\":\"ask\"}'"]}"#);
        let chat = Caller {
            in_pane: true,
            chat_gated: true,
        };
        let call = |session: &str| {
            json!({"cwd": &*root, "session_id": session, "tool_name": "Bash",
                   "tool_input": {"command": "ls"}})
            .to_string()
        };
        // Another agent under the chat's CLI, and a nested `claude` with its own session.
        assert!(gate("gemini", &call("s1"), &data, chat).contains("deny"));
        assert!(gate("claude", &call("nested"), &data, chat).contains("ask"));
        std::fs::create_dir_all(data.join("chat-gated")).expect("mkdir");
        std::fs::write(
            data.join("chat-gated/s1"),
            root.to_string_lossy().as_bytes(),
        )
        .expect("write");
        assert_eq!(gate("claude", &call("s1"), &data, chat), "{}");
    }

    #[test]
    fn an_agent_whose_hook_cannot_block_is_not_supported() {
        let args = ["gate", "--agent", "codex"].map(str::to_owned);
        assert!(run_hook(&args, Some(&TestDir::new("lumen-hook-codex"))).is_err());
    }
}
