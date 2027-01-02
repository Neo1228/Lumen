//! Multi-provider LLM transport for Lumen.
//!
//! Providers: OpenGateway (OpenAI-compatible SSE), Anthropic Messages, Gemini generateContent,
//! the native agent harness, Codex CLI, Claude Code CLI and Ollama.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

/// Set on a chat's Claude Code process: its calls are gated by the chat, so `lumen hook gate` does
/// not ask about them a second time.
pub const CHAT_GATED_ENV: &str = "LUMEN_CHAT_GATED";

#[cfg(test)]
mod admin_tests;
mod agentproto;
mod anthropic;
mod approval_mode;
pub mod approval_risk;
pub mod approval_rules;
mod audio;
pub mod bench;
mod chunk;
mod claude;
mod codex;
mod config;
mod decide;
mod discovery;
mod emit;
#[cfg(any(test, feature = "test-support"))]
mod fake;
#[cfg(test)]
mod http_tls_tests;
#[cfg(any(test, feature = "test-support"))]
pub use fake::Responder as FakeResponder;
pub mod fixed_cost;
mod gemini;
mod http;
mod images;
pub mod lifecycle;
mod mcp;
mod model_table;
mod native;
mod ollama;
mod openai;
mod openai_compat;
#[cfg(any(test, feature = "test-support"))]
mod permission_probe;
mod prefix;
mod process;
pub mod record;
mod registry;
pub mod spill;
mod sse;
pub mod todo;
mod tokens;
mod types;
mod wire;

pub use agentproto::acp::AgentCalls;
pub use agentproto::hosted::{
    AgentHost, AgentLaunch, HostLink, HostedAgent, HostedControl, HostedEvent,
};
pub use approval_mode::ApprovalMode;
pub use audio::{
    DEFAULT_TRANSCRIPTION_MODEL, MAX_AUDIO_BYTES, TranscriptionTarget, transcribe_audio_with_prompt,
};
pub use claude::BUDGET_STOP;
#[cfg(any(test, feature = "test-support"))]
pub use config::use_data_dir_for_tests;
pub use config::{DataDirEnv, lumen_data_dir, lumen_data_dir_for};
pub use discovery::{
    CliCommand, CliModel, agent_commands, fast_switch, is_model_id, save_reported, set_fast_switch,
};
pub use images::{
    MAX_IMAGE_BYTES, MAX_IMAGES_PER_MESSAGE, attachment_from_bytes, attachment_from_path,
    base64_encode, image_media_type, is_image_path,
};
pub use mcp::{
    BearerSource, McpConfig, McpDiffKind, McpDiffLine, McpError, McpPromptArgumentInfo,
    McpPromptInfo, McpResourceInfo, McpServerConfig, McpServerStats, McpToolChange,
    approve_mcp_tool, count_noun, get_mcp_prompt, list_mcp_prompts, list_mcp_resources,
    load_mcp_config_from_paths, map_prompt_arguments, mcp_config_summary, mcp_server_stats,
    mcp_tool_changes, parse_mcp_config, pending_workspace_mcp, pending_workspace_mcp_in,
    read_mcp_resource, set_deferred_mcp_tools, set_mcp_bearer_source, set_shared_processes,
    trust_workspace_mcp_in, unpinned_mcp_package, untrust_workspace_mcp_in,
};
pub use mcp::{McpProxyGates, McpProxyOptions, run_mcp_proxy};
/// The tool name of the rows that hold a subagent's own messages.
pub const SUBAGENT_MESSAGE: &str = claude::SUBAGENT_TEXT;
/// The tool name of the row saying a subagent stopped at its token budget; `detail` is the cap.
pub const SUBAGENT_BUDGET: &str = claude::SUBAGENT_BUDGET_ROW;
/// The tool name of the row counting what one subagent of the built-in agent has spent; `detail`
/// is `<input tokens> <output tokens> <cost in USD>`.
pub const SUBAGENT_USAGE: &str = "subagent_usage";
/// The tool name of the row saying why a reply stopped before its end; `detail` is the reason.
pub const RESPONSE_STOPPED: &str = wire::STOP_NOTICE_ROW;
/// Subagents the built-in agent runs at once unless the request names another number.
pub const SUBAGENT_PARALLEL_DEFAULT: usize = 4;
/// Most subagents the built-in agent runs at once, whatever the request asks for.
pub const SUBAGENT_PARALLEL_MAX: usize = 8;
pub use lumen_core::session::{ToolExchange, ToolRound};
pub use model_table::{
    DEFAULT_CONTEXT_WINDOW, LOCAL_DEFAULT_CONTEXT_WINDOW, MAX_OUTPUT_RESERVE, MIN_OUTPUT_RESERVE,
    ModelFamily, ModelInfo, ModelPricing, PRICES_CHECKED, context_window, family_for, input_budget,
    model_info, output_reserve,
};
pub use native::gate::{gate_folder, in_data_folder};
pub use native::routing::{self, Purpose, Routing};
pub use native::{head_tail, line_counts, run_shell_bounded, serve_agent_tools, text_diff_preview};
pub use openai_compat::{EndpointError, endpoint_error};
#[cfg(any(test, feature = "test-support"))]
pub use permission_probe::{ProbeAgent, ProbeCall, probe};
pub use prefix::{CacheBreakCause, in_conversation};
pub use registry::ProviderRegistry;
pub use registry::table::{
    ACP_PREFIX, NATIVE_ID, OPENGATEWAY_ID, ProviderTraits, provider_ids, provider_traits,
};
pub use tokens::{
    CalibrationEntry, CountKind, TokenCalibration, TokenCount, TokenCounter, TokenEncoding,
    TokenError, count_remote_provider, encoding_for_model, ensure_vocab, estimate_for_family,
    estimate_tokens, provider_count_available, vocab_path,
};
pub use types::{
    AgentQuestion, AgentSession, ApprovalContext, ApprovalDecision, ApprovalHook, ApprovalKind,
    ApprovalPreview, ApprovalRequest, ChangeKind, ChangeKindLine, ChatEvent, ChatMessage,
    ChatRequest, DiagnosticsHook, Effort, Failure, FailureCause, FileChange, FileContent,
    HarnessMode, ImageAttachment, ModelSpec, PostEditError, PreviewFile, PreviewHunk, PreviewLine,
    ProviderError, QuestionAnswer, QuestionOption, Reach, ResponseHeaders, Role, SecretAsk,
    SecretSlot, SubagentRef, TokenBudget, ToolActivity, ToolKind, Unseen, UnseenSide, UnseenWhy,
    Withdrawal, auto_approve_hook, deny_all_hook,
};

#[cfg(test)]
mod tests;
