//! Managed hook installers: each agent CLI's own hook config gets a command entry pointing at
//! the Lumen hook script written in the data dir. Installs are idempotent, always merge into the
//! file as it is now, preserve foreign entries and refuse files that cannot be read or parsed. The original file bytes are kept in a
//! sidecar so an uninstall restores the file byte-for-byte when the user did not edit it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value as TomlValue, value};

use super::scripts::{agent_hooks_dir, hook_command_for, write_gate_script, write_hook_script};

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

/// The agents whose hook can refuse a call and whose reply format `lumen hook gate` speaks, with
/// the event that runs before a tool. Codex's `notify` only notifies.
const GATE_HOOKS: [(&str, &str); 6] = [
    ("claude", "PreToolUse"),
    ("gemini", "BeforeTool"),
    ("droid", "PreToolUse"),
    ("qwen-code", "PreToolUse"),
    ("kimi", "PreToolUse"),
    ("copilot", "PreToolUse"),
];
/// Their ids.
pub const GATED_AGENTS: [&str; 6] = ["claude", "gemini", "droid", "qwen-code", "kimi", "copilot"];
/// Seconds an agent waits for the gates: a hook command of the workspace may take a while.
const GATE_TIMEOUT_SECONDS: i64 = 600;

fn gate_event(agent: &str) -> Option<&'static str> {
    GATE_HOOKS
        .iter()
        .find(|(id, _)| *id == agent)
        .map(|(_, event)| *event)
}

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

/// Reads one environment variable.
type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// The variable that moves an agent's config folder, and the config's path inside it.
fn config_override(agent: &str) -> Option<(&'static str, &'static str)> {
    match agent {
        "claude" => Some(("CLAUDE_CONFIG_DIR", "settings.json")),
        "codex" => Some(("CODEX_HOME", "config.toml")),
        "copilot" => Some(("COPILOT_HOME", "hooks/lumen.json")),
        "kimi" => Some(("KIMI_CODE_HOME", "config.toml")),
        "qwen-code" => Some(("QWEN_HOME", "settings.json")),
        // Gemini CLI takes the home folder, not the config folder.
        "gemini" => Some(("GEMINI_CLI_HOME", ".gemini/settings.json")),
        _ => None,
    }
}

fn config_path(spec: &InstallerSpec, home: &Path, env: Env<'_>) -> PathBuf {
    let moved = config_override(spec.id).and_then(|(name, file)| {
        let value = PathBuf::from(env(name).filter(|value| !value.is_empty())?);
        let folder = match value.strip_prefix("~") {
            Ok(rest) => home.join(rest),
            Err(_) => value,
        };
        folder.is_absolute().then(|| folder.join(file))
    });
    moved.unwrap_or_else(|| home.join(spec.config_rel))
}

/// The environment that applies to `home`: the process's own only for the user's real home, so
/// an explicit other home is never redirected.
fn live_env(home: &Path) -> impl Fn(&str) -> Option<OsString> {
    let live = user_home().is_some_and(|user| user == home);
    move |name| {
        live.then(|| lumen_common::proc::login_env::var_os(name))
            .flatten()
    }
}

/// The text of the config; `None` only when there is no file. Anything else that keeps it from
/// being read refuses, so it is never taken for an empty one.
fn read_config(config: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(config) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(crate::i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )),
    }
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
    prior: &Prior,
    installed_text: &str,
    previous_notify: Option<&str>,
    gate_program: Option<&Path>,
) -> Result<(), String> {
    let path = sidecar_path(data_dir, agent);
    let parent = path
        .parent()
        .ok_or_else(|| crate::i18n::tr("korean.msg.sidecar_path_has_no_parent"))?;
    std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    let original = prior
        .original
        .as_deref()
        .filter(|text| !is_owned_command(text, agent));
    // The user's file as it was before Lumen's entries, kept beside the sidecar.
    if let Some(original) = original {
        lumen_core::fsutil::write_private(&parent.join(format!("{agent}.backup")), original)
            .map_err(|err| err.to_string())?;
    }
    let value = json!({
        "config_path": config.to_string_lossy(),
        "gate_program": gate_program.map(|path| path.to_string_lossy()),
        "had_file": prior.had_file,
        "original": original,
        "previous_notify": previous_notify,
        "installed_text": installed_text,
    });
    let text = serde_json::to_string_pretty(&value).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&path, text).map_err(|err| err.to_string())
}

