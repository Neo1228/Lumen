//! Every per-agent fact the status channels need, one [`AgentHooks`] row per agent, keyed by the
//! catalog id. Adding an agent here covers its installer, foreground-process detection, title
//! keywords, OSC 7501 app ids and hook payload shape.

use crate::install::InstallerSpec;
use crate::install::spec::{
    CLAUDE_COMPAT_EVENTS, CLAUDE_EVENTS, CLAUDE_MATCHER_EVENTS, CODEX_EVENTS, COPILOT_EVENTS,
    CURSOR_EVENTS, ConfigStyle, GEMINI_EVENTS, KIMI_EVENTS,
};

/// Which event vocabulary an agent's hook bodies speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Payload {
    Claude,
    Gemini,
    Generic,
}

/// The arguments after the program name.
pub(crate) struct Args<'a>(pub(crate) &'a [String]);

impl Args<'_> {
    fn has(&self, flag: &str) -> bool {
        self.0.iter().any(|arg| arg == flag)
    }

    fn subcommand(&self) -> &str {
        self.0.first().map_or("", String::as_str)
    }
}

fn claude_print(a: &Args<'_>) -> bool {
    a.has("-p") || a.has("--print") || a.has("--output-format") && a.has("--input-format")
}

fn prompt_flag(a: &Args<'_>) -> bool {
    a.has("-p") || a.has("--prompt")
}

fn runs(a: &Args<'_>) -> bool {
    a.subcommand() == "run"
}

/// The JSON shape of a hook's refusal or question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateReply {
    /// `hookSpecificOutput` naming the event, as Claude Code and the CLIs that follow it take it.
    HookSpecific,
    /// `hookSpecificOutput` without the event name.
    HookSpecificUnnamed,
    /// `{"decision", "reason"}`.
    Decision,
    /// The permission decision at the top level.
    Flat,
}

/// What a pre-tool hook of one agent expects. Every field is spelled out per agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GateProtocol {
    /// The pre-tool event the hook is installed for.
    pub event: &'static str,
    pub reply: GateReply,
    /// The hook can hand a question to the person; otherwise the call is refused.
    pub can_ask: bool,
    /// A pass prints nothing, because the CLI adds any output to the model's context.
    pub silent_pass: bool,
    /// Lumen's chat marks its own sessions of this CLI, so the hook leaves the asking to the chat.
    pub chat_asks: bool,
    /// Units of the hook's `timeout` field in one second.
    pub timeout_per_second: i64,
    /// On Windows the CLI starts a program with arguments without a shell.
    pub windows_exec_form: bool,
    /// The hook asks for the call to be blocked when it cannot run or times out.
    pub block_on_failure: bool,
}

/// What a hook that follows Claude Code's protocol expects, and the answer for an unknown agent.
const COMPATIBLE_GATE: GateProtocol = GateProtocol {
    event: "PreToolUse",
    reply: GateReply::HookSpecific,
    can_ask: true,
    silent_pass: false,
    chat_asks: false,
    timeout_per_second: 1,
    windows_exec_form: false,
    block_on_failure: false,
};

/// The protocol of `agent`'s pre-tool hook. An agent without a gate gets the compatible one.
#[must_use]
pub fn gate_protocol(agent: &str) -> GateProtocol {
    hooks(agent)
        .and_then(|row| row.gate)
        .unwrap_or(COMPATIBLE_GATE)
}

pub(crate) struct AgentHooks {
    pub id: &'static str,
    /// The managed hook installer, when Lumen can write one.
    pub install: Option<InstallerSpec>,
    /// How `lumen hook gate` speaks to the agent, when its hook can refuse a call.
    pub gate: Option<GateProtocol>,
    /// An idle report over OSC 7501 ends a turn that succeeded, not one that was cut off.
    pub idle_means_done: bool,
    /// The variable that moves the config folder, and the config's path inside it.
    pub config_env: Option<(&'static str, &'static str)>,
    /// Executable names that run this agent in a terminal.
    pub cli_names: &'static [&'static str],
    /// OSC 7501 `app` ids that differ from the catalog id.
    pub app_ids: &'static [&'static str],
    /// Words that anchor the terminal-title keyword rules.
    pub title_names: &'static [&'static str],
    /// True for a one-shot invocation, which is not an interactive agent pane.
    pub headless: fn(&Args<'_>) -> bool,
    pub payload: Payload,
    /// Windows runs the hook command through PowerShell, which needs `& 'path'`.
    pub powershell_call: bool,
    /// The hook prints nothing when it has nothing to say.
    pub silent_reply: bool,
}

const BASE: AgentHooks = AgentHooks {
    id: "",
    install: None,
    gate: None,
    idle_means_done: false,
    config_env: None,
    cli_names: &[],
    app_ids: &[],
    title_names: &[],
    headless: |_| false,
    payload: Payload::Generic,
    powershell_call: false,
    silent_reply: false,
};

/// The row for `id`, or for an id an earlier version stored.
pub(crate) fn hooks(id: &str) -> Option<&'static AgentHooks> {
    let id = lumen_agents::canonical_id(id);
    AGENT_HOOKS.iter().find(|row| row.id == id)
}

