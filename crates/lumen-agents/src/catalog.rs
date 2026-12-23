//! The catalog of agent CLIs: 47 launch modes with detection, launch, prompt injection, permission
//! presets, resume, install and update data.
//!
//! The table is static data. Order: the ten agents earlier Lumen versions listed first (so
//! settings and index-based callers keep their meaning), then the rest.

use crate::spec::{
    AgentSpec, InstallCommand, KeyQuirks, Platform, PromptInjection, ReadySignal, ReleaseSource,
    ResumeSpec, TrustKind, UpdateHint,
};

/// Whole prompts `mcode` dispatches as subcommands even after `--` (mcode 0.8.3 grammar).
const MINIMAX_SUBCOMMANDS: &[&str] = &[
    "exec",
    "acp",
    "app-server",
    "app",
    "ppt",
    "login",
    "logout",
    "update",
    "help",
    "provider",
    "plugin",
    "mcp",
    "init",
];

/// Defaults every entry overrides field by field.
pub(crate) const BASE: AgentSpec = AgentSpec {
    id: "",
    label: "",
    legacy_ids: &[],
    detect: &[""],
    required: &[],
    unsupported: &[],
    launch: &[""],
    expected_process: "",
    injection: PromptInjection::Argv,
    separator: false,
    reserved_prompts: &[],
    draft_flag: None,
    draft_env: None,
    paste_needs_typed_request: false,
    trust: None,
    ready: None,
    submit_ready: None,
    ready_timeout_ms: 0,
    submit_retry_delay_ms: 0,
    submit_retry_budget_ms: 0,
    line_settle_ms: 0,
    keys: KeyQuirks::NONE,
    suppress_osc_color_replies: false,
    env: &[],
    yolo_args: &[],
    auto_args: &[],
    yolo_env: &[],
    auto_env: &[],
    resume: None,
    model_flag: None,
    models: &[],
    install: &[],
    login: &[],
    login_slash: None,
    update: UpdateHint::NONE,
    homepage: "",
    icon: "prompt",
    favicon: None,
};

