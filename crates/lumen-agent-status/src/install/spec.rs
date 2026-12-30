//! Installer descriptions, install results and where each config file lives.

use super::*;

/// Seconds an agent waits for the gates: a hook command of the workspace may take a while.
pub(super) const GATE_TIMEOUT_SECONDS: i64 = 600;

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

pub(crate) const CLAUDE_EVENTS: &[&str] = &[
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

pub(crate) const CLAUDE_MATCHER_EVENTS: &[&str] = &[
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Elicitation",
    "ElicitationResult",
];

pub(crate) const CLAUDE_COMPAT_EVENTS: &[&str] = &[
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

pub(crate) const GEMINI_EVENTS: &[&str] = &[
    "BeforeAgent",
    "AfterAgent",
    "BeforeTool",
    "AfterTool",
    "Notification",
];

pub(crate) const CURSOR_EVENTS: &[&str] = &[
    "beforeSubmitPrompt",
    "stop",
    "preToolUse",
    "postToolUse",
    "postToolUseFailure",
    "beforeShellExecution",
    "beforeMCPExecution",
    "afterAgentResponse",
];

pub(crate) const COPILOT_EVENTS: &[&str] = &[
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

pub(crate) const CODEX_EVENTS: &[&str] = &["notify"];

pub(crate) const KIMI_EVENTS: &[&str] = &[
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
pub(super) type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

pub(super) fn config_path(spec: &InstallerSpec, home: &Path, env: Env<'_>) -> PathBuf {
    let moved = hooks(spec.id)
        .and_then(|row| row.config_env)
        .and_then(|(name, file)| {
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
pub(super) fn live_env(home: &Path) -> impl Fn(&str) -> Option<OsString> {
    let live = user_home().is_some_and(|user| user == home);
    move |name| {
        live.then(|| lumen_common::proc::login_env::var_os(name))
            .flatten()
    }
}
