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
            provider_label: "Lumen".to_string(),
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
            "description": "Delegate a focused subtask to a subagent and return its report. Roles: scout and reviewer are read-only; worker may edit files; tester runs checks. Use for research or verification that would clutter this conversation. Several task calls in one reply run at the same time: make each self-contained and give writers separate files.",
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
                "name": "apply_patch",
                "description": "Apply a diff-based edit atomically across one or more workspace files. Accepts a unified diff (`--- a/path`, `+++ b/path`, `@@ -a,b +c,d @@`; use /dev/null to create or delete), search/replace blocks (`*** Update File: path` with `<<<<<<< SEARCH` / ======= / `>>>>>>> REPLACE`, `*** Add File: path`, `*** Delete File: path`), or `edits`: an array of `{path, search/old_text, replace/new_text, replace_all?}` or `{path, blocks: [...]}`. Context matching tolerates indentation and whitespace drift. If any file fails, no file is written.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "patch": {"type": "string", "description": "Unified diff or search/replace block text."},
                        "edits": {"type": "array", "description": "Array of per-file search/replace edits.", "items": {"type": "object"}},
                        "path": {"type": "string", "description": "Single-file edit path when not passing patch or edits."},
                        "old_text": {"type": "string", "description": "Existing text to replace (single-file mode)."},
                        "new_text": {"type": "string", "description": "Replacement text (single-file mode)."},
                        "replace_all": {"type": "boolean", "description": "Replace every occurrence (single-file mode)."}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "edit",
                "description": "Edit one workspace file using a search/replace pair (`path` with `old_text`/`new_text` or `search`/`replace`, optional `blocks` array), or the same `patch` / `edits` forms as apply_patch. Matching tolerates whitespace drift; ambiguous matches fail with a clear message.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "File path to edit."},
                        "old_text": {"type": "string", "description": "Existing text to replace."},
                        "new_text": {"type": "string", "description": "Replacement text."},
                        "replace_all": {"type": "boolean", "description": "Replace every occurrence."},
                        "blocks": {"type": "array", "description": "Search/replace blocks for one file.", "items": {"type": "object"}},
                        "patch": {"type": "string", "description": "Unified diff or search/replace block text."},
                        "edits": {"type": "array", "description": "Array of per-file search/replace edits.", "items": {"type": "object"}}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_files",
                "description": "Search workspace text files line by line and return path:line matches.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "Regex (Rust syntax, no look-around or backreferences)."},
                        "literal": {"type": "boolean", "description": "Match query as plain text."},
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
                "name": "symbol_map",
                "description": "List the declarations (name and line) of the Rust, TS/JS, Python and Go files under a path. Cheaper than reading files to find where something is.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Directory or file. Defaults to '.'."},
                        "max_files": {"type": "integer", "description": "Files listed (1-400). Defaults to 40."}
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "glob",
                "description": "Find files by glob pattern (such as **/*.rs or src/**/*.ts) under the working directory. Skips hidden files and build directories.",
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
                        "command": {"type": "string", "description": "Shell command to execute."},
                        "timeout_secs": {"type": "integer", "description": "Time limit, 1-600 seconds. Default 120."}
                    },
                    "required": ["command"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "web_fetch",
                "description": "Fetch a public http:// or https:// URL and return its readable text (HTML scripts and styles removed). Private and loopback hosts are refused.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": {"type": "string", "description": "Absolute http or https URL to fetch."}
                    },
                    "required": ["url"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "todo",
                "description": "Replace the visible task list for this workspace. Use it to plan multi-step work and keep each item's status current (pending, in_progress, completed).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "todos": {
                            "type": "array",
                            "description": "The full ordered task list (at most 50 items).",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "content": {"type": "string", "description": "Short task description."},
                                    "status": {"type": "string", "enum": ["pending", "in_progress", "completed"], "description": "Task status."}
                                },
                                "required": ["content", "status"]
                            }
                        }
                    },
                    "required": ["todos"]
                }
            }
        }
    ])
}