/// Every launch mode, in listing order.
pub static AGENTS: [AgentSpec; 47] = [
    AgentSpec {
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
        ..BASE
    },
    AgentSpec {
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
        ..BASE
    },
    AgentSpec {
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
        ..BASE
    },
    AgentSpec {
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
            // https://opencode.ai/v1/docs/ ("Using NPM")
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
        ..BASE
    },
    AgentSpec {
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
            // https://cursor.com/install?win32=true (Cursor's PowerShell installer)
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
        ..BASE
    },
    AgentSpec {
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
            // https://github.com/github/copilot-cli#installation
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
        ..BASE
    },
    AgentSpec {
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
            // https://github.com/Factory-AI/factory#installation
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "irm https://app.factory.ai/cli/windows | iex",
            },
        ],
        login: &["droid"],
        login_slash: Some("/login"),
        homepage: "https://factory.ai",
        icon: "hex",
        ..BASE
    },
    AgentSpec {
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
            // https://aider.chat/docs/install.html
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "irm https://aider.chat/install.ps1 | iex",
            },
        ],
        homepage: "https://aider.chat",
        icon: "prompt",
        ..BASE
    },
    AgentSpec {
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
        ..BASE
    },
    AgentSpec {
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
        ..BASE
    },
    AgentSpec {
        id: "claude-agent-teams",
        label: "Claude Agent Teams",
        detect: &["claude"],
        launch: &["claude"],
        expected_process: "claude",
        injection: PromptInjection::StdinAfterStart,
        paste_needs_typed_request: true,
        trust: Some(TrustKind::Claude),
        ready: Some(ReadySignal::ClaudeComposerPrompt),
        keys: KeyQuirks {
            ctrl_enter_csi_u: true,
            ctrl_delete_esc_d: true,
            ..KeyQuirks::NONE
        },
        env: &[("CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS", "1")],
        yolo_args: &["--dangerously-skip-permissions"],
        auto_args: &["--permission-mode", "auto"],
        resume: Some(ResumeSpec::id(&["--resume"])),
        model_flag: Some("--model"),
        models: &["sonnet", "opus", "haiku"],
        homepage: "https://claude.ai/code",
        icon: "burst",
        ..BASE
    },
    AgentSpec {
        id: "codebuddy",
        label: "CodeBuddy",
        detect: &["codebuddy", "cbc"],
        launch: &["codebuddy"],
        expected_process: "codebuddy",
        injection: PromptInjection::Argv,
        separator: true,
        yolo_args: &["--dangerously-skip-permissions"],
        resume: Some(ResumeSpec::id(&["--resume"])),
        install: &[InstallCommand {
            platform: None,
            command: "npm install -g @tencent-ai/codebuddy-code",
        }],
        login: &["codebuddy"],
        login_slash: Some("/login"),
        update: UpdateHint {
            source: ReleaseSource::Npm("@tencent-ai/codebuddy-code"),
            self_update: Some(&["update"]),
            self_update_since: None,
            manual: None,
        },
        homepage: "https://www.codebuddy.ai",
        icon: "cube",
        favicon: Some("codebuddy.ai"),
        ..BASE
    },
    AgentSpec {
        id: "openclaude",
        label: "OpenClaude",
        detect: &["openclaude"],
        launch: &["openclaude"],
        expected_process: "openclaude",
        injection: PromptInjection::Argv,
        separator: true,
        draft_flag: Some("--prefill"),
        yolo_args: &["--dangerously-skip-permissions"],
        model_flag: Some("--model"),
        homepage: "https://github.com/Gitlawb/openclaude",
        icon: "burst",
        ..BASE
    },
    AgentSpec {
        id: "autohand",
        label: "Autohand Code",
        detect: &["autohand"],
        launch: &["autohand"],
        expected_process: "autohand",
        injection: PromptInjection::StdinAfterStart,
        yolo_args: &["--unrestricted"],
        homepage: "https://autohand.ai",
        icon: "ring",
        favicon: Some("autohand.ai"),
        ..BASE
    },
    AgentSpec {
        id: "ante",
        label: "Ante",
        detect: &["ante"],
        launch: &["ante"],
        expected_process: "ante",
        injection: PromptInjection::StdinAfterStart,
        yolo_args: &["--yolo"],
        homepage: "https://antigma.ai",
        icon: "ring",
        favicon: Some("antigma.ai"),
        ..BASE
    },
    AgentSpec {
        id: "trae",
        label: "Trae",
        detect: &["traecli"],
        launch: &["traecli"],
        expected_process: "traecli",
        injection: PromptInjection::Argv,
        separator: true,
        yolo_args: &["--yolo"],
        homepage: "https://www.trae.cn",
        icon: "cube",
        favicon: Some("www.trae.cn"),
        ..BASE
    },
    AgentSpec {
        id: "opencode2",
        label: "OpenCode 2",
        detect: &["opencode2"],
        launch: &["opencode2", "--standalone"],
        expected_process: "opencode2",
        injection: PromptInjection::FlagPrompt,
        ready: Some(ReadySignal::RenderCursorAfterBracketedPaste),
        submit_ready: Some(ReadySignal::OpencodeAgentRow),
        ready_timeout_ms: 20000,
        submit_retry_budget_ms: 1000,
        keys: KeyQuirks {
            cmd_arrow_ctrl_a_e: true,
            ..KeyQuirks::NONE
        },
        resume: Some(ResumeSpec::id(&["--session"])),
        model_flag: Some("--model"),
        login: &["opencode2", "auth", "login"],
        update: UpdateHint {
            source: ReleaseSource::Npm("@opencode/cli"),
            self_update: Some(&["upgrade"]),
            self_update_since: None,
            manual: None,
        },
        homepage: "https://opencode.ai",
        icon: "prompt",
        ..BASE
    },
    AgentSpec {
        id: "mimo-code",
        label: "MiMo Code",
        detect: &["mimo"],
        launch: &["mimo"],
        expected_process: "mimo",
        injection: PromptInjection::FlagPrompt,
        ready: Some(ReadySignal::RenderCursorAfterBracketedPaste),
        resume: Some(ResumeSpec::id(&["--session"])),
        model_flag: Some("--model"),
        install: &[
            InstallCommand {
                platform: None,
                command: "curl -fsSL https://mimo.xiaomi.com/install | bash",
            },
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "irm https://mimo.xiaomi.com/install.ps1 | iex",
            },
        ],
        login: &["mimo", "auth", "login"],
        update: UpdateHint {
            source: ReleaseSource::Npm("@mimo-ai/cli"),
            self_update: Some(&["upgrade"]),
            self_update_since: None,
            manual: None,
        },
        homepage: "https://mimo.xiaomi.com",
        icon: "wave",
        favicon: Some("mimo.xiaomi.com"),
        ..BASE
    },
    AgentSpec {
        id: "minimax-code",
        label: "MiniMax Code",
        detect: &["mcode"],
        launch: &["mcode"],
        expected_process: "minimax-code",
        injection: PromptInjection::Argv,
        separator: true,
        reserved_prompts: MINIMAX_SUBCOMMANDS,
        homepage: "https://agent.minimax.io",
        icon: "wave",
        favicon: Some("agent.minimax.io"),
        ..BASE
    },
    AgentSpec {
        id: "pi",
        label: "Pi",
        detect: &["pi"],
        launch: &["pi"],
        expected_process: "pi",
        injection: PromptInjection::Argv,
        submit_retry_budget_ms: 20000,
        keys: KeyQuirks {
            windows_shift_enter_csi_u: true,
            ..KeyQuirks::NONE
        },
        resume: Some(ResumeSpec {
            args: &["--session"],
            joined: false,
            transcript_path: true,
            program: None,
        }),
        model_flag: Some("--model"),
        login: &["pi"],
        login_slash: Some("/login"),
        homepage: "https://github.com/badlogic/pi-mono",
        icon: "diamond",
        ..BASE
    },
    AgentSpec {
        id: "omp",
        label: "OMP",
        detect: &["omp"],
        launch: &["omp"],
        expected_process: "omp",
        injection: PromptInjection::Argv,
        separator: true,
        submit_retry_budget_ms: 20000,
        keys: KeyQuirks {
            windows_shift_enter_csi_u: true,
            ..KeyQuirks::NONE
        },
        resume: Some(ResumeSpec::id(&["--resume"])),
        model_flag: Some("--model"),
        login: &["omp"],
        login_slash: Some("/login"),
        update: UpdateHint {
            source: ReleaseSource::Npm("@oh-my-pi/pi-coding-agent"),
            self_update: Some(&["update"]),
            self_update_since: None,
            manual: None,
        },
        homepage: "https://github.com/can1357/oh-my-pi",
        icon: "diamond",
        ..BASE
    },
    AgentSpec {
        id: "prime-agent",
        label: "Prime Agent",
        detect: &["prime-agent"],
        launch: &["prime-agent"],
        expected_process: "prime-agent",
        injection: PromptInjection::Argv,
        separator: true,
        keys: KeyQuirks {
            windows_shift_enter_csi_u: true,
            ..KeyQuirks::NONE
        },
        resume: Some(ResumeSpec {
            args: &["--resume"],
            joined: false,
            transcript_path: true,
            program: None,
        }),
        homepage: "https://www.primeintellect.ai",
        icon: "diamond",
        favicon: Some("primeintellect.ai"),
        ..BASE
    },
    AgentSpec {
        id: "qoder",
        label: "Qoder CLI",
        detect: &["qodercli", "qoder"],
        launch: &["qodercli"],
        expected_process: "qodercli",
        injection: PromptInjection::FlagPromptInteractive,
        trust: Some(TrustKind::Qoder),
        yolo_args: &["--dangerously-skip-permissions"],
        resume: Some(ResumeSpec::id(&["--resume"])),
        homepage: "https://qoder.com",
        icon: "cube",
        favicon: Some("qoder.com"),
        ..BASE
    },
    AgentSpec {
        id: "qoder-cn",
        label: "Qoder CLI China",
        detect: &["qoderclicn", "qodercn"],
        launch: &["qoderclicn"],
        expected_process: "qoderclicn",
        injection: PromptInjection::FlagPromptInteractive,
        trust: Some(TrustKind::QoderCn),
        yolo_args: &["--dangerously-skip-permissions"],
        resume: Some(ResumeSpec::id(&["--resume"])),
        install: &[
            InstallCommand {
                platform: None,
                command: "curl -fsSL https://qoder.com.cn/install | bash",
            },
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "irm https://qoder.com.cn/install.ps1 | iex",
            },
        ],
        login: &["qoderclicn"],
        login_slash: Some("/login"),
        homepage: "https://qoder.com.cn",
        icon: "cube",
        favicon: Some("qoder.cn"),
        ..BASE
    },
    AgentSpec {
        id: "antigravity",
        label: "Antigravity",
        detect: &["agy"],
        launch: &["agy"],
        expected_process: "agy",
        injection: PromptInjection::FlagPromptInteractive,
        trust: Some(TrustKind::Antigravity),
        ready: Some(ReadySignal::AntigravityComposerPrompt),
        ready_timeout_ms: 20000,
        line_settle_ms: 45,
        suppress_osc_color_replies: true,
        yolo_args: &["--dangerously-skip-permissions"],
        auto_args: &["--mode", "auto"],
        resume: Some(ResumeSpec::id(&["--conversation"])),
        install: &[
            InstallCommand {
                platform: None,
                command: "curl -fsSL https://antigravity.google/cli/install.sh | bash",
            },
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "irm https://antigravity.google/cli/install.ps1 | iex",
            },
        ],
        update: UpdateHint {
            source: ReleaseSource::None,
            self_update: Some(&["update"]),
            self_update_since: None,
            manual: None,
        },
        homepage: "https://antigravity.google",
        icon: "spark",
        favicon: Some("antigravity.google"),
        ..BASE
    },
    AgentSpec {
        id: "kilo",
        label: "Kilocode",
        detect: &["kilo"],
        launch: &["kilo"],
        expected_process: "kilo",
        injection: PromptInjection::StdinAfterStart,
        model_flag: Some("--model"),
        install: &[
            InstallCommand {
                platform: None,
                command: "curl -fsSL https://kilo.ai/cli/install | bash",
            },
            // https://kilo.ai/docs/code-with-ai/platforms/cli
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "npm install -g @kilocode/cli",
            },
        ],
        login: &["kilo", "auth", "login"],
        update: UpdateHint {
            source: ReleaseSource::Npm("@kilocode/cli"),
            self_update: Some(&["upgrade"]),
            self_update_since: None,
            manual: None,
        },
        homepage: "https://kilo.ai",
        icon: "prompt",
        ..BASE
    },
    AgentSpec {
        id: "kiro",
        label: "Kiro",
        detect: &["kiro-cli"],
        launch: &["kiro-cli", "chat", "--tui"],
        expected_process: "kiro-cli",
        injection: PromptInjection::StdinAfterStart,
        yolo_args: &["--trust-all-tools"],
        resume: Some(ResumeSpec::id(&["--resume-id"])),
        install: &[
            InstallCommand {
                platform: None,
                command: "curl -fsSL https://cli.kiro.dev/install | bash",
            },
            // https://cli.kiro.dev/install.ps1 (usage line in the script; Windows 11)
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "irm https://cli.kiro.dev/install.ps1 | iex",
            },
        ],
        login: &["kiro-cli", "login"],
        homepage: "https://kiro.dev",
        icon: "ring",
        favicon: Some("kiro.dev"),
        ..BASE
    },
    AgentSpec {
        id: "crush",
        label: "Charm",
        detect: &["crush"],
        launch: &["crush"],
        expected_process: "crush",
        injection: PromptInjection::StdinAfterStart,
        yolo_args: &["--yolo"],
        homepage: "https://github.com/charmbracelet/crush",
        icon: "diamond",
        favicon: Some("charm.sh"),
        ..BASE
    },
    AgentSpec {
        id: "aug",
        label: "Auggie",
        detect: &["auggie"],
        launch: &["auggie"],
        expected_process: "auggie",
        injection: PromptInjection::StdinAfterStart,
        install: &[InstallCommand {
            platform: None,
            command: "npm install -g @augmentcode/auggie",
        }],
        login: &["auggie", "auth", "login", "--headless"],
        update: UpdateHint {
            source: ReleaseSource::Npm("@augmentcode/auggie"),
            self_update: None,
            self_update_since: None,
            manual: Some("npm install -g @augmentcode/auggie@latest"),
        },
        homepage: "https://www.augmentcode.com",
        icon: "bolt",
        favicon: Some("augmentcode.com"),
        ..BASE
    },
    AgentSpec {
        id: "cline",
        label: "Cline",
        detect: &["cline"],
        launch: &["cline"],
        expected_process: "cline",
        injection: PromptInjection::StdinAfterStart,
        yolo_args: &["--auto-approve", "true"],
        install: &[InstallCommand {
            platform: None,
            command: "npm install -g cline",
        }],
        login: &["cline", "auth"],
        homepage: "https://cline.bot",
        icon: "orbit",
        favicon: Some("cline.bot"),
        ..BASE
    },
    AgentSpec {
        id: "freebuff",
        label: "Freebuff",
        detect: &["freebuff"],
        launch: &["freebuff"],
        expected_process: "freebuff",
        injection: PromptInjection::StdinAfterStart,
        homepage: "https://freebuff.com",
        icon: "cross",
        favicon: Some("freebuff.com"),
        ..BASE
    },
    AgentSpec {
        id: "codebuff",
        label: "Codebuff",
        detect: &["codebuff"],
        launch: &["codebuff"],
        expected_process: "codebuff",
        injection: PromptInjection::StdinAfterStart,
        homepage: "https://codebuff.com",
        icon: "cross",
        favicon: Some("codebuff.com"),
        ..BASE
    },
    AgentSpec {
        id: "command-code",
        label: "Command Code",
        detect: &["command-code"],
        launch: &["command-code", "--trust"],
        expected_process: "command-code",
        injection: PromptInjection::Argv,
        separator: true,
        yolo_args: &["--yolo"],
        homepage: "https://commandcode.ai",
        icon: "prompt",
        favicon: Some("commandcode.ai"),
        ..BASE
    },
    AgentSpec {
        id: "continue",
        label: "Continue",
        detect: &["cn"],
        launch: &["cn"],
        expected_process: "cn",
        injection: PromptInjection::StdinAfterStart,
        yolo_args: &["--allow", "*"],
        homepage: "https://continue.dev",
        icon: "ring",
        favicon: Some("continue.dev"),
        ..BASE
    },
    AgentSpec {
        id: "kimi",
        label: "Kimi",
        detect: &["kimi", "kimi-code"],
        launch: &["kimi"],
        expected_process: "kimi",
        injection: PromptInjection::StdinAfterStart,
        trust: Some(TrustKind::Kimi),
        yolo_args: &["--auto"],
        resume: Some(ResumeSpec::id(&["--session"])),
        model_flag: Some("--model"),
        install: &[
            InstallCommand {
                platform: None,
                command: "curl -fsSL https://code.kimi.com/kimi-code/install.sh | bash",
            },
            // https://github.com/MoonshotAI/kimi-code#install
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "irm https://code.kimi.com/kimi-code/install.ps1 | iex",
            },
        ],
        login: &["kimi", "login"],
        update: UpdateHint {
            source: ReleaseSource::Npm("@moonshot-ai/kimi-code"),
            self_update: Some(&["update", "--yes"]),
            self_update_since: Some("2.0.0"),
            manual: Some("https://moonshotai.github.io/kimi-code/"),
        },
        homepage: "https://moonshotai.github.io/kimi-code/",
        icon: "wave",
        favicon: Some("moonshot.cn"),
        ..BASE
    },
    AgentSpec {
        id: "mistral-vibe",
        label: "Mistral Vibe",
        detect: &["vibe", "mistral-vibe"],
        launch: &["vibe"],
        expected_process: "vibe",
        injection: PromptInjection::StdinAfterStart,
        yolo_args: &["--agent", "auto-approve"],
        homepage: "https://mistral.ai",
        icon: "bolt",
        favicon: Some("mistral.ai"),
        ..BASE
    },
    AgentSpec {
        id: "qwen-code",
        label: "Qwen Code",
        detect: &["qwen"],
        launch: &["qwen"],
        expected_process: "qwen",
        injection: PromptInjection::StdinAfterStart,
        trust: Some(TrustKind::QwenCode),
        submit_retry_delay_ms: 1200,
        yolo_args: &["--approval-mode", "yolo"],
        resume: Some(ResumeSpec::id(&["--resume"])),
        model_flag: Some("--model"),
        install: &[
            InstallCommand {
                platform: None,
                command: "curl -fsSL https://qwen-code-assets.oss-cn-hangzhou.aliyuncs.com/installation/install-qwen-standalone.sh | bash",
            },
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "irm https://qwen-code-assets.oss-cn-hangzhou.aliyuncs.com/installation/install-qwen-standalone.ps1 | iex",
            },
        ],
        login: &["qwen"],
        login_slash: Some("/auth"),
        update: UpdateHint {
            source: ReleaseSource::Npm("@qwen-code/qwen-code"),
            self_update: Some(&["update"]),
            self_update_since: Some("0.20.0"),
            manual: Some("npm install -g @qwen-code/qwen-code@latest"),
        },
        homepage: "https://github.com/QwenLM/qwen-code",
        icon: "wave",
        favicon: Some("qwenlm.github.io"),
        ..BASE
    },
    AgentSpec {
        id: "rovo",
        label: "Rovo Dev",
        detect: &["acli"],
        launch: &["acli", "rovodev", "run"],
        expected_process: "acli",
        injection: PromptInjection::StdinAfterStart,
        yolo_args: &["--yolo"],
        homepage: "https://www.atlassian.com",
        icon: "hex",
        favicon: Some("atlassian.com"),
        ..BASE
    },
    AgentSpec {
        id: "hermes",
        label: "Hermes",
        detect: &["hermes"],
        launch: &["hermes", "--tui"],
        expected_process: "hermes",
        injection: PromptInjection::HermesQuery,
        yolo_args: &["--yolo"],
        resume: Some(ResumeSpec::id(&["--resume"])),
        install: &[
            InstallCommand {
                platform: None,
                command: "curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash",
            },
            // https://hermes-agent.nousresearch.com/docs/user-guide/windows-native
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "iex (irm https://hermes-agent.nousresearch.com/install.ps1)",
            },
        ],
        login: &["hermes", "model"],
        update: UpdateHint {
            source: ReleaseSource::Github {
                repo: "NousResearch/hermes-agent",
                tag_prefix: "v",
            },
            self_update: None,
            self_update_since: None,
            manual: Some("hermes update"),
        },
        homepage: "https://hermes-agent.nousresearch.com",
        icon: "wave",
        favicon: Some("nousresearch.com"),
        ..BASE
    },
    AgentSpec {
        id: "openclaw",
        label: "OpenClaw",
        detect: &["openclaw"],
        launch: &["openclaw"],
        expected_process: "openclaw",
        injection: PromptInjection::StdinAfterStart,
        homepage: "https://openclaw.ai",
        icon: "orbit",
        favicon: Some("openclaw.ai"),
        ..BASE
    },
    AgentSpec {
        id: "grok",
        label: "Grok",
        detect: &["grok"],
        launch: &["grok"],
        expected_process: "grok",
        injection: PromptInjection::Argv,
        separator: true,
        ready: Some(ReadySignal::GrokComposerPrompt),
        keys: KeyQuirks {
            ctrl_enter_csi_u: true,
            ..KeyQuirks::NONE
        },
        yolo_args: &["--permission-mode", "bypassPermissions"],
        resume: Some(ResumeSpec::id(&["--resume"])),
        model_flag: Some("--model"),
        login: &["grok", "login"],
        update: UpdateHint {
            source: ReleaseSource::None,
            self_update: Some(&["update"]),
            self_update_since: None,
            manual: None,
        },
        homepage: "https://x.ai",
        icon: "cross",
        favicon: Some("x.ai"),
        ..BASE
    },
    AgentSpec {
        id: "muse",
        label: "Muse",
        detect: &["muse"],
        launch: &["muse", "--trust-workspace"],
        expected_process: "muse",
        injection: PromptInjection::StdinAfterStart,
        keys: KeyQuirks {
            windows_paste_alt_enter: true,
            ..KeyQuirks::NONE
        },
        yolo_args: &["--yolo"],
        resume: Some(ResumeSpec::id(&["resume"])),
        homepage: "https://dev.meta.ai",
        icon: "ring",
        favicon: Some("dev.meta.ai"),
        ..BASE
    },
    AgentSpec {
        id: "dsh",
        label: "DeepSeek Harness",
        detect: &["dsh-tui", "dst"],
        required: &["dsh"],
        launch: &["dsh-tui", "."],
        expected_process: "dsh",
        injection: PromptInjection::StdinAfterStart,
        ready: Some(ReadySignal::DshComposerPrompt),
        submit_retry_delay_ms: 1000,
        submit_retry_budget_ms: 30000,
        yolo_env: &[("DSH_PERMISSION_MODE", "danger-full-access")],
        resume: Some(ResumeSpec::id(&["--backend=dsh", "--resume"])),
        install: &[InstallCommand {
            platform: None,
            command: "npm install -g @deepseek-ai/dsh",
        }],
        login: &["dsh", "web"],
        update: UpdateHint {
            source: ReleaseSource::Npm("@deepseek-ai/dsh"),
            self_update: None,
            self_update_since: None,
            manual: Some("npm install -g @deepseek-ai/dsh@latest"),
        },
        homepage: "https://deepseek-harness.github.io/deepseek-harness/",
        icon: "wave",
        ..BASE
    },
    AgentSpec {
        id: "zcode",
        label: "ZCode",
        detect: &["zcode"],
        launch: &["zcode"],
        expected_process: "zcode-cli",
        injection: PromptInjection::StdinAfterStart,
        ready: Some(ReadySignal::ZcodeComposerPrompt),
        yolo_args: &["--mode", "yolo"],
        resume: Some(ResumeSpec::id(&["--resume"])),
        homepage: "https://zcode.z.ai",
        icon: "cube",
        favicon: Some("zcode.z.ai"),
        ..BASE
    },
    AgentSpec {
        id: "devin",
        label: "Devin",
        detect: &["devin"],
        launch: &["devin"],
        expected_process: "devin",
        injection: PromptInjection::Argv,
        separator: true,
        yolo_args: &[
            "--permission-mode",
            "bypass",
            "--respect-workspace-trust",
            "false",
        ],
        resume: Some(ResumeSpec::id(&["--resume"])),
        install: &[
            InstallCommand {
                platform: None,
                command: "curl -fsSL https://cli.devin.ai/install.sh | bash",
            },
            InstallCommand {
                platform: Some(Platform::Windows),
                command: "irm https://cli.devin.ai/install.ps1 | iex",
            },
        ],
        login: &["devin", "auth", "login"],
        update: UpdateHint {
            source: ReleaseSource::None,
            self_update: None,
            self_update_since: None,
            manual: Some("devin update"),
        },
        homepage: "https://devin.ai",
        icon: "hex",
        favicon: Some("devin.ai"),
        ..BASE
    },
    AgentSpec {
        id: "jcode",
        label: "Jcode",
        detect: &["jcode"],
        launch: &["jcode"],
        expected_process: "jcode",
        injection: PromptInjection::StdinAfterStart,
        suppress_osc_color_replies: true,
        resume: Some(ResumeSpec::id(&["--resume"])),
        homepage: "https://jcode.sh",
        icon: "prompt",
        favicon: Some("jcode.sh"),
        ..BASE
    },
    AgentSpec {
        id: "reasonix",
        label: "Reasonix",
        detect: &["reasonix"],
        launch: &["reasonix"],
        expected_process: "reasonix",
        injection: PromptInjection::StdinAfterStart,
        homepage: "https://reasonix.homes",
        icon: "diamond",
        favicon: Some("reasonix.homes"),
        ..BASE
    },
];

/// The spec for `id` (current or an id an earlier version stored).
#[must_use]
pub fn spec(id: &str) -> Option<&'static AgentSpec> {
    AGENTS
        .iter()
        .find(|spec| spec.id == id)
        .or_else(|| AGENTS.iter().find(|spec| spec.legacy_ids.contains(&id)))
        .or_else(|| {
            id.starts_with("plugin/")
                .then(|| {
                    crate::plugin::plugin_specs()
                        .into_iter()
                        .find(|spec| spec.id == id)
                })
                .flatten()
        })
}

/// The current id for `id`, mapping ids an earlier version stored. Unknown ids come back unchanged.
#[must_use]
pub fn canonical_id(id: &str) -> &str {
    spec(id).map_or(id, |spec| spec.id)
}

/// Index of `id` in [`AGENTS`].
#[must_use]
pub fn index_of(id: &str) -> Option<usize> {
    let id = canonical_id(id);
    crate::plugin::all_specs()
        .iter()
        .position(|spec| spec.id == id)
}
