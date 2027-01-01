//! Local plugin manifest support for Lumen.
//!
//! Discovers `lumen-plugin.json` manifests from the repo and the app data
//! directory, tracks trust/enable state in `plugin-state.json`, and resolves
//! declared commands, hooks, and MCP servers. Plugin code is never executed.
//!
//! Concerns: `manifest` parsing and validation, `discover` directory scan,
//! `trust` persisted trust/enable state, `resolve` aliases, hooks and MCP
//! servers of active plugins, [`summary()`] the `/plugin` text.

mod content;
pub(crate) mod discover;
pub(crate) mod key;
pub(crate) mod manifest;
mod resolve;
mod select;
mod summary;
#[cfg(test)]
mod test_support;
mod trust;
pub mod v2;

use std::path::PathBuf;

pub(crate) use content::Allowed;
pub use discover::{dev_paths_file, discover, load_dev_paths, problems};
pub use key::{Origin, PluginKey};
pub use resolve::{hook_commands, mcp_servers, resolve_alias};
pub use select::named;
pub use summary::summary;
pub(crate) use trust::is_enabled;
pub use trust::{set_enabled, set_trusted};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCommand {
    pub alias: String,
    pub command: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginMcpServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Address of a remote (HTTP) server; `command` is empty then. Only format-2 plugins declare these.
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginManifest {
    pub name: String,
    pub version: String,
    pub description: String,
    pub commands: Vec<PluginCommand>,
    pub hooks: Vec<(String, Vec<String>)>,
    pub mcp: Vec<PluginMcpServer>,
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plugin {
    pub id: String,
    pub manifest: PluginManifest,
    pub dir: PathBuf,
    pub trusted: bool,
    pub enabled: bool,
    pub source: String,
    /// SHA-256 of the manifest, the rest of the plugin directory and (repo plugins) the repository path;
    /// trust is only valid for this exact content in this place.
    pub manifest_hash: String,
    /// Trusted once, but the manifest differs (or predates hash tracking): untrusted until re-trusted.
    pub changed: bool,
    /// Format-2 detail (profile, capabilities, contributions, consent); `None` for a format-1 plugin.
    pub v2: Option<std::sync::Arc<v2::registry::PluginV2>>,
}

/// Status shown when a previously trusted plugin no longer matches its trusted manifest.
pub const PLUGIN_CHANGED_STATUS: &str =
    "Plugin changed since it was trusted; review and trust again";

impl Plugin {
    /// Trusted and enabled: only active plugins contribute commands, hooks and MCP servers.
    fn is_active(&self) -> bool {
        self.trusted && self.enabled
    }

    /// What the records of this plugin are kept under. It reads the disk.
    #[must_use]
    pub fn key(&self) -> PluginKey {
        PluginKey::new(&self.source, &self.repo(), &self.id)
    }

    /// The repository of a repository plugin (`<repository>/.lumen/plugins/<id>`); else empty.
    pub(crate) fn repo(&self) -> PathBuf {
        let repo = (self.source == "repo")
            .then(|| self.dir.ancestors().nth(3))
            .flatten();
        repo.map(|repo| {
            lumen_common::paths::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf())
        })
        .unwrap_or_default()
    }
}
