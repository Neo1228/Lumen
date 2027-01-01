//! Lumen application state: sessions, persistence, slash commands, provider requests, background event polling, and keyboard/scroll input.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations)]
#![warn(
    clippy::too_many_lines,
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

mod accounts;
mod admin;
mod agent_backend;
mod agent_change;
mod agent_detach;
mod agent_handoff;
mod agent_hibernate;
mod agent_history;
mod agent_keys;
mod agent_launch;
mod agent_launch_plan;
mod agent_maintain;
mod agent_options;
mod agent_registry;
mod agent_scenes;
mod agent_session_list;
mod agent_status;
mod agent_surface;
mod agents;
mod app_menu;
mod app_menu_native;
mod app_state;
pub mod approval_reading;
mod approval_reply;
mod approval_rules;
mod approval_steer;
mod approval_summary;
mod approvals;
mod artifacts;
mod attach_picker;
mod attachments;
mod attention;
pub mod attention_list;
mod authorship;
mod automation;
mod automations_ui;
mod bots_ui;
mod browser;
mod chat;
mod chat_compact;
mod chat_context;
mod chat_interaction;
mod chat_mention;
mod chat_options;
mod chat_purge;
mod chat_queue;
mod chat_shake;
mod checkpoints;
mod cli_accounts;
mod cli_install;
mod clipboard;
mod clipboard_image;
mod clock;
mod command_sandbox;
mod common;
mod composer_field;
mod connections;
mod context_info;
mod continue_in;
mod cost;
mod crash;
mod dashboard;
pub mod data_removal;
mod deep_links;
mod dictation;
mod dock;
mod draft;
mod drag;
mod editor;
mod emulator_screen;
mod errors;
mod evidence;
mod extents;
mod file_jobs;
mod files;
mod forge;
mod forge_pages;
mod git;
mod goal_check;
mod goal_loop;
mod groups;
mod headless_run;
mod history;
mod history_cli;
mod hooks_trust;
mod host;
pub mod i18n;
mod image_lightbox;
mod inbox;
mod input;
mod kanban;
mod keymap;
mod layout;
mod lsp;
mod mcp_slash;
mod menus;
mod model;
mod model_catalog;
mod model_routing;
mod notes;
mod notify;
mod onboarding;
mod orchestration;
mod os;
pub mod overlay_dialogs;
mod pages;
mod palette;
mod palette_sources;
mod pane_kinds;
mod pane_prefs;
mod panes;
mod perf_notices;
mod permission_row;
mod persist;
mod pet;
#[cfg(test)]
mod picker_tests;
mod pinch;
mod platform;
mod plugin_actions;
mod plugin_catalog;
mod plugin_host;
mod plugin_language;
mod plugin_scenes;
mod plugins;
mod pr_notice;
pub mod profile_backup;
mod projects;
mod provider_headers;
mod reads;
mod reexports;
mod remote_hosts;
mod remote_prompt;
mod report;
mod restore_guard;
pub mod safe_mode;
mod scenes;
mod seed_data;
mod selection;
mod session;
mod session_nav;
mod session_undo;
mod settings;
mod sharing;
mod sidebar_plan;
mod skill_draft;
mod skill_review;
mod skills;
mod slash;
mod slash_popup;
mod spend_limit;
mod starter_tasks;
mod stats;
mod status;
mod status_bar;
mod subagents;
mod tabs;
mod tasks;
mod terminal;
mod test_explorer;
mod tick;
mod todos;
mod tool_fetch;
mod tool_trust;
mod turn_machine;
mod turn_stall;
mod turn_state;
#[cfg(test)]
mod two_windows;
mod types;
mod updates;
mod usage_limit;
mod user_input_cards;
mod util;
pub mod view_jobs;
mod viewer_ext;
mod web_search;
pub mod window_registry;
mod workspace;
mod workspace_info;
mod workspace_search;
mod workspaces;

#[cfg(any(test, feature = "test-support"))]
mod test_hooks;
#[cfg(test)]
mod tests;
#[cfg(test)]
use tests::prelude::*;

pub use agent_options::AgentOptionsLine;
pub use reexports::*;

pub(crate) use app_state::ScrollGlide;

use crate::groups::*;
use crate::persist::PersistState;

/// All application state, one sub-struct per concern (see the `groups` module and
/// `docs/architecture/state.md`).
pub struct State {
    /// The session list, the open one, usage totals, undo buffers and the sidebar search.
    pub(crate) chats: ChatList,
    /// The unsent message and everything that feeds it.
    pub(crate) composer: Composer,
    /// Provider, model, effort and mode, and what the providers report.
    pub(crate) models: ModelChoice,
    /// Running turns, approvals, checkpoints, spend and todos.
    pub(crate) chat: ChatRuntime,
    /// Presentation of the open transcript.
    pub(crate) transcript: Transcript,
    /// Window size, panes, tabs, focus, drags and list scroll offsets.
    pub(crate) layout: Layout,
    /// Pointer, hover, open menus and one-shot motion cues.
    pub(crate) frame: FrameState,
    /// Pickers, Quick Open and Jump, with their indexes and jobs.
    pub(crate) palette: Palette,
    /// The editor buffer, its preferences, LSP, DAP and diagnostics.
    pub(crate) code: CodeTools,
    /// The viewer, lightbox, browser panel and device screen.
    pub(crate) preview: Preview,
    /// Shown, split, parked and floating terminals.
    pub(crate) terms: Terminals,
    /// Agents: runs, CLI catalog, status, history and orchestration.
    pub(crate) fleet: Fleet,
    /// The open folder, the other workspaces and their lists.
    pub(crate) ws: WorkspaceState,
    /// File tree, file jobs, trash and workspace search.
    pub(crate) files: FileOps,
    /// Plugins and the trust prompts for hooks and MCP.
    pub(crate) ext: Extensions,
    /// Work that starts without a prompt: automations and bots.
    pub(crate) automation: AutomationState,
    /// Inbox, toasts, sounds, keep-awake and the pet.
    pub(crate) attention: Attention,
    /// App-wide settings, keys, updates, platform services and dialogs.
    pub(crate) app: AppShell,
    /// What the hosting process provides: data directory, clipboard, tasks and scene flags.
    pub(crate) host: Host,
    /// The status line; almost every concern writes it.
    pub(crate) status: StatusMessage,
    /// Where and how sessions are written.
    store: PersistState,
    /// Source control panel and diff views.
    scm: ScmState,
    /// Tasks page, pull/merge request page and checks panel.
    pub(crate) forge: forge_pages::ForgeUi,
    /// Full pages (Stats, Session history, Artifacts, Skills) and the accounts/profiles state.
    pub(crate) pages: pages::Pages,
    /// Waits for the job threads, after everything above has cancelled its own.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) jobs_end: test_hooks::JobsEnd,
    /// The test folder the data directory lies in. Last, so it is removed after everything
    /// above has written what it writes when dropped.
    #[cfg(any(test, feature = "test-support"))]
    _test_dir: Option<lumen_common::testutil::TestDir>,
}