/// Whether the OSC 7501 program `app` reports idle when a turn succeeded.
pub(crate) fn idle_means_done(app: &str) -> bool {
    AGENT_HOOKS
        .iter()
        .any(|row| row.idle_means_done && (row.id == app || row.app_ids.contains(&app)))
}

pub(crate) static AGENT_HOOKS: &[AgentHooks] = &[
    AgentHooks {
        id: "claude",
        install: Some(InstallerSpec {
            id: "claude",
            config_rel: ".claude/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        gate: Some(GateProtocol {
            chat_asks: true,
            windows_exec_form: true,
            block_on_failure: true,
            ..COMPATIBLE_GATE
        }),
        config_env: Some(("CLAUDE_CONFIG_DIR", "settings.json")),
        cli_names: &["claude"],
        app_ids: &["claude-code"],
        title_names: &["claude"],
        headless: claude_print,
        payload: Payload::Claude,
        ..BASE
    },
    AgentHooks {
        id: "openclaude",
        install: Some(InstallerSpec {
            id: "openclaude",
            config_rel: ".openclaude/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["openclaude"],
        headless: claude_print,
        payload: Payload::Claude,
        ..BASE
    },
    AgentHooks {
        id: "codex",
        install: Some(InstallerSpec {
            id: "codex",
            config_rel: ".codex/config.toml",
            style: ConfigStyle::CodexNotifyToml,
            events: CODEX_EVENTS,
            matcher_events: &[],
        }),
        config_env: Some(("CODEX_HOME", "config.toml")),
        cli_names: &["codex"],
        title_names: &["codex"],
        headless: |a| a.subcommand() == "exec",
        ..BASE
    },
    AgentHooks {
        id: "gemini",
        install: Some(InstallerSpec {
            id: "gemini",
            config_rel: ".gemini/settings.json",
            style: ConfigStyle::GeminiJson,
            events: GEMINI_EVENTS,
            matcher_events: &[],
        }),
        gate: Some(GateProtocol {
            event: "BeforeTool",
            reply: GateReply::Decision,
            can_ask: false,
            timeout_per_second: 1_000,
            ..COMPATIBLE_GATE
        }),
        config_env: Some(("GEMINI_CLI_HOME", ".gemini/settings.json")),
        cli_names: &["gemini"],
        title_names: &["gemini"],
        headless: |a| a.has("-p") || a.has("--prompt") && a.has("--output-format"),
        payload: Payload::Gemini,
        powershell_call: true,
        ..BASE
    },
    AgentHooks {
        id: "qoder",
        install: Some(InstallerSpec {
            id: "qoder",
            config_rel: ".qoder/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["qodercli"],
        app_ids: &["qodercli"],
        title_names: &["qoder"],
        payload: Payload::Claude,
        ..BASE
    },
    AgentHooks {
        id: "qoder-cn",
        install: Some(InstallerSpec {
            id: "qoder-cn",
            config_rel: ".qoder-cn/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["qoderclicn"],
        app_ids: &["qoderclicn"],
        payload: Payload::Claude,
        ..BASE
    },
    AgentHooks {
        id: "qwen-code",
        install: Some(InstallerSpec {
            id: "qwen-code",
            config_rel: ".qwen/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        gate: Some(COMPATIBLE_GATE),
        config_env: Some(("QWEN_HOME", "settings.json")),
        cli_names: &["qwen"],
        title_names: &["qwen"],
        headless: prompt_flag,
        payload: Payload::Claude,
        ..BASE
    },
    AgentHooks {
        id: "codebuddy",
        install: Some(InstallerSpec {
            id: "codebuddy",
            config_rel: ".codebuddy/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["codebuddy"],
        payload: Payload::Claude,
        ..BASE
    },
    AgentHooks {
        id: "antigravity",
        install: Some(InstallerSpec {
            id: "antigravity",
            config_rel: ".antigravity/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["agy"],
        title_names: &["antigravity"],
        ..BASE
    },
    AgentHooks {
        id: "amp",
        install: Some(InstallerSpec {
            id: "amp",
            config_rel: ".config/amp/plugins/lumen-hook/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: &["tool.call", "pre_tool_call", "stop", "prompt.submit"],
            matcher_events: &[],
        }),
        cli_names: &["amp"],
        title_names: &["amp"],
        headless: |a| a.has("-x") || a.has("--execute"),
        ..BASE
    },
    AgentHooks {
        id: "cursor",
        install: Some(InstallerSpec {
            id: "cursor",
            config_rel: ".cursor/hooks.json",
            style: ConfigStyle::CursorJson,
            events: CURSOR_EVENTS,
            matcher_events: &[],
        }),
        cli_names: &["cursor-agent"],
        title_names: &["cursor agent"],
        headless: |a| a.has("-p") || a.has("--print"),
        ..BASE
    },
    AgentHooks {
        id: "droid",
        install: Some(InstallerSpec {
            id: "droid",
            config_rel: ".factory/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        gate: Some(COMPATIBLE_GATE),
        cli_names: &["droid"],
        title_names: &["droid", "factory"],
        ..BASE
    },
    AgentHooks {
        id: "command-code",
        install: Some(InstallerSpec {
            id: "command-code",
            config_rel: ".command-code/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        ..BASE
    },
    AgentHooks {
        id: "grok",
        install: Some(InstallerSpec {
            id: "grok",
            config_rel: ".grok/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["grok"],
        app_ids: &["grok-build"],
        title_names: &["grok"],
        headless: |a| a.subcommand() == "run" || a.has("--prompt"),
        ..BASE
    },
    AgentHooks {
        id: "copilot",
        install: Some(InstallerSpec {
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
        }),
        gate: Some(GateProtocol {
            reply: GateReply::Flat,
            ..COMPATIBLE_GATE
        }),
        config_env: Some(("COPILOT_HOME", "hooks/lumen.json")),
        cli_names: &["copilot"],
        title_names: &["copilot"],
        headless: prompt_flag,
        ..BASE
    },
    AgentHooks {
        id: "hermes",
        install: Some(InstallerSpec {
            id: "hermes",
            config_rel: ".hermes/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["hermes"],
        title_names: &["hermes"],
        ..BASE
    },
    AgentHooks {
        id: "devin",
        install: Some(InstallerSpec {
            id: "devin",
            config_rel: ".devin/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["devin"],
        title_names: &["devin"],
        ..BASE
    },
    AgentHooks {
        id: "kimi",
        install: Some(InstallerSpec {
            id: "kimi",
            config_rel: ".kimi-code/config.toml",
            style: ConfigStyle::KimiToml,
            events: KIMI_EVENTS,
            matcher_events: &[],
        }),
        gate: Some(GateProtocol {
            reply: GateReply::HookSpecificUnnamed,
            can_ask: false,
            silent_pass: true,
            ..COMPATIBLE_GATE
        }),
        config_env: Some(("KIMI_CODE_HOME", "config.toml")),
        cli_names: &["kimi"],
        app_ids: &["kimi-code"],
        title_names: &["kimi"],
        silent_reply: true,
        ..BASE
    },
    AgentHooks {
        id: "muse",
        install: Some(InstallerSpec {
            id: "muse",
            config_rel: ".muse/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["muse"],
        title_names: &["muse"],
        ..BASE
    },
    AgentHooks {
        id: "zcode",
        install: Some(InstallerSpec {
            id: "zcode",
            config_rel: ".zcode/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["zcode"],
        title_names: &["zcode"],
        ..BASE
    },
    AgentHooks {
        id: "dsh",
        install: Some(InstallerSpec {
            id: "dsh",
            config_rel: ".dsh/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["dsh"],
        app_ids: &["dsh-tui"],
        ..BASE
    },
    AgentHooks {
        id: "jcode",
        install: Some(InstallerSpec {
            id: "jcode",
            config_rel: ".jcode/settings.json",
            style: ConfigStyle::ClaudeJson,
            events: CLAUDE_COMPAT_EVENTS,
            matcher_events: CLAUDE_MATCHER_EVENTS,
        }),
        cli_names: &["jcode"],
        ..BASE
    },
    AgentHooks {
        id: "kiro",
        install: Some(InstallerSpec {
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
        }),
        cli_names: &["kiro-cli"],
        app_ids: &["kiro-cli"],
        title_names: &["kiro"],
        ..BASE
    },
    AgentHooks {
        id: "opencode",
        cli_names: &["opencode"],
        title_names: &["opencode"],
        headless: runs,
        idle_means_done: true,
        ..BASE
    },
    AgentHooks {
        id: "opencode2",
        cli_names: &["opencode2"],
        title_names: &["opencode2"],
        headless: runs,
        ..BASE
    },
    AgentHooks {
        id: "aider",
        cli_names: &["aider"],
        title_names: &["aider"],
        headless: |a| a.has("--message") || a.has("--yes"),
        ..BASE
    },
    AgentHooks {
        id: "goose",
        cli_names: &["goose"],
        title_names: &["goose"],
        headless: runs,
        ..BASE
    },
    AgentHooks {
        id: "crush",
        cli_names: &["crush"],
        title_names: &["crush"],
        ..BASE
    },
    AgentHooks {
        id: "kilo",
        cli_names: &["kilo"],
        title_names: &["kilo"],
        ..BASE
    },
    AgentHooks {
        id: "cline",
        cli_names: &["cline"],
        title_names: &["cline"],
        ..BASE
    },
    AgentHooks {
        id: "autohand",
        cli_names: &["autohand"],
        ..BASE
    },
    AgentHooks {
        id: "mimo-code",
        cli_names: &["mimo"],
        ..BASE
    },
    AgentHooks {
        id: "minimax-code",
        cli_names: &["mcode"],
        app_ids: &["mcode"],
        ..BASE
    },
    AgentHooks {
        id: "omp",
        cli_names: &["omp"],
        ..BASE
    },
];