fn remove_sidecar(data_dir: &Path, agent: &str) {
    let _ = std::fs::remove_file(sidecar_path(data_dir, agent));
}

/// The config as it is now, and what an uninstall may put back.
struct Prior {
    current: Option<String>,
    had_file: bool,
    /// The bytes to restore; `None` when uninstalling has to strip our entries instead.
    original: Option<String>,
}

/// Every install merges into the current file. The earlier sidecar's original is carried forward
/// only while the file is exactly what that install wrote: after an edit, restoring it would
/// throw the edit away.
fn prior(data_dir: &Path, agent: &str, config: &Path) -> Result<Prior, String> {
    let current = read_config(config)?;
    if let Some(sidecar) = read_sidecar(data_dir, agent)
        && current.is_some()
        && sidecar.get("installed_text").and_then(Value::as_str) == current.as_deref()
    {
        return Ok(Prior {
            had_file: sidecar
                .get("had_file")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            original: sidecar
                .get("original")
                .and_then(Value::as_str)
                .map(str::to_owned),
            current,
        });
    }
    Ok(Prior {
        had_file: current.is_some(),
        original: current
            .clone()
            .filter(|text| !is_owned_command(text, agent)),
        current,
    })
}

fn is_owned_command(command: &str, agent: &str) -> bool {
    let script = super::scripts::script_file_name(agent);
    command.contains(&script)
        || command.contains(&format!("lumen-{agent}-hook"))
        || command.contains(&format!("lumen-{agent}-gate"))
}

/// One hook object that Lumen added: its command names our script, or it runs `lumen hook gate`
/// with arguments.
fn owned_hook(hook: &Value, agent: &str) -> bool {
    hook.get("command")
        .and_then(Value::as_str)
        .is_some_and(|command| is_owned_command(command, agent))
        || gate_arguments(hook, agent)
}

fn gate_arguments(hook: &Value, agent: &str) -> bool {
    hook.get("args")
        .and_then(Value::as_array)
        .is_some_and(|args| {
            let words: Vec<&str> = args.iter().filter_map(Value::as_str).take(4).collect();
            words == ["hook", "gate", "--agent", agent]
        })
}

/// Take Lumen's hooks out of `definitions`, leaving what the user added to the same groups.
/// Returns whether anything was ours.
fn retain_foreign(definitions: &mut Vec<Value>, agent: &str) -> bool {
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
                    && is_owned_command(command, agent)
            })
        })
}

