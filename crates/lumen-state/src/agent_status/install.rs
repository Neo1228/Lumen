//! Managed hook installers: each agent CLI's own hook config gets a command entry pointing at
//! the Lumen hook script written in the data dir. Installs are idempotent, preserve foreign
//! entries and refuse invalid config files untouched. The original file bytes are kept in a
//! sidecar so an uninstall restores the file byte-for-byte when the user did not edit it.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value as TomlValue, value};

use super::scripts::{agent_hooks_dir, hook_command, write_hook_script};

/// Agent ids with a managed installer (the reference's 23).
pub const MANAGED_AGENTS: [&str; 23] = [
    "claude",
    "openclaude",
    "codex",
    "gemini",
    "qoder",
    "qoder-cn",
    "qwen-code",
    "codebuddy",
    "antigravity",
    "amp",
    "cursor",
    "droid",
    "command-code",
    "grok",
    "copilot",
    "hermes",
    "devin",
    "kimi",
    "muse",
    "zcode",
    "dsh",
    "jcode",
    "kiro",
];

/// How an agent reads its hook configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigStyle {
    /// Claude Code `settings.json`: `hooks.<Event>[].hooks[].command` (timeout seconds).
    ClaudeJson,
    /// Gemini `settings.json`: same shape, timeout in milliseconds, no matchers.
    GeminiJson,
    /// Cursor `hooks.json`: `hooks.<event>[].command`.
    CursorJson,
    /// Copilot `hooks/lumen.json`: Claude shape with `version: 1`.
    CopilotJson,
    /// Codex `config.toml` `notify = [command]`.
    CodexNotifyToml,
    /// Kimi `config.toml` `[[hooks]]` tables.
    KimiToml,
}

#[derive(Debug)]
pub struct InstallerSpec {
    pub id: &'static str,
    /// Config path relative to the user's home directory.
    pub config_rel: &'static str,
    pub style: ConfigStyle,
    pub events: &'static [&'static str],
    /// Events whose definition gets `matcher: "*"`.
    pub matcher_events: &'static [&'static str],
}

const CLAUDE_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "Stop",
    "StopFailure",
    "SubagentStart",
    "SubagentStop",
    "TeammateIdle",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "PostCompact",
    "SessionEnd",
    "Elicitation",
    "ElicitationResult",
    "PostToolBatch",
];
const CLAUDE_MATCHER_EVENTS: &[&str] = &[
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Elicitation",
    "ElicitationResult",
];
const CLAUDE_COMPAT_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "Stop",
    "StopFailure",
    "SubagentStart",
    "SubagentStop",
    "TeammateIdle",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "PostCompact",
];
const GEMINI_EVENTS: &[&str] = &[
    "BeforeAgent",
    "AfterAgent",
    "BeforeTool",
    "AfterTool",
    "Notification",
];
const CURSOR_EVENTS: &[&str] = &[
    "beforeSubmitPrompt",
    "stop",
    "preToolUse",
    "postToolUse",
    "postToolUseFailure",
    "beforeShellExecution",
    "beforeMCPExecution",
    "afterAgentResponse",
];
const COPILOT_EVENTS: &[&str] = &[
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "subagentStart",
    "SubagentStop",
    "PreCompact",
    "Stop",
    "ErrorOccurred",
    "PermissionRequest",
    "Notification",
];
const CODEX_EVENTS: &[&str] = &["notify"];
const KIMI_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Stop",
    "StopFailure",
    "Interrupt",
];

