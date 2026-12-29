//! Claude-shaped JSON hook configs (Claude, Gemini, Copilot and their relatives).

use super::*;

pub(super) fn is_owned_command(command: &str, agent: &str) -> bool {
    let script = crate::scripts::script_file_name(agent);
    command.contains(&script)
        || command.contains(&format!("lumen-{agent}-hook"))
        || command.contains(&format!("lumen-{agent}-gate"))
}

/// One hook object that Lumen added: its command names our script, or it runs `lumen hook gate`
/// with arguments.
pub(super) fn owned_hook(hook: &Value, agent: &str) -> bool {
    hook.get("command")
        .and_then(Value::as_str)
        .is_some_and(|command| is_owned_command(command, agent))
        || gate_arguments(hook, agent)
}

pub(super) fn gate_arguments(hook: &Value, agent: &str) -> bool {
    hook.get("args")
        .and_then(Value::as_array)
        .is_some_and(|args| {
            let words: Vec<&str> = args.iter().filter_map(Value::as_str).take(4).collect();
            words == ["hook", "gate", "--agent", agent]
        })
}

/// Take Lumen's hooks out of `definitions`, leaving what the user added to the same groups.
/// Returns whether anything was ours.
pub(super) fn retain_foreign(definitions: &mut Vec<Value>, agent: &str) -> bool {
    let mut removed = false;
    definitions.retain_mut(|definition| {
        if owned_hook(definition, agent) {
            removed = true;
            return false;
        }
        let Some(hooks) = definition.get_mut("hooks").and_then(Value::as_array_mut) else {
            return true;
        };
        let before = hooks.len();
        hooks.retain(|hook| !owned_hook(hook, agent));
        if hooks.len() == before {
            return true;
        }
        removed = true;
        !hooks.is_empty()
    });
    removed
}

pub(super) fn owned_command_present(definition: &Value, command: &str, agent: &str) -> bool {
    if definition.get("command").and_then(Value::as_str) == Some(command) {
        return true;
    }
    definition
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|hooks| {
            hooks.iter().any(|hook| {
                hook.get("command").and_then(Value::as_str) == Some(command)
                    && is_owned_command(command, agent)
            })
        })
}

pub(super) fn claude_definition(
    command: &str,
    event: &str,
    spec: &InstallerSpec,
    milliseconds: bool,
) -> Value {
    // Gemini expects the timeout in milliseconds.
    let timeout = if milliseconds { 5_000 } else { 5 };
    let mut definition = json!({ "hooks": [
        {"type": "command", "command": command, "timeout": timeout}
    ] });
    if spec.matcher_events.contains(&event) {
        definition["matcher"] = Value::String("*".to_owned());
    }
    definition
}

/// The hook object that asks `lumen hook gate` before a tool runs.
pub(super) fn gate_hook(agent: &str, gate: &Gate<'_>, windows: bool) -> Value {
    // Claude Code on Windows starts a program with arguments without any shell, which neither
    // PowerShell's quoting nor the console's code page can break.
    let mut hook = if windows && agent == "claude" {
        json!({"type": "command", "command": gate.program.to_string_lossy(), "args": [
            "hook", "gate", "--agent", agent, "--data-dir", gate.data_dir.to_string_lossy()]})
    } else {
        json!({"type": "command", "command": hook_command_for(agent, gate.script, windows)})
    };
    hook["timeout"] = if agent == "gemini" {
        json!(GATE_TIMEOUT_SECONDS * 1_000)
    } else {
        json!(GATE_TIMEOUT_SECONDS)
    };
    // Claude Code otherwise runs the call when the hook times out or cannot start.
    if agent == "claude" {
        hook["onFailure"] = json!("block");
    }
    hook
}

/// What the gate hook of one agent runs.
pub(super) struct Gate<'a> {
    pub(super) script: &'a Path,
    pub(super) program: &'a Path,
    pub(super) data_dir: &'a Path,
}

pub(super) fn install_json(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    prior: &Prior,
    gate: Option<&Gate<'_>>,
) -> Result<String, String> {
    let mut root: Value = match &prior.current {
        Some(text) => serde_json::from_str(text).map_err(|err| {
            lumen_i18n::tr_with(
                "korean.msg.could_not_parse",
                &[("config", &config.display()), ("err", &err)],
            )
        })?,
        None => json!({}),
    };
    let Some(root_object) = root.as_object_mut() else {
        return Err(lumen_i18n::tr_with(
            "korean.msg.could_not_parse_not_a_json_object",
            &[("config", &config.display())],
        ));
    };
    if spec.style == ConfigStyle::CopilotJson && !root_object.contains_key("version") {
        root_object.insert("version".to_owned(), json!(1));
    }
    let hooks = root_object
        .entry("hooks".to_owned())
        .or_insert_with(|| json!({}));
    let Some(hooks_object) = hooks.as_object_mut() else {
        return Err(lumen_i18n::tr_with(
            "korean.msg.could_not_parse_hooks_is_not_an_object",
            &[("config", &config.display())],
        ));
    };
    let command = hook_command_for(spec.id, script, cfg!(windows));
    let milliseconds = spec.style == ConfigStyle::GeminiJson;
    for event in spec.events {
        let entry = hooks_object
            .entry((*event).to_owned())
            .or_insert_with(|| json!([]));
        if !entry.is_array() {
            return Err(lumen_i18n::tr_with(
                "korean.msg.could_not_parse_hooks_is_not_an_array",
                &[("config", &config.display()), ("event", &event)],
            ));
        }
        let Some(definitions) = entry.as_array_mut() else {
            continue;
        };
        retain_foreign(definitions, spec.id);
        definitions.push(claude_definition(&command, event, spec, milliseconds));
        if let Some(gate) = gate.filter(|_| gate_event(spec.id) == Some(*event)) {
            let mut definition = claude_definition(&command, event, spec, milliseconds);
            definition["hooks"][0] = gate_hook(spec.id, gate, cfg!(windows));
            definitions.push(definition);
        }
    }
    Ok(format!(
        "{}\n",
        serde_json::to_string_pretty(&root).map_err(|err| err.to_string())?
    ))
}

pub(super) fn strip_json(spec: &InstallerSpec, config: &Path) -> Result<(), String> {
    let Some(text) = read_config(config)? else {
        return Ok(());
    };
    let mut root: Value = serde_json::from_str(&text).map_err(|err| {
        lumen_i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )
    })?;
    let Some(root_object) = root.as_object_mut() else {
        return Err(lumen_i18n::tr_with(
            "korean.msg.could_not_parse_not_a_json_object",
            &[("config", &config.display())],
        ));
    };
    if let Some(hooks) = root_object.get_mut("hooks").and_then(Value::as_object_mut) {
        let keys: Vec<String> = hooks.keys().cloned().collect();
        let mut removed = false;
        for key in keys {
            if let Some(definitions) = hooks.get_mut(&key).and_then(Value::as_array_mut)
                && retain_foreign(definitions, spec.id)
            {
                removed = true;
                if definitions.is_empty() {
                    hooks.remove(&key);
                }
            }
        }
        if removed && hooks.is_empty() {
            root_object.remove("hooks");
        }
    }
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&root).map_err(|err| err.to_string())?
    );
    write_config(config, &text)
}
