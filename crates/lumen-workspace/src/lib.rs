//! Workspace-level services with no `State` coupling: fuzzy file index (`quick`), git-worktree projects, plugin discovery and trust, event hooks, search and scheduled automations.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

mod error;
pub use error::WorkspaceError;
pub mod automations;
mod build_cache;
pub mod clipboard_files;
pub mod command_binding;
pub mod content_pins;
pub mod file_ops;
pub mod file_trash;
pub mod folder_review;
pub mod hook_gate;
pub mod hooks;
pub mod import;
pub mod open_in;
pub mod placement;
pub mod plugins;
pub mod ports;
pub mod projects;
pub mod quick;
pub mod repo_config;
pub mod search;
pub mod skills;
pub mod task_group;
pub mod testing;
pub mod tool_pipeline;
pub mod watch;
pub mod worktree;
pub mod worktree_env;
pub mod worktree_overlap;
pub mod worktree_scan;
pub mod worktree_sources;
