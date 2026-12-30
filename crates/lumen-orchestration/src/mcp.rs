//! MCP stdio tool surface for orchestration.
//!
//! Speaks newline-delimited JSON-RPC 2.0 on stdin/stdout. Clients of revision 2026-07-28 are served
//! statelessly (`server/discover`, per-request `_meta`, `tools/list`, `tools/call`); clients of
//! earlier revisions get `initialize`, `notifications/initialized` and `ping` as well. Every tool
//! maps to the same operations as the `lumen orchestrate` CLI.

use std::io::{BufRead, Write};
use std::path::Path;

use serde_json::{Value, json};

use crate::actor::{Action, Actor, Caller, Surface};
use crate::decompose::parse_plan;
use crate::model::{MessageKind, OrchestrationConfig, TaskSpec};
use crate::runtime::{Orchestrator, Outgoing};
use crate::store::Store;
use lumen_common::mcp_server;

/// Protocol revision answered when the client does not propose a supported one.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Tool catalogue: name, description, JSON input schema.
#[allow(
    clippy::too_many_lines,
    reason = "one JSON document per tool keeps the surface readable"
)]
pub fn tool_definitions() -> Vec<Value> {
    let run = json!({"type": "string", "description": "Run id (defaults to the latest run where optional)"});
    vec![
        json!({
            "name": "orchestrate_start",
            "description": "Start an orchestration run for a goal. The coordinator agent decomposes it into a task graph, or pass a plan object to skip decomposition.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "goal": {"type": "string"},
                    "repo": {"type": "string", "description": "Repository root for per-task worktrees"},
                    "base": {"type": "string"},
                    "plan": {"type": "object", "description": "{tasks:[{id,title,prompt,deps,gate}]}"}
                },
                "required": ["goal"]
            }
        }),
        json!({
            "name": "orchestrate_status",
            "description": "Get a run's task graph, states, dispatches and counters.",
            "inputSchema": {"type": "object", "properties": {"run": run}}
        }),
        json!({
            "name": "orchestrate_list",
            "description": "List orchestration runs with task counters.",
            "inputSchema": {"type": "object", "properties": {}}
        }),
        json!({
            "name": "orchestrate_add_task",
            "description": "Add a task to a run's graph.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "run": run,
                    "id": {"type": "string"},
                    "title": {"type": "string"},
                    "prompt": {"type": "string"},
                    "deps": {"type": "array", "items": {"type": "string"}},
                    "agent": {"type": "string"},
                    "gate": {"type": "string", "enum": ["tests", "review", "none"]}
                },
                "required": ["run", "id"]
            }
        }),
        json!({
            "name": "orchestrate_send",
            "description": "Send a mailbox message to an agent of a run (to: task id, coordinator, or *).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "run": run,
                    "from": {"type": "string"},
                    "to": {"type": "string"},
                    "kind": {"type": "string"},
                    "subject": {"type": "string"},
                    "body": {"type": "string"},
                    "task": {"type": "string"},
                    "reply_to": {"type": "string"},
                    "key": {"type": "string"}
                },
                "required": ["run", "from", "to"]
            }
        }),
        json!({
            "name": "orchestrate_inbox",
            "description": "Read mailbox messages for an agent; marks them read unless peek is true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "run": run,
                    "agent": {"type": "string"},
                    "peek": {"type": "boolean"}
                },
                "required": ["run", "agent"]
            }
        }),
        json!({
            "name": "orchestrate_done",
            "description": "Report a task result. Advances gates (tests command, reviewer agent) and unblocks dependents.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "run": run,
                    "task": {"type": "string"},
                    "status": {"type": "string", "enum": ["ok", "failed"]},
                    "summary": {"type": "string"}
                },
                "required": ["run", "task"]
            }
        }),
        json!({
            "name": "orchestrate_gate",
            "description": "Approve or reject a task waiting on a review gate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "run": run,
                    "task": {"type": "string"},
                    "approved": {"type": "boolean"},
                    "note": {"type": "string"}
                },
                "required": ["run", "task", "approved"]
            }
        }),
        json!({
            "name": "orchestrate_request_permission",
            "description": "A worker asks for permission to do something it may not do by default. Poll orchestrate_permissions (or read your inbox) for the answer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "run": run,
                    "task": {"type": "string"},
                    "action": {"type": "string"},
                    "reason": {"type": "string"}
                },
                "required": ["run", "task", "action"]
            }
        }),
        json!({
            "name": "orchestrate_decide_permission",
            "description": "A coordinator answers a worker permission request with a reason. Refused unless 'Let coordinators approve worker permissions' is on; the first answer counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "run": run,
                    "id": {"type": "string"},
                    "allow": {"type": "boolean"},
                    "reason": {"type": "string"}
                },
                "required": ["run", "id", "allow", "reason"]
            }
        }),
        json!({
            "name": "orchestrate_permissions",
            "description": "List the run's worker permission requests and their answers.",
            "inputSchema": {"type": "object", "properties": {"run": run}, "required": ["run"]}
        }),
        json!({
            "name": "orchestrate_tick",
            "description": "Run one scheduler step: collect finished agents, evaluate gates and dispatch ready tasks.",
            "inputSchema": {"type": "object", "properties": {"run": run}, "required": ["run"]}
        }),
        json!({
            "name": "orchestrate_recover",
            "description": "Requeue tasks left active by a previous process from the JSONL store.",
            "inputSchema": {"type": "object", "properties": {"run": run}, "required": ["run"]}
        }),
        json!({
            "name": "orchestrate_cancel",
            "description": "Cancel a whole run or one task.",
            "inputSchema": {
                "type": "object",
                "properties": {"run": run, "task": {"type": "string"}},
                "required": ["run"]
            }
        }),
        json!({
            "name": "orchestrate_config",
            "description": "Read the orchestration settings (concurrency, default agents, coordinator prompt).",
            "inputSchema": {"type": "object", "properties": {}}
        }),
        json!({
            "name": "orchestrate_inbox_info",
            "description": "Show the loopback API endpoint and token for running agents.",
            "inputSchema": {"type": "object", "properties": {}}
        }),
    ]
}

