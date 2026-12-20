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
        description: "List tool requests waiting for approval.",
        method: "approvals.list",
        cap: Cap::Read,
        read_only: true,
        destructive: false,
        schema: none,
    },
    Tool {
        name: "lumen_approval_resolve",
        description: "Approve or deny one pending tool request.",
        method: "approvals.resolve",
        cap: Cap::Approve,
        read_only: false,
        destructive: true,
        schema: || json!({"type": "object", "properties": {"id": {"type": "string"}, "decision": {"type": "string", "enum": ["approve", "deny"]}}, "required": ["id", "decision"], "additionalProperties": false}),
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
}
