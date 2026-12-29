//! Entries 24 to 35 of the listing.

use super::*;

pub(super) const QODER_CN: AgentSpec = AgentSpec {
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
};

pub(super) const ANTIGRAVITY: AgentSpec = AgentSpec {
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
};

pub(super) const KILO: AgentSpec = AgentSpec {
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
};

pub(super) const KIRO: AgentSpec = AgentSpec {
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
};

pub(super) const CRUSH: AgentSpec = AgentSpec {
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
};

pub(super) const AUG: AgentSpec = AgentSpec {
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
    chat_provider: Some("acp-auggie"),
    ..BASE
};

pub(super) const CLINE: AgentSpec = AgentSpec {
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
};

pub(super) const FREEBUFF: AgentSpec = AgentSpec {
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
};

pub(super) const CODEBUFF: AgentSpec = AgentSpec {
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
};

pub(super) const COMMAND_CODE: AgentSpec = AgentSpec {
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
};

pub(super) const CONTINUE: AgentSpec = AgentSpec {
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
};

pub(super) const KIMI: AgentSpec = AgentSpec {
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
};