/// Serve MCP over `input`/`output` until EOF. Returns when the input closes.
pub fn serve(data_dir: &Path, input: impl BufRead, output: &mut impl Write) -> std::io::Result<()> {
    let mut orchestrator = Orchestrator::open(data_dir);
    for line in input.lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(_) => {
                let payload = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {"code": -32700, "message": "parse error"}
                });
                writeln!(output, "{payload}")?;
                output.flush()?;
                continue;
            }
        };
        // Revision 2025-03-26, which `initialize` accepts, lets a client send a batch.
        let response = match &request {
            Value::Array(batch) => {
                let replies: Vec<Value> = batch
                    .iter()
                    .filter_map(|request| handle_message(&mut orchestrator, data_dir, request))
                    .collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            request => handle_message(&mut orchestrator, data_dir, request),
        };
        if let Some(response) = response {
            let text = serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_owned());
            writeln!(output, "{text}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn handle_message(
    orchestrator: &mut Orchestrator,
    data_dir: &Path,
    request: &Value,
) -> Option<Value> {
    // Notifications (initialized, cancelled) have no id and take no reply.
    let id = request.get("id").cloned()?;
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    if mcp_server::is_modern(request) {
        return Some(mcp_server::answer(
            request,
            "lumen-orchestration",
            env!("CARGO_PKG_VERSION"),
            &["2025-06-18", "2025-03-26", "2024-11-05"],
            json!({"tools": {}}),
            |method, _| match method {
                "tools/list" => Some(Ok(json!({"tools": tool_definitions()}))),
                "tools/call" => Some(call_result(orchestrator, data_dir, request)),
                _ => None,
            },
        ));
    }
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let proposed = request
                .pointer("/params/protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL_VERSION);
            let version = match proposed {
                "2025-06-18" | "2025-03-26" | "2024-11-05" => proposed,
                _ => PROTOCOL_VERSION,
            };
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "lumen-orchestration", "version": env!("CARGO_PKG_VERSION")}
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_definitions()})),
        "tools/call" => call_result(orchestrator, data_dir, request),
        other => Err((-32601, format!("method not found: {other}"))),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
        }
    })
}

fn call_result(
    orchestrator: &mut Orchestrator,
    data_dir: &Path,
    request: &Value,
) -> Result<Value, (i64, String)> {
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    call_tool(orchestrator, data_dir, name, &args)
        .map(|value| json!({"content": [{"type": "text", "text": value.to_string()}]}))
        .map_err(|err| (-32602, err))
}

