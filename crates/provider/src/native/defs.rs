use crate::config::truncate_chars;
use crate::types::ModelSpec;
use serde_json::{Value, json};

pub(super) const LIST_LIMIT: usize = 8192;
/// Longest tool activity summary shown in the transcript, in characters.
const SUMMARY_CHARS: usize = 200;
/// Longest argument text inlined before the summary cap, in characters.
const SUMMARY_ARGS_CHARS: usize = 140;
/// Short summary cap for one query/path/role argument, in characters.
const SUMMARY_SHORT_CHARS: usize = 120;

pub(crate) fn native_models(opengateway: &[ModelSpec]) -> Vec<ModelSpec> {
    opengateway
        .iter()
        .map(|spec| ModelSpec {
            provider: "lumen-native".to_string(),
            provider_label: "Lumen Native".to_string(),
            id: spec.id.clone(),
            label: format!("{} · agent", spec.label),
            efforts: spec.efforts.clone(),
            available: spec.available,
            note: spec.note.clone(),
            agentic: true,
        })
        .collect()
}

fn task_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "task",
            "description": "Delegate a focused subtask to a subagent and return its report. Roles: scout and reviewer are read-only; worker may edit files; tester runs checks. Use for research or verification that would clutter this conversation.",
            "parameters": {
                "type": "object",
                "properties": {
                    "role": {"type": "string", "enum": ["scout", "reviewer", "worker", "tester"], "description": "Subagent role."},
                    "prompt": {"type": "string", "description": "Complete, self-contained instructions for the subagent."}
                },
                "required": ["role", "prompt"]
            }
        }
    })
}

fn native_tool_definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "list_dir",
                "description": "List files and directories at a path relative to the working directory.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Directory path. Defaults to '.'."}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a text file at a path relative to the working directory. Pass offset and/or limit to read a numbered line range of a large file.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "File path to read."},
                        "offset": {"type": "integer", "description": "1-based line to start at. Defaults to 1."},
                        "limit": {"type": "integer", "description": "Maximum lines to return (1-2000). Defaults to all within the byte limit."}
                    },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Write text content to a file at a path relative to the working directory. Optionally verify expected_hash from file_hash before overwriting.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "File path to write."},
                        "content": {"type": "string", "description": "Full file content."},
                        "expected_hash": {"type": "string", "description": "Optional content hash that the existing file must match."}
                    },
                    "required": ["path", "content"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "file_hash",
                "description": "Return the content hash and size of a workspace file for optimistic concurrency on subsequent edits.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "File path to hash."}
                    },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "replace_in_file",
                "description": "Replace an exact text snippet in an existing workspace file. Fails if old_text is missing or ambiguous unless replace_all is true.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "File path to edit."},
                        "old_text": {"type": "string", "description": "Exact existing text to replace."},
                        "new_text": {"type": "string", "description": "Replacement text."},
                        "replace_all": {"type": "boolean", "description": "Replace every occurrence. Defaults to false."},
                        "expected_hash": {"type": "string", "description": "Optional content hash that the file must match before editing."}
                    },
                    "required": ["path", "old_text", "new_text"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_files",
                "description": "Search text files under the workspace for a literal query and return path:line matches.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "Literal text to find."},
                        "path": {"type": "string", "description": "Directory or file path. Defaults to '.'."},
                        "ignore_case": {"type": "boolean", "description": "Case-insensitive search. Defaults to false."},
                        "max_results": {"type": "integer", "description": "Result limit (1-200). Defaults to 50."}
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "glob",
                "description": "Find files by glob pattern (for example **/*.rs or src/**/*.ts) under the working directory. Skips hidden files and build directories.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "pattern": {"type": "string", "description": "Glob pattern using *, ? and **."},
                        "path": {"type": "string", "description": "Directory to search. Defaults to '.'."},
                        "max_results": {"type": "integer", "description": "Result limit (1-1000). Defaults to 200."}
                    },
                    "required": ["pattern"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Run a shell command in the working directory and return its output.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": {"type": "string", "description": "Shell command to execute."}
                    },
                    "required": ["command"]
                }
            }
        }
    ])
}

#[cfg(test)]
pub(super) fn tool_definitions(mcp_tools: &[Value]) -> Value {
    tool_definitions_for(mcp_tools, true)
}

/// Tool list for one model turn. Subagent loops (`include_task == false`) cannot delegate again.
pub(super) fn tool_definitions_for(mcp_tools: &[Value], include_task: bool) -> Value {
    let mut defs = match native_tool_definitions() {
        Value::Array(items) => items,
        _ => Vec::new(),
    };
    if include_task {
        defs.push(task_tool_definition());
    }
    defs.extend(mcp_tools.iter().cloned());
    Value::Array(defs)
}

/// Show control characters instead of acting on them: a model-written command or path must not be able
/// to move the cursor, rewrite the line above or set the terminal title in the surface that shows it.
pub(crate) fn escape_controls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control()
                || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') =>
            {
                out.push_str(&format!("\\u{{{:x}}}", u32::from(ch)));
            }
            ch => out.push(ch),
        }
    }
    out
}

