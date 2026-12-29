//! Entries 36 to the end of the listing.

use super::*;

pub(super) const MISTRAL_VIBE: AgentSpec = AgentSpec {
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
};

pub(super) const QWEN_CODE: AgentSpec = AgentSpec {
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
    chat_provider: Some("acp-qwen"),
    ..BASE
};

pub(super) const ROVO: AgentSpec = AgentSpec {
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
};

pub(super) const HERMES: AgentSpec = AgentSpec {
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
};

pub(super) const OPENCLAW: AgentSpec = AgentSpec {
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
};

pub(super) const GROK: AgentSpec = AgentSpec {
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
};

pub(super) const MUSE: AgentSpec = AgentSpec {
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
};

pub(super) const DSH: AgentSpec = AgentSpec {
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
};

pub(super) const ZCODE: AgentSpec = AgentSpec {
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
};

pub(super) const DEVIN: AgentSpec = AgentSpec {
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
};

pub(super) const JCODE: AgentSpec = AgentSpec {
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
};

pub(super) const REASONIX: AgentSpec = AgentSpec {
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
};
