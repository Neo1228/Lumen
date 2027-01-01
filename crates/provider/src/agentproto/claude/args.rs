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

/// The rule "always allow" makes of a call, and its label: this command, this domain or this
/// MCP tool, and nothing else. The CLI suggests a prefix (`npm test:*`) or a whole mode instead,
/// which would run commands nobody has seen. `None` when it suggests nothing, when the rule
/// would read as a pattern, and for an MCP tool whose name says that it takes something away.
pub(super) fn exact_rule(
    tool: &str,
    input: &Value,
    suggestions: &[Value],
) -> Option<(Value, String)> {
    let suggested = suggestions
        .iter()
        .find(|one| one["type"] == "addRules" && one["behavior"] == "allow")?;
    let project = matches!(
        suggested["destination"].as_str(),
        Some("localSettings" | "projectSettings")
    );
    let (rule, label) = if tool == "Bash" {
        let command = input.get("command").and_then(Value::as_str)?;
        if command.trim().is_empty() || command.contains(['*', '\n', '\\']) {
            return None;
        }
        let label = lumen_i18n::tr(if project {
            "chat_agents.approval.always_command"
        } else {
            "chat_agents.approval.always_command_session"
        });
        (json!({"toolName": tool, "ruleContent": command}), label)
    } else if tool == "WebFetch" {
        let domain = domain_of(input.get("url").and_then(Value::as_str)?)?;
        let label = lumen_i18n::tr_args(
            if project {
                "chat_agents.approval.always_domain"
            } else {
                "chat_agents.approval.always_domain_session"
            },
            &[("domain", lumen_i18n::Arg::Str(&domain))],
        );
        let content = format!("domain:{domain}");
        (json!({"toolName": tool, "ruleContent": content}), label)
    } else {
        let name = tool.strip_prefix("mcp__")?;
        let exact = name.split("__").filter(|part| !part.is_empty()).count() == 2
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
        let harmless =
            crate::approval_risk::classify_request(tool, "", None, &Default::default()).is_none();
        if !exact || !harmless {
            return None;
        }
        let label = lumen_i18n::tr_args(
            if project {
                "chat_agents.approval.always_tool"
            } else {
                "chat_agents.approval.always_tool_session"
            },
            &[("tool", lumen_i18n::Arg::Str(&name.replacen("__", " / ", 1)))],
        );
        (json!({"toolName": tool}), label)
    };
    let rule = json!({
        "type": "addRules",
        "rules": [rule],
        "behavior": "allow",
        "destination": if project { "localSettings" } else { "session" },
    });
    Some((rule, label))
}

/// The host of a web address, `None` for one that two readers may read as different hosts.
fn domain_of(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = match host.split_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => host,
        Some(_) => return None,
        None => host,
    };
    let plain = !host.is_empty()
        && !host.starts_with('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    plain.then(|| host.to_ascii_lowercase())
}
