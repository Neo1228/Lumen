use super::*;

pub(crate) fn permission_mode(mode: HarnessMode) -> &'static str {
    match mode {
        HarnessMode::Plan => "plan",
        HarnessMode::Build | HarnessMode::AcceptEdits => "default",
        HarnessMode::Full => "bypassPermissions",
    }
}

/// Arguments for the interactive control-protocol session (resume id optional).
pub(crate) fn command_args(request: &ChatRequest, resume: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--verbose",
        "--permission-prompt-tool",
        "stdio",
    ]
    .map(String::from)
    .to_vec();
    args.extend([
        "--model".to_string(),
        request.model.clone(),
        "--effort".to_string(),
        effort_arg(request.effort).to_string(),
        "--permission-mode".to_string(),
        permission_mode(request.mode).to_string(),
    ]);
    if let Some(id) = resume {
        args.extend(["--resume".to_string(), id.to_string()]);
    }
    for root in &request.extra_roots {
        args.extend(["--add-dir".to_string(), root.to_string_lossy().into_owned()]);
    }
    args.extend(request.cost_cap_args());
    args.extend(lumen_common::admin_policy::current().claude_flags());
    args
}

pub(super) fn effort_arg(effort: Effort) -> &'static str {
    effort.as_str()
}

/// The rule "always allow" makes of a Bash call, and its label: this command and no other. The
/// CLI suggests a prefix (`npm test:*`) or a whole mode instead, which would run commands nobody
/// has seen. `None` when it suggests nothing, for other tools, whose rules name the tool and not
/// the call, and for a command its rules would read as a pattern.
pub(super) fn exact_rule(
    tool: &str,
    input: &Value,
    suggestions: &[Value],
) -> Option<(Value, String)> {
    let suggested = suggestions
        .iter()
        .find(|one| one["type"] == "addRules" && one["behavior"] == "allow")?;
    let command = input.get("command").and_then(Value::as_str)?;
    if tool != "Bash" || command.trim().is_empty() || command.contains(['*', '\n', '\\']) {
        return None;
    }
    let (destination, label) = match suggested["destination"].as_str() {
        Some("localSettings" | "projectSettings") => {
            ("localSettings", "chat_agents.approval.always_command")
        }
        _ => ("session", "chat_agents.approval.always_command_session"),
    };
    let rule = json!({
        "type": "addRules",
        "rules": [{"toolName": "Bash", "ruleContent": command}],
        "behavior": "allow",
        "destination": destination,
    });
    Some((rule, lumen_i18n::tr(label)))
}
