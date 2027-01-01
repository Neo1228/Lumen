//! Agent status: managed hook installation and reception, payload normalisation and the
//! four-state status store. Holds no application state; `lumen-state` feeds it and renders it.

#![warn(unreachable_pub)]

mod agents;
mod hook_server;
mod install;
mod model;
mod normalize;
mod presence;
mod screen;
mod scripts;
mod store;
mod title;

pub use agents::{GateProtocol, GateReply, gate_protocol};
pub use hook_server::{
    HookEndpoint, HookServer, MAX_HOOK_BODY_BYTES, MAX_HOOK_HEAD_BYTES, tokens_match,
};
pub use install::{
    ConfigStyle, GATED_AGENTS, InstallState, InstallStatus, InstallerSpec, MANAGED_AGENTS, install,
    install_all, installer_spec, refresh_gates, remove, remove_all, status, status_all, user_home,
};
pub use model::{
    AGENT_AUTH_BLOCK_QUIET_MS, AGENT_DONE_QUIET_MS, AgentOutcome, AgentStatusState, DotState,
    HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS, HookUpdate, ProgramStatusFacet,
    STATUS_HOOK_PROTOCOL_VERSION, StatusNotice, StatusOrigin, StatusPayload, StatusTransition,
    SubagentRow,
};
pub use normalize::normalize_hook;
pub use presence::{ForegroundProcess, agent_among, agent_from_argv, foreground_process};
pub use screen::screen_awaits_answer;
pub use scripts::{
    AGENT_HOOKS_DIR, ENDPOINT_FILE, GATE_EVERYWHERE, HookIngress, SCRIPTS_DIR, SPOOL_DIR,
    agent_hooks_dir, endpoint_path, hook_command, posix_script, script_path, spool_dir,
    windows_script, write_endpoint_file, write_hook_script,
};
pub use store::{AgentPhase, AgentStatusRow, AgentStatusStore, app_agent_type};
pub use title::{TitleStatus, classify_title};
