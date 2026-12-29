//! Plugins and the trust prompts for hooks and MCP.

use std::path::Path;

use crate::plugin_host;

/// Plugins and the trust prompts for hooks and MCP.
pub(crate) struct Extensions {
    pub(crate) plugins: Vec<lumen_workspace::plugins::Plugin>,
    /// Format-2 plugin runtime, consent and live UI state.
    pub(crate) plugin_host: plugin_host::PluginHost,
    /// Fingerprint of the hook file the user was last told about (see `hooks_trust`).
    hooks_announced: Option<String>,
    mcp_announced: Option<String>,
}

impl Extensions {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            plugins: Vec::new(),
            plugin_host: plugin_host::PluginHost::new(data_dir),
            hooks_announced: None,
            mcp_announced: None,
        }
    }

    /// Record that the hook trust request `fingerprint` is being announced; false when it
    /// already was.
    pub(crate) fn announce_hooks(&mut self, fingerprint: &str) -> bool {
        first_time(&mut self.hooks_announced, fingerprint)
    }

    /// Announce the next pending hook request again, after trust changed.
    pub(crate) fn forget_hooks_announcement(&mut self) {
        self.hooks_announced = None;
    }

    /// [`Extensions::announce_hooks`] for workspace MCP servers.
    pub(crate) fn announce_mcp(&mut self, fingerprint: &str) -> bool {
        first_time(&mut self.mcp_announced, fingerprint)
    }

    pub(crate) fn forget_mcp_announcement(&mut self) {
        self.mcp_announced = None;
    }
}

fn first_time(announced: &mut Option<String>, fingerprint: &str) -> bool {
    if announced.as_deref() == Some(fingerprint) {
        return false;
    }
    *announced = Some(fingerprint.to_owned());
    true
}
