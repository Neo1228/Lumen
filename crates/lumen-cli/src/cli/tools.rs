//! Browser and computer verbs: each runs one of the agent tools (the same code and the same
//! Settings switches as `lumen mcp tools`) against the workspace browser or the desktop.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::groups::{Out, needed};
use super::{invalid_argument, spec};
use crate::error::CliError;

/// Run `calls` in one process (the desktop target and screenshot mapping live in memory) and
/// return the last answer's content; any failed call fails the command.
fn call_tools(
    root: &Path,
    data_dir: &Path,
    calls: &[(&str, Value)],
) -> Result<Vec<Value>, CliError> {
    let mut input = String::new();
    for (index, (name, arguments)) in calls.iter().enumerate() {
        let request = json!({
            "jsonrpc": "2.0", "id": index + 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        });
        input.push_str(&format!("{request}\n"));
    }
    let mut output = Vec::new();
    lumen_provider::serve_agent_tools(root, data_dir, input.as_bytes(), &mut output)
        .map_err(|err| CliError::coded("io", err.to_string()))?;
    let mut content = Vec::new();
    let mut answers = 0;
    for line in String::from_utf8_lossy(&output).lines() {
        let reply: Value =
            serde_json::from_str(line).map_err(|err| CliError::coded("io", err.to_string()))?;
        answers += 1;
        let result = &reply["result"];
        content = result["content"].as_array().cloned().unwrap_or_default();
        if result["isError"] != json!(false) {
            let text = content
                .first()
                .and_then(|c| c["text"].as_str())
                .unwrap_or("tool failed");
            return Err(CliError::coded("unavailable", text.to_owned()));
        }
    }
    if answers != calls.len() {
        return Err(CliError::coded("io", "the tool did not answer"));
    }
    Ok(content)
}

fn joined_text(content: &[Value]) -> String {
    content
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn finish(out: Out, content: &[Value], parsed: &spec::Parsed) -> Result<i32, CliError> {
    let text = joined_text(content);
    if let Some(image) = content.iter().find(|c| c["type"] == "image") {
        let file = needed(parsed, "--out", "screenshot")?;
        let bytes =
            lumen_platform::updater::verify::base64_decode(image["data"].as_str().unwrap_or(""))
                .map_err(|err| CliError::coded("io", err.to_string()))?;
        std::fs::write(file, &bytes)
            .map_err(|err| CliError::coded("io", format!("{file}: {err}")))?;
        return out.emit(
            &json!({"file": file, "bytes": bytes.len(), "text": text}),
            || {
                println!("wrote {file}\n{text}");
            },
        );
    }
    out.emit(&json!({"result": text}), || println!("{text}"))
}

fn workspace(parsed: &spec::Parsed) -> Result<PathBuf, CliError> {
    match parsed.value("--workspace") {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => std::env::current_dir().map_err(|err| CliError::coded("io", err.to_string())),
    }
}

/// Copy the flags that are present into `args`, as text or as numbers.
fn copy_flags(
    parsed: &spec::Parsed,
    args: &mut Map<String, Value>,
    flags: &[(&str, &str, bool)],
) -> Result<(), CliError> {
    for (flag, key, numeric) in flags {
        let Some(text) = parsed.value(flag) else {
            continue;
        };
        let value = if *numeric {
            let number: f64 = text
                .parse()
                .map_err(|_| invalid_argument(format!("{flag} expects a number")))?;
            if number.fract() == 0.0 && number.abs() < 1e15 {
                json!(number as i64)
            } else {
                json!(number)
            }
        } else {
            json!(text)
        };
        args.insert((*key).to_owned(), value);
    }
    Ok(())
}

fn positional<'a>(parsed: &'a spec::Parsed, what: &str) -> Result<&'a str, CliError> {
    parsed
        .positionals
        .first()
        .map(String::as_str)
        .ok_or_else(|| invalid_argument(what))
}

