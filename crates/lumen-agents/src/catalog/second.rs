//! Entries 11 to 23 of the listing.

use super::*;

pub(super) const CLAUDE_AGENT_TEAMS: AgentSpec = AgentSpec {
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
    policy_cli: Some(&CLAUDE_CLI),
    refuses_root_bypass: true,
    ..BASE
};

pub(super) const CODEBUDDY: AgentSpec = AgentSpec {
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
};

pub(super) const OPENCLAUDE: AgentSpec = AgentSpec {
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
};

pub(super) const AUTOHAND: AgentSpec = AgentSpec {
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
};

pub(super) const ANTE: AgentSpec = AgentSpec {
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
};

pub(super) const TRAE: AgentSpec = AgentSpec {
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
};

pub(super) const OPENCODE2: AgentSpec = AgentSpec {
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
};

pub(super) const MIMO_CODE: AgentSpec = AgentSpec {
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
    chat_provider: Some("acp-mimo"),
    ..BASE
};

pub(super) const MINIMAX_CODE: AgentSpec = AgentSpec {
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
};

pub(super) const PI: AgentSpec = AgentSpec {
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
};

pub(super) const OMP: AgentSpec = AgentSpec {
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
};

pub(super) const PRIME_AGENT: AgentSpec = AgentSpec {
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
};

pub(super) const QODER: AgentSpec = AgentSpec {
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
};