fn claude_definition(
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
fn gate_hook(agent: &str, gate: &Gate<'_>, windows: bool) -> Value {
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
struct Gate<'a> {
    script: &'a Path,
    program: &'a Path,
    data_dir: &'a Path,
}

fn json_status(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
) -> Result<(usize, Value), String> {
    let Some(text) = read_config(config)? else {
        return Ok((0, json!({})));
    };
    let value: Value = serde_json::from_str(&text).map_err(|err| {
        crate::i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )
    })?;
    let command = hook_command_for(spec.id, script, cfg!(windows));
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

/// The running program when it is Lumen, which the gate hook has to call.
fn lumen_program() -> Option<PathBuf> {
    program_from(
        std::env::current_exe().ok(),
        lumen_common::proc::login_env::var_os("APPIMAGE"),
        lumen_common::proc::login_env::var_os("APPDIR"),
    )
}

/// `exe` when it is Lumen; inside an AppImage the image file, because the mounted path is gone
/// after the app quits.
fn program_from(
    exe: Option<PathBuf>,
    appimage: Option<OsString>,
    appdir: Option<OsString>,
) -> Option<PathBuf> {
    let exe = exe.filter(|exe| exe.file_stem().is_some_and(|stem| stem == "lumen"))?;
    let mounted = appdir.is_some_and(|dir| !dir.is_empty() && exe.starts_with(dir));
    Some(
        appimage
            .filter(|path| mounted && !path.is_empty())
            .map_or(exe, PathBuf::from),
    )
}

/// Install the managed hook for `agent` under an explicit `home` and Lumen data dir.
pub fn install(agent: &str, home: &Path, data_dir: &Path) -> InstallStatus {
    install_with(agent, home, data_dir, lumen_program().as_deref())
}

/// [`install`] with the Lumen program the gate hook calls; without one only the status hook is
/// installed.
fn install_with(agent: &str, home: &Path, data_dir: &Path, lumen: Option<&Path>) -> InstallStatus {
    install_in(agent, home, data_dir, lumen, &live_env(home))
}

/// Point the gate hooks at the running Lumen again after it moved or was updated.
pub(super) fn refresh_gates(home: &Path, data_dir: &Path) {
    refresh_gates_with(home, data_dir, lumen_program().as_deref());
}

fn refresh_gates_with(home: &Path, data_dir: &Path, lumen: Option<&Path>) {
    let Some(lumen) = lumen else {
        return;
    };
    for agent in GATED_AGENTS {
        if let Some(sidecar) = read_sidecar(data_dir, agent)
            && sidecar.get("gate_program").and_then(Value::as_str) != lumen.to_str()
        {
            install_with(agent, home, data_dir, Some(lumen));
        }
    }
}

fn install_in(
    agent: &str,
    home: &Path,
    data_dir: &Path,
    lumen: Option<&Path>,
    env: Env<'_>,
) -> InstallStatus {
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
    let config = config_path(spec, home, env);
    let script = match write_hook_script(data_dir, spec.id) {
        Ok(path) => path,
        Err(err) => return status_from_counts(spec, &config, &PathBuf::new(), 0, Some(err)),
    };
    let program = lumen.filter(|_| gate_event(spec.id).is_some());
    let gate_script = match program {
        Some(lumen) => write_gate_script(data_dir, spec.id, lumen).map(Some),
        None => Ok(None),
    };
    let gate_script = match gate_script {
        Ok(gate) => gate,
        Err(err) => return status_from_counts(spec, &config, &script, 0, Some(err)),
    };
    let gate = gate_script
        .as_deref()
        .zip(program)
        .map(|(script, program)| Gate {
            script,
            program,
            data_dir,
        });
    let result = prior(data_dir, spec.id, &config).and_then(|prior| {
        let (text, previous_notify) = match spec.style {
            ConfigStyle::ClaudeJson | ConfigStyle::GeminiJson | ConfigStyle::CopilotJson => (
                install_json(spec, &config, &script, &prior, gate.as_ref())?,
                None,
            ),
            ConfigStyle::CursorJson => (install_cursor_json(spec, &config, &script, &prior)?, None),
            ConfigStyle::CodexNotifyToml => {
                install_codex_toml(spec, &config, &script, data_dir, &prior)?
            }
            ConfigStyle::KimiToml => (
                install_kimi_toml(spec, &config, &script, &prior, gate.as_ref())?,
                None,
            ),
        };
        if prior.current.as_deref() != Some(text.as_str()) {
            write_config(&config, &text)?;
        }
        write_sidecar(
            data_dir,
            spec.id,
            &config,
            &prior,
            &text,
            previous_notify.as_deref(),
            program,
        )
    });
    match result {
        // What the config holds now; whether the program is still there is a later question.
        Ok(()) => entries_status(agent, home, data_dir, env),
        Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
    }
}

fn install_json(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    prior: &Prior,
    gate: Option<&Gate<'_>>,
) -> Result<String, String> {
    let mut root: Value = match &prior.current {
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
    let command = hook_command_for(spec.id, script, cfg!(windows));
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

fn install_cursor_json(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    prior: &Prior,
) -> Result<String, String> {
    let mut root: Value = match &prior.current {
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
    let command = hook_command_for(spec.id, script, cfg!(windows));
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
        retain_foreign(definitions, spec.id);
        definitions.push(json!({"command": command}));
    }
    Ok(format!(
        "{}\n",
        serde_json::to_string_pretty(&root).map_err(|err| err.to_string())?
    ))
}

fn install_codex_toml(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    data_dir: &Path,
    prior: &Prior,
) -> Result<(String, Option<String>), String> {
    let mut doc: DocumentMut = match &prior.current {
        Some(text) => text.parse().map_err(|err| {
            crate::i18n::tr_with(
                "korean.msg.could_not_parse",
                &[("config", &config.display()), ("err", &err)],
            )
        })?,
        None => DocumentMut::new(),
    };
    let command = hook_command_for(spec.id, script, cfg!(windows));
    let mut array = toml_edit::Array::new();
    array.push(TomlValue::from(command));
    // The user's own notifier, which ours replaces while installed.
    let previous_notify = match doc.get("notify").and_then(Item::as_value) {
        Some(notify) if !is_owned_notify(notify, spec.id) => Some(notify.to_string()),
        _ => read_sidecar(data_dir, spec.id)
            .and_then(|sidecar| sidecar.get("previous_notify")?.as_str().map(str::to_owned)),
    };
    doc["notify"] = value(array);
    Ok((doc.to_string(), previous_notify))
}

fn install_kimi_toml(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    prior: &Prior,
    gate: Option<&Gate<'_>>,
) -> Result<String, String> {
    let mut doc: DocumentMut = match &prior.current {
        Some(text) => text.parse().map_err(|err| {
            crate::i18n::tr_with(
                "korean.msg.could_not_parse",
                &[("config", &config.display()), ("err", &err)],
            )
        })?,
        None => DocumentMut::new(),
    };
    let command = hook_command_for(spec.id, script, cfg!(windows));
    let hooks = doc
        .entry("hooks")
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()));
    let Some(tables) = hooks.as_array_of_tables_mut() else {
        return Err(crate::i18n::tr_with(
            "korean.msg.could_not_parse_hooks_must_be_hooks_tabl",
            &[("config", &config.display())],
        ));
    };
    tables.retain(|table| !owned_table(table, spec.id));
    for event in spec.events {
        let mut table = Table::new();
        table["event"] = value(*event);
        table["command"] = value(command.clone());
        table["timeout"] = value(5_i64);
        tables.push(table);
        if let Some(gate) = gate.filter(|_| gate_event(spec.id) == Some(*event)) {
            let mut table = Table::new();
            table["event"] = value(*event);
            table["command"] = value(hook_command_for(spec.id, gate.script, cfg!(windows)));
            table["timeout"] = value(GATE_TIMEOUT_SECONDS);
            tables.push(table);
        }
    }
    Ok(doc.to_string())
}

fn owned_table(table: &Table, agent: &str) -> bool {
    table
        .get("command")
        .and_then(Item::as_str)
        .is_some_and(|text| is_owned_command(text, agent))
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
    let env = live_env(home);
    let script = super::scripts::script_path(data_dir, spec.id);
    let sidecar = read_sidecar(data_dir, spec.id);
    // Take the entries out of the file they were put in, wherever the variables point now.
    let config = sidecar
        .as_ref()
        .and_then(|sidecar| sidecar.get("config_path")?.as_str().map(PathBuf::from))
        .unwrap_or_else(|| config_path(spec, home, &env));
    let current = match read_config(&config) {
        Ok(current) => current,
        Err(detail) => return status_from_counts(spec, &config, &script, 0, Some(detail)),
    };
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
    let Some(text) = read_config(config)? else {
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
    let Some(text) = read_config(config)? else {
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
    let Some(text) = read_config(config)? else {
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
        tables.retain(|table| !owned_table(table, spec.id));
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
    status_in(agent, home, data_dir, &live_env(home))
}

/// [`status`], and a gate whose program is gone counts as partly installed.
fn status_in(agent: &str, home: &Path, data_dir: &Path, env: Env<'_>) -> InstallStatus {
    let mut status = entries_status(agent, home, data_dir, env);
    let missing = read_sidecar(data_dir, agent)
        .and_then(|sidecar| sidecar.get("gate_program")?.as_str().map(PathBuf::from))
        .filter(|program| !program.exists());
    if status.state == InstallState::Installed
        && let Some(program) = missing
    {
        status.state = InstallState::Partial;
        status.detail = Some(format!(
            "{}: {}",
            program.display(),
            crate::i18n::tr("korean.msg.not_found")
        ));
    }
    status
}

fn entries_status(agent: &str, home: &Path, data_dir: &Path, env: Env<'_>) -> InstallStatus {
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
    let config = config_path(spec, home, env);
    let script = super::scripts::script_path(data_dir, spec.id);
    match spec.style {
        ConfigStyle::ClaudeJson
        | ConfigStyle::GeminiJson
        | ConfigStyle::CopilotJson
        | ConfigStyle::CursorJson => match json_status(spec, &config, &script) {
            Ok((installed, _)) => status_from_counts(spec, &config, &script, installed, None),
            Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
        },
        ConfigStyle::CodexNotifyToml => match read_config(&config) {
            Ok(Some(text)) => match text.parse::<DocumentMut>() {
                Ok(doc) => {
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
            Ok(None) => status_from_counts(spec, &config, &script, 0, None),
            Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
        },
        ConfigStyle::KimiToml => match read_config(&config) {
            Ok(Some(text)) => match text.parse::<DocumentMut>() {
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
            Ok(None) => status_from_counts(spec, &config, &script, 0, None),
            Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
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

    fn tempdir(tag: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-hooks-install", tag)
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
    }

    #[test]
    fn a_blocking_agent_also_gets_a_gate_hook_and_loses_it_again() {
        let root = tempdir("gate");
        let home = root.join("home");
        let data = root.join("data");
        let lumen = root.join("lumen");
        for agent in MANAGED_AGENTS {
            let status = install_with(agent, &home, &data, Some(&lumen));
            assert_eq!(status.state, InstallState::Installed, "{agent}: {status:?}");
            // A second install replaces the entries instead of adding to them.
            install_with(agent, &home, &data, Some(&lumen));
            let config = home.join(installer_spec(agent).expect("spec").config_rel);
            let text = std::fs::read_to_string(&config).expect("config");
            let expected = usize::from(GATED_AGENTS.contains(&agent));
            // A gate is a script named for the agent, or (Claude Code on Windows) the Lumen
            // program started with `hook gate --agent <agent>` and no shell.
            let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            let gates = text.matches(&format!("lumen-{agent}-gate")).count()
                + compact
                    .matches(&format!("\"hook\",\"gate\",\"--agent\",\"{agent}\""))
                    .count();
            assert_eq!(gates, expected, "{agent}: {text}");
            remove(agent, &home, &data);
            assert!(!config.exists(), "{agent}");
        }
        assert_eq!(GATE_HOOKS.map(|(agent, _)| agent), GATED_AGENTS, "one list");
    }

    #[cfg(unix)]
    #[test]
    fn the_gate_script_stays_out_of_the_way_outside_a_lumen_pane() {
        let root = tempdir("gate-script");
        let data = root.join("My Data's");
        // Stands in for Lumen: says what it was asked and refuses.
        let lumen = root.join("lumen");
        std::fs::write(&lumen, "#!/bin/sh\necho \"$@\"\n").expect("write");
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&lumen, std::fs::Permissions::from_mode(0o700)).expect("mode");
        }
        let script = write_gate_script(&data, "claude", &lumen).expect("script");
        let run = |pane: &str| {
            let out = lumen_common::proc::command("/bin/sh")
                .arg(&script)
                .env("LUMEN_PANE_KEY", pane)
                .stdin(std::process::Stdio::null())
                .output()
                .expect("sh");
            (
                out.status.code(),
                String::from_utf8_lossy(&out.stdout).trim().to_owned(),
            )
        };
        assert_eq!(run(""), (Some(0), "{}".to_owned()));
        let (code, said) = run("tab-1");
        assert_eq!(code, Some(0));
        assert!(
            said.starts_with("hook gate --agent claude --data-dir"),
            "{said}"
        );
        // A gate that fails blocks; a Lumen that is gone does not.
        std::fs::write(&lumen, "#!/bin/sh\nexit 1\n").expect("write");
        assert_eq!(run("tab-1").0, Some(2));
        std::fs::remove_file(&lumen).expect("remove");
        assert_eq!(run("tab-1"), (Some(0), "{}".to_owned()));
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
    }

    fn config_of(home: &Path, agent: &str) -> PathBuf {
        let config = home.join(installer_spec(agent).expect("spec").config_rel);
        std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
        config
    }

    #[test]
    fn a_third_install_keeps_what_the_user_wrote() {
        let root = tempdir("third");
        for (agent, before, added, kept) in [
            ("claude", "{}\n", "{\"theme\":\"light\",", "light"),
            ("codex", "", "model = \"mine\"\n", "mine"),
            ("kimi", "", "[ui]\nname = \"mine\"\n", "mine"),
        ] {
            let home = root.join(agent).join("home");
            let data = root.join(agent).join("data");
            let config = config_of(&home, agent);
            std::fs::write(&config, before).expect("write");
            install(agent, &home, &data);
            let text = std::fs::read_to_string(&config).expect("read");
            let edited = if agent == "claude" {
                text.replacen('{', added, 1)
            } else {
                format!("{added}{text}")
            };
            std::fs::write(&config, edited).expect("edit");
            install(agent, &home, &data);
            install(agent, &home, &data);
            let left = std::fs::read_to_string(&config).expect("read");
            assert!(left.contains(kept), "{agent}: {left}");
            // Without the sidecar (a reset data folder) the user's lines still stay.
            std::fs::remove_dir_all(&data).expect("reset");
            install(agent, &home, &data);
            install(agent, &home, &data);
            remove(agent, &home, &data);
            let left = std::fs::read_to_string(&config).expect("kept");
            assert!(left.contains(kept), "{agent}: {left}");
        }
    }

    #[test]
    fn a_config_that_is_not_utf8_is_refused_untouched() {
        let root = tempdir("utf8");
        let home = root.join("home");
        let data = root.join("data");
        for agent in ["claude", "codex", "kimi", "cursor"] {
            let config = config_of(&home, agent);
            std::fs::write(&config, b"# \xff\n").expect("write");
            assert_eq!(install(agent, &home, &data).state, InstallState::Error);
            assert_eq!(remove(agent, &home, &data).state, InstallState::Error);
            assert_eq!(
                std::fs::read(&config).expect("kept"),
                b"# \xff\n",
                "{agent}"
            );
        }
    }

    #[test]
    fn a_users_command_in_our_group_survives() {
        let root = tempdir("mixed");
        let home = root.join("home");
        let data = root.join("data");
        let config = config_of(&home, "claude");
        install("claude", &home, &data);
        let mut value: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).expect("read")).expect("json");
        value["hooks"]["Stop"][0]["hooks"]
            .as_array_mut()
            .expect("hooks")
            .push(json!({"type": "command", "command": "say mine"}));
        std::fs::write(&config, value.to_string()).expect("edit");
        for _ in 0..2 {
            install("claude", &home, &data);
            let text = std::fs::read_to_string(&config).expect("read");
            assert_eq!(text.matches("say mine").count(), 1, "{text}");
        }
        remove("claude", &home, &data);
        let text = std::fs::read_to_string(&config).expect("read");
        assert!(
            text.contains("say mine") && !text.contains("lumen-claude-hook"),
            "{text}"
        );
    }

    #[test]
    fn the_claude_gate_entry_blocks_on_failure() {
        let root = tempdir("on-failure");
        let home = root.join("home");
        let data = root.join("data");
        let lumen = root.join("lumen");
        std::fs::write(&lumen, "").expect("write");
        install_with("claude", &home, &data, Some(&lumen));
        let text = std::fs::read_to_string(home.join(".claude/settings.json")).expect("read");
        let value: Value = serde_json::from_str(&text).expect("json");
        let gates: Vec<&Value> = value["hooks"]["PreToolUse"]
            .as_array()
            .expect("definitions")
            .iter()
            .flat_map(|definition| definition["hooks"].as_array().expect("hooks"))
            .filter(|hook| hook["onFailure"] == "block")
            .collect();
        assert_eq!(gates.len(), 1, "{text}");
        assert_eq!(gates[0]["timeout"], GATE_TIMEOUT_SECONDS);
    }

    #[test]
    fn an_overridden_config_dir_gets_the_hook() {
        let root = tempdir("override");
        let home = root.join("home");
        let data = root.join("data");
        let moved = root.join("moved");
        for (agent, variable, file) in [
            ("claude", "CLAUDE_CONFIG_DIR", "settings.json"),
            ("codex", "CODEX_HOME", "config.toml"),
            ("copilot", "COPILOT_HOME", "hooks/lumen.json"),
            ("kimi", "KIMI_CODE_HOME", "config.toml"),
            ("qwen-code", "QWEN_HOME", "settings.json"),
            ("gemini", "GEMINI_CLI_HOME", ".gemini/settings.json"),
        ] {
            let folder = moved.join(agent);
            let env = |name: &str| (name == variable).then(|| folder.clone().into_os_string());
            let status = install_in(agent, &home, &data, None, &env);
            assert_eq!(status.state, InstallState::Installed, "{status:?}");
            assert!(folder.join(file).is_file(), "{agent}");
            // The variable is gone by the time of the uninstall.
            remove(agent, &home, &data);
            assert!(!folder.join(file).exists(), "{agent}");
        }
        assert!(!home.exists());
    }

    #[test]
    fn the_gate_script_names_the_appimage_file() {
        let program = program_from(
            Some("/tmp/.mount_x/usr/bin/lumen".into()),
            Some("/apps/Lumen.AppImage".into()),
            Some("/tmp/.mount_x".into()),
        );
        assert_eq!(program, Some(PathBuf::from("/apps/Lumen.AppImage")));
        // Variables inherited from another AppImage change nothing.
        let program = program_from(
            Some("/usr/bin/lumen".into()),
            Some("/apps/Other.AppImage".into()),
            Some("/tmp/.mount_y".into()),
        );
        assert_eq!(program, Some(PathBuf::from("/usr/bin/lumen")));
    }

    #[test]
    fn startup_rewrites_a_gate_script_that_names_a_vanished_program() {
        let root = tempdir("moved-app");
        let home = root.join("home");
        let data = root.join("data");
        let (old, new) = (root.join("old-lumen"), root.join("new-lumen"));
        std::fs::write(&old, "").expect("write");
        install_with("claude", &home, &data, Some(&old));
        std::fs::remove_file(&old).expect("remove");
        assert_eq!(status("claude", &home, &data).state, InstallState::Partial);
        std::fs::write(&new, "").expect("write");
        refresh_gates_with(&home, &data, Some(&new));
        let scripts = agent_hooks_dir(&data).join("scripts");
        let name = crate::agent_status::scripts::gate_file_name("claude");
        let text = std::fs::read_to_string(scripts.join(name)).expect("script");
        assert!(text.contains("new-lumen"), "{text}");
        assert_eq!(
            status("claude", &home, &data).state,
            InstallState::Installed
        );
    }

    #[test]
    fn windows_hook_commands_are_runnable_by_the_shell_that_reads_them() {
        let gate = Gate {
            script: Path::new(r"C:\Users\주완\lumen-claude-gate.cmd"),
            program: Path::new(r"C:\Users\주완\lumen.exe"),
            data_dir: Path::new(r"C:\Users\주완\data"),
        };
        let claude = gate_hook("claude", &gate, true);
        assert_eq!(claude["command"], r"C:\Users\주완\lumen.exe");
        assert_eq!(claude["args"][3], "claude");
        assert!(owned_hook(&claude, "claude"));
        let gemini = gate_hook("gemini", &gate, true);
        let command = gemini["command"].as_str().expect("command");
        assert!(command.starts_with("& '"), "{command}");
    }
}
