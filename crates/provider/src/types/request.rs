use super::*;
use lumen_common::proc::turn_env::TurnEnv;

/// One selectable answer of an [`AgentQuestion`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// Optional preview (markdown or code) shown beside the option.
    #[serde(default)]
    pub preview: Option<String>,
}

/// A question an external agent asks the user (Claude `AskUserQuestion`, Codex
/// `item/tool/requestUserInput`, ACP elicitation forms).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentQuestion {
    /// Stable id inside one request (answers are keyed by it).
    pub id: String,
    /// Short label (about 12 characters) shown as the card tab.
    #[serde(default)]
    pub header: String,
    pub question: String,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    #[serde(default)]
    pub multi_select: bool,
    /// A free-text answer is allowed besides (or instead of) the options.
    #[serde(default)]
    pub allow_other: bool,
    /// The answer is a secret: never echoed into the transcript.
    #[serde(default)]
    pub secret: bool,
}

/// The user's answer to one [`AgentQuestion`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnswer {
    pub id: String,
    /// The question text, echoed because some agents key answers by it.
    pub question: String,
    /// Selected option labels or the typed text; several for multi-select.
    pub answers: Vec<String>,
}

/// What an [`ApprovalRequest`] asks the user for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ApprovalKind {
    /// Run a tool call (the default).
    #[default]
    Tool,
    /// Review a plan the agent proposes before it starts working (`ExitPlanMode`, plan items).
    PlanReview { markdown: String },
    /// Answer one or more questions from the agent.
    Questions(Vec<AgentQuestion>),
    /// Type a secret the agent's next command needs. It goes into [`SecretAsk::slot`], never
    /// into the decision.
    Secret(SecretAsk),
    /// Do something only a person can do, then say it is done.
    ManualStep { instructions: String },
}

/// What a secret card asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretAsk {
    /// Environment variable the next command receives.
    pub name: String,
    /// Why the agent needs it, in its own words.
    pub reason: String,
    /// The variable holds the path of a private temporary file instead of the value.
    pub as_file: bool,
    /// Filled by the surface that asks the user, before it approves.
    pub slot: SecretSlot,
}

/// Where the typed value is handed from the card to the waiting tool call. It is not part of the
/// decision, which is shown, relayed and recorded.
#[derive(Clone, Default)]
pub struct SecretSlot(Arc<std::sync::Mutex<Option<lumen_common::secrets::Secret>>>);

impl SecretSlot {
    pub fn fill(&self, value: lumen_common::secrets::Secret) {
        *self.lock() = Some(value);
    }

    /// The value, which the slot no longer holds afterwards.
    #[must_use]
    pub fn take(&self) -> Option<lumen_common::secrets::Secret> {
        self.lock().take()
    }

    #[must_use]
    pub fn is_filled(&self) -> bool {
        self.lock().is_some()
    }

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, Option<lumen_common::secrets::Secret>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl std::fmt::Debug for SecretSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretSlot")
    }
}

impl PartialEq for SecretSlot {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SecretSlot {}

/// Extra context a provider attaches to a tool approval: a sentence about what the call does, why
/// the agent asks (its permission-rule reason) and a path outside the allowed roots it needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApprovalContext {
    /// What the call does, in the agent's words (`Bash` `description`).
    pub description: Option<String>,
    /// Why the call needs a decision (a permission rule or the agent's `reason`).
    pub reason: Option<String>,
    /// A directory or file the call needs access to beyond the workspace.
    pub blocked_path: Option<String>,
    /// The subagent that asks; `None` when the main agent does.
    pub subagent: Option<SubagentRef>,
    /// Set when the provider can take the request back; a host drops its card then.
    pub withdrawn: Option<Withdrawal>,
    /// Names of the secrets this call receives in its environment.
    pub secrets: Vec<String>,
    /// A person has to decide: a hook asked, or the call changed a protected file. No mode,
    /// saved rule or unattended hook approves it.
    pub explicit: bool,
    /// The command asks for the network, which the command sandbox closes.
    pub network: bool,
    /// The command asks to run outside the command sandbox, with the person's full access. Said
    /// on every card beside whatever else there is to say.
    pub leaves: bool,
    /// What the command sandbox comes to for this command; `None` for anything but a command
    /// Lumen runs.
    pub sandbox: Option<lumen_common::sandbox::Standing>,
    /// The project folder the call runs in, when that is on this computer.
    pub folder: Option<PathBuf>,
    /// The MCP server itself marks the tool as one that destroys.
    pub destructive: bool,
    /// How far the command reaches once it runs; `None` when Lumen does not know.
    pub reach: Option<Reach>,
    /// The command runs inside the sandbox and the user chose to be asked only to leave it:
    /// a host that would ask may approve it itself.
    pub contained: bool,
}