const SPECS: &[InstallerSpec] = &[
    InstallerSpec {
        id: "claude",
        config_rel: ".claude/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "openclaude",
        config_rel: ".openclaude/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "codex",
        config_rel: ".codex/config.toml",
        style: ConfigStyle::CodexNotifyToml,
        events: CODEX_EVENTS,
        matcher_events: &[],
    },
    InstallerSpec {
        id: "gemini",
        config_rel: ".gemini/settings.json",
        style: ConfigStyle::GeminiJson,
        events: GEMINI_EVENTS,
        matcher_events: &[],
    },
    InstallerSpec {
        id: "qoder",
        config_rel: ".qoder/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "qoder-cn",
        config_rel: ".qoder-cn/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "qwen-code",
        config_rel: ".qwen/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "codebuddy",
        config_rel: ".codebuddy/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "antigravity",
        config_rel: ".antigravity/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "amp",
        config_rel: ".config/amp/plugins/lumen-hook/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: &["tool.call", "pre_tool_call", "stop", "prompt.submit"],
        matcher_events: &[],
    },
    InstallerSpec {
        id: "cursor",
        config_rel: ".cursor/hooks.json",
        style: ConfigStyle::CursorJson,
        events: CURSOR_EVENTS,
        matcher_events: &[],
    },
    InstallerSpec {
        id: "droid",
        config_rel: ".factory/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "command-code",
        config_rel: ".command-code/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "grok",
        config_rel: ".grok/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "copilot",
        config_rel: ".copilot/hooks/lumen.json",
        style: ConfigStyle::CopilotJson,
        events: COPILOT_EVENTS,
        matcher_events: &[
            "PreToolUse",
            "PostToolUse",
            "PostToolUseFailure",
            "PermissionRequest",
        ],
    },
    InstallerSpec {
        id: "hermes",
        config_rel: ".hermes/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "devin",
        config_rel: ".devin/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "kimi",
        config_rel: ".kimi-code/config.toml",
        style: ConfigStyle::KimiToml,
        events: KIMI_EVENTS,
        matcher_events: &[],
    },
    InstallerSpec {
        id: "muse",
        config_rel: ".muse/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "zcode",
        config_rel: ".zcode/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "dsh",
        config_rel: ".dsh/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "jcode",
        config_rel: ".jcode/settings.json",
        style: ConfigStyle::ClaudeJson,
        events: CLAUDE_COMPAT_EVENTS,
        matcher_events: CLAUDE_MATCHER_EVENTS,
    },
    InstallerSpec {
        id: "kiro",
        config_rel: ".kiro/hooks.json",
        style: ConfigStyle::CursorJson,
        events: &[
            "agentSpawn",
            "userPromptSubmit",
            "preToolUse",
            "postToolUse",
            "stop",
        ],
        matcher_events: &[],
    },
];

pub fn installer_spec(agent: &str) -> Option<&'static InstallerSpec> {
    SPECS.iter().find(|spec| spec.id == agent)
}

/// Result of an install, remove or status query for one agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallStatus {
    pub agent: String,
    pub state: InstallState,
    pub config_path: String,
    pub script_path: String,
    pub detail: Option<String>,
    pub installed_events: usize,
    pub total_events: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallState {
    Installed,
    Partial,
    NotInstalled,
    Error,
}

impl InstallState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Partial => "partial",
            Self::NotInstalled => "not_installed",
            Self::Error => "error",
        }
    }
}

fn config_path(spec: &InstallerSpec, home: &Path) -> PathBuf {
    home.join(spec.config_rel)
}

fn sidecar_path(data_dir: &Path, agent: &str) -> PathBuf {
    agent_hooks_dir(data_dir)
        .join("install-state")
        .join(format!("{agent}.json"))
}

