//! The data model of one agent CLI: how to detect it, how to start it, how a prompt reaches it,
//! what its permission presets are and how to install, update and resume it.
//!
//! Every field is `'static` data so the whole catalog is a `const` table (see [`crate::catalog`]).

use lumen_common::admin_policy::CliProvider;

/// Operating system a launch decision is made for.
/// How an agent's resume command line turns into a fork.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForkStyle {
    /// Append this flag.
    Flag(&'static str),
    /// Replace the `resume` subcommand with this one.
    Subcommand(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    Macos,
    Linux,
    Windows,
}

impl Platform {
    /// The platform this binary runs on.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// How the first prompt reaches a started agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptInjection {
    /// Positional argument at the end of the command (after `--` when the CLI needs it).
    Argv,
    /// `--prompt <text>`; the TUI stays open.
    FlagPrompt,
    /// `--prompt-interactive <text>`: run the prompt, then stay interactive.
    FlagPromptInteractive,
    /// `-i <text>`: interactive with an initial prompt.
    FlagInteractive,
    /// `chat --query=<text> --tui` (the CLI owns readiness and submission).
    HermesQuery,
    /// Start the bare TUI and paste the prompt once its composer is ready.
    StdinAfterStart,
}

impl PromptInjection {
    /// Stable id used in golden files and diagnostics.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Argv => "argv",
            Self::FlagPrompt => "flag-prompt",
            Self::FlagPromptInteractive => "flag-prompt-interactive",
            Self::FlagInteractive => "flag-interactive",
            Self::HermesQuery => "hermes-query",
            Self::StdinAfterStart => "stdin-after-start",
        }
    }
}

/// Screen state that means the composer of an agent accepts pasted text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadySignal {
    /// Bracketed paste is on and the screen went quiet.
    RenderQuietAfterBracketedPaste,
    /// Bracketed paste is on and the cursor is shown again.
    RenderCursorAfterBracketedPaste,
    CodexComposerPrompt,
    GrokComposerPrompt,
    DshComposerPrompt,
    ClaudeComposerPrompt,
    ZcodeComposerPrompt,
    AntigravityComposerPrompt,
    CopilotComposerPrompt,
    /// OpenCode's agent/model row is painted (Enter is taken only after that).
    OpencodeAgentRow,
}

/// Agents whose first-run "trust this folder?" menu would eat a pasted prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrustKind {
    Claude,
    Cursor,
    Copilot,
    Codex,
    Antigravity,
    Qoder,
    QoderCn,
    QwenCode,
    Kimi,
}

/// How the id of a past session becomes launch arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResumeSpec {
    /// Arguments after the program, before the id (`["--resume"]`, `["resume"]`).
    pub args: &'static [&'static str],
    /// The id is glued to the last argument (`--resume=<id>`).
    pub joined: bool,
    /// The agent resumes from its transcript file path, not an id.
    pub transcript_path: bool,
    /// Program override when the resume command differs from the launch program.
    pub program: Option<&'static str>,
}

impl ResumeSpec {
    pub const fn id(args: &'static [&'static str]) -> Self {
        Self {
            args,
            joined: false,
            transcript_path: false,
            program: None,
        }
    }
}

/// One install command for a platform family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallCommand {
    /// `None`: every platform. `Some(Windows)`: Windows only; `Some(Macos|Linux)`: that one.
    pub platform: Option<Platform>,
    /// A command line the user reads and runs in a terminal tab. Never run silently.
    pub command: &'static str,
}

/// Where the newest release of an agent is published.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseSource {
    /// Unknown: no automatic latest-version lookup.
    None,
    Npm(&'static str),
    Github {
        repo: &'static str,
        tag_prefix: &'static str,
    },
}

/// How an installed agent updates itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdateHint {
    pub source: ReleaseSource,
    /// Arguments that make the CLI update itself (`codex update`).
    pub self_update: Option<&'static [&'static str]>,
    /// First version that understands `self_update` (older ones read it as a prompt).
    pub self_update_since: Option<&'static str>,
    /// What to tell the user when no self-update exists.
    pub manual: Option<&'static str>,
}

impl UpdateHint {
    pub const NONE: Self = Self {
        source: ReleaseSource::None,
        self_update: None,
        self_update_since: None,
        manual: None,
    };
}

/// Per-agent key encodings the terminal input layer applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyQuirks {
    /// Ctrl+Enter is sent as CSI-u (`ESC [ 13 ; 5 u`).
    pub ctrl_enter_csi_u: bool,
    /// Ctrl+Delete is sent as `ESC d`.
    pub ctrl_delete_esc_d: bool,
    /// Cmd+Left/Right under kitty flags send Ctrl+A / Ctrl+E.
    pub cmd_arrow_ctrl_a_e: bool,
    /// Windows Shift+Enter is sent as CSI-u.
    pub windows_shift_enter_csi_u: bool,
    /// Windows paste newlines are `ESC CR` (Alt+Enter) because the TUI reads console input records.
    pub windows_paste_alt_enter: bool,
}

impl KeyQuirks {
    pub const NONE: Self = Self {
        ctrl_enter_csi_u: false,
        ctrl_delete_esc_d: false,
        cmd_arrow_ctrl_a_e: false,
        windows_shift_enter_csi_u: false,
        windows_paste_alt_enter: false,
    };
}

