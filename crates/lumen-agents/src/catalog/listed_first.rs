//! The ten agents earlier Lumen versions listed first.

use super::*;

pub(super) const CLAUDE: AgentSpec = AgentSpec {
    id: "claude",
    label: "Claude",
    detect: &["claude"],
    launch: &["claude"],
    expected_process: "claude",
    injection: PromptInjection::Argv,
    separator: true,
    draft_flag: Some("--prefill"),
    paste_needs_typed_request: true,
    trust: Some(TrustKind::Claude),
    ready: Some(ReadySignal::ClaudeComposerPrompt),
    keys: KeyQuirks {
        ctrl_enter_csi_u: true,
        ctrl_delete_esc_d: true,
        ..KeyQuirks::NONE
    },
    yolo_args: &["--dangerously-skip-permissions"],
    auto_args: &["--permission-mode", "auto"],
    resume: Some(ResumeSpec::id(&["--resume"])),
    model_flag: Some("--model"),
    models: &["sonnet", "opus", "haiku"],
    install: &[
        InstallCommand {
            platform: None,
            command: "curl -fsSL https://claude.ai/install.sh | bash",
        },
        InstallCommand {
            platform: Some(Platform::Windows),
            command: "irm https://claude.ai/install.ps1 | iex",
        },
    ],
    login: &["claude", "auth", "login"],
    update: UpdateHint {
        source: ReleaseSource::Npm("@anthropic-ai/claude-code"),
        self_update: Some(&["update"]),
        self_update_since: None,
        manual: None,
    },
    homepage: "https://claude.ai/code",
    icon: "burst",
    chat_provider: Some("claude-cli"),
    headless_args: &["-p"],
    add_dir_flag: Some("--add-dir"),
    has_transcripts: true,
    fork: Some(ForkStyle::Flag("--fork-session")),
    home_env: Some("CLAUDE_CONFIG_DIR"),
    skills_dir: Some(".claude"),
    policy_cli: Some(&CLAUDE_CLI),
    refuses_root_bypass: true,
    ..BASE
};

pub(super) const CODEX: AgentSpec = AgentSpec {
    id: "codex",
    label: "Codex",
    detect: &["codex"],
    launch: &["codex"],
    expected_process: "codex",
    injection: PromptInjection::Argv,
    separator: true,
    trust: Some(TrustKind::Codex),
    ready: Some(ReadySignal::CodexComposerPrompt),
    ready_timeout_ms: 20000,
    submit_retry_delay_ms: 1200,
    keys: KeyQuirks {
        windows_paste_alt_enter: true,
        ..KeyQuirks::NONE
    },
    yolo_args: &["--dangerously-bypass-approvals-and-sandbox"],
    auto_args: &["--approve-for-me"],
    resume: Some(ResumeSpec::id(&["resume"])),
    model_flag: Some("--model"),
    models: &["gpt-5-codex", "gpt-5", "o3"],
    install: &[
        InstallCommand {
            platform: None,
            command: "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
        },
        InstallCommand {
            platform: Some(Platform::Windows),
            command: "irm https://chatgpt.com/codex/install.ps1 | iex",
        },
    ],
    login: &["codex", "login"],
    update: UpdateHint {
        source: ReleaseSource::Github {
            repo: "openai/codex",
            tag_prefix: "rust-v",
        },
        self_update: Some(&["update"]),
        self_update_since: Some("0.126.0"),
        manual: Some("npm install -g @openai/codex@latest"),
    },
    homepage: "https://github.com/openai/codex",
    icon: "atom",
    chat_provider: Some("codex-cli"),
    headless_args: &["exec"],
    add_dir_flag: Some("--add-dir"),
    has_transcripts: true,
    fork: Some(ForkStyle::Subcommand("fork")),
    home_env: Some("CODEX_HOME"),
    skills_dir: Some(".agents"),
    policy_cli: Some(&CODEX_CLI),
    ..BASE
};