fn read_sidecar(data_dir: &Path, agent: &str) -> Option<Value> {
    let text = std::fs::read_to_string(sidecar_path(data_dir, agent)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_sidecar(
    data_dir: &Path,
    agent: &str,
    config: &Path,
    had_file: bool,
    original: Option<&str>,
    installed_text: &str,
    previous_notify: Option<&str>,
) -> Result<(), String> {
    let path = sidecar_path(data_dir, agent);
    let parent = path
        .parent()
        .ok_or_else(|| crate::i18n::tr("korean.msg.sidecar_path_has_no_parent"))?;
    std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    let value = json!({
        "config_path": config.to_string_lossy(),
        "had_file": had_file,
        "original": original.filter(|text| !text.contains(&format!("lumen-{agent}-hook"))),
        "previous_notify": previous_notify,
        "installed_text": installed_text,
    });
    let text = serde_json::to_string_pretty(&value).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_atomic(&path, text).map_err(|err| err.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn remove_sidecar(data_dir: &Path, agent: &str) {
    let _ = std::fs::remove_file(sidecar_path(data_dir, agent));
}

/// Original file state to restore on uninstall: an existing sidecar wins while the config is
/// still exactly what the last install wrote.
fn baseline_for_install(data_dir: &Path, agent: &str, config: &Path) -> (bool, Option<String>) {
    let current = std::fs::read_to_string(config).ok();
    if let Some(sidecar) = read_sidecar(data_dir, agent)
        && sidecar.get("installed_text").and_then(Value::as_str) == current.as_deref()
        && current.is_some()
    {
        let had_file = sidecar
            .get("had_file")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let original = sidecar
            .get("original")
            .and_then(Value::as_str)
            .map(str::to_owned);
        return (had_file, original);
    }
    match current {
        Some(text) => (true, Some(text)),
        None => (false, None),
    }
}

fn is_owned_command(command: &str, agent: &str) -> bool {
    let script = super::scripts::script_file_name(agent);
    command.contains(&script) || command.contains(&format!("lumen-{agent}-hook"))
}

fn owned_definition(definition: &Value, agent: &str) -> bool {
    if let Some(command) = definition.get("command").and_then(Value::as_str)
        && is_owned_command(command, agent)
    {
        return true;
    }
    definition
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|hooks| {
            hooks.iter().any(|hook| {
                hook.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(|command| is_owned_command(command, agent))
            })
        })
}

fn owned_command_present(definition: &Value, command: &str, agent: &str) -> bool {
    if definition.get("command").and_then(Value::as_str) == Some(command) {
        return true;
    }
    definition
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|hooks| {
            hooks.iter().any(|hook| {
                hook.get("command").and_then(Value::as_str) == Some(command)
                    && hook
                        .get("command")
                        .and_then(Value::as_str)
                        .is_some_and(|text| is_owned_command(text, agent))
            })
        })
}

fn claude_definition(
    command: &str,
    event: &str,
    spec: &InstallerSpec,
    milliseconds: bool,
) -> Value {
    let timeout = if milliseconds { 5_000 } else { 5 };
    let mut hook = json!({"type": "command", "command": command, "timeout": timeout});
    if milliseconds {
        // Gemini expects the timeout in milliseconds on the hook object.
        hook = json!({"type": "command", "command": command, "timeout": 5000});
    }
    let mut definition = json!({ "hooks": [hook] });
    if spec.matcher_events.contains(&event) {
        definition["matcher"] = Value::String("*".to_owned());
    }
    let _ = timeout;
    definition
}

fn json_status(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
) -> Result<(usize, Value), String> {
    let Ok(text) = std::fs::read_to_string(config) else {
        return Ok((0, json!({})));
    };
    let value: Value = serde_json::from_str(&text).map_err(|err| {
        crate::i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )
    })?;
    let command = hook_command(script);
    let installed = spec
        .events
        .iter()
        .filter(|event| {
            value
                .get("hooks")
                .and_then(|hooks| hooks.get(**event))
                .and_then(Value::as_array)
                .is_some_and(|definitions| {
                    definitions
                        .iter()
                        .any(|definition| owned_command_present(definition, &command, spec.id))
                })
        })
        .count();
    Ok((installed, value))
}

fn status_from_counts(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    installed: usize,
    detail: Option<String>,
) -> InstallStatus {
    let total = spec.events.len();
    let state = if detail.is_some() && installed == 0 {
        InstallState::Error
    } else if installed == total {
        InstallState::Installed
    } else if installed == 0 {
        InstallState::NotInstalled
    } else {
        InstallState::Partial
    };
    InstallStatus {
        agent: spec.id.to_owned(),
        state,
        config_path: config.to_string_lossy().into_owned(),
        script_path: script.to_string_lossy().into_owned(),
        detail,
        installed_events: installed,
        total_events: total,
    }
}

/// Install the managed hook for `agent` under an explicit `home` and Lumen data dir.
pub fn install(agent: &str, home: &Path, data_dir: &Path) -> InstallStatus {
    let Some(spec) = installer_spec(agent) else {
        return InstallStatus {
            agent: agent.to_owned(),
            state: InstallState::Error,
            config_path: String::new(),
            script_path: String::new(),
            detail: Some(crate::i18n::tr_with(
                "korean.msg.unknown_agent",
                &[("agent", &agent)],
            )),
            installed_events: 0,
            total_events: 0,
        };
    };
    let script = match write_hook_script(data_dir, spec.id) {
        Ok(path) => path,
        Err(err) => {
            return status_from_counts(
                spec,
                &config_path(spec, home),
                &PathBuf::new(),
                0,
                Some(err),
            );
        }
    };
    let config = config_path(spec, home);
    let result = match spec.style {
        ConfigStyle::ClaudeJson | ConfigStyle::GeminiJson | ConfigStyle::CopilotJson => {
            install_json(spec, &config, &script, data_dir)
        }
        ConfigStyle::CursorJson => install_cursor_json(spec, &config, &script, data_dir),
        ConfigStyle::CodexNotifyToml => install_codex_toml(spec, &config, &script, data_dir),
        ConfigStyle::KimiToml => install_kimi_toml(spec, &config, &script, data_dir),
    };
    match result {
        Ok(()) => status(agent, home, data_dir),
        Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
    }
}

fn install_json(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    data_dir: &Path,
) -> Result<(), String> {
    let (had_file, original) = baseline_for_install(data_dir, spec.id, config);
    let mut root: Value = match &original {
        Some(text) => serde_json::from_str(text).map_err(|err| {
            crate::i18n::tr_with(
                "korean.msg.could_not_parse",
                &[("config", &config.display()), ("err", &err)],
            )
        })?,
        None => json!({}),
    };
    let Some(root_object) = root.as_object_mut() else {
        return Err(crate::i18n::tr_with(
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
        return Err(crate::i18n::tr_with(
            "korean.msg.could_not_parse_hooks_is_not_an_object",
            &[("config", &config.display())],
        ));
    };
    let command = hook_command(script);
    let milliseconds = spec.style == ConfigStyle::GeminiJson;
    for event in spec.events {
        let entry = hooks_object
            .entry((*event).to_owned())
            .or_insert_with(|| json!([]));
        if !entry.is_array() {
            return Err(crate::i18n::tr_with(
                "korean.msg.could_not_parse_hooks_is_not_an_array",
                &[("config", &config.display()), ("event", &event)],
            ));
        }
        let Some(definitions) = entry.as_array_mut() else {
            continue;
        };
        definitions.retain(|definition| !owned_definition(definition, spec.id));
        definitions.push(claude_definition(&command, event, spec, milliseconds));
    }
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&root).map_err(|err| err.to_string())?
    );
    write_config(config, &text)?;
    write_sidecar(
        data_dir,
        spec.id,
        config,
        had_file,
        original.as_deref(),
        &text,
        None,
    )
}

fn install_cursor_json(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    data_dir: &Path,
) -> Result<(), String> {
    let (had_file, original) = baseline_for_install(data_dir, spec.id, config);
    let mut root: Value = match &original {
        Some(text) => serde_json::from_str(text).map_err(|err| {
            crate::i18n::tr_with(
                "korean.msg.could_not_parse",
                &[("config", &config.display()), ("err", &err)],
            )
        })?,
        None => json!({"version": 1}),
    };
    let Some(root_object) = root.as_object_mut() else {
        return Err(crate::i18n::tr_with(
            "korean.msg.could_not_parse_not_a_json_object",
            &[("config", &config.display())],
        ));
    };
    root_object
        .entry("version".to_owned())
        .or_insert_with(|| json!(1));
    let hooks = root_object
        .entry("hooks".to_owned())
        .or_insert_with(|| json!({}));
    let Some(hooks_object) = hooks.as_object_mut() else {
        return Err(crate::i18n::tr_with(
            "korean.msg.could_not_parse_hooks_is_not_an_object",
            &[("config", &config.display())],
        ));
    };
    let command = hook_command(script);
    for event in spec.events {
        let entry = hooks_object
            .entry((*event).to_owned())
            .or_insert_with(|| json!([]));
        if !entry.is_array() {
            return Err(crate::i18n::tr_with(
                "korean.msg.could_not_parse_hooks_is_not_an_array",
                &[("config", &config.display()), ("event", &event)],
            ));
        }
        let Some(definitions) = entry.as_array_mut() else {
            continue;
        };
        definitions.retain(|definition| !owned_definition(definition, spec.id));
        definitions.push(json!({"command": command}));
    }
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&root).map_err(|err| err.to_string())?
    );
    write_config(config, &text)?;
    write_sidecar(
        data_dir,
        spec.id,
        config,
        had_file,
        original.as_deref(),
        &text,
        None,
    )
}

