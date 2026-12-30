//! The catalog of agent CLIs: 47 launch modes with detection, launch, prompt injection, permission
//! presets, resume, install and update data.
//!
//! The table is static data. Order: the ten agents earlier Lumen versions listed first (so
//! settings and index-based callers keep their meaning), then the rest.

mod fourth;
mod listed_first;
mod second;
mod third;

use lumen_common::admin_policy::{CLAUDE_CLI, CODEX_CLI};

use crate::spec::{
    AgentSpec, ForkStyle, InstallCommand, KeyQuirks, Platform, PromptInjection, ReadySignal,
    ReleaseSource, ResumeSpec, TrustKind, UpdateHint,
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
    chat_provider: None,
    headless_args: &[],
    add_dir_flag: None,
    has_transcripts: false,
    fork: None,
    home_env: None,
    skills_dir: None,
    policy_cli: None,
    refuses_root_bypass: false,
};

/// Every launch mode, in listing order.
pub static AGENTS: [AgentSpec; 47] = [
    listed_first::CLAUDE,
    listed_first::CODEX,
    listed_first::GEMINI,
    listed_first::OPENCODE,
    listed_first::CURSOR,
    listed_first::COPILOT,
    listed_first::DROID,
    listed_first::AIDER,
    listed_first::GOOSE,
    listed_first::AMP,
    second::CLAUDE_AGENT_TEAMS,
    second::CODEBUDDY,
    second::OPENCLAUDE,
    second::AUTOHAND,
    second::ANTE,
    second::TRAE,
    second::OPENCODE2,
    second::MIMO_CODE,
    second::MINIMAX_CODE,
    second::PI,
    second::OMP,
    second::PRIME_AGENT,
    second::QODER,
    third::QODER_CN,
    third::ANTIGRAVITY,
    third::KILO,
    third::KIRO,
    third::CRUSH,
    third::AUG,
    third::CLINE,
    third::FREEBUFF,
    third::CODEBUFF,
    third::COMMAND_CODE,
    third::CONTINUE,
    third::KIMI,
    fourth::MISTRAL_VIBE,
    fourth::QWEN_CODE,
    fourth::ROVO,
    fourth::HERMES,
    fourth::OPENCLAW,
    fourth::GROK,
    fourth::MUSE,
    fourth::DSH,
    fourth::ZCODE,
    fourth::DEVIN,
    fourth::JCODE,
    fourth::REASONIX,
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