pub(super) const GEMINI: AgentSpec = AgentSpec {
    id: "gemini",
    label: "Gemini",
    detect: &["gemini"],
    launch: &["gemini"],
    expected_process: "gemini",
    injection: PromptInjection::FlagPromptInteractive,
    yolo_args: &["--yolo"],
    auto_args: &["--approval-mode", "auto_edit"],
    resume: Some(ResumeSpec::id(&["--resume"])),
    model_flag: Some("--model"),
    models: &["gemini-2.5-pro", "gemini-2.5-flash"],
    install: &[InstallCommand {
        platform: None,
        command: "npm install -g @google/gemini-cli",
    }],
    login: &["gemini"],
    login_slash: Some("/auth"),
    homepage: "https://github.com/google-gemini/gemini-cli",
    icon: "spark",
    favicon: Some("gemini.google.com"),
    headless_args: &["-p"],
    add_dir_flag: Some("--include-directories"),
    ..BASE
};

pub(super) const OPENCODE: AgentSpec = AgentSpec {
    id: "opencode",
    label: "OpenCode",
    detect: &["opencode"],
    launch: &["opencode"],
    expected_process: "opencode",
    injection: PromptInjection::FlagPrompt,
    ready: Some(ReadySignal::RenderCursorAfterBracketedPaste),
    submit_ready: Some(ReadySignal::OpencodeAgentRow),
    ready_timeout_ms: 20000,
    submit_retry_budget_ms: 1000,
    keys: KeyQuirks {
        ctrl_enter_csi_u: true,
        cmd_arrow_ctrl_a_e: true,
        ..KeyQuirks::NONE
    },
    resume: Some(ResumeSpec::id(&["--session"])),
    model_flag: Some("--model"),
    install: &[
        InstallCommand {
            platform: None,
            command: "curl -fsSL https://opencode.ai/install | bash",
        },
        // From the "Using NPM" install instructions.
        InstallCommand {
            platform: Some(Platform::Windows),
            command: "npm install -g opencode-ai",
        },
    ],
    login: &["opencode", "auth", "login"],
    update: UpdateHint {
        source: ReleaseSource::Npm("opencode-ai"),
        self_update: Some(&["upgrade"]),
        self_update_since: None,
        manual: None,
    },
    homepage: "https://opencode.ai",
    icon: "prompt",
    headless_args: &["run"],
    skills_dir: Some(".agents"),
    ..BASE
};

pub(super) const CURSOR: AgentSpec = AgentSpec {
    id: "cursor",
    label: "Cursor Agent",
    legacy_ids: &["cursor-agent"],
    detect: &["cursor-agent"],
    launch: &["cursor-agent"],
    expected_process: "cursor-agent",
    injection: PromptInjection::Argv,
    separator: true,
    trust: Some(TrustKind::Cursor),
    yolo_args: &["--yolo"],
    auto_args: &["--auto-review"],
    resume: Some(ResumeSpec::id(&["--resume"])),
    model_flag: Some("--model"),
    models: &["auto", "sonnet-4", "gpt-5"],
    install: &[
        InstallCommand {
            platform: None,
            command: "curl https://cursor.com/install -fsS | bash",
        },
        // Cursor's PowerShell installer.
        InstallCommand {
            platform: Some(Platform::Windows),
            command: "irm 'https://cursor.com/install?win32=true' | iex",
        },
    ],
    login: &["cursor-agent", "login"],
    update: UpdateHint {
        source: ReleaseSource::None,
        self_update: Some(&["update"]),
        self_update_since: None,
        manual: None,
    },
    homepage: "https://cursor.com/cli",
    icon: "hex",
    favicon: Some("cursor.com"),
    headless_args: &["-p"],
    ..BASE
};

pub(super) const COPILOT: AgentSpec = AgentSpec {
    id: "copilot",
    label: "GitHub Copilot",
    detect: &["copilot"],
    launch: &["copilot"],
    expected_process: "copilot",
    injection: PromptInjection::FlagInteractive,
    trust: Some(TrustKind::Copilot),
    ready: Some(ReadySignal::CopilotComposerPrompt),
    submit_retry_budget_ms: 15000,
    yolo_args: &["--yolo"],
    resume: Some(ResumeSpec {
        args: &["--resume="],
        joined: true,
        transcript_path: false,
        program: None,
    }),
    model_flag: Some("--model"),
    models: &["gpt-5", "claude-sonnet-4"],
    install: &[
        InstallCommand {
            platform: None,
            command: "curl -fsSL https://gh.io/copilot-install | bash",
        },
        InstallCommand {
            platform: Some(Platform::Windows),
            command: "winget install GitHub.Copilot",
        },
    ],
    login: &["copilot", "login"],
    update: UpdateHint {
        source: ReleaseSource::Npm("@github/copilot"),
        self_update: Some(&["update"]),
        self_update_since: None,
        manual: None,
    },
    homepage: "https://github.com/github/copilot-cli",
    icon: "hex",
    headless_args: &["-p"],
    ..BASE
};