fn install_codex_toml(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    data_dir: &Path,
) -> Result<(), String> {
    let (had_file, original) = baseline_for_install(data_dir, spec.id, config);
    let mut doc: DocumentMut = match &original {
        Some(text) => text.parse().map_err(|err| {
            crate::i18n::tr_with(
                "korean.msg.could_not_parse",
                &[("config", &config.display()), ("err", &err)],
            )
        })?,
        None => DocumentMut::new(),
    };
    let command = hook_command(script);
    let mut array = toml_edit::Array::new();
    array.push(TomlValue::from(command));
    // The user's own notifier, which ours replaces while installed.
    let previous_notify = match doc.get("notify").and_then(Item::as_value) {
        Some(notify) if !is_owned_notify(notify, spec.id) => Some(notify.to_string()),
        _ => read_sidecar(data_dir, spec.id)
            .and_then(|sidecar| sidecar.get("previous_notify")?.as_str().map(str::to_owned)),
    };
    doc["notify"] = value(array);
    let text = doc.to_string();
    write_config(config, &text)?;
    write_sidecar(
        data_dir,
        spec.id,
        config,
        had_file,
        original.as_deref(),
        &text,
        previous_notify.as_deref(),
    )
}

fn install_kimi_toml(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    data_dir: &Path,
) -> Result<(), String> {
    let (had_file, original) = baseline_for_install(data_dir, spec.id, config);
    let mut doc: DocumentMut = match &original {
        Some(text) => text.parse().map_err(|err| {
            crate::i18n::tr_with(
                "korean.msg.could_not_parse",
                &[("config", &config.display()), ("err", &err)],
            )
        })?,
        None => DocumentMut::new(),
    };
    let command = hook_command(script);
    let hooks = doc
        .entry("hooks")
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()));
    let Some(tables) = hooks.as_array_of_tables_mut() else {
        return Err(crate::i18n::tr_with(
            "korean.msg.could_not_parse_hooks_must_be_hooks_tabl",
            &[("config", &config.display())],
        ));
    };
    let mut kept: Vec<Table> = Vec::new();
    for table in tables.iter() {
        let owned = table
            .get("command")
            .and_then(Item::as_str)
            .is_some_and(|text| is_owned_command(text, spec.id));
        if !owned {
            kept.push(table.clone());
        }
    }
    *tables = ArrayOfTables::new();
    for table in kept {
        tables.push(table);
    }
    for event in spec.events {
        let mut table = Table::new();
        table["event"] = value(*event);
        table["command"] = value(command.clone());
        table["timeout"] = value(5_i64);
        tables.push(table);
    }
    let text = doc.to_string();
    write_config(config, &text)?;
    write_sidecar(
        data_dir,
        spec.id,
        config,
        had_file,
        original.as_deref(),
        &text,
        None,
    )
}

