//! State unit tests.

/// Names the unit tests reach through `use crate::*`.
pub(crate) mod prelude {
    pub(crate) use std::cell::RefCell;
    pub(crate) use std::collections::HashSet;
    pub(crate) use std::path::{Path, PathBuf};
    pub(crate) use std::sync::Arc;
    pub(crate) use std::time::{Duration, Instant};

    pub(crate) use lumen_core::dock::PRIMARY_GROUP;
    pub(crate) use lumen_core::timeutil::now_secs;

    pub(crate) use crate::app_state::sample_data_flag_enabled;
    pub(crate) use crate::types::{ContextMenuState, FocusArea, ViewerState};
}

mod agent_backend;
mod agent_history;
mod agent_launch;
mod agent_maintain;
#[cfg(unix)]
mod agent_options;
mod agent_protocols;
mod agent_reach;
mod agents_approvals;
mod app_menu;
mod app_menu_native;
mod approval_attention;
mod automations;
mod background_tasks;
mod bots;
mod bots_host;
mod centre_tabs;
mod chat_interaction;
mod chat_mention;
mod chat_options;
mod chat_turns;
mod checkpoints;
#[cfg(unix)]
mod cli_accounts;
mod cold_readers;
mod commands;
mod concurrent_turns;
mod context_management;
mod continue_in;
mod debug_editor;
mod deep_links;
#[cfg(unix)]
mod detached_turns;
#[cfg(unix)]
mod dictation;
mod dock_layout;
mod document_pictures;
mod editor;
mod editor_history;
mod editor_image;
mod editor_latency;
mod editor_tabs;
mod editor_tools;
mod error_text;
mod evidence;
mod exit_safety;
mod file_ops;
mod files_viewer;
mod first_run;
mod image_lightbox;
mod inbox_keepawake;
mod insights_pages;
mod integrations_pane;
mod key_routing;
mod keymap;
mod keymap_surfaces;
mod language;
mod lsp_editor;
mod lsp_features;
mod mcp_trust;
mod menu_keys;
mod modal_input_menu;
mod orchestration;
mod pages;
mod permission;
mod persist_golden;
mod persist_journal;
mod persist_robust;
mod persist_store;
mod phone;
mod plugin_contrib;
mod plugin_host;
mod pref_readers;
mod rail;
mod ranking;
mod recovery;
mod restore_safety;
mod save_cost;
mod save_worker;
mod scroll_menus;
mod search;
mod search_quick;
mod security;
mod send_queue;
mod session_history;
mod session_nav;
mod settings_general;
mod settings_general_prefs;
mod settings_pages;
mod settings_select;
mod settings_workflow;
mod setup_cost;
mod shared_process;
mod sidebar_drop;
mod skill_draft;
mod slash_paths;
mod split_panes;
mod ssh_question;
mod state_ops_off_thread;
mod status_lint;
pub(crate) mod support;
mod tab_invariants;
mod terminal_panes;
mod terminal_park;
mod terminal_restore;
mod text_input;
mod tick_turn;
mod tool_fetch;
#[cfg(unix)]
mod tool_trust;
mod transcript_cold;
mod ui_thread_io;
mod viewer_ext;
mod vim_editing;
mod vim_visual;
mod workspace_info;
mod workspace_sessions;
