//! MCP servers in Settings: list, add, edit, enable, disable and remove the servers of the user's
//! own `mcp.json` (the file the agent already reads), and show the trust state of the servers a
//! workspace brings along.
//!
//! A disabled server moves from `mcpServers` to `disabledMcpServers` in the same file. The loader
//! reads only `mcpServers`, so a disabled server is simply not started, and enabling it moves the
//! entry back unchanged. The file is always written in the `{"mcpServers": {..}}` form.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lumen_provider::{McpServerStats, McpToolChange};
use serde_json::{Map, Value};

use super::nav::{Confirm, SettingsField};
use crate::State;
use crate::status::StatusMessage;

mod catalog;
mod form;
mod state;
mod user_file;
pub use catalog::{MCP_CATALOG, McpCatalogEntry};
use form::entry_of;
pub use form::{McpForm, quote_word, split_words};
use user_file::keep_unowned_keys;

const ENABLED_KEY: &str = "mcpServers";
const DISABLED_KEY: &str = "disabledMcpServers";
/// The loader keeps at most this many servers.
const MAX_SERVERS: usize = 16;

/// How a server is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpTransport {
    Stdio,
    Http,
}

/// One server row of the Settings list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpEntry {
    pub name: String,
    pub transport: McpTransport,
    /// Command (stdio) or URL without credentials (http), for display.
    pub target: String,
    pub arg_count: usize,
    pub enabled: bool,
    /// The administrator policy does not let this server start.
    pub blocked: bool,
}

/// What is worth knowing about a server beyond its configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpNote {
    /// Tools, token cost and last call, once the server has been listed.
    pub stats: Option<McpServerStats>,
    /// The package an `npx`/`uvx` launch fetches without an exact version.
    pub unpinned: Option<String>,
}

/// Trust state of the workspace's own MCP files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMcpTrust {
    /// No `mcp.json` in the workspace.
    NoFile,
    Trusted,
    /// Present but not approved (or changed since it was).
    Pending {
        changed: bool,
    },
}

#[derive(Debug, Default)]
pub struct McpUi {
    pub(crate) entries: Vec<McpEntry>,
    pub(crate) workspace: Vec<String>,
    pub(crate) trust: Option<WorkspaceMcpTrust>,
    pub(crate) warnings: Vec<String>,
    pub(crate) form: Option<McpForm>,
    /// Why the form was refused, shown under it.
    pub(crate) form_error: Option<String>,
    pub(crate) file_error: Option<String>,
    pub(crate) catalog_open: bool,
    pub(crate) catalog_view: String,
    pub(crate) auth: super::mcp_auth::McpAuthState,
    /// Per server name.
    notes: BTreeMap<String, McpNote>,
    /// Tools switched off until the user approves their new definition.
    changes: Vec<McpToolChange>,
    /// When the pane last read its data, in Unix seconds.
    read_at: i64,
}

impl McpUi {
    pub fn entries(&self) -> &[McpEntry] {
        &self.entries
    }

    pub fn note(&self, name: &str) -> Option<&McpNote> {
        self.notes.get(name)
    }

    pub fn changes(&self) -> &[McpToolChange] {
        &self.changes
    }

    /// When the pane last read its data, in Unix seconds.
    pub const fn read_at(&self) -> i64 {
        self.read_at
    }

    /// Names of the servers the workspace's own files define.
    pub fn workspace_servers(&self) -> &[String] {
        &self.workspace
    }

    pub fn trust(&self) -> WorkspaceMcpTrust {
        self.trust.unwrap_or(WorkspaceMcpTrust::NoFile)
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub const fn form(&self) -> Option<&McpForm> {
        self.form.as_ref()
    }

    pub fn form_error(&self) -> Option<&str> {
        self.form_error.as_deref()
    }

    /// Why the user file cannot be edited (unreadable or too large), if it cannot.
    pub fn file_error(&self) -> Option<&str> {
        self.file_error.as_deref()
    }

    pub const fn catalog_open(&self) -> bool {
        self.catalog_open
    }

    pub fn catalog_view(&self) -> &str {
        &self.catalog_view
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    #[test]
    fn editing_keeps_the_keys_the_form_does_not_own() {
        let old = serde_json::json!({
            "command": "run", "args": ["a"], "env": {"K": "1"}, "timeout": 9, "type": "stdio"
        });
        let edited = keep_unowned_keys(Some(&old), serde_json::json!({ "command": "other" }));
        assert_eq!(
            edited,
            serde_json::json!({ "command": "other", "timeout": 9, "type": "stdio" })
        );
        let moved = keep_unowned_keys(
            Some(&old),
            serde_json::json!({ "url": "https://mcp.internal" }),
        );
        assert_eq!(
            moved,
            serde_json::json!({ "url": "https://mcp.internal", "timeout": 9 })
        );
    }
}