fn write_config(config: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = config.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    // A symlinked config (dotfiles) is written where it points, so it stays a link.
    let target = match std::fs::symlink_metadata(config) {
        Ok(meta) if meta.is_symlink() => {
            std::fs::canonicalize(config).map_err(|err| err.to_string())?
        }
        _ => config.to_path_buf(),
    };
    lumen_core::fsutil::write_atomic(&target, text).map_err(|err| err.to_string())
}

/// Remove the managed hook for `agent`, restoring the original file when it was not edited.
pub fn remove(agent: &str, home: &Path, data_dir: &Path) -> InstallStatus {
    let Some(spec) = installer_spec(agent) else {
        return InstallStatus {
            agent: agent.to_owned(),
            state: InstallState::Error,
            config_path: String::new(),
            script_path: String::new(),
            detail: Some(crate::i18n::tr_with(
                "korean.msg.unknown_agent",
                &[("agent", &agent)],
            )),
            installed_events: 0,
            total_events: 0,
        };
    };
    let config = config_path(spec, home);
    let script = super::scripts::script_path(data_dir, spec.id);
    let sidecar = read_sidecar(data_dir, spec.id);
    let current = std::fs::read_to_string(&config).ok();
    if let (Some(sidecar), Some(current)) = (&sidecar, &current)
        && sidecar.get("installed_text").and_then(Value::as_str) == Some(current.as_str())
    {
        let had_file = sidecar
            .get("had_file")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let original = sidecar.get("original").and_then(Value::as_str);
        let restored = match original {
            _ if !had_file => {
                let _ = std::fs::remove_file(&config);
                Some(Ok(()))
            }
            Some(original) => Some(write_config(&config, original)),
            // No clean original: strip our entries below.
            None => None,
        };
        match restored {
            Some(Ok(())) => {
                remove_sidecar(data_dir, spec.id);
                return status(agent, home, data_dir);
            }
            Some(Err(_)) => {
                return status_from_counts(
                    spec,
                    &config,
                    &script,
                    0,
                    Some(crate::i18n::tr(
                        "korean.msg.could_not_restore_original_config",
                    )),
                );
            }
            None => {}
        }
    }
    // The user or another tool edited the config after install: strip only our entries.
    let result = match spec.style {
        ConfigStyle::ClaudeJson | ConfigStyle::GeminiJson | ConfigStyle::CopilotJson => {
            strip_json(spec, &config)
        }
        ConfigStyle::CursorJson => strip_json(spec, &config),
        ConfigStyle::CodexNotifyToml => strip_codex_toml(
            spec,
            &config,
            sidecar
                .as_ref()
                .and_then(|sidecar| sidecar.get("previous_notify")?.as_str()),
        ),
        ConfigStyle::KimiToml => strip_kimi_toml(spec, &config),
    };
    match result {
        Ok(()) => {
            remove_sidecar(data_dir, spec.id);
            status(agent, home, data_dir)
        }
        Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
    }
}

fn strip_json(spec: &InstallerSpec, config: &Path) -> Result<(), String> {
    let Ok(text) = std::fs::read_to_string(config) else {
        return Ok(());
    };
    let mut root: Value = serde_json::from_str(&text).map_err(|err| {
        crate::i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )
    })?;
    let Some(root_object) = root.as_object_mut() else {
        return Err(crate::i18n::tr_with(
            "korean.msg.could_not_parse_not_a_json_object",
            &[("config", &config.display())],
        ));
    };
    if let Some(hooks) = root_object.get_mut("hooks").and_then(Value::as_object_mut) {
        let keys: Vec<String> = hooks.keys().cloned().collect();
        for key in keys {
            if let Some(definitions) = hooks.get_mut(&key).and_then(Value::as_array_mut) {
                definitions.retain(|definition| !owned_definition(definition, spec.id));
                if definitions.is_empty() {
                    hooks.remove(&key);
                }
            }
        }
        if hooks.is_empty() {
            root_object.remove("hooks");
        }
    }
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&root).map_err(|err| err.to_string())?
    );
    write_config(config, &text)
}

