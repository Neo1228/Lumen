//! File and directory names shared by Lumen's on-disk stores.
//!
//! One definition per store keeps the desktop app, the CLI, the companion and the provider from
//! drifting apart on the names they read and write.

use std::path::{Path, PathBuf};

pub use lumen_common::paths::{canonicalize, simplified};

/// Session store in the data directory (`sessions.json`).
pub const SESSIONS_FILE: &str = "sessions.json";

/// Append-only session log beside the store (`sessions.log.jsonl`).
pub const SESSIONS_LOG_FILE: &str = "sessions.log.jsonl";

/// Advisory lock guarding the session store (`sessions.lock`).
pub const SESSIONS_LOCK_FILE: &str = "sessions.lock";

/// Companion snapshot written beside the session store (`companion-state.json`).
pub const COMPANION_STATE_FILE: &str = "companion-state.json";

/// User preferences beside the session store (`preferences.json`).
pub const PREFERENCES_FILE: &str = "preferences.json";

/// Workspace-local Lumen directory (`.lumen`).
pub const LUMEN_DIR: &str = ".lumen";

/// MCP server configuration file (`mcp.json`).
pub const MCP_FILE: &str = "mcp.json";

/// Workspace trust grant store (`workspace-trust.json`).
pub const WORKSPACE_TRUST_FILE: &str = "workspace-trust.json";

/// Addresses a person approved for an MCP sign-in (`tool-oauth-hosts.json`).
pub const SIGN_IN_HOSTS_FILE: &str = "tool-oauth-hosts.json";

/// File listing paths copied into a new worktree (`.worktreeinclude`).
pub const WORKTREE_INCLUDE_FILE: &str = ".worktreeinclude";

/// Workspace file in `.lumen`.
pub fn workspace_file(cwd: &Path, name: &str) -> PathBuf {
    cwd.join(LUMEN_DIR).join(name)
}