/// `goto`, `snapshot`, `click`, `type`, `screenshot`, `eval`, `wait`, `network` and `tab …`.
pub(super) fn run_browser(
    words: &[&str],
    parsed: &spec::Parsed,
    dir: &Path,
    out: Out,
) -> Result<i32, CliError> {
    let mut args = Map::new();
    let element = [
        ("--index", "index", true),
        ("--selector", "selector", false),
    ];
    let name = match words {
        ["goto"] => {
            args.insert(
                "url".into(),
                json!(positional(parsed, "goto requires a URL")?),
            );
            "browser_navigate"
        }
        ["snapshot"] => "browser_snapshot",
        ["click"] => {
            copy_flags(parsed, &mut args, &element)?;
            copy_flags(
                parsed,
                &mut args,
                &[
                    ("--x", "x", true),
                    ("--y", "y", true),
                    ("--button", "button", false),
                ],
            )?;
            "browser_click"
        }
        ["type"] => {
            copy_flags(parsed, &mut args, &element)?;
            args.insert(
                "text".into(),
                json!(positional(parsed, "type requires text")?),
            );
            "browser_type"
        }
        ["screenshot"] => {
            needed(parsed, "--out", "screenshot")?;
            "browser_screenshot"
        }
        ["eval"] => {
            args.insert(
                "expression".into(),
                json!(positional(parsed, "eval requires an expression")?),
            );
            "browser_evaluate"
        }
        ["wait"] => {
            copy_flags(
                parsed,
                &mut args,
                &[
                    ("--selector", "selector", false),
                    ("--text", "text", false),
                    ("--url", "url_contains", false),
                    ("--ms", "ms", true),
                    ("--timeout-ms", "timeout_ms", true),
                ],
            )?;
            "browser_wait"
        }
        ["network"] => {
            copy_flags(parsed, &mut args, &[("--limit", "limit", true)])?;
            "browser_network"
        }
        ["tab", action] => {
            let action = match *action {
                "list" => "list",
                "create" => "new",
                "switch" => "activate",
                "close" => "close",
                other => return Err(invalid_argument(format!("unknown tab command '{other}'"))),
            };
            args.insert("action".into(), json!(action));
            if matches!(action, "activate" | "close") {
                args.insert("id".into(), json!(needed(parsed, "--id", "tab")?));
            }
            copy_flags(parsed, &mut args, &[("--url", "url", false)])?;
            "browser_tabs"
        }
        _ => {
            return Err(invalid_argument(format!(
                "unknown command '{}'",
                words.join(" ")
            )));
        }
    };
    let content = call_tools(&workspace(parsed)?, dir, &[(name, Value::Object(args))])?;
    finish(out, &content, parsed)
}

/// `computer …`: desktop control, behind the computer-use switch.
pub(super) fn run_computer(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    out: Out,
) -> Result<i32, CliError> {
    // Stopping needs no workspace and works with computer use switched off. There
    // is deliberately no verb that releases it: an agent could run that.
    if sub == "stop" {
        lumen_common::kill_switch::engage_kill_switch(dir)
            .map_err(|err| CliError::coded("io", err))?;
        return out.emit(&json!({"stopped": true}), || {
            println!("computer use stopped; release it in Settings > Browser & computer use");
        });
    }
    let root = workspace(parsed)?;
    let mut args = Map::new();
    let point = [("--x", "x", true), ("--y", "y", true)];
    let name = match sub {
        "capabilities" => {
            let request = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n";
            let mut output = Vec::new();
            lumen_provider::serve_agent_tools(&root, dir, request.as_bytes(), &mut output)
                .map_err(|err| CliError::coded("io", err.to_string()))?;
            let reply: Value = serde_json::from_slice(&output)
                .map_err(|err| CliError::coded("io", err.to_string()))?;
            let tools: Vec<&str> = reply["result"]["tools"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|tool| tool["name"].as_str())
                .filter(|name| name.starts_with("computer_"))
                .collect();
            return out.emit(
                &json!({"enabled": !tools.is_empty(), "tools": tools}),
                || {
                    if tools.is_empty() {
                        println!(
                            "computer use is off: turn it on in Settings > Browser & computer use"
                        );
                    }
                    for tool in &tools {
                        println!("{tool}");
                    }
                },
            );
        }
        "screenshot" => {
            needed(parsed, "--out", "screenshot")?;
            "computer_screenshot"
        }
        "activate" => {
            args.insert(
                "app".into(),
                json!(needed(parsed, "--app", "computer activate")?),
            );
            "computer_activate"
        }
        "move" => {
            copy_flags(parsed, &mut args, &point)?;
            "computer_mouse_move"
        }
        "click" => {
            copy_flags(parsed, &mut args, &point)?;
            copy_flags(
                parsed,
                &mut args,
                &[("--button", "button", false), ("--count", "count", true)],
            )?;
            "computer_click"
        }
        "drag" => {
            copy_flags(
                parsed,
                &mut args,
                &[
                    ("--from-x", "from_x", true),
                    ("--from-y", "from_y", true),
                    ("--to-x", "to_x", true),
                    ("--to-y", "to_y", true),
                ],
            )?;
            "computer_drag"
        }
        "type-text" => {
            args.insert("text".into(), json!(needed(parsed, "--text", "type-text")?));
            "computer_type"
        }
        "press-key" => {
            args.insert("chord".into(), json!(needed(parsed, "--key", "press-key")?));
            "computer_key"
        }
        "scroll" => {
            copy_flags(parsed, &mut args, &point)?;
            copy_flags(
                parsed,
                &mut args,
                &[
                    ("--delta-x", "delta_x", true),
                    ("--delta-y", "delta_y", true),
                ],
            )?;
            "computer_scroll"
        }
        other => {
            return Err(invalid_argument(format!(
                "unknown computer command '{other}'"
            )));
        }
    };
    let mut calls: Vec<(&str, Value)> = Vec::new();
    if !matches!(sub, "screenshot" | "activate") {
        // Input goes to the chosen application, at pixels of a screenshot taken now.
        let app = needed(parsed, "--app", "computer input")?;
        calls.push(("computer_activate", json!({"app": app})));
        calls.push(("computer_screenshot", json!({})));
    }
    calls.push((name, Value::Object(args)));
    let content = call_tools(&root, dir, &calls)?;
    finish(out, &content, parsed)
}