fn is_owned_notify(notify: &TomlValue, agent: &str) -> bool {
    notify.as_array().is_some_and(|array| {
        array.iter().any(|value| {
            value
                .as_str()
                .is_some_and(|text| is_owned_command(text, agent))
        })
    })
}

fn strip_codex_toml(
    spec: &InstallerSpec,
    config: &Path,
    previous_notify: Option<&str>,
) -> Result<(), String> {
    let Ok(text) = std::fs::read_to_string(config) else {
        return Ok(());
    };
    let mut doc: DocumentMut = text.parse().map_err(|err| {
        crate::i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )
    })?;
    let owned = doc
        .get("notify")
        .and_then(Item::as_value)
        .is_some_and(|notify| is_owned_notify(notify, spec.id));
    if owned {
        match previous_notify.and_then(|text| text.trim().parse::<TomlValue>().ok()) {
            Some(previous) => doc["notify"] = value(previous),
            None => {
                doc.remove("notify");
            }
        }
    }
    let text = doc.to_string();
    write_config(config, &text)
}

fn strip_kimi_toml(spec: &InstallerSpec, config: &Path) -> Result<(), String> {
    let Ok(text) = std::fs::read_to_string(config) else {
        return Ok(());
    };
    let mut doc: DocumentMut = text.parse().map_err(|err| {
        crate::i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )
    })?;
    let mut remove_hooks = false;
    if let Some(tables) = doc.get_mut("hooks").and_then(Item::as_array_of_tables_mut) {
        let mut kept: Vec<Table> = Vec::new();
        for table in tables.iter() {
            let owned = table
                .get("command")
                .and_then(Item::as_str)
                .is_some_and(|text| is_owned_command(text, spec.id));
            if !owned {
                kept.push(table.clone());
            }
        }
        *tables = ArrayOfTables::new();
        for table in kept {
            tables.push(table);
        }
        remove_hooks = tables.is_empty();
    }
    if remove_hooks {
        doc.remove("hooks");
    }
    let text = doc.to_string();
    write_config(config, &text)
}

/// Report the current install state for `agent`.
pub fn status(agent: &str, home: &Path, data_dir: &Path) -> InstallStatus {
    let Some(spec) = installer_spec(agent) else {
        return InstallStatus {
            agent: agent.to_owned(),
            state: InstallState::Error,
            config_path: String::new(),
            script_path: String::new(),
            detail: Some(crate::i18n::tr_with(
                "korean.msg.unknown_agent",
                &[("agent", &agent)],
            )),
            installed_events: 0,
            total_events: 0,
        };
    };
    let config = config_path(spec, home);
    let script = super::scripts::script_path(data_dir, spec.id);
    match spec.style {
        ConfigStyle::ClaudeJson
        | ConfigStyle::GeminiJson
        | ConfigStyle::CopilotJson
        | ConfigStyle::CursorJson => match json_status(spec, &config, &script) {
            Ok((installed, _)) => status_from_counts(spec, &config, &script, installed, None),
            Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
        },
        ConfigStyle::CodexNotifyToml => match std::fs::read_to_string(&config) {
            Ok(text) => match text.parse::<DocumentMut>() {
                Ok(doc) => {
                    let command = hook_command(&script);
                    let installed: usize = doc
                        .get("notify")
                        .and_then(Item::as_value)
                        .and_then(TomlValue::as_array)
                        .map_or(0, |array| {
                            array
                                .iter()
                                .filter(|value| {
                                    value
                                        .as_str()
                                        .is_some_and(|text| is_owned_command(text, spec.id))
                                })
                                .count()
                        });
                    let _ = command;
                    status_from_counts(spec, &config, &script, usize::from(installed > 0), None)
                }
                Err(_) => status_from_counts(
                    spec,
                    &config,
                    &script,
                    0,
                    Some(crate::i18n::tr_with(
                        "korean.msg.could_not_parse_2",
                        &[("config", &config.display())],
                    )),
                ),
            },
            Err(_) => status_from_counts(spec, &config, &script, 0, None),
        },
        ConfigStyle::KimiToml => match std::fs::read_to_string(&config) {
            Ok(text) => match text.parse::<DocumentMut>() {
                Ok(doc) => {
                    let mut installed = 0usize;
                    let mut seen: std::collections::HashSet<String> =
                        std::collections::HashSet::new();
                    if let Some(tables) = doc.get("hooks").and_then(Item::as_array_of_tables) {
                        for table in tables.iter() {
                            let owned = table
                                .get("command")
                                .and_then(Item::as_str)
                                .is_some_and(|text| is_owned_command(text, spec.id));
                            if let Some(event) = table.get("event").and_then(Item::as_str)
                                && owned
                                && seen.insert(event.to_owned())
                            {
                                installed += 1;
                            }
                        }
                    }
                    status_from_counts(spec, &config, &script, installed, None)
                }
                Err(_) => status_from_counts(
                    spec,
                    &config,
                    &script,
                    0,
                    Some(crate::i18n::tr_with(
                        "korean.msg.could_not_parse_2",
                        &[("config", &config.display())],
                    )),
                ),
            },
            Err(_) => status_from_counts(spec, &config, &script, 0, None),
        },
    }
}