pub(super) const DROID: AgentSpec = AgentSpec {
    id: "droid",
    label: "Droid",
    detect: &["droid"],
    launch: &["droid"],
    expected_process: "droid",
    injection: PromptInjection::Argv,
    keys: KeyQuirks {
        windows_shift_enter_csi_u: true,
        ctrl_enter_csi_u: true,
        ..KeyQuirks::NONE
    },
    yolo_args: &["--auto", "high"],
    auto_args: &["--auto", "medium"],
    resume: Some(ResumeSpec::id(&["--resume"])),
    model_flag: Some("--model"),
    models: &["claude-sonnet-4", "gpt-5"],
    install: &[
        InstallCommand {
            platform: None,
            command: "curl -fsSL https://app.factory.ai/cli | sh",
        },
        InstallCommand {
            platform: Some(Platform::Windows),
            command: "irm https://app.factory.ai/cli/windows | iex",
        },
    ],
    login: &["droid"],
    login_slash: Some("/login"),
    homepage: "https://factory.ai",
    icon: "hex",
    headless_args: &["exec"],
    ..BASE
};

pub(super) const AIDER: AgentSpec = AgentSpec {
    id: "aider",
    label: "Aider",
    detect: &["aider"],
    launch: &["aider"],
    expected_process: "aider",
    injection: PromptInjection::StdinAfterStart,
    yolo_args: &["--yes-always"],
    auto_args: &["--yes-always"],
    model_flag: Some("--model"),
    install: &[
        InstallCommand {
            platform: None,
            command: "pip install aider-chat",
        },
        InstallCommand {
            platform: Some(Platform::Windows),
            command: "irm https://aider.chat/install.ps1 | iex",
        },
    ],
    homepage: "https://aider.chat",
    icon: "prompt",
    headless_args: &["--message"],
    ..BASE
};

pub(super) const GOOSE: AgentSpec = AgentSpec {
    id: "goose",
    label: "Goose",
    detect: &["goose"],
    launch: &["goose"],
    expected_process: "goose",
    injection: PromptInjection::StdinAfterStart,
    yolo_env: &[("GOOSE_MODE", "auto")],
    model_flag: Some("--model"),
    install: &[
        InstallCommand {
            platform: None,
            command: "curl -fsSL https://github.com/aaif-goose/goose/releases/download/stable/download_cli.sh | bash",
        },
        InstallCommand {
            platform: Some(Platform::Windows),
            command: "irm https://raw.githubusercontent.com/aaif-goose/goose/main/download_cli.ps1 | iex",
        },
    ],
    login: &["goose", "configure"],
    update: UpdateHint {
        source: ReleaseSource::Github {
            repo: "aaif-goose/goose",
            tag_prefix: "v",
        },
        self_update: Some(&["update"]),
        self_update_since: None,
        manual: None,
    },
    homepage: "https://block.github.io/goose",
    icon: "orbit",
    favicon: Some("goose-docs.ai"),
    headless_args: &["run", "-t"],
    ..BASE
};

pub(super) const AMP: AgentSpec = AgentSpec {
    id: "amp",
    label: "Amp",
    detect: &["amp"],
    launch: &["amp"],
    expected_process: "amp",
    injection: PromptInjection::StdinAfterStart,
    yolo_args: &["--dangerously-allow-all"],
    model_flag: Some("--model"),
    models: &["smart", "rush", "deep"],
    install: &[InstallCommand {
        platform: None,
        command: "npm install -g @sourcegraph/amp",
    }],
    homepage: "https://ampcode.com",
    icon: "bolt",
    favicon: Some("ampcode.com"),
    headless_args: &["-x"],
    ..BASE
};