/// One agent CLI Lumen can launch in a terminal tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentSpec {
    /// Stable id stored in settings.
    pub id: &'static str,
    /// Display name.
    pub label: &'static str,
    /// Ids earlier Lumen versions stored for this agent.
    pub legacy_ids: &'static [&'static str],
    /// Executable names that identify the agent on PATH, primary first.
    pub detect: &'static [&'static str],
    /// Other commands that must exist as well before the agent counts as installed.
    pub required: &'static [&'static str],
    /// Platforms where this launch mode is not offered.
    pub unsupported: &'static [Platform],
    /// Base command: program first, then fixed arguments (`["kiro-cli", "chat", "--tui"]`).
    pub launch: &'static [&'static str],
    /// Process name the agent shows once running (differs from the binary for a few).
    pub expected_process: &'static str,
    pub injection: PromptInjection,
    /// Put `--` between the arguments and a positional prompt.
    pub separator: bool,
    /// Prompts that are also the name of a subcommand. A space after them makes the CLI read a prompt.
    pub reserved_prompts: &'static [&'static str],
    /// The CLI's own flag for text that waits in its input unsent (`--prefill`).
    pub draft_flag: Option<&'static str>,
    /// Environment variable that seeds the input without submitting.
    pub draft_env: Option<&'static str>,
    /// The agent follows pasted text only where typed words ask, so a lead line is typed first.
    pub paste_needs_typed_request: bool,
    pub trust: Option<TrustKind>,
    pub ready: Option<ReadySignal>,
    /// What to wait for before a paste that is sent at once; `ready` when unset.
    pub submit_ready: Option<ReadySignal>,
    /// Hard deadline for the ready signal (0 = the 8 s default).
    pub ready_timeout_ms: u32,
    /// Delay before one blind extra Enter (0 = none).
    pub submit_retry_delay_ms: u32,
    /// How long Enter is re-pressed while the composer still holds the prompt.
    pub submit_retry_budget_ms: u32,
    /// Extra milliseconds per prompt line before Enter.
    pub line_settle_ms: u32,
    pub keys: KeyQuirks,
    /// The agent paints early OSC 10/11 colour replies as composer text.
    pub suppress_osc_color_replies: bool,
    /// Environment every launch sets.
    pub env: &'static [(&'static str, &'static str)],
    /// Arguments of the "never ask" preset.
    pub yolo_args: &'static [&'static str],
    /// Arguments of the "approve what is safe" preset.
    pub auto_args: &'static [&'static str],
    pub yolo_env: &'static [(&'static str, &'static str)],
    pub auto_env: &'static [(&'static str, &'static str)],
    pub resume: Option<ResumeSpec>,
    /// Argument that selects a model.
    pub model_flag: Option<&'static str>,
    /// Suggested model values.
    pub models: &'static [&'static str],
    pub install: &'static [InstallCommand],
    /// Command that signs in (`["claude", "auth", "login"]`); empty when the CLI signs in itself.
    pub login: &'static [&'static str],
    /// Slash command that signs in inside the TUI (`/login`).
    pub login_slash: Option<&'static str>,
    pub update: UpdateHint,
    pub homepage: &'static str,
    /// Id of the glyph the sidebar and the new-tab menu draw.
    pub icon: &'static str,
    /// Domain whose favicon stands in for the mark where a glyph is not drawn.
    pub favicon: Option<&'static str>,
    /// The chat provider that runs this agent when it is not reached as `acp-<id>`.
    pub chat_provider: Option<&'static str>,
    /// Arguments that make the program answer one prompt and exit.
    pub headless_args: &'static [&'static str],
    /// The flag that adds another folder to the agent's workspace.
    pub add_dir_flag: Option<&'static str>,
    /// The CLI writes session transcripts Lumen reads to resume, hibernate and continue.
    pub has_transcripts: bool,
    /// How a resumed session is forked instead of continued; `None` when it cannot be.
    pub fork: Option<ForkStyle>,
    /// The variable that moves the CLI's login folder, for the CLIs whose accounts Lumen reads.
    pub home_env: Option<&'static str>,
    /// The folder in the home directory whose `skills` subfolder the CLI reads; `None` for Lumen's.
    pub skills_dir: Option<&'static str>,
    /// How the administrator's policy knows the CLI; `None` for one it knows as `acp-<id>`.
    pub policy_cli: Option<&'static CliProvider>,
    /// The CLI refuses its bypass flag when it runs as root outside a declared sandbox.
    pub refuses_root_bypass: bool,
}

impl AgentSpec {
    /// The executable that detection looks for first.
    #[must_use]
    pub const fn primary_command(&self) -> &'static str {
        self.detect[0]
    }

    /// The program the launch command starts.
    #[must_use]
    pub const fn launch_program(&self) -> &'static str {
        self.launch[0]
    }

    /// True when this launch mode is offered on `platform`.
    #[must_use]
    pub fn supported_on(&self, platform: Platform) -> bool {
        !self.unsupported.contains(&platform)
    }

    /// The install command for `platform`: a platform-specific one first, then a generic one. A
    /// generic piped installer (`curl … | bash`) is a POSIX shell line, which PowerShell cannot
    /// run, so Windows needs its own entry for it.
    #[must_use]
    pub fn install_command(&self, platform: Platform) -> Option<&'static str> {
        self.install
            .iter()
            .find(|c| c.platform == Some(platform))
            .or_else(|| {
                self.install.iter().find(|c| {
                    c.platform.is_none()
                        && (platform != Platform::Windows || !c.command.contains('|'))
                })
            })
            .map(|c| c.command)
    }
}