pub fn install_all(home: &Path, data_dir: &Path) -> Vec<InstallStatus> {
    MANAGED_AGENTS
        .iter()
        .map(|agent| install(agent, home, data_dir))
        .collect()
}

pub fn remove_all(home: &Path, data_dir: &Path) -> Vec<InstallStatus> {
    MANAGED_AGENTS
        .iter()
        .map(|agent| remove(agent, home, data_dir))
        .collect()
}

pub fn status_all(home: &Path, data_dir: &Path) -> Vec<InstallStatus> {
    MANAGED_AGENTS
        .iter()
        .map(|agent| status(agent, home, data_dir))
        .collect()
}

/// Default home directory for live installs.
pub fn user_home() -> Option<PathBuf> {
    crate::util::home_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-hooks-install-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn claude_install_is_idempotent_and_preserves_foreign_hooks() {
        let root = tempdir("claude");
        let home = root.join("home");
        let data = root.join("data");
        let config = home.join(".claude/settings.json");
        std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
        let original = "{\n  \"theme\": \"dark\",\n  \"hooks\": {\n    \"Stop\": [\n      {\"hooks\": [{\"type\": \"command\", \"command\": \"say done\"}]}\n    ]\n  }\n}\n";
        std::fs::write(&config, original).expect("write");
        let first = install("claude", &home, &data);
        assert_eq!(first.state, InstallState::Installed, "{first:?}");
        assert_eq!(first.installed_events, first.total_events);
        let after_first = std::fs::read_to_string(&config).expect("read");
        let value: Value = serde_json::from_str(&after_first).expect("json");
        assert_eq!(value["theme"], "dark");
        let stop = value["hooks"]["Stop"].as_array().expect("stop");
        assert!(stop.iter().any(|d| d.to_string().contains("say done")));
        let second = install("claude", &home, &data);
        assert_eq!(second.state, InstallState::Installed);
        let after_second = std::fs::read_to_string(&config).expect("read");
        let stop_after =
            serde_json::from_str::<Value>(&after_second).expect("json")["hooks"]["Stop"]
                .as_array()
                .expect("stop")
                .len();
        assert_eq!(
            stop_after, 2,
            "second install replaces the managed entry, not duplicates"
        );
        assert!(after_second.contains("say done"));

        let removed = remove("claude", &home, &data);
        assert_eq!(removed.state, InstallState::NotInstalled);
        assert_eq!(
            std::fs::read_to_string(&config).expect("restored"),
            original
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn invalid_json_is_refused_untouched() {
        let root = tempdir("invalid");
        let home = root.join("home");
        let data = root.join("data");
        let config = home.join(".gemini/settings.json");
        std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
        let broken = "{ not json";
        std::fs::write(&config, broken).expect("write");
        let result = install("gemini", &home, &data);
        assert_eq!(result.state, InstallState::Error);
        assert_eq!(std::fs::read_to_string(&config).expect("read"), broken);
        assert_eq!(std::fs::read_to_string(config).expect("read"), broken);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn codex_and_kimi_toml_install_and_restore() {
        let root = tempdir("toml");
        let home = root.join("home");
        let data = root.join("data");
        let codex = home.join(".codex/config.toml");
        std::fs::create_dir_all(codex.parent().expect("parent")).expect("dir");
        let original_codex = "# user settings\nmodel = \"gpt-5\"\n";
        std::fs::write(&codex, original_codex).expect("write");
        let status = install("codex", &home, &data);
        assert_eq!(status.state, InstallState::Installed, "{status:?}");
        let text = std::fs::read_to_string(&codex).expect("read");
        assert!(text.contains("model = \"gpt-5\""));
        assert!(text.contains("notify = ["));
        assert!(text.contains("lumen-codex-hook"));
        remove("codex", &home, &data);
        assert_eq!(
            std::fs::read_to_string(&codex).expect("restored"),
            original_codex
        );

        let kimi = home.join(".kimi-code/config.toml");
        std::fs::create_dir_all(kimi.parent().expect("parent")).expect("dir");
        std::fs::write(&kimi, "[ui]\ntheme = \"dark\"\n").expect("write");
        let status = install("kimi", &home, &data);
        assert_eq!(status.state, InstallState::Installed, "{status:?}");
        assert_eq!(status.installed_events, KIMI_EVENTS.len());
        let text = std::fs::read_to_string(&kimi).expect("read");
        assert!(text.contains("[[hooks]]"));
        assert!(text.contains("event = \"Stop\""));
        remove("kimi", &home, &data);
        assert!(
            std::fs::read_to_string(&kimi)
                .expect("restored")
                .contains("[ui]")
        );
        assert!(
            !std::fs::read_to_string(&kimi)
                .expect("restored")
                .contains("[[hooks]]")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn all_twenty_three_installers_install_and_uninstall_under_temp_home() {
        let root = tempdir("all");
        let home = root.join("home");
        let data = root.join("data");
        let statuses = install_all(&home, &data);
        assert_eq!(statuses.len(), 23);
        for status in &statuses {
            assert_eq!(status.state, InstallState::Installed, "{status:?}");
            assert!(Path::new(&status.script_path).exists(), "{}", status.agent);
        }
        let removed = remove_all(&home, &data);
        for status in &removed {
            assert_eq!(status.state, InstallState::NotInstalled, "{status:?}");
        }
        let listed = status_all(&home, &data);
        assert!(
            listed
                .iter()
                .all(|status| status.state == InstallState::NotInstalled)
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn user_edits_after_install_are_preserved_on_remove() {
        let root = tempdir("edits");
        let home = root.join("home");
        let data = root.join("data");
        install("claude", &home, &data);
        let config = home.join(".claude/settings.json");
        let mut value: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).expect("read")).expect("json");
        value["theme"] = json!("light");
        std::fs::write(&config, serde_json::to_string_pretty(&value).expect("json"))
            .expect("write");
        remove("claude", &home, &data);
        let after: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).expect("read")).expect("json");
        assert_eq!(after["theme"], "light");
        assert!(after.get("hooks").is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reinstall_after_an_edit_still_removes_the_hooks() {
        let root = tempdir("reinstall");
        let home = root.join("home");
        let data = root.join("data");
        let config = home.join(".claude/settings.json");
        std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
        std::fs::write(&config, "{}\n").expect("write");
        install("claude", &home, &data);
        let mut value: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).expect("read")).expect("json");
        value["theme"] = json!("light");
        std::fs::write(&config, value.to_string()).expect("edit");
        install("claude", &home, &data);
        let removed = remove("claude", &home, &data);
        assert_eq!(removed.state, InstallState::NotInstalled, "{removed:?}");
        let left = std::fs::read_to_string(&config).expect("kept");
        assert!(
            left.contains("light") && !left.contains("lumen-claude-hook"),
            "{left}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_users_codex_notifier_comes_back_after_codex_edits_the_config() {
        let root = tempdir("notify");
        let home = root.join("home");
        let data = root.join("data");
        let config = home.join(".codex/config.toml");
        std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
        std::fs::write(&config, "notify = [\"my-notifier\"]\n").expect("write");
        install("codex", &home, &data);
        install("codex", &home, &data);
        let mut text = std::fs::read_to_string(&config).expect("read");
        text.push_str("\n[projects.work]\ntrust_level = \"trusted\"\n");
        std::fs::write(&config, text).expect("edit");
        remove("codex", &home, &data);
        let left = std::fs::read_to_string(&config).expect("kept");
        assert!(
            left.contains("my-notifier") && left.contains("trust_level"),
            "{left}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_config_stays_a_link() {
        let root = tempdir("link");
        let home = root.join("home");
        let data = root.join("data");
        let config = home.join(".claude/settings.json");
        std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
        let target = root.join("dotfiles.json");
        std::fs::write(&target, "{}\n").expect("write");
        std::os::unix::fs::symlink(&target, &config).expect("link");
        install("claude", &home, &data);
        assert!(
            std::fs::symlink_metadata(&config)
                .expect("meta")
                .is_symlink()
        );
        assert!(
            std::fs::read_to_string(&target)
                .expect("read")
                .contains("lumen-claude-hook")
        );
        remove("claude", &home, &data);
        assert!(
            std::fs::symlink_metadata(&config)
                .expect("meta")
                .is_symlink()
        );
        assert_eq!(std::fs::read_to_string(&target).expect("read"), "{}\n");
        let _ = std::fs::remove_dir_all(root);
    }
}