/// A tool call comes from the coordinator, or from the agent this server's environment and
/// ancestry say runs it.
fn permit(
    orchestrator: &mut Orchestrator,
    name: &str,
    args: &Value,
    resolve: impl Fn(&Orchestrator) -> Result<String, String>,
) -> Result<(), String> {
    let (from, agent, task) = (
        string_arg(args, "from"),
        string_arg(args, "agent"),
        string_arg(args, "task"),
    );
    let action = match name {
        "orchestrate_start" => Action::Start,
        "orchestrate_send" => Action::Send { from: &from },
        "orchestrate_inbox" => Action::ReadInbox { agent: &agent },
        "orchestrate_done" => Action::Report { task: &task },
        "orchestrate_gate" => Action::Judge { task: &task },
        "orchestrate_request_permission" => Action::AskPermission { task: &task },
        "orchestrate_decide_permission" => Action::DecidePermission,
        "orchestrate_add_task" | "orchestrate_cancel" => Action::Change,
        "orchestrate_tick" | "orchestrate_recover" => Action::Drive,
        _ => return Ok(()),
    };
    let run = match action {
        Action::Start => None,
        _ => Some(resolve(orchestrator)?),
    };
    let actor = orchestrator.allow(&Caller::this_process(Surface::Api), run.as_deref(), action)?;
    orchestrator.nest_under(match actor {
        Actor::Agent(agent) => agent,
        _ => None,
    });
    Ok(())
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm per MCP tool keeps the mapping table together"
)]
fn call_tool(
    orchestrator: &mut Orchestrator,
    data_dir: &Path,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let run_arg = args.get("run").and_then(Value::as_str);
    let resolve = |orch: &Orchestrator| -> Result<String, String> {
        match run_arg {
            Some(id) => Ok(id.to_owned()),
            None => orch
                .store()
                .latest_run_id()?
                .ok_or_else(|| "no orchestration runs yet".to_owned()),
        }
    };
    permit(orchestrator, name, args, resolve)?;
    match name {
        "orchestrate_start" => {
            let goal = string_arg(args, "goal");
            let repo = args
                .get("repo")
                .and_then(Value::as_str)
                .map(std::path::PathBuf::from);
            let base = args.get("base").and_then(Value::as_str).map(str::to_owned);
            match args.get("plan") {
                Some(plan) => {
                    let mut config = orchestrator.config().clone();
                    config.default_tests_gate = false;
                    let specs = parse_plan(&plan.to_string(), &config)?;
                    let workspace = repo
                        .clone()
                        .or_else(|| std::env::current_dir().ok())
                        .unwrap_or_default();
                    let run = orchestrator.start_with_specs(
                        &goal,
                        repo.as_deref(),
                        base.as_deref(),
                        specs,
                        workspace,
                    )?;
                    Ok(json!({"run": run.meta.id, "state": run.state, "tasks": run.tasks.len()}))
                }
                None => {
                    let run =
                        orchestrator.start(&goal, repo.as_deref(), base.as_deref(), None, 0)?;
                    Ok(json!({"run": run.meta.id, "state": run.state, "tasks": run.tasks.len()}))
                }
            }
        }
        "orchestrate_status" => {
            let id = resolve(orchestrator)?;
            let run = orchestrator.run(&id)?;
            Ok(json!(run))
        }
        "orchestrate_list" => Ok(json!({"runs": orchestrator.store().list_runs()?})),
        "orchestrate_add_task" => {
            let id = resolve(orchestrator)?;
            let gate = string_arg(args, "gate");
            let gates = match gate.trim().to_ascii_lowercase().as_str() {
                "tests" => vec![crate::model::GateSpec::Tests {
                    command: orchestrator.config().test_command.clone(),
                }],
                "review" => vec![crate::model::GateSpec::default_review()],
                _ => Vec::new(),
            };
            let deps: Vec<String> = args
                .get("deps")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|dep| dep.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let spec = TaskSpec {
                id: string_arg(args, "id"),
                title: string_arg(args, "title"),
                prompt: string_arg(args, "prompt"),
                deps,
                agent: string_arg(args, "agent"),
                gates,
                max_retries: None,
                timeout_secs: None,
            };
            let task = orchestrator.add_task(&id, spec)?;
            Ok(json!(task))
        }
        "orchestrate_send" => {
            let id = resolve(orchestrator)?;
            let kind = MessageKind::parse(&string_arg(args, "kind"));
            let text = |name| args.get(name).and_then(Value::as_str);
            let (from, to) = (string_arg(args, "from"), string_arg(args, "to"));
            let (subject, body) = (string_arg(args, "subject"), string_arg(args, "body"));
            let message = orchestrator.post(
                &id,
                Outgoing {
                    from: &from,
                    to: &to,
                    kind,
                    subject: &subject,
                    body: &body,
                    task_id: text("task"),
                    reply_to: text("reply_to"),
                    key: text("key"),
                },
            )?;
            Ok(json!(message))
        }
        "orchestrate_inbox" => {
            let id = resolve(orchestrator)?;
            let peek = args.get("peek").and_then(Value::as_bool).unwrap_or(false);
            let messages = orchestrator.inbox(&id, &string_arg(args, "agent"), peek)?;
            Ok(json!({"messages": messages}))
        }
        "orchestrate_done" => {
            let id = resolve(orchestrator)?;
            let task = string_arg(args, "task");
            let status = string_arg(args, "status");
            let ok = !matches!(
                status.trim().to_ascii_lowercase().as_str(),
                "failed" | "error" | "fail"
            );
            let summary = args.get("summary").and_then(Value::as_str);
            // An agent's own server inherits its dispatch.
            let env = |name| lumen_common::proc::login_env::var(name).ok();
            let dispatch = args
                .get("dispatch")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| {
                    env("LUMEN_ORCHESTRATION_DISPATCH_ID").filter(|_| {
                        env("LUMEN_ORCHESTRATION_RUN_ID").as_deref() == Some(id.as_str())
                            && env("LUMEN_ORCHESTRATION_TASK_ID").as_deref() == Some(task.as_str())
                    })
                });
            let (run, next) =
                orchestrator.record_done_from(&id, &task, dispatch.as_deref(), ok, summary)?;
            let run = match next {
                Some(next) => orchestrator.resume(next)?,
                None => run,
            };
            Ok(json!({"run": run.meta.id, "state": run.state}))
        }
        "orchestrate_gate" => {
            let id = resolve(orchestrator)?;
            let task = string_arg(args, "task");
            let approved = args
                .get("approved")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let note = args.get("note").and_then(Value::as_str);
            let run = orchestrator.gate_decision(&id, &task, approved, note)?;
            Ok(json!({"run": run.meta.id, "state": run.state}))
        }
        "orchestrate_request_permission" => {
            let id = resolve(orchestrator)?;
            let request = orchestrator.request_permission(
                &id,
                &string_arg(args, "task"),
                &string_arg(args, "action"),
                &string_arg(args, "reason"),
            )?;
            Ok(json!(request))
        }
        "orchestrate_decide_permission" => {
            let id = resolve(orchestrator)?;
            let allow = args.get("allow").and_then(Value::as_bool).unwrap_or(false);
            let request = orchestrator.decide_permission(
                &id,
                &string_arg(args, "id"),
                allow,
                crate::model::Decider::Coordinator,
                &string_arg(args, "reason"),
            )?;
            Ok(json!(request))
        }
        "orchestrate_permissions" => {
            let id = resolve(orchestrator)?;
            let run = orchestrator.run(&id)?;
            Ok(json!({"run": id, "permissions": run.permissions}))
        }
        "orchestrate_tick" => {
            let id = resolve(orchestrator)?;
            let report = orchestrator.tick(&id)?;
            Ok(
                json!({"run": report.run.meta.id, "state": report.run.state, "dispatched": report.dispatched, "finished": report.finished}),
            )
        }
        "orchestrate_recover" => {
            let id = resolve(orchestrator)?;
            let requeued = orchestrator.recover(&id)?;
            Ok(json!({"run": id, "requeued": requeued}))
        }
        "orchestrate_cancel" => {
            let id = resolve(orchestrator)?;
            let task = args.get("task").and_then(Value::as_str);
            let run = orchestrator.cancel(&id, task)?;
            Ok(json!({"run": run.meta.id, "state": run.state}))
        }
        "orchestrate_config" => {
            let config: OrchestrationConfig = Store::new(data_dir).load_config();
            Ok(json!(config))
        }
        "orchestrate_inbox_info" => {
            let store = Store::new(data_dir);
            let endpoint = store
                .read_api_endpoint()
                .map(|endpoint| json!({"url": endpoint.url, "token": endpoint.token}))
                .unwrap_or(Value::Null);
            Ok(json!({"api": endpoint}))
        }
        other => Err(format!("unknown tool '{other}'")),
    }
}

fn string_arg(args: &Value, key: &str) -> String {
    args.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}
