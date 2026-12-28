//! The tools Lumen exposes over MCP. Each tool maps to one IPC method and one capability; the
//! server only lists tools whose capability the operator allowed with `--caps` and the token holds.

use serde_json::{Value, json};

use crate::ipc::Cap;

/// One MCP tool.
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// The IPC method the call is forwarded to.
    pub method: &'static str,
    pub cap: Cap,
    pub read_only: bool,
    pub destructive: bool,
    pub schema: fn() -> Value,
}

fn none() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

fn text_prompt() -> Value {
    json!({"type": "object", "properties": {
        "text": {"type": "string", "maxLength": 20000, "description": "The prompt to run."},
        "workspace": {"type": "string", "description": "Workspace folder; defaults to the current one."},
        "session": {"type": "string", "description": "Session id to continue; defaults to a new one."}
    }, "required": ["text"], "additionalProperties": false})
}

/// Every tool Lumen can expose.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "lumen_status",
        description: "Lumen app status: version, current workspace, session counts, update state.",
        method: "status",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_workspaces_list",
        description: "List the workspaces Lumen knows.",
        method: "workspaces.list",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_workspace_create",
        description: "Create a git worktree workspace for a repository and branch.",
        method: "workspaces.create",
        cap: Cap::Workspaces,
        read_only: false,
        destructive: false,
        schema: || {
            json!({"type": "object", "properties": {
        "repo": {"type": "string", "description": "Path of an existing git repository."},
        "branch": {"type": "string", "maxLength": 200, "description": "Branch to create or check out."}
    }, "required": ["repo", "branch"], "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_workspace_open",
        description: "Open a workspace folder in the Lumen window.",
        method: "open.workspace",
        cap: Cap::Open,
        read_only: false,
        destructive: false,
        schema: || json!({"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"], "additionalProperties": false}),
    },
    Tool {
        name: "lumen_open_file",
        description: "Open a file (inside the current workspace) in the editor.",
        method: "open.file",
        cap: Cap::Open,
        read_only: false,
        destructive: false,
        schema: || json!({"type": "object", "properties": {"path": {"type": "string"}, "line": {"type": "integer", "minimum": 1}}, "required": ["path"], "additionalProperties": false}),
    },
    Tool {
        name: "lumen_sessions_list",
        description: "List agent sessions with titles and message counts.",
        method: "sessions.list",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_session_read",
        description: "Read the latest messages of one agent session.",
        method: "sessions.read",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: || json!({"type": "object", "properties": {"id": {"type": "string"}, "limit": {"type": "integer", "minimum": 1, "maximum": 200}}, "required": ["id"], "additionalProperties": false}),
    },
    Tool {
        name: "lumen_agent_runs",
        description: "List agent runs in flight and recent results.",
        method: "runs.list",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_agent_prompt",
        description: "Send a prompt to a Lumen agent session. The run uses Lumen's own approval policy.",
        method: "prompt.send",
        cap: Cap::Prompt,
        read_only: false,
        destructive: false,
        schema: text_prompt,
    },
    Tool {
        name: "lumen_approvals_list",
        description: "List tool requests waiting for approval, each with the words and diff it asks to have allowed, its `seen` digest, and in `unseen` the files whose content cannot be shown.",
        method: "approvals.list",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_approval_resolve",
        description: "Approve or deny one pending tool request. A long request is approved only with the `seen` digest that lumen_approvals_list returned for it.",
        method: "approvals.resolve",
        cap: Cap::Approve,
        read_only: false,
        destructive: true,
        schema: || {
            json!({"type": "object", "properties": {
            "id": {"type": "string"},
            "decision": {"type": "string", "enum": ["approve", "deny"]},
            "seen": {"type": "string", "maxLength": 64, "description": "The `seen` value lumen_approvals_list returned for this request, showing that all of its words and diff were read. Needed to approve a long request or one with unseen files."},
            "without_viewing": {"type": "boolean", "description": "Approve although the files listed in the request's `unseen` (binary or too large) cannot be shown. Set it only when the user accepted each of those files by name. Needs `seen`."}
        }, "required": ["id", "decision"], "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_notes_list",
        description: "List the notes of the current workspace.",
        method: "notes.list",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_notes_add",
        description: "Append a note to the current workspace.",
        method: "notes.add",
        cap: Cap::Notes,
        read_only: false,
        destructive: false,
        schema: || json!({"type": "object", "properties": {"text": {"type": "string", "maxLength": 20000}}, "required": ["text"], "additionalProperties": false}),
    },
    Tool {
        name: "lumen_browser_tabs",
        description: "List the tabs of the browser Lumen is connected to.",
        method: "browser.tabs",
        cap: Cap::Browser,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_browser_navigate",
        description: "Navigate the connected browser to a URL (http or https).",
        method: "browser.navigate",
        cap: Cap::Browser,
        read_only: false,
        destructive: false,
        schema: || json!({"type": "object", "properties": {"url": {"type": "string", "maxLength": 2048}}, "required": ["url"], "additionalProperties": false}),
    },
    Tool {
        name: "lumen_orchestration_list",
        description: "List multi-agent orchestration runs with task counters.",
        method: "orchestration.list",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_orchestration_status",
        description: "Get a run's task graph, states, dispatches and mailbox messages.",
        method: "orchestration.status",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: || json!({"type": "object", "properties": {"run": {"type": "string", "description": "Run id; defaults to the latest run."}}, "additionalProperties": false}),
    },
    Tool {
        name: "lumen_orchestration_config",
        description: "Read the orchestration settings.",
        method: "orchestration.config",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_orchestration_start",
        description: "Start an orchestration run for a goal, or from an explicit plan object.",
        method: "orchestration.start",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: false,
        schema: || {
            json!({"type": "object", "properties": {
            "goal": {"type": "string", "maxLength": 8000},
            "repo": {"type": "string", "description": "Repository root for per-task worktrees."},
            "base": {"type": "string"},
            "plan": {"type": "object", "description": "{tasks:[{id,title,prompt,deps,gate}]} to skip decomposition."},
            "depth": {"type": "integer", "minimum": 0, "maximum": 8}
        }, "required": ["goal"], "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_orchestration_add_task",
        description: "Add a task to an orchestration run's graph.",
        method: "orchestration.add_task",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: false,
        schema: || {
            json!({"type": "object", "properties": {
            "run": {"type": "string"},
            "id": {"type": "string", "maxLength": 64},
            "title": {"type": "string", "maxLength": 500},
            "prompt": {"type": "string", "maxLength": 8000},
            "deps": {"type": "array", "items": {"type": "string"}},
            "agent": {"type": "string", "maxLength": 128},
            "gate": {"type": "string", "enum": ["tests", "review", "none"]}
        }, "required": ["id"], "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_orchestration_send",
        description: "Send a mailbox message to an agent of a run (to: task id, coordinator or *).",
        method: "orchestration.send",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: false,
        schema: || {
            json!({"type": "object", "properties": {
            "run": {"type": "string"},
            "from": {"type": "string"},
            "to": {"type": "string"},
            "kind": {"type": "string", "enum": ["status", "dispatch", "done", "handoff", "question", "answer", "review", "gate", "note"]},
            "subject": {"type": "string", "maxLength": 200},
            "body": {"type": "string", "maxLength": 8000},
            "task": {"type": "string"}
        }, "required": ["to"], "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_orchestration_inbox",
        description: "Read mailbox messages for an agent; marks them read unless peek is true.",
        method: "orchestration.inbox",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: false,
        schema: || {
            json!({"type": "object", "properties": {
            "run": {"type": "string"},
            "agent": {"type": "string"},
            "peek": {"type": "boolean"}
        }, "required": ["agent"], "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_orchestration_done",
        description: "Report a task result; advances gates and unblocks dependents.",
        method: "orchestration.done",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: false,
        schema: || {
            json!({"type": "object", "properties": {
            "run": {"type": "string"},
            "task": {"type": "string"},
            "status": {"type": "string", "enum": ["ok", "failed"]},
            "summary": {"type": "string", "maxLength": 8000}
        }, "required": ["task"], "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_orchestration_gate",
        description: "Approve or reject a task waiting on a review gate.",
        method: "orchestration.gate",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: true,
        schema: || {
            json!({"type": "object", "properties": {
            "run": {"type": "string"},
            "task": {"type": "string"},
            "approved": {"type": "boolean"},
            "note": {"type": "string", "maxLength": 2000}
        }, "required": ["task", "approved"], "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_orchestration_tick",
        description: "Run one scheduler step: collect finished agents, evaluate gates and dispatch ready tasks.",
        method: "orchestration.tick",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: false,
        schema: || json!({"type": "object", "properties": {"run": {"type": "string"}}, "additionalProperties": false}),
    },
    Tool {
        name: "lumen_orchestration_recover",
        description: "Requeue tasks left active by a previous process from the JSONL store.",
        method: "orchestration.recover",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: false,
        schema: || json!({"type": "object", "properties": {"run": {"type": "string"}}, "additionalProperties": false}),
    },
    Tool {
        name: "lumen_orchestration_cancel",
        description: "Cancel a whole orchestration run or one task.",
        method: "orchestration.cancel",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: true,
        schema: || {
            json!({"type": "object", "properties": {
            "run": {"type": "string"},
            "task": {"type": "string"}
        }, "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_orchestration_retry",
        description: "Run a failed or cancelled orchestration task again.",
        method: "orchestration.retry",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: false,
        schema: || {
            json!({"type": "object", "properties": {
            "run": {"type": "string"},
            "task": {"type": "string"}
        }, "required": ["task"], "additionalProperties": false})
        },
    },
    Tool {
        name: "lumen_orchestration_configure",
        description: "Replace the orchestration settings (concurrency, agents, gates, prompt).",
        method: "orchestration.configure",
        cap: Cap::Orchestrate,
        read_only: false,
        destructive: false,
        schema: || json!({"type": "object", "properties": {"config": {"type": "object"}}, "required": ["config"], "additionalProperties": false}),
    },
];

/// The tool named `name`.
#[must_use]
pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// Check `args` against a tool schema: an object with the required properties, known properties
/// only, and the declared basic types, enums, lengths and ranges.
pub fn validate(schema: &Value, args: &Value) -> Result<(), String> {
    let object = args.as_object().ok_or("arguments must be an object")?;
    let props = schema.get("properties").and_then(Value::as_object);
    for required in schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !object.contains_key(required) {
            return Err(format!("missing required argument {required:?}"));
        }
    }
    for (key, value) in object {
        let spec = props
            .and_then(|props| props.get(key))
            .ok_or_else(|| format!("unknown argument {key:?}"))?;
        match spec.get("type").and_then(Value::as_str) {
            Some("string") => {
                let text = value
                    .as_str()
                    .ok_or_else(|| format!("{key} must be a string"))?;
                if let Some(max) = spec.get("maxLength").and_then(Value::as_u64)
                    && text.chars().count() as u64 > max
                {
                    return Err(format!("{key} is longer than {max} characters"));
                }
                if let Some(allowed) = spec.get("enum").and_then(Value::as_array)
                    && !allowed.iter().any(|candidate| candidate == value)
                {
                    return Err(format!("{key} must be one of {allowed:?}"));
                }
            }
            Some("integer") => {
                let number = value
                    .as_i64()
                    .ok_or_else(|| format!("{key} must be an integer"))?;
                if spec
                    .get("minimum")
                    .and_then(Value::as_i64)
                    .is_some_and(|min| number < min)
                    || spec
                        .get("maximum")
                        .and_then(Value::as_i64)
                        .is_some_and(|max| number > max)
                {
                    return Err(format!("{key} is out of range"));
                }
            }
            Some("boolean") if !value.is_boolean() => {
                return Err(format!("{key} must be a boolean"));
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::protocol;

    #[test]
    fn every_tool_maps_to_a_real_method_with_the_same_capability() {
        let mut names: Vec<_> = TOOLS.iter().map(|t| t.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), TOOLS.len());
        for tool in TOOLS {
            let method = protocol::method(tool.method).expect(tool.method);
            assert_eq!(method.cap, Some(tool.cap), "{}", tool.name);
            assert!(tool.name.starts_with("lumen_") && tool.name.len() <= 64);
            assert!((tool.schema)().get("type").is_some());
            assert!(!(tool.read_only && tool.destructive));
        }
    }

    #[test]
    fn arguments_are_validated_against_the_schema() {
        let schema = (find("lumen_approval_resolve").expect("tool").schema)();
        assert!(validate(&schema, &json!({"id": "a1", "decision": "approve"})).is_ok());
        assert!(validate(&schema, &json!({"id": "a1"})).is_err());
        assert!(validate(&schema, &json!({"id": "a1", "decision": "maybe"})).is_err());
        assert!(
            validate(
                &schema,
                &json!({"id": "a1", "decision": "deny", "extra": 1})
            )
            .is_err()
        );
        assert!(validate(&schema, &json!([])).is_err());
        let read = (find("lumen_session_read").expect("tool").schema)();
        assert!(validate(&read, &json!({"id": "s", "limit": 500})).is_err());
        assert!(validate(&read, &json!({"id": 5})).is_err());
        let prompt = (find("lumen_agent_prompt").expect("tool").schema)();
        assert!(validate(&prompt, &json!({"text": "x".repeat(20001)})).is_err());
    }

    #[test]
    fn an_approval_may_name_what_was_read_and_what_goes_unviewed() {
        let schema = (find("lumen_approval_resolve").expect("tool").schema)();
        let args = json!({"id": "7", "decision": "approve", "seen": "0123456789abcdef",
            "without_viewing": true});
        assert_eq!(validate(&schema, &args), Ok(()));
        assert!(
            validate(
                &schema,
                &json!({"id": "7", "decision": "approve", "without_viewing": "yes"})
            )
            .is_err()
        );
        for name in ["seen", "without_viewing"] {
            assert!(
                schema["properties"][name]["description"].is_string(),
                "{name}"
            );
        }
    }
}