/// Tool list for one model turn. Subagent loops (`include_task == false`) cannot delegate again.
pub(crate) fn tool_definitions_for(
    mcp_tools: &[Value],
    include_task: bool,
    scope: super::agent_tools::ToolScope,
) -> Value {
    let mut defs = match native_tool_definitions() {
        Value::Array(items) => items,
        _ => Vec::new(),
    };
    if include_task {
        defs.push(task_tool_definition());
        // Only the main agent talks to the user.
        defs.extend(super::user_input::definitions());
    }
    defs.extend(super::agent_tools::definitions());
    super::command_sandbox::advertise_network(&mut defs);
    defs.retain(|def| scope.allows(def["function"]["name"].as_str().unwrap_or_default()));
    // The MCP manager already orders these so the request prefix, and so the provider's cache,
    // stays stable.
    defs.extend_from_slice(mcp_tools);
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
pub(crate) fn approval_detail(name: &str, args: &Value) -> String {
    detail_within(name, args, None)
}

/// [`approval_detail`] with nothing left out, for the card, which is read part by part.
pub(crate) fn whole_approval_detail(name: &str, args: &Value) -> String {
    detail_within(name, args, Some(usize::MAX))
}

/// The words of a call, each part cut to its own length, or to `over` when given.
fn detail_within(name: &str, args: &Value, over: Option<usize>) -> String {
    const COMMAND_CHARS: usize = 4_000;
    const BODY_CHARS: usize = 600;
    const MCP_ARGS_CHARS: usize = 2_000;
    let shown = |text: &str, limit: usize| {
        let limit = over.unwrap_or(limit);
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
        name if super::agent_tools::AgentTool::parse(name).is_some() => {
            format!("{name} {}", shown(&args.to_string(), MCP_ARGS_CHARS))
        }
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
        "apply_patch" | "edit" => {
            if let Some(patch) = arg_str(args, "patch").or_else(|| arg_str(args, "diff")) {
                format!("{name}:\n{}", shown(patch, BODY_CHARS))
            } else if args.get("edits").is_some() {
                format!(
                    "{name} {} edits: {}",
                    args.get("edits")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len),
                    shown(&args.to_string(), BODY_CHARS)
                )
            } else if let Some(path) = arg_str(args, "path") {
                format!(
                    "{name} {}\n- {}\n+ {}",
                    shown(path, 400),
                    shown(
                        arg_str(args, "old_text")
                            .or_else(|| arg_str(args, "search"))
                            .unwrap_or(""),
                        BODY_CHARS
                    ),
                    shown(
                        arg_str(args, "new_text")
                            .or_else(|| arg_str(args, "replace"))
                            .unwrap_or(""),
                        BODY_CHARS
                    )
                )
            } else {
                format!("{name} {}", shown(&args.to_string(), BODY_CHARS))
            }
        }
        "task" => {
            let role = arg_str(args, "role").unwrap_or("scout");
            format!(
                "task {role}: {}",
                shown(arg_str(args, "prompt").unwrap_or(""), MCP_ARGS_CHARS)
            )
        }
        "web_fetch" => format!(
            "web_fetch {}",
            shown(
                arg_str(args, "url").unwrap_or("(missing url)"),
                MCP_ARGS_CHARS
            )
        ),
        "todo" => format!("todo {}", shown(&args.to_string(), MCP_ARGS_CHARS)),
        other => escape_controls(&tool_summary(other, args)),
    }
}

pub(crate) fn tool_summary(name: &str, args: &Value) -> String {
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
        crate::mcp::TOOL_SEARCH => format!(
            "tool_search {}",
            truncate_chars(arg_str(args, "query").unwrap_or(""), SUMMARY_SHORT_CHARS)
        ),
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
        "apply_patch" | "edit" => {
            if let Some(patch) = arg_str(args, "patch").or_else(|| arg_str(args, "diff")) {
                let files = patch
                    .lines()
                    .filter(|line| {
                        line.starts_with("+++ ")
                            || line.starts_with("*** Update File:")
                            || line.starts_with("*** Add File:")
                            || line.starts_with("*** Delete File:")
                    })
                    .count();
                format!("{name} {files} file section(s)")
            } else if let Some(edits) = args.get("edits").and_then(Value::as_array) {
                format!("{name} {} edit(s)", edits.len())
            } else {
                let path = arg_str(args, "path").unwrap_or("(missing path)");
                format!("{name} {path}")
            }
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
        "web_fetch" => {
            let url = arg_str(args, "url").unwrap_or("(missing url)");
            format!("web_fetch {}", truncate_chars(url, SUMMARY_CHARS))
        }
        "request_secret" => format!(
            "request_secret {}",
            truncate_chars(arg_str(args, "name").unwrap_or(""), SUMMARY_SHORT_CHARS)
        ),
        "wait_for_user" => format!(
            "wait_for_user {}",
            truncate_chars(
                arg_str(args, "instructions").unwrap_or(""),
                SUMMARY_SHORT_CHARS
            )
        ),
        "todo" => {
            let count = args
                .get("todos")
                .or_else(|| args.get("items"))
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            format!("todo {count} items")
        }
        "browser_navigate" => {
            let url = arg_str(args, "url").unwrap_or("(missing url)");
            format!("browser_navigate {}", truncate_chars(url, SUMMARY_CHARS))
        }
        "browser_click"
        | "browser_type"
        | "browser_evaluate"
        | "browser_wait"
        | "browser_tabs"
        | "browser_allow_origin"
        | "computer_activate"
        | "computer_key" => {
            let detail = arg_str(args, "selector")
                .or_else(|| arg_str(args, "url"))
                .or_else(|| arg_str(args, "origin"))
                .or_else(|| arg_str(args, "expression"))
                .or_else(|| arg_str(args, "chord"))
                .or_else(|| arg_str(args, "app"))
                .or_else(|| arg_str(args, "text"))
                .or_else(|| arg_str(args, "action"))
                .unwrap_or_default();
            let detail = if detail.is_empty() {
                args.get("index")
                    .map(|index| format!("#{index}"))
                    .unwrap_or_default()
            } else {
                truncate_chars(detail, SUMMARY_SHORT_CHARS)
            };
            if detail.is_empty() {
                name.to_owned()
            } else {
                format!("{name} {detail}")
            }
        }
        "browser_snapshot" | "browser_screenshot" | "computer_screenshot" | "browser_network" => {
            name.to_owned()
        }
        "computer_mouse_move" | "computer_click" | "computer_scroll" | "computer_drag" => {
            let x = args
                .get("x")
                .or_else(|| args.get("from_x"))
                .and_then(Value::as_f64);
            let y = args
                .get("y")
                .or_else(|| args.get("from_y"))
                .and_then(Value::as_f64);
            match (x, y) {
                (Some(x), Some(y)) => format!("{name} {x:.0},{y:.0}"),
                _ => name.to_owned(),
            }
        }
        "computer_type" => {
            let count = arg_str(args, "text").map_or(0, |text| text.chars().count());
            format!("computer_type {count} chars")
        }
        other => truncate_chars(other, SUMMARY_SHORT_CHARS),
    }
}

pub(crate) fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}