/// What a command Lumen itself starts can touch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Everything the person can.
    Open,
    /// It writes only to the project and temporary folders, and key folders are hidden.
    Workspace,
    /// The same, without the network.
    Offline,
}

/// Shared mark that the provider no longer waits for an answer.
#[derive(Clone, Debug, Default)]
pub struct Withdrawal(Arc<AtomicBool>);

impl Withdrawal {
    pub fn withdraw(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_withdrawn(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl PartialEq for Withdrawal {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Withdrawal {}

/// Which subagent raised a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentRef {
    /// The id of the `task` row that runs it (the id that stops it).
    pub call: String,
    /// What tells it apart from its siblings: number, role and the start of its task.
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub tool: String,
    pub detail: String,
    pub preview: Option<ApprovalPreview>,
    pub kind: ApprovalKind,
    /// Label of the provider's "always allow" choice (such as `Always allow npm test`);
    /// `None` when the provider cannot remember a decision.
    pub always_label: Option<String>,
    /// Description, reason and needed path shown under the request.
    pub context: ApprovalContext,
}

impl ApprovalRequest {
    /// A plain tool-call approval.
    #[must_use]
    pub fn tool(tool: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            tool: tool.into(),
            detail: detail.into(),
            preview: None,
            kind: ApprovalKind::Tool,
            always_label: None,
            context: Default::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    Approve,
    Deny,
    /// Approve only the listed preview hunk ids (`f{file}.h{hunk}`).
    ApproveHunks(Vec<String>),
    /// Approve and let the provider remember the choice (its own scope, usually the session).
    ApproveAlways,
    /// Deny and tell the agent why (the free-text reply of the approval card).
    DenyWith(String),
    /// Answers to an [`ApprovalKind::Questions`] request.
    Answers(Vec<QuestionAnswer>),
}

impl ApprovalDecision {
    /// Whether the decision allows a tool call to run at all.
    #[must_use]
    pub fn is_approved(&self) -> bool {
        match self {
            Self::Approve | Self::ApproveAlways | Self::Answers(_) => true,
            Self::Deny | Self::DenyWith(_) => false,
            Self::ApproveHunks(ids) => !ids.is_empty(),
        }
    }

    /// The reason text of a denial, when the user gave one.
    #[must_use]
    pub fn feedback(&self) -> Option<&str> {
        match self {
            Self::DenyWith(text) if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        }
    }
}

pub type ApprovalHook = Arc<dyn Fn(ApprovalRequest) -> ApprovalDecision + Send + Sync>;

/// A hook that approves every tool call. Unattended callers that really want no prompts (the
/// user chose `Auto`) must pass this explicitly: a missing hook denies mutating tools.
#[must_use]
pub fn auto_approve_hook() -> ApprovalHook {
    Arc::new(|request| match request.kind {
        ApprovalKind::Tool if !request.context.explicit => ApprovalDecision::Approve,
        _ => ApprovalDecision::Deny,
    })
}

/// A hook that denies every request.
#[must_use]
pub fn deny_all_hook() -> ApprovalHook {
    Arc::new(|_| ApprovalDecision::Deny)
}

#[derive(Clone)]
pub struct ChatRequest {
    pub provider: String,
    pub model: String,
    pub effort: Effort,
    pub mode: HarnessMode,
    pub cwd: PathBuf,
    /// Folders the agent may read and change besides `cwd`: the other repositories of a task.
    /// Each is checked with the same rules as `cwd`.
    pub extra_roots: Vec<PathBuf>,
    pub system: String,
    pub messages: Vec<ChatMessage>,
    pub cancel: Arc<AtomicBool>,
    pub approval: Option<ApprovalHook>,
    /// Resumable session of an external agent backend (Claude, Codex, ACP); `None` runs one-shot.
    pub agent_session: Option<Arc<AgentSession>>,
    /// Extra MCP servers supplied by the host (such as trusted local plugins).
    pub mcp_servers: Vec<crate::mcp::McpServerConfig>,
    /// Token caps for delegated work.
    pub budget: TokenBudget,
    /// A side request (summary, draft): the model gets no tools.
    pub side: bool,
    /// Errors the host's language servers report for files the agent just edited.
    pub diagnostics: Option<DiagnosticsHook>,
    /// Variables added to everything this turn starts.
    pub env: TurnEnv,
}

/// Limits on delegated work. The token caps count input plus output; zero means no cap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenBudget {
    /// This request is itself a subagent and stops at this many tokens.
    pub own: u64,
    /// Each subagent this turn starts stops at this many tokens.
    pub subagent: u64,
    /// Most subagents the built-in agent runs at once; zero means the default.
    pub parallel: usize,
    /// Most this turn may cost, in millionths of a dollar at API list price; zero means no
    /// cap. Only Claude Code takes one; see [`ChatRequest::takes_cost_cap`].
    pub cost_microusd: u64,
}

impl ChatRequest {
    /// Whether the backend of `provider` stops a turn at its cost cap by itself.
    #[must_use]
    pub fn takes_cost_cap(provider: &str) -> bool {
        provider == crate::claude::PROVIDER_ID
    }

    /// Unattended (a turn of an orchestration dispatch), Claude Code must not wait out a usage
    /// limit by itself: the limit has to come back, so that the task waits and holds nothing.
    pub(crate) fn keep_limits_reported(&self, command: &mut std::process::Command) {
        if !self.env.is_empty() {
            command.env_remove("CLAUDE_CODE_RETRY_WATCHDOG");
        }
    }

    /// The arguments that hand Claude Code the cap, rounded down to a cent.
    pub(crate) fn cost_cap_args(&self) -> Vec<String> {
        match self.budget.cost_microusd / 10_000 {
            0 => Vec::new(),
            cents => vec![
                "--max-budget-usd".to_owned(),
                format!("{}.{:02}", cents / 100, cents % 100),
            ],
        }
    }
}

/// One language-server error in a file the agent edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostEditError {
    /// Workspace-relative path.
    pub path: String,
    /// 1-based.
    pub line: u32,
    /// 1-based.
    pub column: u32,
    pub message: String,
}

/// Asked after an edit with the absolute paths it wrote; returns the new errors in them. It may
/// block for a short bounded time, and returns at once when no language server covers the files.
pub type DiagnosticsHook = Arc<dyn Fn(&[PathBuf]) -> Vec<PostEditError> + Send + Sync>;

#[cfg(test)]
impl ChatRequest {
    /// An empty plan-mode request for tests; override fields with struct update syntax.
    pub(crate) fn for_test() -> Self {
        Self {
            provider: String::new(),
            model: "m".into(),
            effort: Effort::High,
            mode: HarnessMode::Plan,
            cwd: std::env::temp_dir(),
            extra_roots: Vec::new(),
            system: String::new(),
            messages: Vec::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            approval: None,
            mcp_servers: Vec::new(),
            budget: Default::default(),
            agent_session: None,
            side: false,
            diagnostics: None,
            env: TurnEnv::default(),
        }
    }
}

impl std::fmt::Debug for ChatRequest {
    /// Message bodies and the system prompt are summarised (sizes only): they can hold secrets.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatRequest")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("effort", &self.effort)
            .field("mode", &self.mode)
            .field("cwd", &self.cwd)
            .field("extra_roots", &self.extra_roots)
            .field("system_bytes", &self.system.len())
            .field("messages", &self.messages.len())
            .field("approval", &self.approval.is_some())
            .field("agent_session", &self.agent_session.is_some())
            .field("mcp_servers", &self.mcp_servers.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod cost_cap_tests {
    use super::*;

    #[test]
    fn a_cap_is_handed_over_in_whole_cents_and_none_as_nothing() {
        let mut request = ChatRequest::for_test();
        assert!(request.cost_cap_args().is_empty());
        request.budget.cost_microusd = 1_239_999;
        assert_eq!(request.cost_cap_args(), ["--max-budget-usd", "1.23"]);
        request.budget.cost_microusd = 9_999;
        assert!(request.cost_cap_args().is_empty());
    }

    #[test]
    fn a_dispatch_turn_does_not_let_claude_wait_out_a_limit() {
        let removed = |request: &ChatRequest| {
            let mut command = lumen_common::proc::command("claude");
            command.env("CLAUDE_CODE_RETRY_WATCHDOG", "1");
            request.keep_limits_reported(&mut command);
            command
                .get_envs()
                .any(|(name, value)| name == "CLAUDE_CODE_RETRY_WATCHDOG" && value.is_none())
        };
        let mut request = ChatRequest::for_test();
        assert!(!removed(&request), "a chat keeps the user's choice");
        request.env = TurnEnv::new(vec![("A".to_owned(), "1".to_owned())], &[]);
        assert!(removed(&request));
    }
}