/// What the user is asked to approve: the complete command, every path, the start of every body that
/// would be written, and the full MCP arguments, with control characters shown escaped. The one-line
/// `tool_summary` is for the activity row and truncates; an approval must not.
pub(super) fn approval_detail(name: &str, args: &Value) -> String {
    const COMMAND_CHARS: usize = 4_000;
    const BODY_CHARS: usize = 600;
    const MCP_ARGS_CHARS: usize = 2_000;
    let shown = |text: &str, limit: usize| {
        let total = text.chars().count();
        let head: String = text.chars().take(limit).collect();
        if total > limit {
            format!(
                "{} … [{} more characters not shown]",
                escape_controls(&head),
                total - limit
            )
        } else {
            escape_controls(&head)
        }
    };
    if crate::mcp::is_mcp_tool_name(name) {
        return format!("{name} {}", shown(&args.to_string(), MCP_ARGS_CHARS));
    }
    match name {
        "run_command" => format!(
            "run_command {}",
            shown(
                arg_str(args, "command").unwrap_or("(missing command)"),
                COMMAND_CHARS
            )
        ),
        "write_file" => {
            let path = arg_str(args, "path").unwrap_or("(missing path)");
            let content = arg_str(args, "content").unwrap_or("");
            format!(
                "write_file {} ({} bytes)\n{}",
                shown(path, 400),
                content.len(),
                shown(content, BODY_CHARS)
            )
        }
        "replace_in_file" => {
            let path = arg_str(args, "path").unwrap_or("(missing path)");
            format!(
                "replace_in_file {}\n- {}\n+ {}",
                shown(path, 400),
                shown(arg_str(args, "old_text").unwrap_or(""), BODY_CHARS),
                shown(arg_str(args, "new_text").unwrap_or(""), BODY_CHARS)
            )
        }
        "task" => {
            let role = arg_str(args, "role").unwrap_or("scout");
            format!(
                "task {role}: {}",
                shown(arg_str(args, "prompt").unwrap_or(""), MCP_ARGS_CHARS)
            )
        }
        other => escape_controls(&tool_summary(other, args)),
    }
}

pub(super) fn tool_summary(name: &str, args: &Value) -> String {
    escape_controls(&tool_summary_raw(name, args))
}

fn tool_summary_raw(name: &str, args: &Value) -> String {
    if crate::mcp::is_mcp_tool_name(name) {
        let args_text = args.to_string();
        if args_text == "{}" {
            return truncate_chars(name, SUMMARY_CHARS);
        }
        return truncate_chars(
            &format!("{name} {}", truncate_chars(&args_text, SUMMARY_ARGS_CHARS)),
            SUMMARY_CHARS,
        );
    }
    match name {
        "list_dir" => {
            let path = arg_str(args, "path").unwrap_or(".");
            format!("list_dir {path}")
        }
        "read_file" => {
            let path = arg_str(args, "path").unwrap_or("(missing path)");
            match (
                args.get("offset").and_then(Value::as_u64),
                args.get("limit").and_then(Value::as_u64),
            ) {
                (Some(offset), Some(limit)) => format!("read_file {path} lines {offset}+{limit}"),
                (Some(offset), None) => format!("read_file {path} from line {offset}"),
                (None, Some(limit)) => format!("read_file {path} first {limit} lines"),
                (None, None) => format!("read_file {path}"),
            }
        }
        "write_file" => {
            let path = arg_str(args, "path").unwrap_or("(missing path)");
            let len = arg_str(args, "content").map(|c| c.len()).unwrap_or(0);
            format!("write_file {path} ({len} bytes)")
        }
        "file_hash" => {
            let path = arg_str(args, "path").unwrap_or("(missing path)");
            format!("file_hash {path}")
        }
        "replace_in_file" => {
            let path = arg_str(args, "path").unwrap_or("(missing path)");
            format!("replace_in_file {path}")
        }
        "search_files" => {
            let query = arg_str(args, "query").unwrap_or("(missing query)");
            format!(
                "search_files {}",
                truncate_chars(query, SUMMARY_SHORT_CHARS)
            )
        }
        "glob" => {
            let pattern = arg_str(args, "pattern").unwrap_or("(missing pattern)");
            format!("glob {}", truncate_chars(pattern, SUMMARY_SHORT_CHARS))
        }
        "task" => {
            let role = arg_str(args, "role").unwrap_or("scout");
            let prompt = arg_str(args, "prompt").unwrap_or("(missing prompt)");
            format!(
                "task {role}: {}",
                truncate_chars(prompt, SUMMARY_SHORT_CHARS)
            )
        }
        "run_command" => {
            let command = arg_str(args, "command").unwrap_or("(missing command)");
            format!("run_command {}", truncate_chars(command, SUMMARY_CHARS))
        }
        other => truncate_chars(other, SUMMARY_SHORT_CHARS),
    }
}

pub(super) fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}
